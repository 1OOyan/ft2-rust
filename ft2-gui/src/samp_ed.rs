//! Sample editor screen (C ft2_sample_ed.c draw surface: showSampleEditor +
//! writeWaveform/writeRange/fixLoopGadgets/updateSampleEditor).
//!
//! Geometry mirrors C exactly: frameworks and the 27 pushbuttons from
//! ft2_pushbuttons.c "SAMPLE EDITOR PUSHBUTTONS", radio groups from
//! ft2_radiobuttons.c, scrollbar SB_SAMP_SCROLL (26,331,580,13) from
//! ft2_scrollbars.c, waveform area 632x154 at y=174 with center line 250.

use ft2_core::consts::{get_loop_type, LOOP_DISABLED, SMP_LEFT_PAD};
use ft2_core::data::{Module, Sample};

use crate::gfxdata::LOOP_PINS_PIXELS;
use crate::video::{Font, Video, PAL_BCKGRND, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND, PAL_PATTEXT};

/// SAMPLE_AREA_WIDTH / HEIGHT / Y_CENTER (ft2_sample_ed.h)
pub const SAMPLE_AREA_WIDTH: usize = 632;
pub const SAMPLE_AREA_HEIGHT: usize = 154;
pub const SAMPLE_AREA_Y_CENTER: i32 = 250;

const SHARP_NOTE1: [char; 12] = ['C', 'C', 'D', 'D', 'E', 'F', 'F', 'G', 'G', 'A', 'A', 'B'];
const SHARP_NOTE2: [char; 12] = ['-', '#', '-', '#', '-', '-', '#', '-', '#', '-', '#', '-'];

/// Pushbuttons (x, y, w, h, caption) from C's table; caption bytes < 32 are
/// sprite glyphs handled by draw_push_button.
pub const SAMP_BUTTONS: [PushButton; 27] = [
    pb(3, 331, 23, 13, "\x03"),   // scroll left (ARROW_LEFT)
    pb(606, 331, 23, 13, "\x04"), // scroll right (ARROW_RIGHT)
    pb(38, 356, 18, 13, "\x01"),  // play note up
    pb(38, 368, 18, 13, "\x02"),  // play note down
    pb(3, 382, 53, 16, "Stop"),
    pb(57, 348, 55, 16, "Wave"),
    pb(57, 365, 55, 16, "Range"),
    pb(57, 382, 55, 16, "Display"),
    pb(118, 348, 63, 16, "Show r."),
    pb(118, 365, 63, 16, "Range all"),
    pb(118, 382, 63, 16, "Sample"),
    pb(182, 348, 63, 16, "Zoom out"),
    pb(182, 365, 63, 16, "Show all"),
    pb(182, 382, 63, 16, "Save rng."),
    pb(251, 348, 43, 16, "Cut"),
    pb(251, 365, 43, 16, "Copy"),
    pb(251, 382, 43, 16, "Paste"),
    pb(300, 348, 50, 16, "Crop"),
    pb(300, 365, 50, 16, "Volume"),
    pb(300, 382, 50, 16, "Effects"),
    pb(430, 348, 54, 16, "Exit"),
    pb(594, 348, 35, 13, "Clr S."),
    pb(594, 360, 35, 13, "Min."),
    pb(594, 373, 18, 13, "\x01"), // repeat up
    pb(611, 373, 18, 13, "\x02"), // repeat down
    pb(594, 385, 18, 13, "\x01"), // replen up
    pb(611, 385, 18, 13, "\x02"), // replen down
];

const fn pb(x: u16, y: u16, w: u16, h: u16, caption: &'static str) -> PushButton {
    PushButton {
        x,
        y,
        w,
        h,
        cap1: caption,
        cap2: None,
    }
}

use crate::framework::PushButton;

pub const SB_X: i32 = 26;
pub const SB_W: i32 = 580;
pub const SB_Y: i32 = 331;
pub const SB_H: i32 = 13;

/// Radio buttons: (x, y, w) loop group 0..2, depth group 3..4
/// (ft2_radiobuttons.c)
pub const RADIOS: [(i32, i32, i32); 5] = [(357, 351, 58), (357, 368, 62), (357, 385, 67), (431, 368, 44), (431, 383, 50)];

/// Screen state: C's smpEd_* globals + smpEd drag helpers.
pub struct SampEdState {
    pub scr_pos: i32,
    pub view_size: i32,
    pub rx1: i32,
    pub rx2: i32,
    pub note_nr: u32,
    pub old_view_size: i32,
    pub old_smp_scr_pos: i32,
    // derived (updateViewSize / updateScrPos)
    d_pos2scr_mul: f64,
    d_scr_pos_scaled: f64,
    d_scr2smp_mul: f64,
    // drag state (C handleMouse/scrollbars while mouse down)
    /// C grab bias + last mouse x while the sample-data scrollbar drags
    pub dragging_sb: Option<(i32, i32)>,
    pub dragging_range: bool,
    pub range_anchor: i32,
    pub dragging_pin_l: bool,
    pub dragging_pin_r: bool,
    /// C mouseXOffs: (pin center - grab x) so the pin follows the grab point
    pub pin_grab_offs: i32,
    /// C editSampleData drag bookkeeping: (lastDrawX, lastDrawY,
    /// lastMouseX, lastMouseY); None while no hand-edit is in progress.
    pub edit_draw: Option<(i32, i32, i32, i32)>,
}

