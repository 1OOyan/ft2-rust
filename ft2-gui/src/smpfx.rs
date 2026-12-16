//! C sample-effects sub-screen (ft2_smpfx.c, buttons ft2_pushbuttons.c:233-250,
//! checkbox ft2_checkboxes.c:77): the Effects button swaps the sample-editor
//! button band for waveform shapers, resonant filters, bass/treble shelves,
//! amplitude scaling, undo and cross-fade.

use ft2_core::consts::SMP_LEFT_PAD;
use ft2_core::data::Sample;

/// 12dB/oct resonant filter state (C resoFilter_t, ft2_smpfx.c:36-41)
#[derive(Clone, Copy)]
pub struct ResoFilter {
    pub a1: f64,
    pub a2: f64,
    pub a3: f64,
    pub b1: f64,
    pub b2: f64,
    in0: f64,
    in1: f64,
    out0: f64,
    out1: f64,
}

pub const RESONANCE_RANGE: u32 = 99;
const RESONANCE_MIN: f64 = 0.01;
const CUTOFF_EPSILON: f64 = 1e-4;

/// C pbSfx button table (x, y, w, h, caption)
pub const SFX_BUTTONS: [crate::framework::PushButton; 18] = [
    pb(78, 350, 18, 13, "\x01"), // cycles up
    pb(95, 350, 18, 13, "\x02"), // cycles down
    pb(3, 365, 54, 16, "Triangle"),
    pb(59, 365, 54, 16, "Saw"),
    pb(3, 382, 54, 16, "Sine"),
    pb(59, 382, 54, 16, "Square"),
    pb(192, 350, 18, 13, "\x01"), // resonance up
    pb(209, 350, 18, 13, "\x02"), // resonance down
    pb(119, 365, 53, 16, "lp filter"),
    pb(174, 365, 53, 16, "hp filter"),
    pb(269, 350, 13, 13, "-"), // sub bass
    pb(281, 350, 13, 13, "+"), // add bass
    pb(269, 367, 13, 13, "-"), // sub treble
    pb(281, 367, 13, 13, "+"), // add treble
    pb(233, 382, 61, 16, "Amplitude"),
    pb(300, 348, 50, 16, "Undo"),
    pb(300, 365, 50, 16, "X-Fade"),
    pb(300, 382, 50, 16, "Back..."),
];

/// C CB_SAMPFX_NORMALIZATION (ft2_checkboxes.c:77)
pub const SFX_NORM_CB: (u16, u16, u16, u16) = (119, 384, 95, 12);

const fn pb(x: u16, y: u16, w: u16, h: u16, cap: &'static str) -> crate::framework::PushButton {
    crate::framework::PushButton {
        x,
        y,
        w,
        h,
        cap1: cap,
        cap2: None,
    }
}

/// C sampleUndo backup (ft2_smpfx.c:53-113)
#[derive(Clone)]
pub struct Undo {
    pub instr: u8,
    pub smp: u8,
    pub flags: u8,
    pub length: i32,
    pub loop_start: i32,
    pub loop_length: i32,
    pub keep_mark: bool,
    pub data16: Vec<i16>,
    pub data8: Vec<i8>,
}

/// C static state (ft2_smpfx.c:49-51)
#[derive(Clone)]
pub struct SfxState {
    pub cycles: u32,
    pub resonance: u32,
    pub lp_cutoff: i32,
    pub hp_cutoff: i32,
    pub wave_len: i32,
    pub amp: i32,
    pub normalization: bool,
    pub undo: Option<Undo>,
}

impl Default for SfxState {
    fn default() -> Self {
        Self {
            cycles: 1,
            resonance: 0,
            lp_cutoff: 2000,
            hp_cutoff: 200,
            wave_len: 64,
            amp: 75,
            normalization: false,
            undo: None,
        }
    }
}

/// C inputBox modal state: digits type, Enter confirms. text mode accepts
/// arbitrary characters (C's make-dir / rename boxes), digit mode parses a
/// number with C's range checks
pub struct SfxInput {
    pub prompt: &'static str,
    pub buf: String,
    pub action: u8,
    pub min: i32,
    pub max: i32,
    pub even: bool,
    pub text: bool,
}

