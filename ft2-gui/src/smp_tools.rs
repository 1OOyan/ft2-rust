//! C sample-tools modal boxes (ft2_sample_ed_features.c): Resample, Echo and
//! Mix smp. opened from the sample-editor extension screen. Each box mirrors
//! C's widget layout, readouts and apply algorithm.

use ft2_core::consts::SMP_LEFT_PAD;
use ft2_core::data::Sample;

use crate::video::{Font, PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS, PAL_FORGRND};

/// C resample box geometry (drawResampleBox: ft2_sample_ed_features.c)
pub const RES_BOX: (i32, i32, i32, i32) = (209, 230, 214, 54);
/// C echo box geometry (drawEchoBox)
pub const ECHO_BOX: (i32, i32, i32, i32) = (171, 220, 291, 66);
/// C mix box geometry (drawMixSampleBox)
pub const MIX_BOX: (i32, i32, i32, i32) = (192, 240, 248, 38);

pub const RES_APPLY: (u16, u16, u16, u16) = (214, 264, 73, 16);
pub const RES_EXIT: (u16, u16, u16, u16) = (345, 264, 73, 16);
pub const RES_LL: (u16, u16, u16, u16) = (314, 234, 23, 13);
pub const RES_LR: (u16, u16, u16, u16) = (395, 234, 23, 13);
pub const RES_SB: (u16, u16, u16, u16) = (337, 234, 58, 13);
pub const RES_SB_END: u32 = 72;

pub const ECHO_APPLY: (u16, u16, u16, u16) = (345, 266, 56, 16);
pub const ECHO_EXIT: (u16, u16, u16, u16) = (402, 266, 55, 16);
pub const ECHO_CB: (u16, u16, u16, u16) = (176, 268, 146, 12);
pub const ECHO_LL: (u16, u16, u16, u16) = (345, 224, 23, 13);
pub const ECHO_LR: (u16, u16, u16, u16) = (434, 224, 23, 13);
pub const ECHO_DL: (u16, u16, u16, u16) = (345, 238, 23, 13);
pub const ECHO_DR: (u16, u16, u16, u16) = (434, 238, 23, 13);
pub const ECHO_FL: (u16, u16, u16, u16) = (345, 252, 23, 13);
pub const ECHO_FR: (u16, u16, u16, u16) = (434, 252, 23, 13);
pub const ECHO_N_SB: (u16, u16, u16, u16) = (368, 224, 66, 13);
pub const ECHO_D_SB: (u16, u16, u16, u16) = (368, 238, 66, 13);
pub const ECHO_F_SB: (u16, u16, u16, u16) = (368, 252, 66, 13);

pub const MIX_APPLY: (u16, u16, u16, u16) = (197, 258, 73, 16);
pub const MIX_EXIT: (u16, u16, u16, u16) = (361, 258, 73, 16);
pub const MIX_LL: (u16, u16, u16, u16) = (322, 244, 23, 13);
pub const MIX_LR: (u16, u16, u16, u16) = (411, 244, 23, 13);
pub const MIX_SB: (u16, u16, u16, u16) = (345, 244, 66, 13);

/// C static tool state (ft2_sample_ed_features.c:30-33)
#[derive(Clone)]
pub struct ToolState {
    pub rel: i8,
    pub n_echo: i32,
    pub distance: i32,
    pub vol_change: i32,
    pub add_memory: bool,
    pub balance: i8,
}

impl Default for ToolState {
    fn default() -> Self {
        Self {
            rel: 0,
            n_echo: 1,
            distance: 0x100,
            vol_change: 30,
            add_memory: false,
            balance: 50,
        }
    }
}

