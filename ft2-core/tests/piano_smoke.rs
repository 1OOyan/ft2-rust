//! Piano snapshot smoke: engine fills the shared (instr, note) vector while
//! playing; notes light up for the channel triggering instrument 1.
use ft2_core::engine::Engine;
use ft2_core::loader::load_module_auto;

#[test]
fn piano_snapshot_lights_playing_notes() {
    let bytes = std::fs::read("/tmp/xmtest/camelmag.xm");
    let bytes = match bytes {
        Ok(b) => b,
        Err(_) => return, // corpus optional
    };
    let module = load_module_auto(&bytes).unwrap();
    let piano = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut eng = Engine::new(48000);
    eng.attach_piano(piano.clone());
    eng.load_module(module);
    eng.start_playing(ft2_core::consts::PLAYMODE_SONG, 0);

    let mut l = vec![0.0f32; 48000 / 4];
    let mut r = vec![0.0f32; 48000 / 4];
    // ~3 s of rendering crosses many rows; OR the lit set across frames
    // because a key is only down while its note rings
    let mut seen = [false; 96];
    for _ in 0..24 {
        eng.render_stereo(&mut l, &mut r);
        if let Ok(snap) = piano.lock() {
            for &(ins, note) in snap.iter() {
                if ins == 1 && (note as usize) < 96 {
                    seen[note as usize] = true;
                }
            }
        }
    }

    let snap = piano.lock().unwrap();
    assert!(!snap.is_empty(), "snapshot empty");
    let lit = seen.iter().any(|&v| v);
    assert!(lit, "no piano note lit for instrument 1 across the render");
}
