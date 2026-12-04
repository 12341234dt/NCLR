# 触摸测试说明（iOS 17/18）

## 这版改了什么

- 触摸桥不再依赖 `WinitUIView` 类名：只要游戏窗口可见就安装，转发坐标用窗口 surface 像素。
- 桥安装在 UIKit 的 key-window 通知所给的那个窗口上，不再依赖 scene 列表已经收录新窗口。
- 触摸开始时先把游戏窗口设为 key（`send_touch` 在无 key window 时会丢弃事件）。
- `delaysTouchesBegan = YES`，桥成为唯一触摸来源，避免“原生 Started 被取消、合成事件又没到”。
- 没有可转发窗口时不再取消手指（fail-open），并写日志。
- 只有 `extendedGamepad` 才接管触控；杂牌/非标准手柄不再关掉触摸。
- 鼠标：`GCMouseDidConnectNotification` 直接挂 handler（iPhone 上 `.mice` 为空也能用）。
- 键盘：切后台/失焦释放所有按键，避免卡键。
- 引擎补丁：`IOS_HARDWARE_MOUSE` 改为按 shell 报告的“鼠标存在”设置，不再要求同时有手柄；单接鼠标也能进入指针捕获/视角。
- iPhone 不再挂 pointer lock / hover / `UIPointerInteraction`，这些只在 iPad 生效。

## 打包

```bash
export MAIN_SOURCE=$PWD/ios/main_l1.m
bash ios/build-local.sh
```

## 验证步骤

1. 确认 `Documents/` 下没有 `disable-touch-bridge.txt`（有就删掉再启动）。
2. 进入世界，点屏幕 / 推摇杆。
3. 取两个日志：
   - `Documents/nclr-startup.log`
   - `Documents/engine.log`（引擎 stderr）

### 预期日志

`nclr-startup.log`：

```
hw: idiom=0 kb=0 mouse=0(events=0 seen=0) pad=0(- ext=0) attached=0
touch bridge: installed iOS 18 window=UIWindow view=WinitUIView key=1
touch bridge: forward phase=0 window=UIWindow key=1
```

`engine.log`：

```
Horizon: ios hardware input attached=0 mouse=0
Horizon: shell touch start id=... at 812,1660 (#0)
```

### 判据

| 现象 | 结论 |
| --- | --- |
| 没有 `touch bridge: installed`，但有 `touch bridge: no visible window yet` | 游戏窗口还没可见/没被 UIKit 列为 key：把日志发回 |
| 没有 `touch bridge: installed` 也没有上面那行 | 桥被开关关掉了，或 `running` 还是 false |
| 有 `installed`，没有 `forward` | 识别器没收到手指：窗口/手势被别的视图挡住 |
| 有 `forward`，engine.log 没有 `shell touch start` | C ABI/事件循环问题，看 engine.log 的 `dropped` 行 |
| engine.log 有 `dropped (no key window)` | key window 没抢到：把 `nclr-startup.log` 里 `key=` 发回 |
| 两边都有 start，游戏仍无反应 | 引擎 `touch_event` 过滤（hardware/gamepad/GUI），下一轮处理 |

## 运行时开关（放进 Documents，重启 App 生效）

| 文件 | 作用 |
| --- | --- |
| `disable-touch-bridge.txt` | 关闭触摸桥，回到 winit 原生投递 |
| `force-touch-bridge.txt` | 在 iOS 26 上强制启用桥（验证用） |
| `keep-touch-with-gamepad.txt` | 手柄连接时保留触控 UI |

## 已知未验证

- 当前补丁没有在 macOS/Xcode 上编译，也没有上真机；只做了结构检查和 Rust 语法解析。
- `Horizon: shell touch start` 只打印前 10 次开始事件，避免刷屏。
- 参考 Solstice 的是移动端宿主纪律（单一输入所有者、不按设备能力关闭输入），不是它的 WebView 触控实现。