/// C's double-framed box: PAL_BUTTONS fill with BUTTON1/BUTTON2 bevels
pub fn draw_box(v: &mut crate::video::Video, x: i32, y: i32, w: i32, h: i32) {
    v.fill_rect((x + 1) as usize, (y + 1) as usize, (w - 2) as usize, (h - 2) as usize, PAL_BUTTONS);
    v.v_line(x as usize, y as usize, (h - 1) as usize, PAL_BUTTON1);
    v.h_line((x + 1) as usize, y as usize, (w - 2) as usize, PAL_BUTTON1);
    v.v_line((x + w - 1) as usize, y as usize, h as usize, PAL_BUTTON2);
    v.h_line(x as usize, (y + h - 1) as usize, (w - 1) as usize, PAL_BUTTON2);
    v.v_line((x + 2) as usize, (y + 2) as usize, (h - 5) as usize, PAL_BUTTON2);
    v.h_line((x + 3) as usize, (y + 2) as usize, (w - 6) as usize, PAL_BUTTON2);
    v.v_line((x + w - 3) as usize, (y + 2) as usize, (h - 4) as usize, PAL_BUTTON1);
    v.h_line((x + 2) as usize, (y + h - 3) as usize, (w - 4) as usize, PAL_BUTTON1);
}

pub fn draw_resample_box(v: &mut crate::video::Video, st: &ToolState, len: i32, tool_sb: Option<u8>) {
    let (x, y, w, h) = RES_BOX;
    draw_box(v, x, y, w, h);
    v.text_out_shadow(Font::Font1, 215, 236, PAL_FORGRND, PAL_BUTTON2, "Rel. h.tones");
    v.text_out_shadow(Font::Font1, 215, 250, PAL_FORGRND, PAL_BUTTON2, "New sample size");
    // C: dNewLen = length * 2^(rel/12), clamped to MAX_SAMPLE_LEN
    let len = len as f64;
    let d_len_mul = (2.0f64).powf(st.rel as f64 / 12.0);
    let new_len = (len * d_len_mul).min(0x3FFF_FFFF as f64);
    v.hex_out_fg(361, 250, PAL_FORGRND, new_len as i32 as u32, 8);
    let sign = if st.rel == 0 {
        ' '
    } else if st.rel < 0 {
        '-'
    } else {
        '+'
    };
    let val = st.rel.unsigned_abs();
    if val > 9 {
        v.char_out(Font::Font1, 291, 236, PAL_FORGRND, sign as u8);
        v.char_out(Font::Font1, 298, 236, PAL_FORGRND, b'0' + ((val / 10) % 10));
        v.char_out(Font::Font1, 305, 236, PAL_FORGRND, b'0' + (val % 10));
    } else {
        v.char_out(Font::Font1, 298, 236, PAL_FORGRND, sign as u8);
        v.char_out(Font::Font1, 305, 236, PAL_FORGRND, b'0' + val);
    }
    for r in [RES_LL, RES_LR, RES_APPLY, RES_EXIT] {
        crate::framework::draw_push_button(
            v,
            &crate::framework::PushButton {
                x: r.0,
                y: r.1,
                w: r.2,
                h: r.3,
                cap1: if r == RES_LL {
                    "\x01"
                } else if r == RES_LR {
                    "\x02"
                } else if r == RES_APPLY {
                    "Apply"
                } else {
                    "Exit"
                },
                cap2: None,
            },
            false,
        );
    }
    crate::framework::draw_scrollbar_fixed_h(
        v,
        RES_SB.0 as usize,
        RES_SB.1 as usize,
        RES_SB.2 as usize,
        RES_SB.3 as usize,
        st.rel as i32 + 36,
        RES_SB_END as i32,
        tool_sb == Some(0),
    );
}