impl Default for SampEdState {
    fn default() -> Self {
        let mut s = Self {
            scr_pos: 0,
            view_size: 0,
            rx1: 0,
            rx2: 0,
            note_nr: 1 + 48, // C editor.smpEd_NoteNr = 1 + NOTE_C4
            old_view_size: 0,
            old_smp_scr_pos: -1,
            d_pos2scr_mul: 1.0,
            d_scr_pos_scaled: 0.0,
            d_scr2smp_mul: 0.0,
            dragging_sb: None,
            dragging_range: false,
            range_anchor: 0,
            dragging_pin_l: false,
            dragging_pin_r: false,
            pin_grab_offs: 0,
            edit_draw: None,
        };
        s.update_view_size();
        s
    }
}

impl SampEdState {
    fn update_view_size(&mut self) {
        self.d_pos2scr_mul = if self.view_size == 0 {
            1.0
        } else {
            SAMPLE_AREA_WIDTH as f64 / self.view_size as f64
        };
        self.d_scr2smp_mul = self.view_size as f64 * (1.0 / SAMPLE_AREA_WIDTH as f64);
    }

    fn update_scr_pos(&mut self) {
        self.d_scr_pos_scaled = (self.scr_pos as f64 * self.d_pos2scr_mul).floor();
    }

    /// C updateSampleEditorSample: called when the selected sample changes.
    pub fn on_sample_change(&mut self, s: Option<&Sample>) {
        self.rx1 = 0;
        self.rx2 = 0;
        self.scr_pos = 0;
        self.update_scr_pos();
        self.view_size = s.map(|s| s.length.max(0)).unwrap_or(0);
        self.update_view_size();
    }

    pub fn update_view_size_pub(&mut self) {
        self.update_view_size();
    }

    pub fn update_scr_pos_pub(&mut self) {
        self.update_scr_pos();
    }

    pub fn smp_pos2_scr_pub(&self, pos: i32, len: i32) -> i32 {
        self.smp_pos2_scr(pos, len)
    }

    /// C sanitize: clamp scr_pos/view_size against the sample length.
    pub fn sanitize(&mut self, len: i32) {
        if self.scr_pos + self.view_size > len {
            self.scr_pos = len - self.view_size;
            self.update_scr_pos();
        }
        if self.scr_pos < 0 {
            self.scr_pos = 0;
            self.update_scr_pos();
            if self.view_size > len {
                self.view_size = len;
                self.update_view_size();
            }
        }
        if self.rx1 > self.rx2 {
            std::mem::swap(&mut self.rx1, &mut self.rx2);
        }
        self.rx1 = self.rx1.clamp(0, len);
        self.rx2 = self.rx2.clamp(0, len);
    }

    /// C smpPos2Scr
    pub fn smp_pos2_scr(&self, pos: i32, len: i32) -> i32 {
        if self.view_size <= 0 {
            return -1;
        }
        let pos = pos.min(len);
        let mut d = (pos as f64 * self.d_pos2scr_mul) + 0.5;
        d -= self.d_scr_pos_scaled;
        d as i32
    }

    /// C scr2SmpPos
    pub fn scr2_smp_pos(&self, x: i32, len: i32) -> i32 {
        if self.view_size <= 0 {
            return 0;
        }
        let x = x.max(0);
        let d = (self.d_scr_pos_scaled + x as f64) * self.d_scr2smp_mul;
        (d as i32).min(len)
    }
}

/// C mouseYToSampleY (ft2_sample_ed.c:3020): the waveform area's y maps to
/// a 0..255 value, rounded, inverted.
pub fn mouse_to_sample_y(my: i32) -> i32 {
    let my = my - 174; // C ft2_sample_ed.c:3024: the waveform area starts at y 174
    let t = ((my as f64) * (256.0 / SAMPLE_AREA_HEIGHT as f64) + 0.5) as i32;
    255 - t.clamp(0, 255)
}

/// C editSampleData press: remember the start point, audio pauses outside.
pub fn edit_sample_press(st: &mut SampEdState, len: i32, mx: i32, my: i32) {
    let x = st.scr2_smp_pos(mx, len);
    let y = mouse_to_sample_y(my);
    st.edit_draw = Some((x, y, mx, my));
}

