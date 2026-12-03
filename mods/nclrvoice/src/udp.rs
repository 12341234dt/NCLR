//! 客户端 UDP 链接：发 hello / 发音频帧 / 后台接收线程。
//!
//! 只做传输，不认识混音器：收到的字节交给调用方（生产环境是 `crate::packet`）。
//! 不依赖 `mod_api`，可用环回 socket 单独测试。

use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::protocol::{self, Codec, Frame, Kind};

/// 一次最多收多少字节。
pub const MAX_PACKET: usize = protocol::MAX_PACKET;

/// 一个已连接的语音链路（单说话者视角：自己发、自己收别人）。
pub struct Link {
    socket: UdpSocket,
    token: u32,
    sequence: u32,
    sent: u64,
}

impl Link {
    /// 绑定一个随机本地端口并连到 `remote`。
    pub fn bind(remote: SocketAddr, token: u32) -> io::Result<Self> {
        let socket = UdpSocket::bind(("0.0.0.0", 0))?;
        socket.connect(remote)?;
        Ok(Self { socket, token, sequence: 0, sent: 0 })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    pub fn token(&self) -> u32 {
        self.token
    }

    /// 已经发出去的音频帧数。
    pub fn sent_frames(&self) -> u64 {
        self.sent
    }

    /// 让服务端把这个 UDP 地址绑到令牌上。
    pub fn hello(&self) -> io::Result<()> {
        let frame = Frame {
            kind: Kind::Hello,
            speaker: 0,
            sequence: 0,
            sample_rate: 0,
            codec: Codec::PcmS16Le,
            frame_count: 0,
            token: self.token,
            position: [0.0; 3],
            payload: &[],
        };
        let mut bytes = Vec::new();
        protocol::encode(&frame, &mut bytes);
        self.socket.send(&bytes)?;
        Ok(())
    }

    /// 说再见，让服务端立刻把说话者从混音里去掉。
    pub fn bye(&self) -> io::Result<()> {
        let frame = Frame {
            kind: Kind::Bye,
            speaker: 0,
            sequence: 0,
            sample_rate: 0,
            codec: Codec::PcmS16Le,
            frame_count: 0,
            token: self.token,
            position: [0.0; 3],
            payload: &[],
        };
        let mut bytes = Vec::new();
        protocol::encode(&frame, &mut bytes);
        self.socket.send(&bytes)?;
        Ok(())
    }

    /// 把一段单声道 f32 切成 ≤960 点的帧发出去，序号递增。
    pub fn send_audio(&mut self, samples: &[f32], rate: u32) -> io::Result<()> {
        if samples.is_empty() || rate == 0 {
            return Ok(());
        }
        for chunk in samples.chunks(protocol::MAX_FRAMES as usize) {
            let payload = protocol::encode_samples(chunk, Codec::PcmS16Le);
            let frame = Frame {
                kind: Kind::Audio,
                speaker: 0, // 服务端会用玩家真实 id 覆盖
                sequence: self.sequence,
                sample_rate: rate,
                codec: Codec::PcmS16Le,
                frame_count: chunk.len() as u16,
                token: self.token,
                position: [0.0; 3], // 服务端会用权威坐标覆盖
                payload: &payload,
            };
            let mut bytes = Vec::new();
            protocol::encode(&frame, &mut bytes);
            self.socket.send(&bytes)?;
            self.sequence = self.sequence.wrapping_add(1);
            self.sent = self.sent.saturating_add(1);
        }
        Ok(())
    }

    /// 收一个包（调用方要设读超时，否则会一直阻塞）。
    pub fn recv<'a>(&self, buffer: &'a mut [u8]) -> io::Result<&'a [u8]> {
        let read = self.socket.recv(buffer)?;
        Ok(&buffer[..read])
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.socket.set_read_timeout(timeout)
    }

    /// 给接收线程用的独立句柄（同一个 socket）。
    pub fn try_clone_socket(&self) -> io::Result<UdpSocket> {
        self.socket.try_clone()
    }
}