pub fn draw_echo_box(v: &mut crate::video::Video, st: &ToolState, tool_sb: Option<u8>) {
    let (x, y, w, h) = ECHO_BOX;
    draw_box(v, x, y, w, h);
    v.text_out_shadow(Font::Font1, 177, 226, PAL_FORGRND, PAL_BUTTON2, "Number of echoes");
    v.text_out_shadow(Font::Font1, 177, 240, PAL_FORGRND, PAL_BUTTON2, "Echo distance");
    v.text_out_shadow(Font::Font1, 177, 254, PAL_FORGRND, PAL_BUTTON2, "Fade out");
    v.text_out_shadow(Font::Font1, 192, 270, PAL_FORGRND, PAL_BUTTON2, "Add memory to sample");
    v.char_out(Font::Font1, 329, 226, PAL_FORGRND, b'0' + (st.n_echo / 10) as u8);
    v.char_out(Font::Font1, 336, 226, PAL_FORGRND, b'0' + (st.n_echo % 10) as u8);
    v.hex_out_fg(308, 240, PAL_FORGRND, (st.distance << 4) as u32, 5);
    v.text_out_fixed(Font::Font1, 312, 254, PAL_FORGRND, PAL_BUTTONS, &format!("{:03}", st.vol_change));
    v.char_out_shadow(Font::Font1, 334, 254, PAL_FORGRND, PAL_BUTTON2, b'%');
    crate::inst_ed::draw_checkbox(v, ECHO_CB.0 as usize, ECHO_CB.1 as usize, st.add_memory);
    for (r, cap) in [
        (ECHO_LL, "\x01"),
        (ECHO_LR, "\x02"),
        (ECHO_DL, "\x01"),
        (ECHO_DR, "\x02"),
        (ECHO_FL, "\x01"),
        (ECHO_FR, "\x02"),
        (ECHO_APPLY, "Apply"),
        (ECHO_EXIT, "Exit"),
    ] {
        crate::framework::draw_push_button(
            v,
            &crate::framework::PushButton {
                x: r.0,
                y: r.1,
                w: r.2,
                h: r.3,
                cap1: cap,
                cap2: None,
            },
            false,
        );
    }
    crate::framework::draw_scrollbar_fixed_h(
        v,
        ECHO_N_SB.0 as usize,
        ECHO_N_SB.1 as usize,
        ECHO_N_SB.2 as usize,
        ECHO_N_SB.3 as usize,
        st.n_echo,
        64,
        tool_sb == Some(0),
    );
    crate::framework::draw_scrollbar_fixed_h(
        v,
        ECHO_D_SB.0 as usize,
        ECHO_D_SB.1 as usize,
        ECHO_D_SB.2 as usize,
        ECHO_D_SB.3 as usize,
        st.distance,
        16384,
        tool_sb == Some(1),
    );
    crate::framework::draw_scrollbar_fixed_h(
        v,
        ECHO_F_SB.0 as usize,
        ECHO_F_SB.1 as usize,
        ECHO_F_SB.2 as usize,
        ECHO_F_SB.3 as usize,
        st.vol_change,
        100,
        tool_sb == Some(2),
    );
}

pub fn draw_mix_box(v: &mut crate::video::Video, st: &ToolState, tool_sb: Option<u8>) {
    let (x, y, w, h) = MIX_BOX;
    draw_box(v, x, y, w, h);
    v.text_out_shadow(Font::Font1, 198, 246, PAL_FORGRND, PAL_BUTTON2, "Mixing balance");
    v.text_out_fixed(Font::Font1, 299, 246, PAL_FORGRND, PAL_BUTTONS, &format!("{:03}", st.balance));
    for (r, cap) in [(MIX_LL, "\x01"), (MIX_LR, "\x02"), (MIX_APPLY, "Apply"), (MIX_EXIT, "Exit")] {
        crate::framework::draw_push_button(
            v,
            &crate::framework::PushButton {
                x: r.0,
                y: r.1,
                w: r.2,
                h: r.3,
                cap1: cap,
                cap2: None,
            },
            false,
        );
    }
    crate::framework::draw_scrollbar_fixed_h(
        v,
        MIX_SB.0 as usize,
        MIX_SB.1 as usize,
        MIX_SB.2 as usize,
        MIX_SB.3 as usize,
        st.balance as i32,
        100,
        tool_sb == Some(0),
    );
}