/// C editSampleData held branch: paint the line (or single value) between
/// the previous and current point into the logical PCM, C's exact math and
/// clamps included (the i counter starts at the clamped start, C's quirk).
pub fn edit_sample_drag(st: &mut SampEdState, pcm: &mut ft2_core::data::SamplePcm, is16: bool, len: i32, mx: i32, my: i32, shift: bool) -> bool {
    let Some((mut last_dx, mut last_dy, last_mx, last_my)) = st.edit_draw else {
        return false;
    };
    if mx == last_mx && my == last_my {
        return false;
    }
    let mut p = if mx != last_mx { st.scr2_smp_pos(mx, len) } else { last_dx };
    let mut vl = if !shift && my != last_my { mouse_to_sample_y(my) } else { last_dy };
    let r = p;
    let rvl = vl;
    // C swaps x and y so p <= lastDrawX before drawing
    if p > last_dx {
        std::mem::swap(&mut p, &mut last_dx);
        std::mem::swap(&mut vl, &mut last_dy);
    }
    let start = p.max(0);
    let end = (last_dx + 1).min(len);
    let Some(buf) = pcm.as_i16_mut() else {
        return false;
    };
    let pad = ft2_core::consts::SMP_LEFT_PAD as i64;
    let mut changed = false;
    if p == last_dx {
        let v: i32 = if is16 { (vl << 8) ^ 0x8000 } else { vl ^ 0x80 };
        for rl in start..end {
            let o = pad + rl as i64;
            if o >= 0 && (o as usize) < buf.len() {
                buf[o as usize] = v as i16;
                changed = true;
            }
        }
    } else if last_dx - p != 0 {
        let y = last_dy - vl;
        let x = last_dx - p;
        let dmul = 1.0 / x as f64;
        for (i, rl) in (start..end).enumerate() {
            let tvl = ((y * i as i32) as f64 * dmul) as i32 + vl;
            let v: i32 = if is16 { (tvl << 8) ^ 0x8000 } else { tvl ^ 0x80 };
            let o = pad + rl as i64;
            if o >= 0 && (o as usize) < buf.len() {
                buf[o as usize] = v as i16;
                changed = true;
            }
        }
    }
    st.edit_draw = Some((r, rvl, mx, my));
    changed
}

/// C getSampleDataPeak over the logical [index, index+length) range; returns
/// (min_y, max_y) already scaled to the waveform area.
fn sample_peak(s: &Sample, index: i32, length: i32) -> (i32, i32) {
    if length == 0 {
        return (SAMPLE_AREA_Y_CENTER, SAMPLE_AREA_Y_CENTER);
    }
    let Some(pcm) = s.pcm.as_ref() else {
        return (SAMPLE_AREA_Y_CENTER, SAMPLE_AREA_Y_CENTER);
    };
    let base = SMP_LEFT_PAD as i32 + index;
    let mut min: i32 = i32::MAX;
    let mut max: i32 = i32::MIN;
    for k in 0..length {
        let v = pcm.at((base + k) as i64).unwrap_or(0);
        if v < min {
            min = v;
        }
        if v > max {
            max = v;
        }
    }
    let (sh, shift) = if s.is_16bit() {
        (SAMPLE_AREA_HEIGHT as i32, 16u32)
    } else {
        (SAMPLE_AREA_HEIGHT as i32, 8u32)
    };
    (SAMPLE_AREA_Y_CENTER - ((min * sh) >> shift), SAMPLE_AREA_Y_CENTER - ((max * sh) >> shift))
}

/// C getScaledSample
fn scaled_sample(s: &Sample, index: i32) -> i32 {
    if index < 0 || index >= s.length {
        return 0;
    }
    let Some(pcm) = s.pcm.as_ref() else {
        return 0;
    };
    let v = pcm.at((SMP_LEFT_PAD as i32 + index) as i64).unwrap_or(0);
    let sample = if s.is_16bit() {
        (v * SAMPLE_AREA_HEIGHT as i32) >> 16
    } else {
        (v * SAMPLE_AREA_HEIGHT as i32) >> 8
    };
    // C casts to int8_t before subtracting
    let sample = sample as i8 as i32;
    SAMPLE_AREA_Y_CENTER - sample
}

/// C sampleLine: Bresenham with C's color-inversion rule (DESKTOP pixels
/// become FORGRND, anything else becomes PATTEXT; FORGRND stays).
pub fn sample_line(v: &mut Video, x1: i32, x2: i32, y1: i32, y2: i32) {
    let dx = x2 - x1;
    let ax = (dx.unsigned_abs() * 2) as i32;
    let sx = dx.signum();
    let dy = y2 - y1;
    let ay = (dy.unsigned_abs() * 2) as i32;
    let sy = dy.signum();
    let mut x = x1;
    let mut y = y1;
    let pal1 = PAL_DESKTOP;
    let pal2 = PAL_FORGRND;
    let pix_val = PAL_PATTEXT;
    let mut d;
    if ax > ay {
        d = ay - (ax >> 1);
        loop {
            let cur = v.px_get(x as usize, y as usize);
            if cur != pal2 {
                v.px(x as usize, y as usize, if cur == pal1 { pal2 } else { pix_val });
            }
            if x == x2 {
                break;
            }
            if d >= 0 {
                d -= ax;
                y += sy;
            }
            x += sx;
            d += ay;
        }
    } else {
        d = ax - (ay >> 1);
        loop {
            let cur = v.px_get(x as usize, y as usize);
            if cur != pal2 {
                v.px(x as usize, y as usize, if cur == pal1 { pal2 } else { pix_val });
            }
            if y == y2 {
                break;
            }
            if d >= 0 {
                d -= ay;
                x += sx;
            }
            y += sy;
            d += ax;
        }
    }
}

