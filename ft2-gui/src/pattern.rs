//! Port of ft2-clone's pattern-editor region: channel scopes (y 92..173) and
//! the pattern borders / row numbers / channel numbering (y 174..399).
//!
//! Coordinates transcribed from src/ft2_pattern_draw.c (drawPatternBorders,
//! drawPatternEditor), src/scopes/ft2_scopes.c (drawScopes) and the coord
//! tables in src/ft2_tables.c. Cell content (notes/effects text) is a later
//! increment; this module draws the static region structure.

use crate::framework::draw_framework;
use crate::gfxdata::*;
use crate::video::{
    Font, Video, PAL_BCKGRND, PAL_BLCKTXT, PAL_DESKTOP, PAL_DSKTOP1, PAL_DSKTOP2, PAL_FORGRND,
    PAL_MOUSEPT, PAL_PATTEXT, SCREEN_W,
};

pub const SCOPE_HEIGHT: usize = 36;

// Scope box widths per channel count (scopeLenTab rows 2..14 ch).
const SCOPE_LENS: [[u16; 16]; 7] = [
    [285, 285, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [141, 141, 141, 141, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [93, 93, 93, 93, 93, 93, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [69, 69, 69, 69, 69, 69, 69, 69, 0, 0, 0, 0, 0, 0, 0, 0],
    [55, 55, 55, 54, 54, 55, 55, 55, 54, 54, 0, 0, 0, 0, 0, 0],
    [45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 0, 0, 0, 0],
    [39, 38, 38, 38, 38, 38, 38, 39, 38, 38, 38, 38, 38, 38, 0, 0],
];

// Channel column widths (chanWidths), indexed by (chans >> 1) - 1.
const CHAN_WIDTHS: [u16; 6] = [141, 141, 93, 69, 45, 45];

/// Non-extended pattern editor coordinates (pattCoordTable[0][0][0] /
/// pattCoord2Table[0][0][0]).
const LOWER_ROWS_Y: usize = 292;
const UPPER_ROWS_TEXT_Y: usize = 177;
const MID_ROW_TEXT_Y: usize = 283;
const LOWER_ROWS_TEXT_Y: usize = 293;
const NUM_UPPER_ROWS: usize = 13;
const NUM_LOWER_ROWS: usize = 13;
// framework boxes (pattCoord2Table[0][0][0])
const UPPER_FRM_Y: usize = 175;
const LOWER_FRM_Y: usize = 291;
const UPPER_FRM_H: usize = 107;
const LOWER_FRM_H: usize = 107;

/// hex2Dec table from src/ft2_tables.c: decimal value of hex digit pair.
fn hex2dec(row: u8) -> u8 {
    (row >> 4) * 10 + (row & 15)
}

/// C `charOutOutlined`: black outline in 4 directions + colored glyph.
fn char_out_outlined(v: &mut Video, x: usize, y: usize, color: u8, chr: u8) {
    v.char_out(Font::Font1, x.saturating_sub(1), y, PAL_BCKGRND, chr);
    v.char_out(Font::Font1, x + 1, y, PAL_BCKGRND, chr);
    v.char_out(Font::Font1, x, y.saturating_sub(1), PAL_BCKGRND, chr);
    v.char_out(Font::Font1, x, y + 1, PAL_BCKGRND, chr);
    v.char_out(Font::Font1, x, y, color, chr);
}

/// C `drawScopeNumber` (outline=false path).
fn draw_scope_number(v: &mut Video, x: usize, y: usize, ch: u8) {
    let x = x + 1;
    let y = y + 1;
    let ch = ch + 1;
    if ch < 10 {
        v.char_out(Font::Font1, x, y, PAL_MOUSEPT, b'0' + ch);
    } else {
        v.char_out(Font::Font1, x, y, PAL_MOUSEPT, b'0' + ch / 10);
        v.char_out(Font::Font1, x + (FONT1_W / 128 + 1), y, PAL_MOUSEPT, b'0' + ch % 10);
    }
}

/// C `drawRowNums`: two-digit row number at x=8 and x=608 (font4).
fn draw_row_nums(v: &mut Video, y: usize, row: u8, selected: bool) {
    let pix = if selected {
        PAL_FORGRND
    } else if row & 3 == 0 {
        // config.ptnLineLight: every 4th row dimmer
        PAL_BLCKTXT
    } else {
        PAL_PATTEXT
    };
    let dec = hex2dec(row);
    for (x_pos, digit) in [(8usize, dec >> 4), (8 + 8, dec & 15)] {
        let base = digit as usize * 8;
        for ry in 0..8 {
            for rx in 0..8 {
                if FONT4_PIXELS[base + rx + ry * FONT4_W] != 0 {
                    v.px(x_pos + rx, y + ry, pix);
                    v.px(608 + rx, y + ry, pix);
                }
            }
        }
    }
}

/// C `drawChannelNumbering` at upperRowsY+2.
fn draw_channel_numbering(v: &mut Video, y: usize, chans: usize, x_start: usize, step: usize) {
    let mut x = x_start;
    for ch in 1..=chans {
        if ch < 10 {
            char_out_outlined(v, x, y, PAL_MOUSEPT, b'0' + ch as u8);
        } else {
            char_out_outlined(v, x, y, PAL_MOUSEPT, b'0' + (ch / 10) as u8);
            char_out_outlined(v, x + (FONT1_W / 128 + 1), y, PAL_MOUSEPT, b'0' + (ch % 10) as u8);
        }
        x += step;
    }
}

pub struct PatternState {
    pub num_channels: usize,
    pub curr_row: u16,
}

/// Scopes region + pattern border structure (cell text drawn later).
pub fn draw_pattern_region(v: &mut Video, s: &PatternState) {
    // ---- scopes (drawScopes / drawScopeFramework) ----
    draw_framework(v, 0, 92, 291, 81, true);
    let chans = s.num_channels.clamp(2, 16);
    let chans_per_row = chans / 2;
    let lens = &SCOPE_LENS[chans_per_row - 1];
    for row in 0..2 {
        // C resets the x offset at each row wrap
        let mut xoffs = 3usize;
        let (yoff, liney, fy) = if row == 0 { (95, 112, 94) } else { (134, 151, 133) };
        for i in row * chans_per_row..(row + 1) * chans_per_row {
            let len = lens[i] as usize;
            // per-scope sunken framework (ft2_scopes.c:159)
            draw_framework(v, (xoffs - 1) as u16, fy as u16, (len + 2) as u16, 38, false);
            // stopped playback: inactive scope = black box + flat PATTEXT line
            v.fill_rect(xoffs, yoff, len, SCOPE_HEIGHT, PAL_BCKGRND);
            v.h_line(xoffs, liney, len, PAL_PATTEXT);
            draw_scope_number(v, xoffs, yoff, i as u8);
            // rec. symbol (config.multiRecChn defaults to all-on); C blit()
            // skips PAL_TRANSPR pixels
            for ry in 0..SCOPE_REC_H {
                for rx in 0..SCOPE_REC_W {
                    let idx = SCOPE_REC_PIXELS[ry * SCOPE_REC_W + rx];
                    if idx != 127 {
                        v.px(xoffs + 1 + rx, yoff + 31 + ry, idx);
                    }
                }
            }
            xoffs += len + 3;
        }
    }

    // ---- pattern borders (drawPatternBorders, non-extended, framework on) ----
    v.v_line(0, 174, 225, PAL_DSKTOP1);
    v.v_line(631, 173, 226, PAL_DSKTOP2);
    v.v_line(1, 174, 225, PAL_DESKTOP);
    v.v_line(630, 174, 225, PAL_DESKTOP);
    v.h_line(0, 173, 631, PAL_DSKTOP1);
    v.h_line(1, 174, 630, PAL_DESKTOP);
    v.h_line(1, 398, 630, PAL_DESKTOP);
    v.h_line(0, 399, 632, PAL_DSKTOP2);

    // current-row band
    v.fill_rect(2, LOWER_ROWS_Y - 9, 628, 9, PAL_DESKTOP);

    // row number boxes (top-left, top-right, bottom-left, bottom-right)
    draw_framework(v, 2, UPPER_FRM_Y as u16, 25, UPPER_FRM_H as u16, false);
    draw_framework(v, 604, UPPER_FRM_Y as u16, 26, UPPER_FRM_H as u16, false);
    draw_framework(v, 2, LOWER_FRM_Y as u16, 25, LOWER_FRM_H as u16, false);
    draw_framework(v, 604, LOWER_FRM_Y as u16, 26, LOWER_FRM_H as u16, false);

    // channel columns
    let chans_vis = chans;
    let chan_width = (CHAN_WIDTHS[(chans_vis >> 1) - 1] as usize) + 2;
    let mut xoffs = 28usize;
    for _ in 0..chans_vis {
        v.v_line(xoffs - 1, UPPER_FRM_Y, UPPER_FRM_H, PAL_DESKTOP);
        v.v_line(xoffs - 1, LOWER_FRM_Y, LOWER_FRM_H + 1, PAL_DESKTOP);
        draw_framework(v, xoffs as u16, UPPER_FRM_Y as u16, chan_width as u16, UPPER_FRM_H as u16, false);
        draw_framework(v, xoffs as u16, LOWER_FRM_Y as u16, chan_width as u16, LOWER_FRM_H as u16, false);
        xoffs += chan_width + 1;
    }

    // channel numbering (drawn last in C)
    draw_channel_numbering(v, UPPER_FRM_Y + 2, chans_vis, 30, chan_width + 1);

    // row numbers: upper block rows curr-13..curr-1, middle curr, lower curr+1..curr+13
    let curr = s.curr_row as i32;
    for i in 0..NUM_UPPER_ROWS {
        let row = curr - (NUM_UPPER_ROWS as i32) + i as i32;
        if row >= 0 {
            draw_row_nums(v, UPPER_ROWS_TEXT_Y + i * 8, row as u8, row == curr);
        }
    }
    if curr >= 0 {
        draw_row_nums(v, MID_ROW_TEXT_Y, curr as u8, true);
    }
    for i in 0..NUM_LOWER_ROWS {
        let row = curr + 1 + i as i32;
        if row >= 0 {
            draw_row_nums(v, LOWER_ROWS_TEXT_Y + i * 8, row as u8, false);
        }
    }
    let _ = SCREEN_W;
}