/// C getSampleC4Hz (ft2_replayer.c:286)
pub fn get_sample_c4_hz(s: &Sample, linear: bool) -> i32 {
    let note = 48 + s.relative_note as i32;
    if !(0..10 * 12 - 1).contains(&note) {
        return 0;
    }
    let c4p = (note << 4) + ((s.finetune >> 3) as i32 + 16);
    if c4p < 0 || c4p as usize >= ft2_core::tables::LINEAR_PERIOD_LUT.len() {
        return 0;
    }
    let c4p = c4p as usize;
    let period = if linear {
        ft2_core::tables::LINEAR_PERIOD_LUT[c4p]
    } else {
        ft2_core::tables::AMIGA_PERIOD_LUT[c4p]
    };
    if period == 0 {
        return 0;
    }
    if linear {
        let inv = (6 * 12 * 16 * 4) - period as i32;
        (8363.0 * (inv as f64 / (12.0 * 16.0 * 4.0)).exp2()).round() as i32
    } else {
        let hz = 8363.0 * 1712.0 / period as f64;
        hz.round() as i32
    }
}

/// C setSampleC4Hz (ft2_replayer.c:143): derive relative note and finetune
/// from a target C4 rate so a recorded sample plays at the right pitch
pub fn set_sample_c4_hz(s: &mut Sample, c4hz: f64) {
    let mut hz = c4hz;
    if hz <= 0.0 {
        hz = 44100.0;
    }
    let offset = (48.0 * 16.0) + 16.0; // NOTE_C4 * 16 + 16
    let note = (offset + (hz / 8363.0).log2() * (12.0 * 16.0)).round() as i32;
    let note = note.clamp(0, (10 * 12 * 16) - 1);
    s.finetune = (((note & 31) - 16) << 3) as i8;
    s.relative_note = (((note & !31) >> 4) - 48) as i8;
}

fn reso_r(resonance: u32) -> f64 {
    let mut r = std::f64::consts::SQRT_2;
    if resonance > 0 {
        r = (10.0f64).powf((resonance as f64 * -24.0) / (RESONANCE_RANGE as f64 * 20.0));
        if r < RESONANCE_MIN {
            r = RESONANCE_MIN;
        }
    }
    r
}

/// C setupResoLpFilter: cutoff normalized against the sample C4 Hz unless
/// the caller passes an absolute (normalized) cutoff
pub fn setup_lp(s: &Sample, linear: bool, cutoff: f64, resonance: u32, absolute: bool) -> ResoFilter {
    let mut cutoff = cutoff;
    if !absolute {
        let sample_freq = get_sample_c4_hz(s, linear) as f64;
        if sample_freq <= 0.0 {
            return ResoFilter {
                a1: 1.0,
                a2: 0.0,
                a3: 0.0,
                b1: 0.0,
                b2: 0.0,
                in0: 0.0,
                in1: 0.0,
                out0: 0.0,
                out1: 0.0,
            };
        }
        if cutoff >= sample_freq / 2.0 {
            cutoff = sample_freq / 2.0 - CUTOFF_EPSILON;
        }
        cutoff /= sample_freq;
    }
    let r = reso_r(resonance);
    let c = 1.0 / (std::f64::consts::PI * cutoff).tan();
    let a1 = 1.0 / (1.0 + r * c + c * c);
    ResoFilter {
        a1,
        a2: 2.0 * a1,
        a3: a1,
        b1: 2.0 * (1.0 - c * c) * a1,
        b2: (1.0 - r * c + c * c) * a1,
        in0: 0.0,
        in1: 0.0,
        out0: 0.0,
        out1: 0.0,
    }
}