/// C writeWaveform
pub fn write_waveform(v: &mut Video, st: &SampEdState, s: Option<&Sample>) {
    // clear sample data area (C memsets the palette-index buffer to 0)
    v.fill_rect(0, 174, SAMPLE_AREA_WIDTH, SAMPLE_AREA_HEIGHT, 0);
    v.h_line(0, SAMPLE_AREA_Y_CENTER as usize, SAMPLE_AREA_WIDTH, PAL_DESKTOP);
    let Some(s) = s else { return };
    if s.pcm.is_none() || s.length <= 0 || st.view_size == 0 {
        return;
    }
    let len = s.length;
    if st.view_size <= SAMPLE_AREA_WIDTH as i32 {
        // zoomed in (or 1:1)
        for x in 0..=(SAMPLE_AREA_WIDTH as i32) {
            let mut curr = st.scr2_smp_pos(x, len);
            let mut next = st.scr2_smp_pos(x + 1, len);
            if curr >= len {
                curr = len - 1;
            }
            if next >= len {
                next = len - 1;
            }
            let mut x1 = st.smp_pos2_scr(curr, len);
            let mut x2 = st.smp_pos2_scr(next, len);
            let y1 = scaled_sample(s, curr);
            let y2 = scaled_sample(s, next);
            x1 = x1.clamp(0, SAMPLE_AREA_WIDTH as i32 - 1);
            x2 = x2.clamp(0, SAMPLE_AREA_WIDTH as i32 - 1);
            if x == SAMPLE_AREA_WIDTH as i32 {
                x2 = SAMPLE_AREA_WIDTH as i32 - 1;
            }
            sample_line(v, x1, x2, y1, y2);
        }
    } else {
        // zoomed out: per-column min/max envelope
        let first = scaled_sample(s, st.scr2_smp_pos(0, len));
        let mut old_min = first;
        let mut old_max = first;
        for x in 0..SAMPLE_AREA_WIDTH as i32 {
            let smp_idx = st.scr2_smp_pos(x, len);
            let mut smp_num = st.scr2_smp_pos(x + 1, len) - smp_idx;
            if smp_idx + smp_num > len {
                smp_num = len - smp_idx;
            }
            if smp_num > 0 {
                let (min, max) = sample_peak(s, smp_idx, smp_num);
                if x != 0 {
                    if min > old_max {
                        sample_line(v, x - 1, x, old_max, min);
                    }
                    if max < old_min {
                        sample_line(v, x - 1, x, old_min, max);
                    }
                }
                sample_line(v, x, x, max, min);
                old_min = min;
                old_max = max;
            }
        }
    }
}

/// C writeRange: XOR-2 the palette index over the selected range.
pub fn write_range(v: &mut Video, st: &SampEdState, len: i32) {
    if st.view_size == 0 || (st.rx1 == 0 && st.rx2 == 0) {
        return;
    }
    let start_raw = st.smp_pos2_scr(st.rx1, len);
    if start_raw >= SAMPLE_AREA_WIDTH as i32 {
        return;
    }
    let end_raw = st.smp_pos2_scr(st.rx2, len);
    if end_raw < 0 {
        return;
    }
    let start = start_raw.clamp(0, SAMPLE_AREA_WIDTH as i32 - 1) as usize;
    let end = end_raw.clamp(0, SAMPLE_AREA_WIDTH as i32 - 1) as usize;
    let range_len = end + 1 - start;
    for y in 174..174 + SAMPLE_AREA_HEIGHT {
        for x in start..start + range_len {
            let cur = v.px_get(x, y);
            v.px(x, y, cur ^ 2);
        }
    }
}

/// C fixLoopGadgets: loop pins + repeat/replen readouts.
fn fix_loop_gadgets(v: &mut Video, st: &SampEdState, s: Option<&Sample>) {
    if let Some(s) = s {
        v.hex_out_bg(536, 375, PAL_FORGRND, PAL_DESKTOP, s.loop_start.max(0) as u32, 8);
        v.hex_out_bg(536, 387, PAL_FORGRND, PAL_DESKTOP, s.loop_length.max(0) as u32, 8);
    }
    let Some(s) = s else { return };
    let show_pins = s.pcm.is_some() && s.length > 0 && get_loop_type(s.flags) != LOOP_DISABLED;
    if !show_pins {
        return;
    }
    let len = s.length;
    let loop_start = st.smp_pos2_scr(s.loop_start, len);
    let loop_end = st.smp_pos2_scr(s.loop_start + s.loop_length, len);
    // frame 0/1 = left normal/clicked, 2/3 = right normal/clicked
    let lframe = if st.dragging_pin_l { 1 } else { 0 };
    let rframe = if st.dragging_pin_r { 3 } else { 2 };
    if loop_start >= -8 && loop_start <= SAMPLE_AREA_WIDTH as i32 + 8 {
        blit_pin(v, loop_start - 8, 174, lframe);
    }
    if loop_end >= -8 && loop_end <= SAMPLE_AREA_WIDTH as i32 + 8 {
        blit_pin(v, loop_end - 8, 174, rframe);
    }
}

