// standing stop-fade probe: a pipe for humans and scripts
#![allow(clippy::unwrap_used)]
use ft2_core::engine::Engine;
use std::io::Write;

fn main() {
    let bytes = std::fs::read("/tmp/xmtest/rotten.xm").unwrap();
    let m = ft2_core::loader::load_module_auto(&bytes).unwrap();
    let mut eng = Engine::new(48000);
    eng.load_module(m);
    eng.start_playing(ft2_core::consts::PLAYMODE_SONG, 0);
    let mut l = vec![0f32; 1024];
    let mut r = vec![0f32; 1024];
    let mut out: Vec<[f32; 2]> = Vec::new();
    for _ in 0..96 {
        // 2 s of music before the probe stop
        eng.render_stereo(&mut l, &mut r);
        for i in 0..1024 {
            out.push([l[i], r[i]]);
        }
    }
    eng.stop_playing();
    for _ in 0..48 {
        // 1 s after the stop: the de-click fade lives here
        eng.render_stereo(&mut l, &mut r);
        let mx = l.iter().chain(r.iter()).fold(0f32, |a, b| a.max(b.abs()));
        eprintln!("chunk max {mx:.4}");
        for i in 0..1024 {
            out.push([l[i], r[i]]);
        }
    }
    let mut f = std::fs::File::create("/tmp/engine_stop.raw").unwrap();
    for [a, b] in out.iter().copied() {
        f.write_all(&a.to_le_bytes()).unwrap();
        f.write_all(&b.to_le_bytes()).unwrap();
    }
    eprintln!("samples {}", out.len());
}