/// C resampleThread: nearest-neighbour resampling with 32.32 fixed-point
/// positions, then the relative note and loop geometry scale by the ratio
pub fn resample_apply(s: &mut Sample, rel: i8) {
    let len = s.length.max(0) as usize;
    if len == 0 {
        return;
    }
    let ratio = (2.0f64).powf(rel as f64 / 12.0);
    let new_len = ((len as f64 * ratio).min(0x3FFF_FFFF as f64)).floor() as usize;
    let is16 = s.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false);
    let delta = (((u32::MAX as f64) + 1.0) / ratio).round() as u64;
    let mut pos: u64 = 0;
    let mut out16: Vec<i16> = Vec::with_capacity(new_len);
    let mut out8: Vec<i8> = Vec::with_capacity(new_len);
    if is16 {
        if let Some(pcm) = s.pcm.as_ref() {
            let src = pcm.as_i16();
            for _ in 0..new_len {
                let idx = (pos >> 32) as usize;
                out16.push(if idx < len { src[SMP_LEFT_PAD + idx] } else { 0 });
                pos = pos.wrapping_add(delta);
            }
        }
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&out16)));
    } else {
        if let Some(pcm) = s.pcm.as_ref() {
            let src = pcm.as_i8();
            for _ in 0..new_len {
                let idx = (pos >> 32) as usize;
                out8.push(if idx < len { src[SMP_LEFT_PAD + idx] } else { 0 });
                pos = pos.wrapping_add(delta);
            }
        }
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i8(&out8)));
    }
    s.length = new_len as i32;
    s.relative_note = s.relative_note.wrapping_add(rel);
    s.loop_start = (s.loop_start as f64 * ratio) as i32;
    s.loop_length = (s.loop_length as f64 * ratio) as i32;
    if let Some(arc) = s.pcm.clone() {
        let mut pcm = (*arc).clone();
        s.left_edge_taps = ft2_core::data::fix_sample_edges(&mut pcm, s.length, s.loop_start, s.loop_length, s.flags);
        s.pcm = Some(std::sync::Arc::new(pcm));
    }
}

/// C createEchoThread: echo taps at `distance * 16` with the fade-out ratio
/// per cycle, optionally extending the sample
pub fn echo_apply(s: &mut Sample, n_echo: i32, distance: i32, vol_change: i32, add_memory: bool) {
    let len = s.length.max(0) as usize;
    if n_echo < 1 || len == 0 {
        return;
    }
    let is16 = s.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false);
    let distance16 = distance * 16;
    let vol = vol_change as f64 / 100.0;
    let mut d_smp = if is16 { 32768.0 } else { 128.0 };
    let mut k = 0;
    while k < n_echo && d_smp >= 1.0 {
        d_smp *= vol;
        k += 1;
    }
    let n_echoes = k + 1;
    let mut write_len = len;
    if add_memory {
        let tmp = (distance16 as i64) * (n_echoes - 1) as i64 + write_len as i64;
        write_len = tmp.min(0x3FFF_FFFF_i64) as usize;
    }
    let mut out16: Vec<i16> = Vec::with_capacity(write_len);
    let mut out8: Vec<i8> = Vec::with_capacity(write_len);
    let src16 = if is16 { s.pcm.as_ref().map(|p| p.as_i16().to_vec()) } else { None };
    let src8 = if is16 { None } else { s.pcm.as_ref().map(|p| p.as_i8().to_vec()) };
    for w in 0..write_len {
        let mut d_out = 0.0f64;
        let mut mul = 1.0f64;
        let mut echo_read = w as i32;
        let mut cycle = n_echoes;
        loop {
            if echo_read < len as i32 {
                let v = if is16 {
                    src16.as_ref().map_or(0, |p| p[SMP_LEFT_PAD + echo_read as usize] as i32)
                } else {
                    src8.as_ref().map_or(0, |p| p[SMP_LEFT_PAD + echo_read as usize] as i32)
                };
                d_out += v as f64 * mul;
            }
            mul *= vol;
            echo_read -= distance16;
            if echo_read <= 0 || cycle <= 1 {
                break;
            }
            cycle -= 1;
        }
        let smp32 = d_out.round() as i32;
        if is16 {
            out16.push(smp32.clamp(i16::MIN as i32, i16::MAX as i32) as i16);
        } else {
            out8.push(smp32.clamp(i8::MIN as i32, i8::MAX as i32) as i8);
        }
    }
    s.length = write_len as i32;
    if is16 {
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&out16)));
    } else {
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i8(&out8)));
    }
    if let Some(arc) = s.pcm.clone() {
        let mut pcm = (*arc).clone();
        s.left_edge_taps = ft2_core::data::fix_sample_edges(&mut pcm, s.length, s.loop_start, s.loop_length, s.flags);
        s.pcm = Some(std::sync::Arc::new(pcm));
    }
}