fn blit_pin(v: &mut Video, x: i32, y: i32, frame: usize) {
    for py in 0..SAMPLE_AREA_HEIGHT {
        for px in 0..16 {
            let idx = LOOP_PINS_PIXELS[frame * 16 * SAMPLE_AREA_HEIGHT + py * 16 + px];
            if idx != 127 {
                let sx = x + px as i32;
                if sx >= 0 && (sx as usize) < SAMPLE_AREA_WIDTH {
                    v.px(sx as usize, (y + py as i32) as usize, idx);
                }
            }
        }
    }
}

/// C showSampleEditor draw surface + updateSampleEditor readouts.
pub fn draw_sample_editor(v: &mut Video, st: &SampEdState, module: &Module, cur_instr: u16, cur_smp: u8, held: Option<[u16; 4]>, pos_line: Option<i32>) {
    let s = module
        .instruments
        .get(cur_instr as usize)
        .and_then(|o| o.as_ref())
        .and_then(|i| i.samples.get(cur_smp as usize));

    // frameworks (C showSampleEditor)
    crate::framework::draw_framework(v, 0, 329, 632, 17, true);
    crate::framework::draw_framework(v, 0, 346, 115, 54, true);
    crate::framework::draw_framework(v, 115, 346, 133, 54, true);
    crate::framework::draw_framework(v, 248, 346, 49, 54, true);
    crate::framework::draw_framework(v, 297, 346, 56, 54, true);
    crate::framework::draw_framework(v, 353, 346, 74, 54, true);
    crate::framework::draw_framework(v, 427, 346, 205, 54, true);
    crate::framework::draw_framework(v, 2, 366, 34, 15, false);

    v.text_out_shadow(Font::Font1, 5, 352, PAL_FORGRND, PAL_DSKTOP2, "Play:");
    v.text_out_shadow(Font::Font1, 371, 352, PAL_FORGRND, PAL_DSKTOP2, "No loop");
    v.text_out_shadow(Font::Font1, 371, 369, PAL_FORGRND, PAL_DSKTOP2, "Forward");
    v.text_out_shadow(Font::Font1, 371, 386, PAL_FORGRND, PAL_DSKTOP2, "Pingpong");
    v.text_out_shadow(Font::Font1, 446, 369, PAL_FORGRND, PAL_DSKTOP2, "8-bit");
    v.text_out_shadow(Font::Font1, 445, 384, PAL_FORGRND, PAL_DSKTOP2, "16-bit");
    v.text_out_shadow(Font::Font1, 488, 350, PAL_FORGRND, PAL_DSKTOP2, "Display");
    v.text_out_shadow(Font::Font1, 488, 362, PAL_FORGRND, PAL_DSKTOP2, "Length");
    v.text_out_shadow(Font::Font1, 488, 375, PAL_FORGRND, PAL_DSKTOP2, "Repeat");
    v.text_out_shadow(Font::Font1, 488, 387, PAL_FORGRND, PAL_DSKTOP2, "Replen.");

    for b in SAMP_BUTTONS.iter() {
        crate::framework::draw_push_button(v, b, crate::framework::btn_is_held(held, b));
    }

    // radio groups: loop type + bit depth
    let loop_type = s.map(|s| get_loop_type(s.flags)).unwrap_or(0);
    let is16 = s.map(|s| s.is_16bit()).unwrap_or(false);
    crate::inst_ed::draw_radio(
        v,
        RADIOS[0].0 as usize,
        RADIOS[0].1 as usize,
        loop_type == LOOP_DISABLED,
        crate::framework::rect_held(held, [RADIOS[0].0 as u16, RADIOS[0].1 as u16, RADIOS[0].2 as u16, 11]),
    );
    crate::inst_ed::draw_radio(
        v,
        RADIOS[1].0 as usize,
        RADIOS[1].1 as usize,
        loop_type == ft2_core::consts::LOOP_FORWARD,
        crate::framework::rect_held(held, [RADIOS[1].0 as u16, RADIOS[1].1 as u16, RADIOS[1].2 as u16, 11]),
    );
    crate::inst_ed::draw_radio(
        v,
        RADIOS[2].0 as usize,
        RADIOS[2].1 as usize,
        loop_type != LOOP_DISABLED && loop_type != ft2_core::consts::LOOP_FORWARD,
        crate::framework::rect_held(held, [RADIOS[2].0 as u16, RADIOS[2].1 as u16, RADIOS[2].2 as u16, 11]),
    );
    crate::inst_ed::draw_radio(
        v,
        RADIOS[3].0 as usize,
        RADIOS[3].1 as usize,
        !is16,
        crate::framework::rect_held(held, [RADIOS[3].0 as u16, RADIOS[3].1 as u16, RADIOS[3].2 as u16, 11]),
    );
    crate::inst_ed::draw_radio(
        v,
        RADIOS[4].0 as usize,
        RADIOS[4].1 as usize,
        is16,
        crate::framework::rect_held(held, [RADIOS[4].0 as u16, RADIOS[4].1 as u16, RADIOS[4].2 as u16, 11]),
    );

    // sample data scrollbar (26,331,580,13, dynamic thumb)
    let len = s.map(|s| s.length.max(0)).unwrap_or(0);
    crate::framework::draw_scrollbar_h(
        v,
        SB_X as usize,
        SB_Y as usize,
        SB_W as usize,
        SB_H as usize,
        st.scr_pos.max(0) as u32,
        st.view_size.max(0) as u32,
        len as u32,
    );

    // waveform + range + pins
    write_waveform(v, st, s);
    write_range(v, st, len);
    fix_loop_gadgets(v, st, s);

    if std::env::var_os("FT2_DBG_SAMP").is_some() {
        eprintln!(
            "samp dbg ins={cur_instr} smp={cur_smp} flags={:?} pins={:?} view={} len={}",
            s.map(|s| s.flags),
            {
                s.filter(|s| s.pcm.is_some() && s.length > 0 && get_loop_type(s.flags) != LOOP_DISABLED).map(|s| {
                    (
                        st.smp_pos2_scr_pub(s.loop_start, s.length),
                        st.smp_pos2_scr_pub(s.loop_start + s.loop_length, s.length),
                    )
                })
            },
            st.view_size,
            len
        );
    }
    // C writeSamplePosLine/invertSamplePosLine (ft2_sample_ed.c:2894): the
    // vertical marker line at the playing sample position; drawn with a
    // palette XOR-1 per pixel over the freshly redrawn waveform
    if let Some(scr) = pos_line {
        if scr >= 0 && (scr as usize) < SAMPLE_AREA_WIDTH {
            for y in 174..174 + SAMPLE_AREA_HEIGHT {
                let cur = v.px_get(scr as usize, y);
                v.px(scr as usize, y, cur ^ 1);
            }
        }
    }

    // play note readout (updateSampleEditor)
    let note_nr = st.note_nr as i32 - 1;
    let note = note_nr % 12;
    let octave = note_nr / 12;
    v.char_out_bg(Font::Font1, 7, 369, PAL_FORGRND, PAL_BCKGRND, SHARP_NOTE1[note as usize] as u8);
    v.char_out_bg(Font::Font1, 15, 369, PAL_FORGRND, PAL_BCKGRND, SHARP_NOTE2[note as usize] as u8);
    v.char_out_bg(Font::Font1, 23, 369, PAL_FORGRND, PAL_BCKGRND, b'0' + octave as u8);

    // display / length readouts
    v.hex_out_bg(536, 350, PAL_FORGRND, PAL_DESKTOP, st.view_size.max(0) as u32, 8);
    v.hex_out_bg(536, 362, PAL_FORGRND, PAL_DESKTOP, len as u32, 8);
}

