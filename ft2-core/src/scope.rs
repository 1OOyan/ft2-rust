//! Per-channel scope state, ported from ft2-clone's scopes/ft2_scopes.c.
//!
//! C keeps a global `scope[MAX_CHANNELS]` array of `scope_t` mirrors that the
//! scope thread advances at SCOPE_HZ (64 Hz) and the draw routines read while
//! plotting one raw PCM point per pixel column (the unlined variants; the
//! default specialFlags leave LINED_SCOPES clear). The draw loop writes its
//! wrap/active state back through the same struct, so the position persists
//! across frames — this port mirrors that by handing the GUI a mutable view
//! under the same lock the audio thread uses.

use crate::data::SamplePcm;
use std::sync::{Arc, Mutex};

pub const SCOPE_FRAC_BITS: u32 = 32;
pub const SCOPE_HZ: f64 = 64.0;
/// ft2-clone ft2_replayer.c:448
pub const FT2_MID_C_RATE: f64 = 8363.0;

#[derive(Clone, Debug, Default)]
pub struct ScopeCh {
    pub active: bool,
    pub volume: u32,
    pub sample16: bool,
    pub loop_type: u8,
    pub has_loop: bool,
    pub backwards: bool,
    pub position: i64,
    pub position_frac: u64,
    pub delta: i64,
    pub draw_delta: i64,
    pub sample_end: i64,
    pub loop_start: i64,
    pub loop_length: i64,
    pub loop_end: i64,
    pub pcm: Option<Arc<SamplePcm>>,
    /// C lastChInstr[ch]: last (instr, smp) triggered on this channel;
    /// 255 = empty/none (ft2_scopes.c handleScopesFromChQueue)
    pub last_instr: u8,
    pub last_smp: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Scopes {
    pub ch: Vec<ScopeCh>,
    pub num_channels: usize,
    /// elapsed-time accumulator for the 64 Hz scope thread
    pub acc: f64,
    /// C editor.curSmpChannel: channel last triggered with the editor's
    /// current instrument/sample (or instrument 130 = Wave/Range playback)
    pub cur_smp_channel: u8,
    /// GUI selection mirrored in for the trigger-time match above
    pub gui_cur_instr: u8,
    pub gui_cur_smp: u8,
}

pub type SharedScopes = Arc<Mutex<Scopes>>;

/// Per-channel piano snapshot mirrored to the GUI: (instr_num, piano note
/// with 255 = no key), refreshed by the engine on every replayer tick like
/// C's chSyncData push (ft2_audio.c:828-850).
pub type SharedPiano = Arc<Mutex<Vec<(u8, u8)>>>;

/// Per-channel envelope tick mirror for the instrument editor's live
/// envelope-position line: (instr_num or 255, vol_env_tick, pan_env_tick).
/// Ticks share the editor's 0..324 point-x space (the replayer compares
/// vol_env_tick against points[].0 directly).
pub type SharedEnv = Arc<Mutex<Vec<(u8, u16, u16)>>>;

impl Scopes {
    /// C getSamplePositionFromScopes (ft2_scopes.c:30): position of the
    /// active voice on ch in sample units, pingpong-corrected; -1 if none.
    pub fn sample_position(&self, ch: usize) -> i32 {
        if ch >= self.num_channels {
            return -1;
        }
        let sc = &self.ch[ch];
        if !sc.active || sc.sample_end == 0 {
            return -1;
        }
        if sc.position >= 0 && sc.position < sc.sample_end {
            let mut pos = sc.position;
            if sc.backwards {
                pos = (sc.sample_end - 1) - (pos - sc.loop_start);
            }
            return pos as i32;
        }
        -1
    }
}

impl Scopes {
    pub fn new(num_channels: usize) -> Self {
        Scopes {
            ch: (0..32)
                .map(|_| ScopeCh {
                    last_instr: 255,
                    last_smp: 255,
                    ..ScopeCh::default()
                })
                .collect(),
            num_channels,
            acc: 0.0,
            cur_smp_channel: 0,
            gui_cur_instr: 0,
            gui_cur_smp: 0,
        }
    }
}

/// One 64 Hz scope-thread update for a channel (C updateScopes body).
pub fn advance_one(s: &mut ScopeCh) {
    if !s.active {
        return;
    }
    s.position_frac = s.position_frac.wrapping_add(s.delta as u64);
    s.position += (s.position_frac >> SCOPE_FRAC_BITS) as i64;
    s.position_frac &= (1u64 << SCOPE_FRAC_BITS) - 1;

    if s.position >= s.sample_end {
        if s.loop_type == 2 {
            // LOOP_PINGPONG
            if s.loop_length >= 2 {
                let overflow = s.position - s.sample_end;
                let cycles = overflow / s.loop_length;
                let phase = overflow % s.loop_length;
                s.position = s.loop_start + phase;
                if cycles & 1 == 0 {
                    s.backwards = !s.backwards;
                }
            } else {
                s.position = s.loop_start;
            }
            s.has_loop = true;
        } else if s.loop_type == 1 {
            // LOOP_FORWARD
            if s.loop_length >= 2 {
                s.position = s.loop_start + (s.position - s.sample_end) % s.loop_length;
            } else {
                s.position = s.loop_start;
            }
            s.has_loop = true;
        } else {
            s.active = false;
        }
    }
}

/// Draw one scope window: returns the per-column pixel Y offsets relative to
/// the scope centre line (C's `lineY - sample`), mutating the wrap state
/// exactly like C's SCOPE_HANDLE_POS_* macros inside the draw loop.
pub fn draw_points(s: &mut ScopeCh, width: usize) -> Vec<i32> {
    let mut out = Vec::with_capacity(width);
    if !s.active || s.volume == 0 {
        return out;
    }
    let f_volume = s.volume as f32 * (36.0 / 2.0) / 32768.0;
    let mut position = s.position;
    let mut position_frac = s.position_frac;
    let mut backwards = s.backwards;
    for _ in 0..width {
        let actual = if backwards {
            (s.sample_end - 1) - (position - s.loop_start)
        } else {
            position
        };
        let f_sample = match raw_point_raw(s, actual) {
            Some(v) if s.sample16 => v as f32 * (1.0 / 32768.0),
            Some(v) => v as f32 * (1.0 / 128.0),
            None => 0.0,
        };
        let sample = (f_sample * f_volume).floor() as i32;
        out.push(-sample);
        // SCOPE_UPDATE_READPOS
        position_frac = position_frac.wrapping_add(s.draw_delta as u64);
        position += (position_frac >> SCOPE_FRAC_BITS) as i64;
        position_frac &= (1u64 << SCOPE_FRAC_BITS) - 1;
        // SCOPE_HANDLE_POS_* (write-back state lives in the caller's copy)
        if position >= s.sample_end {
            match s.loop_type {
                2 => {
                    if s.loop_length >= 2 {
                        let overflow = position - s.sample_end;
                        let cycles = overflow / s.loop_length;
                        let phase = overflow % s.loop_length;
                        position = s.loop_start + phase;
                        if cycles & 1 == 0 {
                            backwards = !backwards;
                        }
                    } else {
                        position = s.loop_start;
                    }
                    s.has_loop = true;
                }
                1 => {
                    if s.loop_length >= 2 {
                        position = s.loop_start + (position - s.sample_end) % s.loop_length;
                    } else {
                        position = s.loop_start;
                    }
                    s.has_loop = true;
                }
                _ => {
                    s.active = false;
                    position = s.sample_end;
                }
            }
        }
    }
    s.position = position;
    s.position_frac = position_frac;
    s.backwards = backwards;
    out
}

fn raw_point_raw(s: &ScopeCh, pos: i64) -> Option<i32> {
    let pcm = s.pcm.as_ref()?;
    let idx = crate::consts::SMP_LEFT_PAD as i64 + pos;
    pcm.at(idx)
}