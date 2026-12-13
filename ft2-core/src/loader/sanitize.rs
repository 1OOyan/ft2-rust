//! Post-load sanitization pass, mirroring ft2-clone's `sanitizeInstrument`
//! (src/ft2_inst_ed.c) and `sanitizeSample` (src/ft2_sample_ed.c), which
//! ft2_module_loader.c runs over every instrument and sample after loading.

use crate::consts::MAX_SAMPLE_LEN;
use crate::data::{Envelope, Instrument, Sample};

pub fn sanitize_instrument(ins: &mut Instrument) {
    ins.midi_program = ins.midi_program.clamp(0, 127);
    ins.midi_bend = ins.midi_bend.clamp(0, 36);

    if ins.midi_channel > 15 {
        ins.midi_channel = 15;
    }
    if ins.auto_vib.depth > 0x0F {
        ins.auto_vib.depth = 0x0F;
    }
    if ins.auto_vib.rate > 0x3F {
        ins.auto_vib.rate = 0x3F;
    }
    if ins.auto_vib.typ > 3 {
        ins.auto_vib.typ = 0;
    }

    for i in 0..96 {
        if ins.note2sample_lut[i] >= 16 {
            ins.note2sample_lut[i] = 15;
        }
    }

    sanitize_envelope(&mut ins.vol_env, 64);
    sanitize_envelope(&mut ins.pan_env, 63);
}

fn sanitize_envelope(env: &mut Envelope, max_value: i16) {
    if env.length > 12 {
        env.length = 12;
    }
    if env.sustain > 11 {
        env.sustain = 11;
    }
    if env.loop_start > 11 {
        env.loop_start = 11;
    }
    if env.loop_end > 11 {
        env.loop_end = 11;
    }

    for p in env.points.iter_mut() {
        // C compares (uint16_t) casts: negative ticks/values wrap huge and get
        // clamped to the upper bound.
        if (p.0 as u16) > 32767 {
            p.0 = 32767;
        }
        if (p.1 as u16) > max_value as u16 {
            p.1 = max_value;
        }
    }
}

pub fn sanitize_sample(s: &mut Sample) {
    // forward+pingpong loop flags together mean pingpong (FT2 mixer behavior)
    if s.flags & (1 | 2) == (1 | 2) {
        s.flags &= !1;
    }

    if s.volume > 64 {
        s.volume = 64;
    }

    s.relative_note = s.relative_note.clamp(-48, 71);
    s.length = s.length.clamp(0, MAX_SAMPLE_LEN);

    if s.loop_start < 0 || s.loop_length <= 0 || s.loop_start + s.loop_length > s.length {
        s.loop_start = 0;
        s.loop_length = 0;
        s.flags &= !(1 | 2);
    }
}