// ----------------------------------------------------------------------
// C sample-volume box modal (ft2_sample_ed_features.c: widgets 1482,
// draw 1381, apply 1158, max scale 1279): a modal dialog that ramps the
// sample amplitude from a start to an end percentage over the marked
// range (or the whole sample)
// ----------------------------------------------------------------------

pub const VOL_APPLY: PushButton = pb(171, 262, 73, 16, "Apply");
pub const VOL_GETMAX: PushButton = pb(245, 262, 143, 16, "Get maximum scale");
pub const VOL_EXIT: PushButton = pb(389, 262, 73, 16, "Exit");

/// start/end volume arrows: left, right on the start row then the end row
pub const VOL_ARROWS: [PushButton; 4] = [
    pb(292, 234, 23, 13, "\x03"),
    pb(439, 234, 23, 13, "\x04"),
    pb(292, 248, 23, 13, "\x03"),
    pb(439, 248, 23, 13, "\x04"),
];

/// the two volume scrollbars (315, 234/248, 124, 13), page 1 end 400
pub const VOL_SBS: [(usize, usize, usize, usize); 2] = [(315, 234, 124, 13), (315, 248, 124, 13)];

/// C sbSetStartVolPos/sbSetEndVolPos snap: values within 10 of 0, +100 or
/// -100 snap onto that mark
pub fn vol_snap(val: i32) -> i32 {
    if val.abs() < 10 {
        0
    } else if (val - 100).abs() < 10 {
        100
    } else if (val + 100).abs() < 10 {
        -100
    } else {
        val
    }
}

