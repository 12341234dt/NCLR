fn voice_tick(game: &mut Game<'_>) {
    let audio = game.__horizon_mixins_nclrvoice_audio();
    let listener = audio.listener;
    mod_nclrvoice::tick(listener, |samples, rate, at| {
        audio.push_voice("nclrvoice", 1, samples, rate, at)
    });
}