/// C setupResoHpFilter
pub fn setup_hp(s: &Sample, linear: bool, cutoff: f64, resonance: u32, absolute: bool) -> ResoFilter {
    let mut cutoff = cutoff;
    if !absolute {
        let sample_freq = get_sample_c4_hz(s, linear) as f64;
        if sample_freq <= 0.0 {
            return ResoFilter {
                a1: 1.0,
                a2: 0.0,
                a3: 0.0,
                b1: 0.0,
                b2: 0.0,
                in0: 0.0,
                in1: 0.0,
                out0: 0.0,
                out1: 0.0,
            };
        }
        if cutoff >= sample_freq / 2.0 {
            cutoff = sample_freq / 2.0 - CUTOFF_EPSILON;
        }
        cutoff /= sample_freq;
    }
    let r = reso_r(resonance);
    let c = (std::f64::consts::PI * cutoff).tan();
    let a1 = 1.0 / (1.0 + r * c + c * c);
    ResoFilter {
        a1,
        a2: -2.0 * a1,
        a3: a1,
        b1: 2.0 * (c * c - 1.0) * a1,
        b2: (1.0 - r * c + c * c) * a1,
        in0: 0.0,
        in1: 0.0,
        out0: 0.0,
        out1: 0.0,
    }
}

fn filter_step(f: &mut ResoFilter, x: f64) -> f64 {
    let out = f.a1 * x + f.a2 * f.in0 + f.a3 * f.in1 - f.b1 * f.out0 - f.b2 * f.out1;
    f.in1 = f.in0;
    f.in0 = x;
    f.out1 = f.out0;
    f.out0 = out;
    out
}

/// C applyResoFilter: filter the marked range (or whole sample) in place,
/// clipping or peak-normalizing per the normalization flag
pub fn apply_reso_filter(s: &mut Sample, f: &mut ResoFilter, rx1: i32, rx2: i32, norm: bool) {
    let len_all = s.length.max(0) as usize;
    let (x1, x2) = range(rx1, rx2, len_all);
    if x2 <= x1 {
        return;
    }
    let len = x2 - x1;
    let pad = SMP_LEFT_PAD;
    let is16 = s.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false);
    let Some(pcm) = s.pcm.clone() else { return };
    if is16 {
        let src = pcm.as_i16().to_vec();
        let mut out_buf = src.clone();
        if !norm {
            for i in 0..len {
                let out = filter_step(f, src[pad + x1 + i] as f64);
                out_buf[pad + x1 + i] = out.clamp(i16::MIN as f64, i16::MAX as f64) as i16;
            }
        } else {
            let mut tmp = vec![0.0f64; len];
            for i in 0..len {
                tmp[i] = filter_step(f, src[pad + x1 + i] as f64);
            }
            let peak = tmp.iter().fold(0.0f64, |p, v| p.max(v.abs()));
            if peak > 0.0 {
                let scale = i16::MAX as f64 / peak;
                for i in 0..len {
                    out_buf[pad + x1 + i] = (tmp[i] * scale) as i16;
                }
            }
        }
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I16(out_buf)));
    } else {
        let src = pcm.as_i8().to_vec();
        let mut out_buf = src.clone();
        if !norm {
            for i in 0..len {
                let out = filter_step(f, src[pad + x1 + i] as f64);
                out_buf[pad + x1 + i] = out.clamp(i8::MIN as f64, i8::MAX as f64) as i8;
            }
        } else {
            let mut tmp = vec![0.0f64; len];
            for i in 0..len {
                tmp[i] = filter_step(f, src[pad + x1 + i] as f64);
            }
            let peak = tmp.iter().fold(0.0f64, |p, v| p.max(v.abs()));
            if peak > 0.0 {
                let scale = i8::MAX as f64 / peak;
                for i in 0..len {
                    out_buf[pad + x1 + i] = (tmp[i] * scale) as i8;
                }
            }
        }
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I8(out_buf)));
    }
}

pub fn range(rx1: i32, rx2: i32, len_all: usize) -> (usize, usize) {
    if rx1 < rx2 {
        let a = rx1.max(0) as usize;
        let b = (rx2 as usize).min(len_all);
        (a, b)
    } else {
        (0, len_all)
    }
}

/// C pbSfxSubBass/SubTreble: single filter application
pub fn sub_bass(s: &mut Sample, linear: bool, rx1: i32, rx2: i32) {
    let mut f = setup_hp(s, linear, 0.001, 0, true);
    apply_reso_filter(s, &mut f, rx1, rx2, false);
}

