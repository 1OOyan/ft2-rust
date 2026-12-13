//! Data model: samples, instruments, channels, song, patterns, module.

mod channel;
mod instrument;
mod sample;
mod song;

pub use channel::Channel;
pub use instrument::{AutoVibrato, Envelope, Instrument};
pub use sample::{fix_sample_edges, Sample, SamplePcm};
pub use song::{Module, Pattern, PatternNote, Song};
