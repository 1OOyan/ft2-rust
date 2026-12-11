//! Mixer voice state (one per channel, plus a parallel set of fade-out voices
//! for volume ramping). Mirrors ft2-clone's `voice_t`; the C raw sample
//! pointers become a shared [`Arc<SamplePcm>`].

use crate::data::SamplePcm;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Voice {
    pub active: bool,
    /// Ping-pong loop: currently sampling backwards.
    pub sampling_backwards: bool,
    /// This voice is a fade-out ramp voice (used when a note re-triggers).
    pub is_fade_out_voice: bool,
    /// The sample has looped at least once (affects interpolation tap edges).
    pub has_loop: bool,

    pub panning: u8,
    /// LOOP_DISABLED / LOOP_FORWARD / LOOP_PINGPONG.
    pub loop_type: u8,

    /// Current read position (integer samples) into the logical sample data.
    pub position: i32,
    /// Position where the sample (or loop) ends.
    pub sample_end: i32,
    pub loop_start: i32,
    pub loop_length: i32,

    /// Remaining samples of the current volume ramp (0 = no ramp).
    pub volume_ramp_length: u32,

    /// Fixed-point fractional position accumulator (MIXER_FRAC_BITS).
    pub position_frac: u64,
    /// Per-sample position delta (period → samples/sample), fixed-point.
    pub delta: u64,

    /// Final volume 0.0..1.0 (before panning).
    pub f_volume: f32,
    pub f_curr_volume_l: f32,
    pub f_curr_volume_r: f32,
    pub f_volume_l_delta: f32,
    pub f_volume_r_delta: f32,
    pub f_target_volume_l: f32,
    pub f_target_volume_r: f32,

    /// Shared PCM data; `None` when the voice is idle.
    pub pcm: Option<Arc<SamplePcm>>,
    /// Loop tap-fix window copied from the sample (empty when not looped).
    pub left_edge_taps: Vec<i32>,
}

impl Voice {
    pub fn new() -> Self {
        Voice {
            active: false,
            sampling_backwards: false,
            is_fade_out_voice: false,
            has_loop: false,
            panning: 128,
            loop_type: 0,
            position: 0,
            sample_end: 0,
            loop_start: 0,
            loop_length: 0,
            volume_ramp_length: 0,
            position_frac: 0,
            delta: 0,
            f_volume: 0.0,
            f_curr_volume_l: 0.0,
            f_curr_volume_r: 0.0,
            f_volume_l_delta: 0.0,
            f_volume_r_delta: 0.0,
            f_target_volume_l: 0.0,
            f_target_volume_r: 0.0,
            pcm: None,
            left_edge_taps: Vec::new(),
        }
    }
}

impl Default for Voice {
    fn default() -> Self {
        Voice::new()
    }
}