pub fn sub_treble(s: &mut Sample, linear: bool, rx1: i32, rx2: i32) {
    let mut f = setup_lp(s, linear, 0.33, 0, true);
    apply_reso_filter(s, &mut f, rx1, rx2, false);
}

/// C pbSfxAddBass/AddTreble: mix +/- 25% of the filtered copy, peak-scaling
/// the combined signal when normalization is on
pub fn shelf(s: &mut Sample, linear: bool, hp: bool, sign: f64, norm: bool, rx1: i32, rx2: i32) {
    let mut f = if hp {
        setup_hp(s, linear, if hp { 0.27 } else { 0.015 }, 0, true)
    } else {
        setup_lp(s, linear, 0.015, 0, true)
    };
    let len_all = s.length.max(0) as usize;
    let (x1, x2) = range(rx1, rx2, len_all);
    if x2 <= x1 {
        return;
    }
    let len = x2 - x1;
    let pad = SMP_LEFT_PAD;
    let is16 = s.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false);
    let Some(pcm) = s.pcm.clone() else { return };
    let mut filt = vec![0.0f64; len];
    if is16 {
        let src = pcm.as_i16();
        for i in 0..len {
            filt[i] = filter_step(&mut f, src[pad + x1 + i] as f64);
        }
    } else {
        let src = pcm.as_i8();
        for i in 0..len {
            filt[i] = filter_step(&mut f, src[pad + x1 + i] as f64);
        }
    }
    let base = if is16 { i16::MAX as f64 } else { i8::MAX as f64 };
    if is16 {
        let src = pcm.as_i16().to_vec();
        let mut out_buf = src.clone();
        if !norm {
            for i in 0..len {
                let out = src[pad + x1 + i] as f64 + filt[i] * 0.25 * sign;
                out_buf[pad + x1 + i] = out.clamp(i16::MIN as f64, i16::MAX as f64) as i16;
            }
        } else {
            let mut peak = 0.0f64;
            for i in 0..len {
                peak = peak.max((src[pad + x1 + i] as f64 + filt[i] * 0.25 * sign).abs());
            }
            if peak > 0.0 {
                let scale = base / peak;
                for i in 0..len {
                    out_buf[pad + x1 + i] = ((src[pad + x1 + i] as f64 + filt[i] * 0.25 * sign) * scale) as i16;
                }
            }
        }
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I16(out_buf)));
    } else {
        let src = pcm.as_i8().to_vec();
        let mut out_buf = src.clone();
        if !norm {
            for i in 0..len {
                let out = src[pad + x1 + i] as f64 + filt[i] * 0.25 * sign;
                out_buf[pad + x1 + i] = out.clamp(i8::MIN as f64, i8::MAX as f64) as i8;
            }
        } else {
            let mut peak = 0.0f64;
            for i in 0..len {
                peak = peak.max((src[pad + x1 + i] as f64 + filt[i] * 0.25 * sign).abs());
            }
            if peak > 0.0 {
                let scale = base / peak;
                for i in 0..len {
                    out_buf[pad + x1 + i] = ((src[pad + x1 + i] as f64 + filt[i] * 0.25 * sign) * scale) as i8;
                }
            }
        }
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I8(out_buf)));
    }
}

/// C pbSfxSetAmp: fixed-point percentage scale over the range
pub fn set_amp(s: &mut Sample, amp: i32, rx1: i32, rx2: i32) {
    let len_all = s.length.max(0) as usize;
    let (x1, x2) = range(rx1, rx2, len_all);
    if x2 <= x1 {
        return;
    }
    let len = x2 - x1;
    let mul = ((1i64 << 22) as f64 * (amp as f64 / 100.0)).round() as i32;
    let pad = SMP_LEFT_PAD;
    let is16 = s.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false);
    let Some(pcm) = s.pcm.clone() else { return };
    if is16 {
        let src = pcm.as_i16().to_vec();
        let mut out_buf = src.clone();
        for i in 0..len {
            let sample = (((src[pad + x1 + i] as i64) * mul as i64) >> 22).clamp(i16::MIN as i64, i16::MAX as i64);
            out_buf[pad + x1 + i] = sample as i16;
        }
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I16(out_buf)));
    } else {
        let src = pcm.as_i8().to_vec();
        let mut out_buf = src.clone();
        for i in 0..len {
            let sample = (((src[pad + x1 + i] as i64) * mul as i64) >> 22).clamp(i8::MIN as i64, i8::MAX as i64);
            out_buf[pad + x1 + i] = sample as i8;
        }
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I8(out_buf)));
    }
}

