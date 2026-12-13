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
pub mod midi_out;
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
    test_module_path().and_then(|p| std::fs::read(p).ok())
}