/// C mixThread: balance-weighted mix of the source sample into the current
/// one at the destination depth
pub fn mix_apply(dst: &mut Sample, src: Option<&Sample>, balance: i8) {
    let dst_len = dst.length.max(0) as usize;
    let (src_len, src16, src_data16, src_data8) = match src {
        Some(s) if s.length > 0 && s.pcm.is_some() => match s.pcm.as_ref() {
            Some(p) if p.is_16bit() => (s.length.max(0) as usize, true, p.as_i16().to_vec(), Vec::new()),
            Some(p) => (s.length.max(0) as usize, false, Vec::new(), p.as_i8().to_vec()),
            None => (s.length.max(0) as usize, false, Vec::new(), Vec::new()),
        },
        _ => (0, false, Vec::new(), Vec::new()),
    };
    let max_len = dst_len.max(src_len);
    if max_len == 0 {
        return;
    }
    let dst16 = dst.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false);
    let dst_data16 = if dst16 {
        dst.pcm.as_ref().map(|p| p.as_i16().to_vec()).unwrap_or_default()
    } else {
        Vec::new()
    };
    let dst_data8 = if !dst16 {
        dst.pcm.as_ref().map(|p| p.as_i8().to_vec()).unwrap_or_default()
    } else {
        Vec::new()
    };
    let amp1 = balance as f64 / 100.0;
    let amp2 = 1.0 - amp1;
    let scale1 = if src16 { 1.0 / 32768.0 } else { 1.0 / 128.0 };
    let scale2 = if dst16 { 1.0 / 32768.0 } else { 1.0 / 128.0 };
    let norm = if dst16 { 32768.0 } else { 128.0 };
    let mut out16: Vec<i16> = Vec::with_capacity(max_len);
    let mut out8: Vec<i8> = Vec::with_capacity(max_len);
    for i in 0..max_len {
        let v1 = if i >= src_len {
            0.0
        } else if src16 {
            src_data16[SMP_LEFT_PAD + i] as f64 * scale1
        } else {
            src_data8[SMP_LEFT_PAD + i] as f64 * scale1
        };
        let v2 = if i >= dst_len {
            0.0
        } else if dst16 {
            dst_data16[SMP_LEFT_PAD + i] as f64 * scale2
        } else {
            dst_data8[SMP_LEFT_PAD + i] as f64 * scale2
        };
        let mixed = (v1 * amp1 + v2 * amp2) * norm;
        if dst16 {
            out16.push(mixed.clamp(i16::MIN as f64, i16::MAX as f64) as i16);
        } else {
            out8.push(mixed.clamp(i8::MIN as f64, i8::MAX as f64) as i8);
        }
    }
    dst.length = max_len as i32;
    if dst16 {
        dst.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&out16)));
    } else {
        dst.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i8(&out8)));
    }
    if let Some(arc) = dst.pcm.clone() {
        let mut pcm = (*arc).clone();
        dst.left_edge_taps = ft2_core::data::fix_sample_edges(&mut pcm, dst.length, dst.loop_start, dst.loop_length, dst.flags);
        dst.pcm = Some(std::sync::Arc::new(pcm));
    }
}