/// C setupNewSample: fresh 16-bit forward-looped sample of the given length
pub fn setup_new_sample(s: &mut Sample, length: usize) {
    s.length = length as i32;
    s.loop_start = 0;
    s.loop_length = length as i32;
    s.flags = (s.flags & !(ft2_core::consts::LOOP_DISABLED | ft2_core::consts::LOOP_FORWARD | ft2_core::consts::LOOP_PINGPONG))
        | ft2_core::consts::SAMPLE_16BIT
        | ft2_core::consts::LOOP_FORWARD;
    s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&vec![0i16; length])));
}

/// C pbSfxTriangle/Saw/Sine/Square waveform generation
pub fn wave_sample(kind: u8, len: usize, cycles: u32) -> Vec<i16> {
    let total = len * cycles as usize;
    let mut out = vec![0i16; total];
    match kind {
        0 => {
            // triangle: phase 0..4, dT mapped onto +-1
            let d_delta = 4.0 / len as f64;
            let mut d_phase = 0.0f64;
            for o in out.iter_mut().take(total) {
                let mut dt = d_phase;
                if dt > 3.0 {
                    dt -= 4.0;
                } else if dt >= 1.0 {
                    dt = 2.0 - dt;
                }
                d_phase = (d_phase + d_delta) % 4.0;
                *o = ((i16::MAX as f64) * dt).round() as i16;
            }
        }
        1 => {
            // saw: linear ramp over the range, repeated
            let d_delta = (i16::MAX as f64 * 2.0) / len as f64;
            let mut d_point = 0.0f64;
            for o in out.iter_mut().take(total) {
                // C stores (int16_t)dPoint: the int32 narrowing WRAPS, so the
                // ramp keeps descending past +full-scale instead of clamping
                *o = d_point.round() as i32 as i16;
                d_point += d_delta;
            }
        }
        2 => {
            // sine
            let d_mul = (2.0 * std::f64::consts::PI) / len as f64;
            for (i, o) in out.iter_mut().take(total).enumerate() {
                *o = ((i16::MAX as f64) * ((i as f64) * d_mul).sin()).round() as i16;
            }
        }
        _ => {
            // square: +-full scale per half wave
            let half = len / 2;
            let mut value = i16::MAX;
            let mut counter = 0usize;
            for o in out.iter_mut().take(total) {
                *o = value;
                counter += 1;
                if counter >= half {
                    counter = 0;
                    value = -value;
                }
            }
        }
    }
    out
}

/// C pbSfxUndo: restore the backup taken by the last operation
pub fn restore_undo(s: &mut Sample, undo: &Undo) {
    s.flags = undo.flags;
    s.length = undo.length;
    s.loop_start = undo.loop_start;
    s.loop_length = undo.loop_length;
    if undo.data16.len() == undo.length.max(0) as usize {
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&undo.data16)));
    } else if undo.data8.len() == undo.length.max(0) as usize {
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i8(&undo.data8)));
    }
}

/// C fillSampleUndo: snapshot the current sample before an operation
pub fn fill_undo(s: &Sample, instr: u8, smp: u8, keep_mark: bool) -> Undo {
    let len = s.length.max(0) as usize;
    let mut u = Undo {
        instr,
        smp,
        flags: s.flags,
        length: s.length,
        loop_start: s.loop_start,
        loop_length: s.loop_length,
        keep_mark,
        data16: Vec::new(),
        data8: Vec::new(),
    };
    if let Some(pcm) = s.pcm.as_ref() {
        if pcm.is_16bit() {
            u.data16 = pcm.as_i16()[SMP_LEFT_PAD..SMP_LEFT_PAD + len].to_vec();
        } else {
            u.data8 = pcm.as_i8()[SMP_LEFT_PAD..SMP_LEFT_PAD + len].to_vec();
        }
    }
    u
}