/// 后台接收线程：每个包交给 `on_packet`，`stop` 后最多等一个读超时退出。
pub struct Receiver {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Receiver {
    /// 起一个接收线程。`on_packet` 在接收线程里跑，必须自己保证线程安全。
    pub fn spawn<F>(socket: UdpSocket, mut on_packet: F) -> io::Result<Self>
    where
        F: FnMut(&[u8]) + Send + 'static,
    {
        socket.set_read_timeout(Some(Duration::from_millis(100)))?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("nclrvoice-rx".to_owned())
            .spawn(move || {
                let mut buffer = [0u8; MAX_PACKET];
                while !flag.load(Ordering::Relaxed) {
                    match socket.recv(&mut buffer) {
                        Ok(0) => {}
                        Ok(read) => on_packet(&buffer[..read]),
                        Err(error)
                            if error.kind() == io::ErrorKind::WouldBlock
                                || error.kind() == io::ErrorKind::TimedOut => {}
                        Err(_) => break,
                    }
                }
            })?;
        Ok(Self { stop, thread: Some(thread) })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn pair() -> (Link, Link) {
        // 一条链路当服务端（只收），一条当客户端。
        let server_socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let server_addr = server_socket.local_addr().unwrap();
        let client = Link::bind(server_addr, 42).unwrap();
        let server = Link {
            socket: server_socket,
            token: 0,
            sequence: 0,
            sent: 0,
        };
        (client, server)
    }

    #[test]
    fn audio_frames_arrive_decoded_with_the_token() {
        let (mut client, server) = pair();
        client.hello().unwrap();
        client.send_audio(&[0.5, -0.5, 0.0, 0.25], 16_000).unwrap();

        let mut hello_buffer = [0u8; MAX_PACKET];
        let hello = protocol::decode(server.recv(&mut hello_buffer).unwrap()).unwrap();
        assert_eq!(hello.kind, Kind::Hello);
        assert_eq!(hello.token, 42);

        let mut audio_buffer = [0u8; MAX_PACKET];
        let audio = protocol::decode(server.recv(&mut audio_buffer).unwrap()).unwrap();
        assert_eq!(audio.kind, Kind::Audio);
        assert_eq!(audio.frame_count, 4);
        assert_eq!(audio.sample_rate, 16_000);
        assert_eq!(audio.token, 42);
        let samples = protocol::samples(&audio);
        assert_eq!(samples.len(), 4);
        assert!((samples[0] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn sequences_increase_per_frame() {
        let (mut client, server) = pair();
        let silence = vec![0.0f32; 1000]; // 超过 960，会切成两帧
        client.send_audio(&silence, 48_000).unwrap();

        let mut first_buffer = [0u8; MAX_PACKET];
        let first = protocol::decode(server.recv(&mut first_buffer).unwrap()).unwrap();
        let mut second_buffer = [0u8; MAX_PACKET];
        let second = protocol::decode(server.recv(&mut second_buffer).unwrap()).unwrap();
        assert_eq!(first.sequence, 0);
        assert_eq!(second.sequence, 1);
        assert_eq!(first.frame_count, 960);
        assert_eq!(second.frame_count, 40);
        assert_eq!(client.sent_frames(), 2);
    }

    #[test]
    fn empty_or_rateless_audio_sends_nothing() {
        let (mut client, _server) = pair();
        client.send_audio(&[], 48_000).unwrap();
        client.send_audio(&[0.1, 0.2], 0).unwrap();
        assert_eq!(client.sent_frames(), 0);
    }

    #[test]
    fn the_receiver_thread_hands_packets_to_the_callback() {
        let (mut client, server) = pair();
        let socket = server.try_clone_socket().unwrap();
        let (sender, receiver) = mpsc::channel();
        let mut listener = Receiver::spawn(socket, move |bytes| {
            let _ = sender.send(bytes.to_vec());
        })
        .unwrap();

        client.send_audio(&[0.25f32; 8], 48_000).unwrap();
        let packet = receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("the thread should deliver the packet");
        let frame = protocol::decode(&packet).unwrap();
        assert_eq!(frame.speaker, 0);
        assert_eq!(frame.token, 42);

        listener.stop();
    }

    #[test]
    fn bye_is_a_control_packet() {
        let (client, server) = pair();
        client.bye().unwrap();
        let mut buffer = [0u8; MAX_PACKET];
        let frame = protocol::decode(server.recv(&mut buffer).unwrap()).unwrap();
        assert_eq!(frame.kind, Kind::Bye);
        assert_eq!(frame.token, 42);
    }
}