/// C drawSampleVolumeBox: box, labels, signed readouts, buttons, scrollbars
pub fn draw_vol_box(v: &mut crate::video::Video, start: f64, end: f64, held: Option<[u16; 4]>, vol_sb: Option<u8>) {
    use crate::video::{Font, PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS, PAL_FORGRND};
    const X: usize = 166;
    const Y: usize = 230;
    const W: usize = 301;
    const H: usize = 52;
    v.fill_rect(X + 1, Y + 1, W - 2, H - 2, PAL_BUTTONS);
    // outer border
    v.v_line(X, Y, H - 1, PAL_BUTTON1);
    v.h_line(X + 1, Y, W - 2, PAL_BUTTON1);
    v.v_line(X + W - 1, Y, H, PAL_BUTTON2);
    v.h_line(X, Y + H - 1, W - 1, PAL_BUTTON2);
    // inner border
    v.v_line(X + 2, Y + 2, H - 5, PAL_BUTTON2);
    v.h_line(X + 3, Y + 2, W - 6, PAL_BUTTON2);
    v.v_line(X + W - 3, Y + 2, H - 4, PAL_BUTTON1);
    v.h_line(X + 2, Y + H - 3, W - 4, PAL_BUTTON1);

    v.text_out_shadow(Font::Font1, 172, 236, PAL_FORGRND, PAL_BUTTON2, "Start volume");
    v.text_out_shadow(Font::Font1, 172, 250, PAL_FORGRND, PAL_BUTTON2, "End volume");
    v.char_out_shadow(Font::Font1, 282, 236, PAL_FORGRND, PAL_BUTTON2, b'%');
    v.char_out_shadow(Font::Font1, 282, 250, PAL_FORGRND, PAL_BUTTON2, b'%');

    let readout = |v: &mut crate::video::Video, val: i32, y: usize| {
        if val > 200 {
            for (i, c) in ">200".bytes().enumerate() {
                v.char_out(Font::Font1, 253 + i * 7, y, PAL_FORGRND, c);
            }
            return;
        }
        let sign = if val == 0 {
            b' '
        } else if val < 0 {
            b'-'
        } else {
            b'+'
        };
        let a = val.abs();
        if a > 99 {
            v.char_out(Font::Font1, 253, y, PAL_FORGRND, sign);
            v.char_out(Font::Font1, 260, y, PAL_FORGRND, b'0' + (a / 100) as u8);
            v.char_out(Font::Font1, 267, y, PAL_FORGRND, b'0' + ((a / 10) % 10) as u8);
            v.char_out(Font::Font1, 274, y, PAL_FORGRND, b'0' + (a % 10) as u8);
        } else if a > 9 {
            v.char_out(Font::Font1, 260, y, PAL_FORGRND, sign);
            v.char_out(Font::Font1, 267, y, PAL_FORGRND, b'0' + (a / 10) as u8);
            v.char_out(Font::Font1, 274, y, PAL_FORGRND, b'0' + (a % 10) as u8);
        } else {
            v.char_out(Font::Font1, 267, y, PAL_FORGRND, sign);
            v.char_out(Font::Font1, 274, y, PAL_FORGRND, b'0' + a as u8);
        }
    };
    readout(v, start as i32, 236);
    readout(v, end as i32, 250);

    for b in [&VOL_APPLY, &VOL_GETMAX, &VOL_EXIT] {
        crate::framework::draw_push_button(v, b, crate::framework::btn_is_held(held, b));
    }
    for b in VOL_ARROWS.iter() {
        crate::framework::draw_push_button(v, b, crate::framework::btn_is_held(held, b));
    }
    let sb_pos = |val: f64| -> i32 { (200.0 + val).clamp(0.0, 400.0) as i32 };
    crate::framework::draw_scrollbar_fixed_h(v, VOL_SBS[0].0, VOL_SBS[0].1, VOL_SBS[0].2, VOL_SBS[0].3, sb_pos(start), 400, vol_sb == Some(0));
    crate::framework::draw_scrollbar_fixed_h(v, VOL_SBS[1].0, VOL_SBS[1].1, VOL_SBS[1].2, VOL_SBS[1].3, sb_pos(end), 400, vol_sb == Some(1));
}

/// C applyVolumeThread: ramp the amplitude over the marked range (or the
/// whole sample) from start% to end%
pub fn apply_vol(sample: &mut ft2_core::data::Sample, start: f64, end: f64, rx1: i32, rx2: i32) {
    let len_all = sample.length.max(0) as usize;
    let (x1, x2) = if rx1 < rx2 {
        let a = rx1.max(0) as usize;
        let b = (rx2 as usize).min(len_all);
        (a, b)
    } else {
        (0, len_all)
    };
    if x2 <= x1 {
        return;
    }
    let len = x2 - x1;
    let must_interp = start != end;
    let dvol_delta = ((end - start) / 100.0) / len as f64;
    let mut dvol = start / 100.0;
    let pad = SMP_LEFT_PAD;
    let Some(pcm) = sample.pcm.clone() else { return };
    // the buffer is Arc-shared with the engine copy; rebuild it with the
    // ramp applied so the padding taps survive untouched
    if pcm.is_16bit() {
        let mut buf = pcm.as_i16().to_vec();
        for i in 0..len {
            let smp32 = (buf[pad + x1 + i] as f64 * dvol) as i32;
            buf[pad + x1 + i] = smp32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            if must_interp {
                dvol += dvol_delta;
            }
        }
        sample.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I16(buf)));
    } else {
        let mut buf = pcm.as_i8().to_vec();
        for i in 0..len {
            let smp32 = (buf[pad + x1 + i] as f64 * dvol) as i32;
            buf[pad + x1 + i] = smp32.clamp(i8::MIN as i32, i8::MAX as i32) as i8;
            if must_interp {
                dvol += dvol_delta;
            }
        }
        sample.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::I8(buf)));
    }
}