fn xfade_val(is16: bool, b16: &[i16], b8: &[i8], pad: usize, len_all: usize, i: i32) -> f64 {
    if i < 0 || i >= len_all as i32 {
        return 0.0;
    }
    if is16 {
        b16[pad + i as usize] as f64
    } else {
        b8[pad + i as usize] as f64
    }
}

fn xfade_put(is16: bool, b16: &mut [i16], b8: &mut [i8], pad: usize, len_all: usize, i: i32, v: f64) {
    if i < 0 || i >= len_all as i32 {
        return;
    }
    if is16 {
        b16[pad + i as usize] = v.clamp(i16::MIN as f64, i16::MAX as f64) as i16;
    } else {
        b8[pad + i as usize] = v.clamp(i8::MIN as f64, i8::MAX as f64) as i8;
    }
}

/// C sampXFade (ft2_sample_ed.c:2177): cross-fade the loop point inside the
/// marked range; Err carries C's okBox message
pub fn xfade(s: &mut Sample, rx1: i32, rx2: i32) -> Result<(), &'static str> {
    let len_all = s.length.max(0) as usize;
    if len_all == 0 {
        return Err("X-Fade can only be used on a loop-enabled sample!");
    }
    let loop_type = s.flags & 3;
    if loop_type == ft2_core::consts::LOOP_DISABLED {
        return Err("X-Fade can only be used on a loop-enabled sample!");
    }
    if rx2 == 0 {
        return Err("No range selected! Make a small range that includes loop start or loop end.");
    }
    if rx2 - rx1 <= 2 {
        return Err("Invalid range!");
    }
    let mut x1 = rx1;
    let mut x2 = rx2;
    let pad = SMP_LEFT_PAD;
    let is16 = s.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false);
    let Some(pcm) = s.pcm.clone() else {
        return Err("Invalid range!");
    };
    let mut buf16: Vec<i16> = pcm.as_i16().to_vec();
    let mut buf8: Vec<i8> = pcm.as_i8().to_vec();
    if loop_type == ft2_core::consts::LOOP_PINGPONG {
        // C sampXFade: dispatch on x1 <= loopStart into exactly ONE branch
        let mut y1 = s.loop_start;
        if x1 <= y1 {
            if x2 <= y1 || x2 >= s.loop_start + s.loop_length {
                return Err("Error: No loop point found inside marked data.");
            }
        } else {
            y1 += s.loop_length;
            if x1 >= y1 || x2 <= y1 || x2 >= len_all as i32 {
                return Err("Error: No loop point found inside marked data.");
            }
        }
        {
            let dx1 = x1;
            let dx2 = x2;
            let mut d1 = y1 - dx1;
            if dx2 - y1 > d1 {
                d1 = dx2 - y1;
            }
            let d2 = y1 - dx1;
            let d3 = dx2 - y1;
            if d1 < 1 || d2 < 1 || d3 < 1 {
                return Err("Invalid range! Try to mark more data.");
            }
            if y1 - d1 < 0 || y1 + d1 >= len_all as i32 {
                return Err("Not enough sample data outside loop!");
            }
            let d2mul = 1.0 / d2 as f64;
            let d3mul = 1.0 / d3 as f64;
            for i in 0..d1 {
                let a_idx = y1 - i - 1;
                let b_idx = y1 + i;
                let d_i = i as f64;
                let d_a = xfade_val(is16, &buf16, &buf8, pad, len_all, a_idx);
                let d_b = xfade_val(is16, &buf16, &buf8, pad, len_all, b_idx);
                if i < d2 {
                    let s1 = 1.0 - d_i * d2mul;
                    let s2 = 2.0 - s1;
                    xfade_put(is16, &mut buf16, &mut buf8, pad, len_all, a_idx, (d_a * s2 + d_b * s1) / (s1 + s2));
                }
                if i < d3 {
                    let s1 = 1.0 - d_i * d3mul;
                    let s2 = 2.0 - s1;
                    xfade_put(is16, &mut buf16, &mut buf8, pad, len_all, b_idx, (d_b * s2 + d_a * s1) / (s1 + s2));
                }
            }
        }
    } else {
        // forward loop: shift the range one loop length back when it sits
        // inside the loop, then blend around loop start
        if x1 > s.loop_start {
            x1 -= s.loop_length;
            x2 -= s.loop_length;
        }
        if x1 < 0 || x2 <= x1 || x2 >= len_all as i32 {
            return Err("Invalid range!");
        }
        let length = x2 - x1;
        let x = (length + 1) >> 1;
        let y1 = s.loop_start - x;
        let y2 = s.loop_start + s.loop_length - x;
        if y1 < 0 || y2 + length >= len_all as i32 {
            return Err("Not enough sample data outside loop!");
        }
        let d1 = length;
        let d2 = s.loop_start - y1;
        let d3 = length - d2;
        if y1 + length <= s.loop_start || d1 == 0 || d3 == 0 || d1 > s.loop_length {
            return Err("Invalid range!");
        }
        let d_r = (s.loop_start - x) as f64 / length as f64;
        let d1mul = 1.0 / d1 as f64;
        let d2mul = 1.0 / d2 as f64;
        let d3mul = 1.0 / d3 as f64;
        for i in 0..length {
            let a_idx = y1 + i;
            let b_idx = y2 + i;
            let d_i = i as f64;
            let d_a = xfade_val(is16, &buf16, &buf8, pad, len_all, a_idx);
            let d_b = xfade_val(is16, &buf16, &buf8, pad, len_all, b_idx);
            let s2 = d_i * d1mul;
            let s1 = 1.0 - s2;
            let (dc, dd) = if y1 + i < s.loop_start {
                let s3 = 1.0 - (1.0 - d_r) * d_i * d2mul;
                let s4 = d_r * d_i * d2mul;
                ((d_a * s3 + d_b * s4) / (s3 + s4), (d_a * s2 + d_b * s1) / (s1 + s2))
            } else {
                let s3 = 1.0 - (1.0 - d_r) * (d1 as f64 - d_i) * d3mul;
                let s4 = d_r * (d1 as f64 - d_i) * d3mul;
                ((d_a * s2 + d_b * s1) / (s1 + s2), (d_a * s4 + d_b * s3) / (s3 + s4))
            };
            xfade_put(is16, &mut buf16, &mut buf8, pad, len_all, a_idx, dc);
            xfade_put(is16, &mut buf16, &mut buf8, pad, len_all, b_idx, dd);
        }
    }
    if is16 {
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I16(buf16)));
    } else {
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I8(buf8)));
    }
    Ok(())
}

