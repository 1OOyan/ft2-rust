//! Post-load sanitization pass, mirroring ft2-clone's `sanitizeInstrument`
//! (src/ft2_inst_ed.c) and `sanitizeSample` (src/ft2_sample_ed.c), which
//! ft2_module_loader.c runs over every instrument and sample after loading.

use crate::consts::MAX_SAMPLE_LEN;
use crate::data::{Envelope, Instrument, Module, Sample};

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

    for v in ins.note2sample_lut.iter_mut().take(96) {
        if *v >= 16 {
            *v = 15;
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

/// C ft2_module_loader.c:409-425: every format's load tail runs
/// sanitizeInstrument over each instrument and sanitizeSample over each
/// sample (the fixSample half the loaders already do per-sample at decode).
pub fn sanitize_module(m: &mut Module) {
    for ins in m.instruments.iter_mut().flatten() {
        sanitize_instrument(ins);
        for s in ins.samples.iter_mut() {
            sanitize_sample(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C ft2_module_loader.c:409-425 runs the sanitize pass over every
    /// format's instruments and samples; the shared tail does the clamps.
    #[test]
    fn sanitize_module_clamps_out_of_range_values() {
        let mut m = Module::new_empty();
        let mut ins = Instrument::new_empty();
        ins.auto_vib.depth = 20;
        ins.midi_channel = 20;
        // new_empty pre-fills the 16 sample slots, so paint slot 0 directly
        ins.samples[0].volume = 200;
        ins.samples[0].relative_note = 100;
        m.instruments.resize(2, None);
        m.instruments[1] = Some(ins);
        sanitize_module(&mut m);
        let ins = m.instruments[1].as_ref().unwrap();
        assert_eq!(ins.auto_vib.depth, 15);
        assert_eq!(ins.midi_channel, 15);
        let smp = &ins.samples[0];
        assert_eq!(smp.volume, 64);
        assert_eq!(smp.relative_note, 71);
    }
}