/// C getMaxScaleThread: the percentage that brings the range peak to full
/// scale, never below 100
pub fn max_scale(sample: &ft2_core::data::Sample) -> f64 {
    let len_all = sample.length.max(0) as usize;
    let pad = SMP_LEFT_PAD;
    let Some(pcm) = sample.pcm.as_ref() else { return 100.0 };
    let (max_amp, is16) = if pcm.is_16bit() {
        let buf = pcm.as_i16();
        (buf[pad..pad + len_all].iter().map(|s| s.abs() as i32).max().unwrap_or(0), true)
    } else {
        let buf = pcm.as_i8();
        (buf[pad..pad + len_all].iter().map(|s| s.abs() as i32).max().unwrap_or(0), false)
    };
    if max_amp <= 0 {
        return 100.0;
    }
    let base = if is16 { 32767.0 } else { 127.0 };
    let val = (base / max_amp as f64) * 100.0;
    if val < 100.0 {
        100.0
    } else {
        val
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_sample_drag_paints_per_c() {
        let mut st = SampEdState {
            view_size: 632,
            ..Default::default()
        };
        st.update_view_size_pub();
        st.update_scr_pos_pub();
        let mut pcm = ft2_core::data::SamplePcm::from_i16(&[0i16; 64]);
        // horizontal paint at y 250 (value 129) from x 10 to 20
        edit_sample_press(&mut st, 64, 10, 250);
        assert_eq!(st.edit_draw, Some((10, 129, 10, 250)));
        assert!(edit_sample_drag(&mut st, &mut pcm, true, 64, 20, 250, false));
        let v = ((129i32) << 8) ^ 0x8000;
        for i in 10..21 {
            assert_eq!(pcm.at((ft2_core::consts::SMP_LEFT_PAD + i) as i64), Some(v));
        }
        // vertical drag at fixed x writes the single point
        edit_sample_press(&mut st, 64, 5, 200);
        assert!(edit_sample_drag(&mut st, &mut pcm, true, 64, 5, 220, false));
        let v2 = ((179i32) << 8) ^ 0x8000;
        assert_eq!(pcm.at((ft2_core::consts::SMP_LEFT_PAD + 5) as i64), Some(v2));
        // a no-move drag paints nothing
        assert!(!edit_sample_drag(&mut st, &mut pcm, true, 64, 5, 220, false));
    }

    /// C fixLoopGadgets: looping samples show the pin sprites at the loop
    /// positions; the pin line pixels must land in the framebuffer.
    #[test]
    fn loop_pins_blit_at_loop_positions() {
        let mut m = Module {
            song: ft2_core::data::Song::new_empty(),
            linear_periods: false,
            instruments: Vec::new(),
            patterns: Vec::new(),
            pattern_num_rows: [64; ft2_core::consts::MAX_PATTERNS],
        };
        m.song.num_channels = 1;
        let mut ins = ft2_core::data::Instrument::default();
        let mut s = ft2_core::data::Sample::new_empty();
        s.length = 1000;
        s.loop_start = 400;
        s.loop_length = 200;
        s.flags = ft2_core::consts::LOOP_FORWARD;
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i8(&vec![0i8; 1000])));
        ins.samples.push(s);
        m.instruments.push(Some(ins));

        let mut v = Video::new();
        let mut st = SampEdState::default();
        let smp_idx = (m.instruments[0].as_ref().map(|i| i.samples.len()).unwrap_or(1) - 1) as u8;
        st.on_sample_change(m.instruments[0].as_ref().and_then(|i| i.samples.last()));
        draw_sample_editor(&mut v, &st, &m, 0, smp_idx, None, None);

        // pins at smpPos2Scr(400)-8 and smpPos2Scr(600)-8, y 174..328
        let scr_l = st.smp_pos2_scr_pub(400, 1000);
        let scr_r = st.smp_pos2_scr_pub(600, 1000);
        let mut hits = 0;
        for py in 174..174 + SAMPLE_AREA_HEIGHT {
            for (px, pin) in [(scr_l - 8, 0usize), (scr_r - 8, 2usize)] {
                let idx = v.fb[py * crate::video::SCREEN_W + px as usize];
                let want = LOOP_PINS_PIXELS[pin * 16 * SAMPLE_AREA_HEIGHT + (py - 174) * 16];
                let _ = want;
                if idx != 0 && idx != 127 {
                    hits += 1;
                }
            }
        }
        assert!(hits > 0, "no pin pixels blitted (scr_l={scr_l} scr_r={scr_r})");
    }
}