/// C drawSampleCycles + drawFilterResonance + the screen chrome
pub fn draw_smpfx(v: &mut crate::video::Video, st: &SfxState, held: Option<[u16; 4]>) {
    use crate::video::{Font, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND};
    crate::framework::draw_framework(v, 0, 346, 116, 54, true);
    crate::framework::draw_framework(v, 116, 346, 114, 54, true);
    crate::framework::draw_framework(v, 230, 346, 67, 54, true);
    crate::framework::draw_framework(v, 297, 346, 56, 54, true);

    v.text_out_shadow(Font::Font1, 4, 352, PAL_FORGRND, PAL_DSKTOP2, "Cycles:");
    v.fill_rect(54, 352, 7 * 3, 8, PAL_DESKTOP);
    v.text_out(Font::Font1, 54, 352, PAL_FORGRND, &format!("{:03}", st.cycles));
    v.text_out_shadow(Font::Font1, 121, 352, PAL_FORGRND, PAL_DSKTOP2, "Reson.:");
    v.fill_rect(172, 352, 18, 12, PAL_DESKTOP);
    // u8: C's <= 0 is == 0 here
    if st.resonance == 0 {
        v.text_out(Font::Font1, 172, 352, PAL_FORGRND, "off");
    } else {
        v.text_out(Font::Font1, 175, 352, PAL_FORGRND, &format!("{:02}", st.resonance));
    }
    v.text_out_shadow(Font::Font1, 135, 386, PAL_FORGRND, PAL_DSKTOP2, "Normalization");
    v.text_out_shadow(Font::Font1, 235, 352, PAL_FORGRND, PAL_DSKTOP2, "Bass");
    v.text_out_shadow(Font::Font1, 235, 369, PAL_FORGRND, PAL_DSKTOP2, "Treb.");
    crate::inst_ed::draw_checkbox(
        v,
        SFX_NORM_CB.0 as usize,
        SFX_NORM_CB.1 as usize,
        st.normalization,
        crate::framework::rect_held(held, [SFX_NORM_CB.0, SFX_NORM_CB.1, SFX_NORM_CB.2, SFX_NORM_CB.3]),
    );
    for b in SFX_BUTTONS.iter() {
        crate::framework::draw_push_button(v, b, crate::framework::btn_is_held(held, b));
    }
}

