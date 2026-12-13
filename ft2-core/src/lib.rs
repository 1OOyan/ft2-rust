//! # ft2-core
//!
//! A high-accuracy Rust reimplementation of the FastTracker II (XM) engine,
//! based on the ft2-clone codebase. Pure engine: data model, XM loader,
//! replayer, and software mixer — no UI or audio backend. Drive it with
//! [`Engine::render_stereo`] (headless / WAV render) or plug the tick-driven
//! mixing into a real-time audio callback (e.g. cpal).
//!
//! ```no_run
//! use ft2_core::{engine::Engine, loader::load_xm};
//!
//! let data = std::fs::read("song.xm").unwrap();
//! let module = load_xm(&data).unwrap();
//!
//! let mut engine = Engine::new(48_000);
//! engine.load_module(module);
//! engine.start_playing(ft2_core::consts::PLAYMODE_SONG, 0);
//!
//! let mut l = vec![0.0f32; 480];
//! let mut r = vec![0.0f32; 480];
//! engine.render_stereo(&mut l, &mut r);
//! ```

pub mod consts;
pub mod data;
pub mod engine;
pub mod loader;
pub mod mixer;
#[cfg(feature = "playback")]
pub mod playback;

pub mod replayer;
#[cfg(feature = "playback")]
pub mod sampling;
#[cfg(feature = "playback")]
pub mod saver;
pub mod scope;
pub mod tables;

pub use engine::Engine;
pub use loader::load_xm;

/// Mutex lock with poison recovery: one panicking thread must not take the
/// audio thread (or the GUI frame) down with it; C has no lock poisoning.
pub fn mtx_lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

/// Optional test corpus: the first existing module among the non-camelmag
/// set, or `FT2_TEST_MODULE` when set. None when no corpus file is present,
/// so optional tests can skip instead of panicking.
pub fn test_module_path() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("FT2_TEST_MODULE") {
        let pb = std::path::PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let dir = std::path::Path::new("/tmp/xmtest");
    for name in ["rotten.xm", "benxarpaq_song.xm", "crisp.xm", "selma_song.xm", "warrior_of_xaxxa.xm"] {
        let pb = dir.join(name);
        if pb.is_file() {
            return Some(pb);
        }
    }
    None
}

pub fn test_module_bytes() -> Option<Vec<u8>> {
    test_module_path().and_then(|p| std::fs::read(p).ok()).or_else(fixture_module_xm)
}

#[cfg(feature = "playback")]
fn fixture_module_xm() -> Option<Vec<u8>> {
    Some(crate::saver::save_xm(&fixture_module(), "ft2"))
}

#[cfg(not(feature = "playback"))]
fn fixture_module_xm() -> Option<Vec<u8>> {
    None
}

/// Self-contained fixture module: one order, one 64-row pattern with a note
/// on every row, one half-second square-wave sample on instrument 1. The row
/// density and the long sample keep a voice ringing at any instant, so
/// snapshot-style tests see a live voice at every render boundary. CI
/// runners carry no /tmp/xmtest corpus, so the byte and file accessors fall
/// back to serializing this module instead of skipping.
pub fn fixture_module() -> data::Module {
    use data::{Instrument, Module, Pattern, PatternNote, Sample, SamplePcm};
    use std::sync::Arc;
    let mut m = Module::new_empty();
    m.song.song_length = 1;
    m.song.global_volume = 64;
    m.song.bpm = 125;
    m.song.speed = 4;
    m.song.orders[0] = 0;
    m.pattern_num_rows[0] = 64;
    let mut notes = vec![PatternNote::default(); 64 * 32];
    for row in 0..64 {
        notes[row * 32] = PatternNote {
            note: 40 + (row % 24) as u8,
            instr: 1,
            vol: 64,
            efx: 0,
            efx_data: 0,
        };
    }
    m.patterns[0] = Some(Pattern { num_rows: 64, notes });
    let mut smp = Sample::new_empty();
    smp.length = 22050;
    smp.volume = 64;
    smp.panning = 128;
    let mut pcm = SamplePcm::from_i8(&(0..22050).map(|i| if i % 16 < 8 { 60 } else { -60 }).collect::<Vec<i8>>()[..]);
    smp.left_edge_taps = data::fix_sample_edges(&mut pcm, 22050, 16, 64, 1);
    smp.pcm = Some(Arc::new(pcm));
    let mut ins = Instrument::new_empty();
    ins.samples[0] = smp;
    ins.note2sample_lut[39] = 0; // note 40 resolves to slot 0
    m.instruments[1] = Some(ins);
    m
}

/// Test module as a file: the corpus path when present, otherwise the
/// fixture serialized once into the temp dir so path-taking tests also run
/// without the corpus.
pub fn test_module_file() -> std::path::PathBuf {
    if let Some(p) = test_module_path() {
        return p;
    }
    let pb = std::env::temp_dir().join("ft2_test_fixture.xm");
    if !pb.is_file() {
        if let Some(bytes) = fixture_module_xm() {
            let _ = std::fs::write(&pb, bytes);
        }
    }
    pb
}