/// C inputBox button row by dialog type (ft2_sysreqs.c buttonText table):
/// filters (port actions 4/5 = C type 6) get OK/Preview/Cancel, the
/// Nibbles name prompts (12/13 = C type 0) get OK only, everything else
/// is C type 1: OK/Cancel.
pub fn dialog_buttons(inp: &SfxInput) -> Vec<&'static str> {
    match inp.action {
        4 | 5 => vec!["OK", "Preview", "Cancel"],
        12 | 13 => vec!["OK"],
        _ => vec!["OK", "Cancel"],
    }
}

/// C inputBox (ft2_sysreqs.c:418): the full modal input dialog -- window
/// at SYSTEM_REQUEST_Y (91 under the extended editor), headline shadowed
/// in BUTTON2 at y+4, a 250x12 text box at (191, y+24) with C's border
/// pair, and the type's pushbuttons at y+42.
pub fn draw_sfx_input(v: &mut crate::video::Video, inp: &SfxInput, y: usize, held: Option<[u16; 4]>) {
    use crate::framework::{draw_push_button, PushButton};
    use crate::video::{Font, PAL_BCKGRND, PAL_BUTTON1, PAL_BUTTON2, PAL_FORGRND};
    let buttons = dialog_buttons(inp);
    let hlen = crate::video::text_width(Font::Font1, inp.prompt);
    let mut wlen = hlen.max(250);
    let tx = buttons.len() as i32 * 100 - 20;
    if tx as usize > wlen {
        wlen = tx as usize;
    }
    let wlen = (wlen + 100).min(600);
    let x = (632 - wlen) / 2;
    crate::framework::draw_framework(v, x as u16, y as u16, wlen as u16, 64, true);
    v.text_out_shadow(Font::Font1, (632 - hlen) / 2, y + 4, PAL_FORGRND, PAL_BUTTON2, inp.prompt);
    // text box: black field, BUTTON2 top/left, BUTTON1 bottom/right border
    let tbx = (632 - 250) / 2;
    let tby = y + 24;
    v.fill_rect(tbx, tby, 250, 12, PAL_BCKGRND);
    v.h_line(tbx - 1, tby - 1, 252, PAL_BUTTON2);
    v.v_line(tbx - 1, tby, 13, PAL_BUTTON2);
    v.h_line(tbx, tby + 12, 251, PAL_BUTTON1);
    v.v_line(tbx + 250, tby, 12, PAL_BUTTON1);
    v.text_out(Font::Font1, tbx + 2, tby + 1, PAL_FORGRND, &inp.buf);
    // caret at the text end (C's blinking SPRITE_TEXT_CURSOR, held solid)
    let cx = tbx + 2 + crate::video::text_width(Font::Font1, &inp.buf);
    v.fill_rect(cx.min(tbx + 248), tby + 1, 2, 8, PAL_FORGRND);
    // pushbuttons (80 wide, 100 apart, centered)
    for (i, cap) in buttons.iter().enumerate() {
        let bx = ((632 - tx) / 2 + i as i32 * 100) as u16;
        let pb = PushButton {
            x: bx,
            y: (y + 42) as u16,
            w: 80,
            h: 16,
            cap1: cap,
            cap2: None,
        };
        draw_push_button(v, &pb, held == Some([bx, (y + 42) as u16, 80, 16]));
    }
}
