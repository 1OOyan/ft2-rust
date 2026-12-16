//! Port of ft2-clone's pattern-editor region: channel scopes (y 92..173) and
//! the pattern borders / row numbers / channel numbering / cell content
//! (y 174..399).
//!
//! Coordinates transcribed from src/ft2_pattern_draw.c (drawPatternBorders,
//! drawPatternEditor, show* cell routines), src/scopes/ft2_scopes.c
//! (drawScopes) and the coord tables in src/ft2_tables.c. Config defaults
//! confirmed by instrumenting the C app: ptnHex=1, ptnAlternativeLayout=1,
//! ptnShowVolColumn=1, ptnInstrZero=0, ptnFont=0, ptnLineLight=1 (step 4),
//! ptnChnNumbers=1, ptnFrmWrk=1.

use crate::framework::draw_framework;
use crate::gfxdata::*;
use crate::video::{
    Font, Video, PAL_BCKGRND, PAL_BLCKTXT, PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS, PAL_DESKTOP, PAL_DSKTOP1, PAL_DSKTOP2, PAL_FORGRND, PAL_MOUSEPT, PAL_PATTEXT,
    SCREEN_W,
};

pub const SCOPE_HEIGHT: usize = 36;

// Scope box widths per channel count (ft2-clone scopeLenTab[16][32], rows = chansPerRow-1).
pub const SCOPE_LENS: [[u16; 32]; 16] = [
    [285, 285, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [141, 141, 141, 141, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [93, 93, 93, 93, 93, 93, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [69, 69, 69, 69, 69, 69, 69, 69, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [
        55, 55, 55, 54, 54, 55, 55, 55, 54, 54, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        39, 38, 38, 38, 38, 38, 38, 39, 38, 38, 38, 38, 38, 38, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        33, 33, 33, 33, 33, 33, 33, 33, 33, 33, 33, 33, 33, 33, 33, 33, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 29, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        26, 26, 26, 26, 26, 26, 26, 26, 25, 25, 26, 26, 26, 26, 26, 26, 26, 26, 25, 25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        24, 24, 23, 23, 23, 23, 23, 23, 23, 23, 23, 24, 24, 23, 23, 23, 23, 23, 23, 23, 23, 23, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        20, 20, 19, 19, 19, 19, 19, 19, 19, 19, 19, 19, 19, 20, 20, 19, 19, 19, 19, 19, 19, 19, 19, 19, 19, 19, 0, 0, 0, 0, 0, 0,
    ],
    [
        18, 18, 18, 18, 18, 18, 18, 18, 17, 17, 17, 17, 17, 17, 18, 18, 18, 18, 18, 18, 18, 18, 17, 17, 17, 17, 17, 17, 0, 0, 0, 0,
    ],
    [
        17, 17, 17, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 17, 17, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 0, 0,
    ],
    [
        15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15,
    ],
];

// Channel column widths (chanWidths), indexed by (chans >> 1) - 1.
const CHAN_WIDTHS: [u16; 6] = [141, 141, 93, 69, 45, 45];

// vol2charTab1 (font4 glyph indices, <=6 channel layouts)
const VOL2CHAR_TAB1: [u8; 16] = [39, 0, 1, 2, 3, 4, 36, 52, 53, 54, 28, 31, 25, 58, 59, 22];
// vol2charTab2 (tiny-font glyph indices for the volume column)
const VOL2CHAR_TAB2: [u8; 16] = [42, 0, 1, 2, 3, 4, 36, 37, 38, 39, 28, 31, 25, 40, 41, 22];
// C font4 sheet frame stride: 8 frames of 624x8 (ptnFont picks 0..3,
// the font5 no-vol-column glyphs live in frames 4..7)
const FONT4_FRAME: usize = 624 * 8;
// flatNote1Char_med / flatNote2Char_med (font4 pixel offsets)
const FLAT1_MED: [u16; 12] = [96, 104, 104, 112, 112, 120, 128, 128, 80, 80, 88, 88];
const FLAT2_MED: [u16; 12] = [288, 304, 288, 304, 288, 288, 304, 288, 304, 288, 304, 288];
// sharpNote1Char_med / sharpNote2Char_med (font4 pixel offsets)
const SHARP1_MED: [u16; 12] = [96, 96, 104, 104, 112, 120, 120, 128, 128, 80, 80, 88];
const SHARP2_MED: [u16; 12] = [288, 296, 288, 296, 288, 288, 296, 288, 296, 288, 296, 288];
const NOTE_TAB1: [u8; 96] = {
    let mut t = [0u8; 96];
    let mut i = 0;
    while i < 96 {
        t[i] = (i % 12) as u8;
        i += 1;
    }
    t
};
const NOTE_TAB2: [u8; 96] = {
    let mut t = [0u8; 96];
    let mut i = 0;
    while i < 96 {
        t[i] = (i / 12) as u8;
        i += 1;
    }
    t
};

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
    if std::env::var_os("FT2_GUITRACE").is_some() {
        eprintln!("GUITRACE draw_scope_number x={x} y={y}");
    }
    let x = x + 1;
    let y = y + 1;
    let ch = ch + 1;
    if ch < 10 {
        v.char_out(Font::Font1, x, y, PAL_MOUSEPT, b'0' + ch);
    } else {
        v.char_out(Font::Font1, x, y, PAL_MOUSEPT, b'0' + ch / 10);
        v.char_out(Font::Font1, x + 7, y, PAL_MOUSEPT, b'0' + ch % 10);
    }
}

/// Rec-symbol glyph (bmp.scopeRec, 13x4), transcribed from the reference
/// capture at (4,126) for channels with config.multiRecChn set.
const SCROLL_REC_BYTES: [&str; 4] = ["1100111001100", "1110110010000", "1010100010000", "1010111001101"];

/// Channel-scroll arrow button pixel blocks (44x26), transcribed from the C
/// reference capture at (6,770); 'K' black frame/arrow, 'g' button face,
/// 'l' top/left highlight, 'd' bottom shadow.
const SCROLL_ARROW_BTN: [&str; 13] = [
    "KKKKKKKKKKKKKKKKKKKKKKKKKKK",
    "KlllllllllllllllllllllldK",
    "KlgggggggggggggggggggggdK",
    "KlggggggggggKggggggggggdK",
    "KlgggggggggKKggggggggggdK",
    "KlggggggggKKKKKKgggggggdK",
    "KlgggggggKKKKKKKgggggggdK",
    "KlggggggggKKKKKKgggggggdK",
    "KlgggggggggKKggggggggggdK",
    "KlggggggggggKggggggggggdK",
    "KlgggggggggggggggggggggdK",
    "KdddddddddddddddddddddddK",
    "KKKKKKKKKKKKKKKKKKKKKKKKKKK",
];

/// Right-hand scroll arrow button block (25x13 half-scale), transcribed
/// separately: the right button is wider than the left and keeps its
/// highlight on the left edge; only the arrow glyph points the other way.
const SCROLL_ARROW_BTN_R: [&str; 13] = [
    "KKKKKKKKKKKKKKKKKKKKKKKKK",
    "KlllllllllllllllllllllldK",
    "KlgggggggggggggggggggggdK",
    "KlggggggggggKggggggggggdK",
    "KlggggggggggKKgggggggggdK",
    "KlgggggggKKKKKKggggggggdK",
    "KlgggggggKKKKKKKgggggggdK",
    "KlgggggggKKKKKKggggggggdK",
    "KlggggggggggKKgggggggggdK",
    "KlggggggggggKggggggggggdK",
    "KlgggggggggggggggggggggdK",
    "KdddddddddddddddddddddddK",
    "KKKKKKKKKKKKKKKKKKKKKKKKK",
];

fn blit_scroll_arrow_btn_r(v: &mut Video, x0: usize, y0: usize) {
    for (ry, row) in SCROLL_ARROW_BTN_R.iter().enumerate() {
        for (rx, ch) in row.chars().enumerate() {
            let idx = match ch {
                'K' => PAL_BCKGRND,
                'g' => PAL_BUTTONS,
                'l' => PAL_BUTTON1,
                'd' => PAL_BUTTON2,
                _ => continue,
            };
            v.px(x0 + rx, y0 + ry, idx);
        }
    }
}

fn blit_scroll_arrow_btn(v: &mut Video, x0: usize, y0: usize, mirror: bool) {
    for (ry, row) in SCROLL_ARROW_BTN.iter().enumerate() {
        for (rx, ch) in row.chars().enumerate() {
            let col = if mirror { 43 - rx } else { rx };
            let idx = match ch {
                'K' => PAL_BCKGRND,
                'g' => PAL_BUTTONS,
                'l' => PAL_BUTTON1,
                'd' => PAL_BUTTON2,
                _ => continue,
            };
            v.px(x0 + col, y0 + ry, idx);
        }
    }
}

/// C `drawRowNums`: two-digit row number at x=8 and x=608 (font4).
/// config.ptnHex=1: raw hex digits.
fn draw_row_nums(v: &mut Video, y: usize, row: u8, selected: bool, line_colors: bool, hex: bool) {
    if std::env::var_os("FT2_GUITRACE").is_some() {
        eprintln!("GUITRACE draw_row_nums y={y} row={row}");
    }
    let pix = if selected {
        PAL_FORGRND
    } else if row & 3 == 0 && line_colors {
        // config.ptnLineLight: every 4th row dimmer
        PAL_BLCKTXT
    } else {
        PAL_PATTEXT
    };
    // C drawPatternRowNumber: if (!config.ptnHex) row = hex2Dec[row];
    let row = if hex { row } else { HEX2DEC[row as usize] };
    for copy_x in [8usize, 608] {
        for (dx, digit) in [(0usize, row >> 4), (8, row & 15)] {
            let base = digit as usize * 8;
            for ry in 0..8 {
                for rx in 0..8 {
                    if FONT4_PIXELS[base + rx + ry * FONT4_W] != 0 {
                        v.px(copy_x + dx + rx, y + ry, pix);
                    }
                }
            }
        }
    }
}

/// C `drawChannelNumbering`.
fn draw_channel_numbering(v: &mut Video, y: usize, chans: usize, x_start: usize, step: usize, offset: usize) {
    if std::env::var_os("FT2_GUITRACE").is_some() && (160..=170).contains(&y) {
        eprintln!("GUITRACE draw_channel_numbering y={y}");
    }
    let mut x = x_start;
    for ch in offset + 1..=offset + chans {
        if ch < 10 {
            char_out_outlined(v, x, y, PAL_MOUSEPT, b'0' + ch as u8);
        } else {
            char_out_outlined(v, x, y, PAL_MOUSEPT, b'0' + (ch / 10) as u8);
            char_out_outlined(v, x + (FONT1_W / 128 + 1), y, PAL_MOUSEPT, b'0' + (ch % 10) as u8);
        }
        x += step;
    }
}

/// C `pattCharOut` FONT_TYPE3: tiny-font glyph (4x7, cell = chr*4).
fn patt_char_out3(v: &mut Video, x: usize, y: usize, chr: u8, color: u8) {
    let cw = FONT3_W / 43;
    let base = chr as usize * cw;
    for row in 0..FONT3_H {
        for col in 0..cw {
            if FONT3_PIXELS[base + col + row * FONT3_W] != 0 {
                v.px(x + col, y + row, color);
            }
        }
    }
}

/// Blit a font4 glyph region (w pixels wide, 8 tall) at pixel offset `cell`.
fn font4_glyph(v: &mut Video, x: usize, y: usize, cell: usize, w: usize, color: u8) {
    for row in 0..8 {
        for col in 0..w {
            if FONT4_PIXELS[cell + col + row * FONT4_W] != 0 {
                v.px(x + col, y + row, color);
            }
        }
    }
}

/// One pattern cell: note name / key-off / empty dots, instrument, volume,
/// effect (C showNoteNum + showInstrNum + showVolEfx + showEfx, >6ch layout,
/// ptnAlternativeLayout=1 zero markers).
/// One pattern cell: note name / key-off / empty, instrument, volume column
/// and effect, with C's per-tier offsets, alt-layout markers and the
/// no-volume-column font/layout variants (ft2_pattern_draw.c)
#[allow(clippy::too_many_arguments)]
fn draw_cell(v: &mut Video, x: usize, y: usize, c: &ft2_core::data::PatternNote, ctx: &CellCtx) {
    let CellCtx { show_vol, .. } = *ctx;
    cell_note(v, x, y, c, ctx);
    cell_instr(v, x, y, c, ctx);
    if show_vol {
        cell_vol(v, x, y, c, ctx);
    }
    cell_efx(v, x, y, c, ctx);
}

/// note column (C showNoteNum)
fn cell_note(v: &mut Video, x: usize, y: usize, c: &ft2_core::data::PatternNote, ctx: &CellCtx) {
    let CellCtx { color, alt, acc, font, .. } = *ctx;
    let fb = (font as usize) * FONT4_FRAME;
    let nx = x + 3;
    if c.note == 0 || c.note > 97 {
        if alt {
            // C drawEmptyNoteMedium: three pixels at +3/+11/+19, y+3
            v.px(nx + 3, y + 3, color);
            v.px(nx + 11, y + 3, color);
            v.px(nx + 19, y + 3, color);
        } else {
            // C drawEmptyNoteMedium non-alt: font4 cell 43, 24 wide
            font4_glyph(v, nx, y, fb + 43 * 8, 24, color);
        }
    } else if c.note == 97 {
        // key off: font4 cell 40, 24x8
        font4_glyph(v, nx, y, fb + 40 * 8, 24, color);
    } else {
        let n = (c.note - 1) as usize;
        let (t1, t2) = if acc { (FLAT1_MED, FLAT2_MED) } else { (SHARP1_MED, SHARP2_MED) };
        let c1 = t1[NOTE_TAB1[n] as usize] as usize;
        let c2 = t2[NOTE_TAB1[n] as usize] as usize;
        let c3 = (NOTE_TAB2[n] as usize) * 8;
        font4_glyph(v, nx, y, fb + c1, 8, color);
        font4_glyph(v, nx + 8, y, fb + c2, 8, color);
        font4_glyph(v, nx + 16, y, fb + c3, 8, color);
    }
}

/// instrument (C showInstrNum / showInstrNumNoVolColumn)
fn cell_instr(v: &mut Video, x: usize, y: usize, c: &ft2_core::data::PatternNote, ctx: &CellCtx) {
    let CellCtx {
        color,
        alt,
        zeroes,
        show_vol,
        chans,
        font,
        ..
    } = *ctx;
    let fb = (font as usize) * FONT4_FRAME;
    let fb5 = (4 + font as usize) * FONT4_FRAME;
    let (ifont4, ioff, isx, isd, ipitch) = cell_instr_tier(x, chans, show_vol);
    let iwide = if !show_vol && chans <= 4 { 16 } else { 8 };
    if alt && c.instr == 0 {
        v.px(ioff + isx, y + 3, color);
        v.px(ioff + isx + isd, y + 3, color);
    } else if alt || zeroes {
        if ifont4 {
            if iwide == 16 {
                font4_glyph(v, ioff, y, fb5 + (c.instr >> 4) as usize * 16, 16, color);
                font4_glyph(v, ioff + 16, y, fb5 + (c.instr & 15) as usize * 16, 16, color);
            } else {
                font4_glyph(v, ioff, y, fb + (c.instr >> 4) as usize * 8, 8, color);
                font4_glyph(v, ioff + 8, y, fb + (c.instr & 15) as usize * 8, 8, color);
            }
        } else {
            patt_char_out3(v, ioff, y, c.instr >> 4, color);
            patt_char_out3(v, ioff + 4, y, c.instr & 15, color);
        }
    } else {
        let chr1 = c.instr >> 4;
        let chr2 = c.instr & 15;
        if chr1 > 0 {
            if ifont4 {
                font4_glyph(v, ioff, y, fb + chr1 as usize * 8, 8, color);
            } else {
                patt_char_out3(v, ioff, y, chr1, color);
            }
        }
        if chr1 > 0 || chr2 > 0 {
            if ifont4 {
                font4_glyph(v, ioff + ipitch, y, fb + chr2 as usize * 8, 8, color);
            } else {
                patt_char_out3(v, ioff + ipitch, y, chr2, color);
            }
        }
    }
}

/// C showInstrNum per-tier instrument offsets (font4 vs font3, 8/16 wide).
fn cell_instr_tier(x: usize, chans: usize, show_vol: bool) -> (bool, usize, usize, usize, usize) {
    if show_vol {
        if chans <= 4 {
            (true, x + 67, 4usize, 8usize, 8usize)
        } else if chans <= 6 {
            (true, x + 27, 4, 8, 8)
        } else {
            (false, x + 31, 1, 4, 4)
        }
    } else if chans <= 4 {
        // FONT5 16-wide cells at +59
        (true, x + 59, 7, 16, 16)
    } else if chans <= 6 {
        (true, x + 51, 4, 8, 8)
    } else if chans <= 8 {
        (true, x + 27, 4, 8, 8)
    } else {
        (false, x + 23, 1, 4, 4)
    }
}

/// volume column (C showVolEfx)
fn cell_vol(v: &mut Video, x: usize, y: usize, c: &ft2_core::data::PatternNote, ctx: &CellCtx) {
    let CellCtx { color, alt, chans, font, .. } = *ctx;
    let fb = (font as usize) * FONT4_FRAME;
    let (vfont4, voff, vzchar, vsx, vsd) = if chans <= 4 {
        (true, x + 91, 39u8, 4u8, 8u8)
    } else if chans <= 6 {
        (true, x + 51, 39, 4, 8)
    } else {
        (false, x + 43, 42, 1, 4)
    };
    if alt && c.vol == 0 {
        v.px(voff + vsx as usize, y + 3, color);
        v.px(voff + vsx as usize + vsd as usize, y + 3, color);
    } else {
        let tab = if vfont4 { VOL2CHAR_TAB1 } else { VOL2CHAR_TAB2 };
        let v1 = tab[(c.vol >> 4) as usize];
        let v2 = if c.vol < 0x10 { vzchar } else { c.vol & 15 };
        if vfont4 {
            font4_glyph(v, voff, y, fb + v1 as usize * 8, 8, color);
            font4_glyph(v, voff + 8, y, fb + v2 as usize * 8, 8, color);
        } else {
            patt_char_out3(v, voff, y, v1, color);
            patt_char_out3(v, voff + 4, y, v2, color);
        }
    }
}

/// effect + data (C showEfx / showEfxNoVolColumn)
fn cell_efx(v: &mut Video, x: usize, y: usize, c: &ft2_core::data::PatternNote, ctx: &CellCtx) {
    let CellCtx {
        color,
        alt,
        show_vol,
        chans,
        font,
        ..
    } = *ctx;
    let fb = (font as usize) * FONT4_FRAME;
    let fb5 = (4 + font as usize) * FONT4_FRAME;
    let (efont4, eoff, epitch, esx, esd) = if show_vol {
        if chans <= 4 {
            (true, x + 115, 8usize, 4usize, 8usize)
        } else if chans <= 6 {
            (true, x + 67, 8, 4, 8)
        } else {
            (false, x + 55, 4, 1, 4)
        }
    } else if chans <= 4 {
        (true, x + 91, 16, 7, 16)
    } else if chans <= 6 {
        (true, x + 67, 8, 4, 8)
    } else if chans <= 8 {
        (true, x + 43, 8, 4, 8)
    } else {
        (false, x + 31, 4, 1, 4)
    };
    let ewide = if !show_vol && chans <= 4 { 16 } else { 8 };
    if alt && c.efx == 0 && c.efx_data == 0 {
        v.px(eoff + esx, y + 3, color);
        v.px(eoff + esx + esd, y + 3, color);
        v.px(eoff + esx + esd * 2, y + 3, color);
    } else {
        if efont4 {
            if ewide == 16 {
                font4_glyph(v, eoff, y, fb5 + c.efx as usize * 16, 16, color);
                font4_glyph(v, eoff + 16, y, fb5 + (c.efx_data >> 4) as usize * 16, 16, color);
                font4_glyph(v, eoff + 32, y, fb5 + (c.efx_data & 15) as usize * 16, 16, color);
            } else {
                font4_glyph(v, eoff, y, fb + c.efx as usize * 8, 8, color);
                font4_glyph(v, eoff + epitch, y, fb + (c.efx_data >> 4) as usize * 8, 8, color);
                font4_glyph(v, eoff + epitch * 2, y, fb + (c.efx_data & 15) as usize * 8, 8, color);
            }
        } else {
            patt_char_out3(v, eoff, y, c.efx, color);
            patt_char_out3(v, eoff + epitch, y, c.efx_data >> 4, color);
            patt_char_out3(v, eoff + epitch * 2, y, c.efx_data & 15, color);
        }
    }
}

pub struct PatternState<'a> {
    pub num_channels: usize,
    pub curr_row: u16,
    /// Pattern row-major cells (MAX_CHANNELS wide) for the edited pattern.
    pub notes: &'a [ft2_core::data::PatternNote],
    pub num_rows: usize,
    /// editor.channelMuted: muted channels show the cross instead of a scope.
    pub muted: &'a [bool],
    /// config.multiRecChn: armed channels show the rec symbol in the scope.
    pub rec: &'a [bool],
    /// editor cursor channel (arrow left/right, click): drives the cursor
    /// block column (C writeCursor takes xPos from cursor.ch).
    pub cursor_ch: usize,
    /// ui.channelOffset: first visible channel column (channel scrollbar).
    pub chan_offset: usize,
    /// config.ptnStretch: 11-px rows with C's stretch coord row
    pub stretch: bool,
    /// ui.extendedPatternEditor: C's extended editor coord table + chrome
    pub extended: bool,
    /// config.ptnInstrZero: leading-zero instrument digits
    pub show_zeroes: bool,
    pub alt_layout: bool,
    pub acc: bool,
    pub show_vol: bool,
    pub font: u8,
    /// config.ptnLineLight: every 4th row number dimmer
    pub line_colors: bool,
    /// config.ptnChnNumbers: channel numbering row
    pub chan_nums: bool,
    /// C config.ptnHex: hex row numbers (false = decimal via hex2Dec)
    pub hex: bool,
    /// config.ptnFrmWrk: the pattern framework border lines
    pub framework: bool,
    /// C specialFlags LINED_SCOPES: the lined scope draw routines
    pub lined: bool,
    /// config.interpolation: scope sample interpolation mode
    pub interp: u8,
    /// config.maxChansShown: visible channel columns (4/6/8/12)
    pub max_chans: u8,
    /// C ui.maxVisibleChannels' scroll gate is maxVisibleChans2[ptnMaxChannels]
    /// = {4,6,8,12}, not the 2+(idx+1)*2 width count; a song of 11-12 channels
    /// shows no channel scrollbar at the 12 setting in C
    pub max_chans_gate: u8,
    /// ui.helpScreenShown: C handleRedrawing (ft2_video.c:1018) skips
    /// drawScopes while the help panel is up, so the scope band stays clear
    pub help: bool,
    /// pattMark (markX1, markX2, markY1, markY2); markY1 == markY2 = no mark
    pub mark: [i32; 4],
    /// rect of the mouse-held button (transpose screen buttons)
    pub held_btn: Option<[u16; 4]>,
    /// C cursor.object (0=note .. 7=efx data): the writeCursor box follows it
    pub cursor_slot: usize,
    /// Shared scope state (None in dump mode): active scopes plot their raw
    /// PCM window instead of the flat line.
    pub scopes: Option<&'a mut ft2_core::scope::Scopes>,
    /// C ui.transposeShown: the transpose screen replaces the scope region.
    pub transpose: bool,
    /// C ui.advEditShown: advanced edit chrome replaces the scope region
    pub adv_edit: bool,
    /// C ui.instEditorExtShown: instrument editor extension chrome
    pub inst_ext: bool,
    /// current instrument's MIDI state for the extension chrome
    pub ie_midi_on: bool,
    pub ie_mute: bool,
    pub ie_ch: u32,
    pub ie_prg: u32,
    pub ie_bend: u32,
    /// C scrollBar->state mirror: the extension midi bar id being pressed
    pub ie_sb: Option<usize>,
    /// C ui.sampleEditorExtShown chrome
    pub se_ext: bool,
    /// C ui.scopesShown: gates the 16-scope grid only. The top-left resident
    /// screens (transpose/adv/IE-ext/SE-ext) draw regardless of it (the
    /// ft2_gui.c:1074 top-left chain runs before the scopesShown gate).
    pub scopes_shown: bool,
    /// C updateAdvEdit: hexOutBg of srcInstr/curInstr at (92,113)/(92,126)
    pub adv_src_instr: u8,
    pub adv_cur_instr: u8,
    /// C adv edit masking checkbox states
    pub adv_mask_enable: bool,
    pub adv_copy_mask: [bool; 5],
    pub adv_paste_mask: [bool; 5],
    pub adv_transp_mask: [bool; 5],
    /// C ui.aboutScreenShown: the about screen replaces the top region
    /// (scopes included), drawn by main.
    pub about: bool,
}

/// C textOutShadow with font1 (charOutShadow).
fn shadow_text(v: &mut Video, x: usize, y: usize, text: &str) {
    let mut cx = x;
    for chr in text.bytes() {
        v.char_out_shadow(Font::Font1, cx, y, PAL_FORGRND, PAL_DSKTOP2, chr);
        cx += crate::gfxdata::FONT1_WIDTHS[(chr & 0x7F) as usize] as usize;
    }
}

/// The step the draw loop uses for a given shown-window size: the mark
/// hit-test must match the painted columns, not a min-8 fallback.
pub fn pattern_step_shown(shown: usize) -> usize {
    let chan_width = (CHAN_WIDTHS[(shown >> 1) - 1] as usize) + 2;
    chan_width + 1
}

/// C markCoord_t (ft2_tables.c:655): the block-mark band geometry
pub struct MarkCoord {
    pub upper_rows_y: i32,
    pub mid_row_y: i32,
    pub lower_rows_y: i32,
}
/// markCoordTable[stretch][chanScroll][ext]
pub const MARK_COORD: [[[MarkCoord; 2]; 2]; 2] = [
    [
        [
            MarkCoord {
                upper_rows_y: 177,
                mid_row_y: 281,
                lower_rows_y: 293,
            },
            MarkCoord {
                upper_rows_y: 73,
                mid_row_y: 225,
                lower_rows_y: 237,
            },
        ],
        [
            MarkCoord {
                upper_rows_y: 177,
                mid_row_y: 274,
                lower_rows_y: 286,
            },
            MarkCoord {
                upper_rows_y: 73,
                mid_row_y: 225,
                lower_rows_y: 237,
            },
        ],
    ],
    [
        [
            MarkCoord {
                upper_rows_y: 176,
                mid_row_y: 275,
                lower_rows_y: 286,
            },
            MarkCoord {
                upper_rows_y: 75,
                mid_row_y: 229,
                lower_rows_y: 240,
            },
        ],
        [
            MarkCoord {
                upper_rows_y: 175,
                mid_row_y: 274,
                lower_rows_y: 284,
            },
            MarkCoord {
                upper_rows_y: 73,
                mid_row_y: 227,
                lower_rows_y: 238,
            },
        ],
    ],
];

/// C pattCoordMouse_t (ft2_tables.c:487): the mark hit-test bands
pub struct MouseCoord {
    pub upper_rows_y: i32,
    pub mid_row_y: i32,
    pub lower_rows_y: i32,
    pub num_upper: i32,
}
/// pattCoordMouseTable[stretch][chanScroll][ext]
pub const MOUSE_COORD: [[[MouseCoord; 2]; 2]; 2] = [
    [
        [
            MouseCoord {
                upper_rows_y: 177,
                mid_row_y: 281,
                lower_rows_y: 293,
                num_upper: 13,
            },
            MouseCoord {
                upper_rows_y: 73,
                mid_row_y: 225,
                lower_rows_y: 237,
                num_upper: 19,
            },
        ],
        [
            MouseCoord {
                upper_rows_y: 177,
                mid_row_y: 274,
                lower_rows_y: 286,
                num_upper: 12,
            },
            MouseCoord {
                upper_rows_y: 73,
                mid_row_y: 225,
                lower_rows_y: 237,
                num_upper: 19,
            },
        ],
    ],
    [
        [
            MouseCoord {
                upper_rows_y: 176,
                mid_row_y: 275,
                lower_rows_y: 286,
                num_upper: 9,
            },
            MouseCoord {
                upper_rows_y: 75,
                mid_row_y: 229,
                lower_rows_y: 240,
                num_upper: 14,
            },
        ],
        [
            MouseCoord {
                upper_rows_y: 175,
                mid_row_y: 274,
                lower_rows_y: 283,
                num_upper: 9,
            },
            MouseCoord {
                upper_rows_y: 73,
                mid_row_y: 277,
                lower_rows_y: 238,
                num_upper: 14,
            },
        ],
    ],
];

/// C ptnNumRows / ptnLineSub (ft2_pattern_ed.c:33), mode = ext*4 + stretch*2 + chanScroll
pub const PTN_NUM_ROWS: [i32; 8] = [27, 25, 20, 19, 42, 40, 31, 30];
pub const PTN_LINE_SUB: [i32; 8] = [13, 12, 9, 9, 20, 19, 15, 14];

/// C mouseYToRow (ft2_pattern_ed.c:784) verbatim: clamp the pointer into the
/// data region, walk the upper/middle/bottom bands of the mouse coord table
/// and clamp into ptnNumRows[mode] and the pattern length.
pub fn row_at_y2(y: i32, curr: i32, stretch: bool, chan_scroll: bool, ext: bool, pattern_len: i32) -> i32 {
    let co = &MOUSE_COORD[stretch as usize][chan_scroll as usize][ext as usize];
    let max_y = if chan_scroll { 382 } else { 396 };
    let my = y.clamp(co.upper_rows_y, max_y);
    let ch = if stretch { 11 } else { 8 };
    if my < co.mid_row_y {
        let row = curr - (co.num_upper - (my - co.upper_rows_y) / ch);
        row.max(0)
    } else if my >= co.mid_row_y && my <= co.mid_row_y + 10 {
        curr
    } else {
        let mode = (ext as usize) * 4 + (stretch as usize) * 2 + chan_scroll as usize;
        let mut row = (curr + 1) + (my - co.lower_rows_y) / ch;
        let max_row = (PTN_NUM_ROWS[mode] + curr - PTN_LINE_SUB[mode]) - 1;
        if row > max_row {
            row = max_row;
        }
        if row >= pattern_len {
            pattern_len - 1
        } else {
            row
        }
    }
}

/// C columnModeTab (ft2_pattern_draw.c:22)
pub const COLUMN_MODE: [usize; 12] = [0, 0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 3];
/// C pattCursorXTab / pattCursorWTab (ft2_tables.c:693), index
/// volCol*32 + columnModeTab[shown-1]*8 + cursor.object
pub const CURSOR_XT: [u16; 64] = [
    32, 88, 104, 0, 0, 120, 136, 152, 32, 80, 88, 0, 0, 96, 104, 112, 32, 56, 64, 0, 0, 72, 80, 88, 32, 52, 56, 0, 0, 60, 64, 68, 32, 96, 104, 120, 128, 144, 152,
    160, 32, 56, 64, 80, 88, 96, 104, 112, 32, 60, 64, 72, 76, 84, 88, 92, 32, 60, 64, 72, 76, 84, 88, 92,
];
pub const CURSOR_WT: [u16; 64] = [
    48, 16, 16, 0, 0, 16, 16, 16, 48, 8, 8, 0, 0, 8, 8, 8, 24, 8, 8, 0, 0, 8, 8, 8, 16, 4, 4, 0, 0, 4, 4, 4, 48, 8, 8, 8, 8, 8, 8, 8, 24, 8, 8, 8, 8, 8, 8, 8, 24,
    4, 4, 4, 4, 4, 4, 4, 24, 4, 4, 4, 4, 4, 4, 4,
];

/// C writePatternBlockMark (ft2_pattern_draw.c:200): mark block drawn by
/// XOR-ing each pixel's palette index with 2. rowHeight 8, markCoordTable
/// [stretch 0][chanScroll][ext 0]; x uses the channel step (C
/// patternChannelWidth), clamps per C.
#[allow(clippy::too_many_arguments)]
fn write_pattern_block_mark(
    v: &mut Video,
    mark: &[i32; 4],
    curr: i32,
    chan_scroll: bool,
    stretch: bool,
    ext: bool,
    chan_offset: usize,
    step: usize,
    shown: usize,
    num_upper: i32,
    num_lower: i32,
    row_height: i32,
) {
    let (x1m, x2m, y1m, y2m) = (mark[0], mark[1], mark[2], mark[3]);
    if y1m > y2m {
        return;
    }
    let start_ch = chan_offset as i32;
    // C endCh = channelOffset + numChannelsShown - 1
    let end_ch = start_ch + shown as i32 - 1;
    let start_row = curr - num_upper;
    let end_row = curr + num_lower;
    if x1m > end_ch || x2m < start_ch || y1m > end_row || y2m < start_row {
        return;
    }

    let mc = &MARK_COORD[stretch as usize][chan_scroll as usize][ext as usize];
    let patt_y_start = mc.upper_rows_y;

    let mut x1 = 32 + ((x1m - start_ch) * step as i32);
    if x1 < 32 {
        x1 = 32;
    }
    let mut x2 = (32 - 8) + (((x2m + 1) - start_ch) * step as i32);
    if x2 > 608 {
        x2 = 608;
    }

    let y1 = if y1m < curr {
        let y = patt_y_start + ((y1m - start_row) * row_height);
        y.max(patt_y_start)
    } else if y1m == curr {
        mc.mid_row_y
    } else {
        mc.lower_rows_y + ((y1m - (curr + 1)) * row_height)
    };

    let y2 = if y2m - 1 < curr {
        mc.upper_rows_y + ((y2m - start_row) * row_height)
    } else if y2m - 1 == curr {
        mc.mid_row_y + 11
    } else {
        let patt_y_end = mc.lower_rows_y + (num_lower * row_height);
        let y = mc.lower_rows_y + ((y2m - (curr + 1)) * row_height);
        y.min(patt_y_end)
    };

    if y1 >= y2 {
        return;
    }

    for y in y1..y2 {
        for x in x1..x2 {
            let idx = v.fb[(y as usize) * 632 + x as usize];
            v.fb[(y as usize) * 632 + x as usize] = idx ^ 2;
        }
    }
}

/// Scope box rectangles in 632x400 space for click hit-testing (C's
/// testScopesMouseDown geometry: chansPerRow = numChannels >> 1).
pub fn scope_rects(num_channels: usize) -> Vec<(usize, usize, usize, usize)> {
    let chans = num_channels.max(2);
    let per_row = chans / 2;
    let lens = &SCOPE_LENS[(per_row - 1).min(15)];
    let mut out = Vec::new();
    for row in 0..2 {
        let mut xoffs = 3usize;
        let yoff = if row == 0 { 95 } else { 134 };
        for &lv in &lens[row * per_row..(row + 1) * per_row] {
            let len = lv as usize;
            out.push((xoffs, yoff, len, SCOPE_HEIGHT));
            xoffs += len + 3;
        }
    }
    out
}

/// Scopes region only (C drawScopes + drawScopeFramework): stays visible
/// while the instrument/sample editors are open (C only hides it in the Ext
/// editors and the transpose screen).
fn blit_checkbox(v: &mut Video, x: usize, y: usize, on: bool) {
    use crate::gfxdata::{CHECKBOX_GFX_H, CHECKBOX_GFX_PIXELS, CHECKBOX_GFX_W};
    let frame = if on { 2 } else { 0 };
    let fh = CHECKBOX_GFX_H / 8;
    for py in 0..fh {
        for px in 0..CHECKBOX_GFX_W {
            let idx = CHECKBOX_GFX_PIXELS[frame * CHECKBOX_GFX_W * fh + py * CHECKBOX_GFX_W + px];
            if idx != 127 {
                v.px(x + px, y + py, idx);
            }
        }
    }
}

/// C ft2_checkboxes.c / ft2_scrollbars.c / ft2_pushbuttons.c extension rows:
/// two checkboxes, three horizontal fixed-thumb scrollbars and six arrow
/// buttons at C's table rects.
/// C's IE-ext MIDI ch/prg/bend arrow pairs at (172/265, 130/144/158)
pub const IE_EXT_MIDI_ARROWS: [crate::framework::PushButton; 6] = [
    crate::framework::PushButton {
        x: 172,
        y: 130,
        w: 23,
        h: 13,
        cap1: "\x03",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 265,
        y: 130,
        w: 23,
        h: 13,
        cap1: "\x04",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 172,
        y: 144,
        w: 23,
        h: 13,
        cap1: "\x03",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 265,
        y: 144,
        w: 23,
        h: 13,
        cap1: "\x04",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 172,
        y: 158,
        w: 23,
        h: 13,
        cap1: "\x03",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 265,
        y: 158,
        w: 23,
        h: 13,
        cap1: "\x04",
        cap2: None,
    },
];

fn ie_ext_widgets(v: &mut Video, s: &PatternState) {
    blit_checkbox(v, 3, 112, s.ie_midi_on);
    blit_checkbox(v, 172, 112, s.ie_mute);
    crate::framework::draw_scrollbar_fixed_h(v, 195, 130, 70, 13, s.ie_ch as i32, 15, s.ie_sb == Some(0));
    crate::framework::draw_scrollbar_fixed_h(v, 195, 144, 70, 13, s.ie_prg as i32, 127, s.ie_sb == Some(1));
    crate::framework::draw_scrollbar_fixed_h(v, 195, 158, 70, 13, s.ie_bend as i32, 36, s.ie_sb == Some(2));
    // C drawMIDICh/Prg/Bend readouts: dec2 at (156,132), dec3 at (149,146),
    // dec2 at (156,160)
    use crate::video::{Font, PAL_DESKTOP, PAL_FORGRND};
    v.text_out_fixed(Font::Font1, 156, 132, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", s.ie_ch + 1));
    v.text_out_fixed(Font::Font1, 149, 146, PAL_FORGRND, PAL_DESKTOP, &format!("{:03}", s.ie_prg));
    v.text_out_fixed(Font::Font1, 156, 160, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", s.ie_bend));
    for b in IE_EXT_MIDI_ARROWS {
        crate::framework::draw_push_button(v, &b, crate::framework::btn_is_held(s.held_btn, &b));
    }
}

pub fn draw_scopes_region(v: &mut Video, s: &mut PatternState) {
    if std::env::var_os("FT2_RECDBG").is_some() {
        thread_local! {
            static LAST_OVERLAY: std::cell::Cell<u8> = const { std::cell::Cell::new(255) };
        }
        let cur = u8::from(s.transpose) | (u8::from(s.adv_edit) << 1) | (u8::from(s.inst_ext) << 2) | (u8::from(s.se_ext) << 3);
        LAST_OVERLAY.with(|l| {
            if l.get() != cur {
                eprintln!(
                    "[recdbg] scopes overlay tr={:?} adv={:?} ie={:?} se={:?}",
                    s.transpose, s.adv_edit, s.inst_ext, s.se_ext
                );
                l.set(cur);
            }
        });
    }
    // ---- scopes (drawScopes / drawScopeFramework) ----
    if s.transpose {
        scopes_transpose(v, s);
        return;
    }
    if s.adv_edit {
        scopes_adv_edit(v, s);
        return;
    }
    if s.inst_ext {
        scopes_inst_ext(v, s);
        return;
    }
    if s.se_ext {
        scopes_se_ext(v, s);
        return;
    }
    if s.about {
        return;
    }
    // C: drawScopes/drawScopeFramework follow ui.scopesShown while the
    // top-left residents above draw regardless of it
    if s.scopes_shown {
        draw_scope_grid(v, s);
    }
}

/// C's 16-scope grid: two rows of per-chansPerRow scopes with per-scope
/// framework, mute cross, wave and rec glyph.
fn draw_scope_grid(v: &mut Video, s: &mut PatternState) {
    draw_framework(v, 0, 92, 291, 81, true);
    // C's drawScopes/testScopesMouseDown use song.numChannels directly (not
    // the clamped visible-channel count), so >16-channel modules get 11
    // scopes per row; the click hit-rects (scope_rects) use the same raw
    // count. The old max_chans clamp(4,12) desynced draw from hit-test on
    // wide modules (camelmag's 22 channels drew 6 scopes/row while clicks
    // tested 11/row), which is why mute/arm clicks missed.
    let chans = s.num_channels.max(2);
    let chans_per_row = chans / 2;
    let lens = &SCOPE_LENS[(chans_per_row - 1).min(15)];
    for row in 0..2 {
        // C resets the x offset at each row wrap
        let mut xoffs = 3usize;
        let (yoff, liney, fy) = if row == 0 { (95, 112, 94) } else { (134, 151, 133) };
        for (i, &lv) in lens.iter().enumerate().take((row + 1) * chans_per_row).skip(row * chans_per_row) {
            let len = lv as usize;
            // per-scope sunken framework (ft2_scopes.c:159)
            draw_framework(v, (xoffs - 1) as u16, fy as u16, (len + 2) as u16, 38, false);
            if s.muted.get(i).copied().unwrap_or(false) {
                draw_scope_muted(v, xoffs, yoff, len, chans_per_row);
                draw_scope_number(v, xoffs, yoff, i as u8);
                xoffs += len + 3;
                continue;
            }
            // scope window: active scopes plot the raw PCM window (C's
            // unlined draw routines), inactive ones a flat PATTEXT line
            v.fill_rect(xoffs, yoff, len, SCOPE_HEIGHT, PAL_BCKGRND);
            let drew_wave = draw_scope_wave(v, s, i, xoffs, yoff, len, liney);
            if !drew_wave {
                v.h_line(xoffs, liney, len, PAL_PATTEXT);
            }
            draw_scope_number(v, xoffs, yoff, i as u8);
            draw_scope_rec(v, xoffs, yoff, i, s);
            xoffs += len + 3;
        }
    }
}

/// Muted channel: black box + cross graphic (C redrawScope:170); the cross
/// comes from the per-chansPerRow variant sheet so it squashes with the
/// scope window; the number draws on top.
fn draw_scope_muted(v: &mut Video, xoffs: usize, yoff: usize, len: usize, chans_per_row: usize) {
    v.fill_rect(xoffs, yoff, len, SCOPE_HEIGHT, PAL_BCKGRND);
    let lookup = (chans_per_row - 1).min(15);
    let cw = crate::gfxdata::SCOPE_MUTE_WIDTHS[lookup] as usize;
    let chh = crate::gfxdata::SCOPE_MUTE_HEIGHTS[lookup] as usize;
    let off = crate::gfxdata::SCOPE_MUTE_OFFS[lookup];
    let cx = xoffs as i32 + ((len as i32 - cw as i32) >> 1);
    for r in 0..chh {
        for c in 0..cw {
            let px = cx + c as i32;
            if !(0..632).contains(&px) {
                continue; // C blitFastClipX clips at screen edges
            }
            let idx = crate::gfxdata::SCOPE_MUTE_PIXELS[off + r * crate::gfxdata::SCOPE_MUTE_W + c];
            if idx != 127 {
                v.px(px as usize, yoff + 6 + r, idx);
            }
        }
    }
}

/// The scope wave: lined segments or the raw point window, mean-centered.
fn draw_scope_wave(v: &mut Video, s: &mut PatternState, i: usize, xoffs: usize, yoff: usize, len: usize, liney: usize) -> bool {
    let mut drew_wave = false;
    if let Some(sc) = s.scopes.as_deref_mut() {
        if let Some(chs) = sc.ch.get_mut(i) {
            if s.lined {
                // C linedScopeDraw* : interpolated samples joined by
                // scopeLine segments instead of one pixel per column
                let segs = ft2_core::scope::draw_points_lined(chs, len, s.interp);
                if !segs.is_empty() {
                    // center the window on its own mean (deviation from C)
                    let mut series = Vec::with_capacity(segs.len() + 1);
                    series.push(segs[0].1);
                    for seg in &segs {
                        series.push(seg.2);
                    }
                    let mean = ft2_core::scope::window_mean(&series);
                    for (x, o1, o2) in segs {
                        for (px, py) in ft2_core::scope::scope_line_pixels(x, o1 - mean, o2 - mean) {
                            let y = liney as i32 + py;
                            if px >= 0 && y >= yoff as i32 && y < (yoff + SCOPE_HEIGHT) as i32 {
                                v.px((xoffs as i32 + px) as usize, y as usize, PAL_PATTEXT);
                            }
                        }
                    }
                    drew_wave = true;
                }
            } else {
                let pts = ft2_core::scope::draw_points(chs, len);
                if !pts.is_empty() {
                    // center the window on its own mean (deviation from C)
                    let mean = ft2_core::scope::window_mean(&pts);
                    for (x, dy) in pts.iter().enumerate() {
                        let y = liney as i32 + (dy - mean);
                        if y >= yoff as i32 && y < (yoff + SCOPE_HEIGHT) as i32 {
                            v.px(xoffs + x, y as usize, PAL_PATTEXT);
                        }
                    }
                    drew_wave = true;
                }
            }
        }
    }
    drew_wave
}

/// rec. symbol: C blits bmp.scopeRec only for channels armed in
/// config.multiRecChn; the captured config arms channels 1-4 (STATE probe:
/// multiRec=1111...). Glyph transcribed at (4,126).
fn draw_scope_rec(v: &mut Video, xoffs: usize, yoff: usize, i: usize, s: &PatternState) {
    if s.rec.get(i).copied().unwrap_or(false) {
        for (r, row_str) in SCROLL_REC_BYTES.iter().take(4).enumerate() {
            for (c, &bit) in row_str.as_bytes().iter().take(13).enumerate() {
                if bit == b'1' {
                    v.fill_rect(xoffs + 1 + c, yoff + 31 + r, 1, 1, PAL_MOUSEPT);
                }
            }
        }
    }
}

/// transpose screen (C drawTranspose / showTranspose): scopes hidden,
/// six framework boxes + labels + the 32 transpose buttons instead
fn scopes_transpose(v: &mut Video, s: &mut PatternState) {
    draw_framework(v, 0, 92, 53, 16, true);
    draw_framework(v, 53, 92, 119, 16, true);
    draw_framework(v, 172, 92, 119, 16, true);
    draw_framework(v, 0, 108, 53, 65, true);
    draw_framework(v, 53, 108, 119, 65, true);
    draw_framework(v, 172, 108, 119, 65, true);
    shadow_text(v, 4, 95, "Transp.");
    shadow_text(v, 58, 95, "Current instrument");
    shadow_text(v, 188, 95, "All instruments");
    shadow_text(v, 4, 114, "Track");
    shadow_text(v, 4, 129, "Pattern");
    shadow_text(v, 4, 144, "Song");
    shadow_text(v, 4, 159, "Block");
    for b in &crate::framework::TRANSP_BUTTONS {
        crate::framework::draw_push_button(v, b, crate::framework::btn_is_held(s.held_btn, b));
    }
}

pub const ADV_REMAP_BUTTONS: [crate::framework::PushButton; 4] = [
    crate::framework::PushButton {
        x: 3,
        y: 138,
        w: 51,
        h: 16,
        cap1: "Track",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 55,
        y: 138,
        w: 52,
        h: 16,
        cap1: "Pattern",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 3,
        y: 155,
        w: 51,
        h: 16,
        cap1: "Song",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 55,
        y: 155,
        w: 52,
        h: 16,
        cap1: "Block",
        cap2: None,
    },
];

/// C drawAdvEdit: six framework boxes + labels replace the scopes
fn scopes_adv_edit(v: &mut Video, s: &mut PatternState) {
    draw_framework(v, 0, 92, 110, 17, true);
    draw_framework(v, 0, 109, 110, 64, true);
    draw_framework(v, 110, 92, 124, 81, true);
    draw_framework(v, 234, 92, 19, 81, true);
    draw_framework(v, 253, 92, 19, 81, true);
    draw_framework(v, 272, 92, 19, 81, true);
    shadow_text(v, 4, 96, "Instr. remap:");
    shadow_text(v, 4, 113, "Old number");
    shadow_text(v, 4, 126, "New number");
    v.hex_out_bg(92, 113, PAL_FORGRND, PAL_DESKTOP, s.adv_src_instr as u32, 2);
    v.hex_out_bg(92, 126, PAL_FORGRND, PAL_DESKTOP, s.adv_cur_instr as u32, 2);
    shadow_text(v, 129, 96, "Masking enable");
    shadow_text(v, 114, 109, "Note");
    shadow_text(v, 114, 122, "Instrument number");
    shadow_text(v, 114, 135, "Volume column");
    shadow_text(v, 114, 148, "Effect digit 1");
    shadow_text(v, 114, 161, "Effect digit 2,3");
    shadow_text(v, 239, 95, "C");
    shadow_text(v, 258, 95, "P");
    shadow_text(v, 277, 95, "T");
    // C showPushButton(PB_REMAP_*) + setAdvEditCheckBoxes
    for b in &ADV_REMAP_BUTTONS {
        crate::framework::draw_push_button(v, b, crate::framework::btn_is_held(s.held_btn, b));
    }
    blit_checkbox(v, 113, 94, s.adv_mask_enable);
    for row in 0..5 {
        let y = 107 + row * 13;
        blit_checkbox(v, 237, y, s.adv_copy_mask[row]);
        blit_checkbox(v, 256, y, s.adv_paste_mask[row]);
        blit_checkbox(v, 275, y, s.adv_transp_mask[row]);
    }
}

/// C drawInstEditorExt: three framework boxes + labels
fn scopes_inst_ext(v: &mut Video, s: &mut PatternState) {
    draw_framework(v, 0, 92, 291, 17, true);
    draw_framework(v, 0, 109, 291, 19, true);
    draw_framework(v, 0, 128, 291, 45, true);
    shadow_text(v, 4, 96, "Instrument Editor Extension:");
    shadow_text(v, 20, 114, "Instrument MIDI enable");
    shadow_text(v, 189, 114, "Mute computer");
    shadow_text(v, 4, 132, "MIDI transmit channel");
    shadow_text(v, 4, 146, "MIDI program");
    shadow_text(v, 4, 160, "Bender range (halftones)");
    // C showCheckBox / showScrollBar / showPushButton of the extension
    ie_ext_widgets(v, s);
}

pub const SE_EXT_BUTTONS: [crate::framework::PushButton; 12] = [
    crate::framework::PushButton {
        x: 3,
        y: 138,
        w: 52,
        h: 16,
        cap1: "Clr. c.bf",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 56,
        y: 138,
        w: 49,
        h: 16,
        cap1: "Sign",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 106,
        y: 138,
        w: 49,
        h: 16,
        cap1: "Echo",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 3,
        y: 155,
        w: 52,
        h: 16,
        cap1: "Backw.",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 56,
        y: 155,
        w: 49,
        h: 16,
        cap1: "B. swap",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 106,
        y: 155,
        w: 49,
        h: 16,
        cap1: "Fix DC",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 161,
        y: 121,
        w: 60,
        h: 16,
        cap1: "Copy ins.",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 222,
        y: 121,
        w: 66,
        h: 16,
        cap1: "Copy smp.",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 161,
        y: 138,
        w: 60,
        h: 16,
        cap1: "Xchg ins.",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 222,
        y: 138,
        w: 66,
        h: 16,
        cap1: "Xchg smp.",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 161,
        y: 155,
        w: 60,
        h: 16,
        cap1: "Resample",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 222,
        y: 155,
        w: 66,
        h: 16,
        cap1: "Mix smp.",
        cap2: None,
    },
];

/// C drawSampleEditorExt: three framework boxes + labels + 12 buttons
fn scopes_se_ext(v: &mut Video, s: &mut PatternState) {
    draw_framework(v, 0, 92, 158, 44, true);
    draw_framework(v, 0, 136, 158, 37, true);
    draw_framework(v, 158, 92, 133, 81, true);
    shadow_text(v, 4, 96, "Rng.:");
    shadow_text(v, 91, 95, "-");
    shadow_text(v, 4, 110, "Range size");
    shadow_text(v, 4, 124, "Copy buf. size");
    shadow_text(v, 162, 96, "Src.instr.");
    shadow_text(v, 245, 96, "smp.");
    shadow_text(v, 162, 109, "Dest.instr.");
    shadow_text(v, 245, 109, "smp.");
    for b in &SE_EXT_BUTTONS {
        crate::framework::draw_push_button(v, b, crate::framework::btn_is_held(s.held_btn, b));
    }
}

/// Shared per-cell draw context (keeps the C cell-column helpers under the
/// argument cap).
#[derive(Clone, Copy)]
struct CellCtx {
    color: u8,
    chans: usize,
    zeroes: bool,
    alt: bool,
    acc: bool,
    show_vol: bool,
    font: u8,
}

/// one pattCoordTable/pattCoord2Table row of C coordinates
/// (frm = C coords - 1, boxes = C y/h verbatim).
struct PattCoord {
    frm_upper_y: usize,
    frm_lower_y: usize,
    frm_h: usize,
    box_yu: usize,
    box_hu: usize,
    box_yl: usize,
    box_hl: usize,
    rows_text_upper: i32,
    mid_text_y: i32,
    lower_text_y: i32,
    num_upper: i32,
    num_lower: i32,
}

/// Scopes region + pattern structure + cell content.
pub fn draw_pattern_region(v: &mut Video, s: &mut PatternState) {
    if std::env::var_os("FT2_NOPATTERN").is_some() {
        return;
    }
    if !s.help {
        draw_scopes_region(v, s);
    }
    // C: the editor columns and the scope row follow ui.numChannelsShown
    let chans = (s.max_chans as usize).clamp(4, 12);

    // C: ui.pattChanScrollShown = numChannelsShown > maxVisibleChannels;
    // the extended editor caps shown channels at maxVisible, so it never
    // scrolls (C's ext capture has no bottom bar on a 14-channel song)
    // C pattChanScrollShown: numChannels > gate, regardless of extended
    let chan_scroll = s.num_channels > s.max_chans_gate as usize;
    let co = patt_coords(s, chan_scroll);

    // channel columns: C ft2_pattern_draw.c clamps ui.numChannelsShown to
    // ui.maxVisibleChannels, so an 8-channel song never draws 10 columns
    let chans_vis = chans.min(s.num_channels).min(s.max_chans_gate as usize);
    let chan_width = (CHAN_WIDTHS[(chans_vis >> 1) - 1] as usize) + 2;
    let step = chan_width + 1; // patternChannelWidth

    pattern_borders(v, s, chan_scroll, chans_vis, step, &co);

    pattern_chan_scrollbar(v, s, chans_vis);

    // row numbers + cell content, C's exact textY progression
    let curr = s.curr_row as i32;
    pattern_rows(v, s, chans_vis, step, chan_scroll, &co, curr);

    // cursor block (C writeCursor, ft2_pattern_draw.c:180)
    pattern_cursor(v, s, (co.lower_text_y - 10) as usize, chans_vis, step);
}

/// pattCoordTable[stretch][chanScroll][ext] + pattCoord2Table row-number
/// boxes, verbatim from C (frm = C coords - 1).
fn patt_coords(s: &PatternState, chan_scroll: bool) -> PattCoord {
    if s.extended && chan_scroll && s.stretch {
        // pattCoordTable[1][1][1] - 1 / pattCoord2Table[1][1][1]
        PattCoord {
            frm_upper_y: 70,
            frm_lower_y: 237,
            frm_h: 158,
            box_yu: 70,
            box_hu: 158,
            box_yl: 237,
            box_hl: 148,
            rows_text_upper: 75,
            mid_text_y: 229,
            lower_text_y: 240,
            num_upper: 14,
            num_lower: 13,
        }
    } else if s.extended && chan_scroll {
        // pattCoordTable[0][1][1] - 1 / pattCoord2Table[1][0][1]
        PattCoord {
            frm_upper_y: 70,
            frm_lower_y: 235,
            frm_h: 156,
            box_yu: 70,
            box_hu: 156,
            box_yl: 235,
            box_hl: 149,
            rows_text_upper: 73,
            mid_text_y: 227,
            lower_text_y: 237,
            num_upper: 19,
            num_lower: 18,
        }
    } else if s.extended && s.stretch {
        // pattCoordTable[1][0][1] - 1 / pattCoord2Table[1][1][0]
        PattCoord {
            frm_upper_y: 70,
            frm_lower_y: 239,
            frm_h: 160,
            box_yu: 70,
            box_hu: 160,
            box_yl: 239,
            box_hl: 159,
            rows_text_upper: 77,
            mid_text_y: 231,
            lower_text_y: 242,
            num_upper: 14,
            num_lower: 14,
        }
    } else if s.extended {
        // pattCoordTable[0][0][1] - 1 / pattCoord2Table[1][0][0]
        PattCoord {
            frm_upper_y: 70,
            frm_lower_y: 235,
            frm_h: 156,
            box_yu: 70,
            box_hu: 156,
            box_yl: 235,
            box_hl: 163,
            rows_text_upper: 73,
            mid_text_y: 227,
            lower_text_y: 237,
            num_upper: 19,
            num_lower: 20,
        }
    } else if chan_scroll && s.stretch {
        PattCoord {
            frm_upper_y: 175,
            frm_lower_y: 284,
            frm_h: 100,
            box_yu: 175,
            box_hu: 100,
            box_yl: 284,
            box_hl: 100,
            rows_text_upper: 177,
            mid_text_y: 276,
            lower_text_y: 286,
            num_upper: 9,
            num_lower: 9,
        }
    } else if chan_scroll {
        PattCoord {
            frm_upper_y: 175,
            frm_lower_y: 284,
            frm_h: 100,
            box_yu: 175,
            box_hu: 101,
            box_yl: 285,
            box_hl: 113,
            rows_text_upper: 177,
            mid_text_y: 276,
            lower_text_y: 286,
            num_upper: 12,
            num_lower: 12,
        }
    } else if s.stretch {
        PattCoord {
            frm_upper_y: 176,
            frm_lower_y: 285,
            frm_h: 100,
            box_yu: 175,
            box_hu: 100,
            box_yl: 284,
            box_hl: 100,
            rows_text_upper: 178,
            mid_text_y: 277,
            lower_text_y: 288,
            num_upper: 9,
            num_lower: 10,
        }
    } else {
        PattCoord {
            frm_upper_y: 175,
            frm_lower_y: 291,
            frm_h: 107,
            box_yu: 175,
            box_hu: 107,
            box_yl: 291,
            box_hl: 107,
            rows_text_upper: 177,
            mid_text_y: 283,
            lower_text_y: 293,
            num_upper: 13,
            num_lower: 13,
        }
    }
}

/// pattern borders, current-row band, row number boxes and the per-column
/// framework (C drawPatternBorders).
fn pattern_borders(v: &mut Video, s: &PatternState, chan_scroll: bool, chans_vis: usize, step: usize, co: &PattCoord) {
    // C ft2_pattern_draw.c:80 gates the pattern framework on ptnFrmWrk
    if s.framework {
        if s.extended {
            v.v_line(0, 69, 330, PAL_DSKTOP1);
            v.v_line(631, 68, 331, PAL_DSKTOP2);
            v.v_line(1, 69, 330, PAL_DESKTOP);
            v.v_line(630, 69, 330, PAL_DESKTOP);
            v.h_line(0, 68, 631, PAL_DSKTOP1);
            v.h_line(1, 69, 630, PAL_DESKTOP);
            v.h_line(1, 398, 630, PAL_DESKTOP);
            v.h_line(0, 399, 632, PAL_DSKTOP2);
        } else {
            v.v_line(0, 174, 225, PAL_DSKTOP1);
            v.v_line(631, 173, 226, PAL_DSKTOP2);
            v.v_line(1, 174, 225, PAL_DESKTOP);
            v.v_line(630, 174, 225, PAL_DESKTOP);
            v.h_line(0, 173, 631, PAL_DSKTOP1);
            v.h_line(1, 174, 630, PAL_DESKTOP);
            if !chan_scroll {
                v.h_line(1, 398, 630, PAL_DESKTOP);
                v.h_line(0, 399, 632, PAL_DSKTOP2);
            }
        }
    }

    // current-row band
    // C fills the current-row band at lowerRowsY - 9 (284/291), height 9.
    let band_y = co.frm_lower_y - 9;
    v.fill_rect(2, band_y, 628, 9, PAL_DESKTOP);

    pattern_row_boxes(v, co.box_yu, co.box_hu, co.box_yl, co.box_hl);

    let mut xoffs = 28usize;
    for _ in 0..chans_vis {
        v.v_line(xoffs - 1, co.frm_upper_y, co.frm_h, PAL_DESKTOP);
        v.v_line(xoffs - 1, co.box_yl, co.box_hl + 1, PAL_DESKTOP);
        draw_framework(
            v,
            xoffs as u16,
            co.frm_upper_y as u16,
            CHAN_WIDTHS[(chans_vis >> 1) - 1] as usize as u16,
            co.box_hu as u16,
            false,
        );
        draw_framework(
            v,
            xoffs as u16,
            co.box_yl as u16,
            CHAN_WIDTHS[(chans_vis >> 1) - 1] as usize as u16,
            co.box_hl as u16,
            false,
        );
        xoffs += step;
    }
    // C draws the closing separator one past the last channel column
    v.v_line(xoffs - 1, co.frm_upper_y, co.frm_h, PAL_DESKTOP);
    v.v_line(xoffs - 1, co.box_yl, co.box_hl + 1, PAL_DESKTOP);
}

/// row number boxes: C ft2_pattern_draw.c:123-126 draws them from
/// pattCoord2Table with the box's own y/h; the +1 on w/h compensates
/// draw_framework's inclusive-edge convention so C's edges land exact
fn pattern_row_boxes(v: &mut Video, box_yu: usize, box_hu: usize, box_yl: usize, box_hl: usize) {
    draw_framework(v, 2, box_yu as u16, 25, box_hu as u16, false);
    draw_framework(v, 604, box_yu as u16, 26, box_hu as u16, false);
    draw_framework(v, 2, box_yl as u16, 25, box_hl as u16, false);
    draw_framework(v, 604, box_yl as u16, 26, box_hl as u16, false);
}

/// C showScrollBar(SB_CHAN_SCROLL) runs last in drawPatternBorders
/// (ft2_pattern_draw.c:163), after the per-column framework boxes; drawing
/// it earlier let their black fills paint over the track and thumb
fn pattern_chan_scrollbar(v: &mut Video, s: &PatternState, chans_vis: usize) {
    if !(chan_scroll_visible(s)) {
        return;
    }
    // channel scrollbar framework + scrollbar (28,385,576,13)
    draw_framework(v, 0, 383, 632, 17, true);
    // C's framework leaves the inner top corners at DESKTOP, not DSKTOP1
    v.px(1, 383, PAL_DESKTOP);
    v.px(630, 383, PAL_DESKTOP);
    let (sx, sy, sw, sh) = (28, 385, 576, 13);
    v.fill_rect(sx, sy, sw, sh, PAL_BCKGRND);
    let end = s.num_channels as u32;
    let page = chans_vis as u32;
    let size = (((sw as f64 / end as f64) * page as f64) + 0.5) as i32;
    let mut thumb_w = size.clamp(1, sw as i32) as usize;
    if thumb_w < 5 {
        thumb_w = 5;
    }
    let thumb_x = if end > page {
        let length = sw - thumb_w;
        let span = end - page;
        sx + ((length as f64 / span as f64) * s.chan_offset as f64 + 0.5) as usize
    } else {
        sx
    };
    v.fill_rect(thumb_x, sy + 1, thumb_w, sh - 2, PAL_PATTEXT);

    // channel-scroll arrow buttons (ft2-clone PB_CHAN_SCROLL_LEFT/RIGHT,
    // shown by drawPatternBorders when ui.pattChanScrollShown): the pixel
    // blocks are transcribed from the C reference capture; the right
    // button mirrors the left one.
    blit_scroll_arrow_btn(v, 3, 385, false);
    blit_scroll_arrow_btn_r(v, 604, 385);
}

fn chan_scroll_visible(s: &PatternState) -> bool {
    !s.extended && s.num_channels > s.max_chans_gate as usize
}

/// row numbers + cell content, C's exact textY progression
fn pattern_rows(v: &mut Video, s: &mut PatternState, chans_vis: usize, step: usize, chan_scroll: bool, co: &PattCoord, curr: i32) {
    // C drawPatternEditor draws the mark block after writeCursor and before
    // the channel numbers (which therefore land on top of the mark).
    let row_height = if s.stretch { 11 } else { 8 };
    if s.mark[2] != s.mark[3] {
        write_pattern_block_mark(
            v,
            &s.mark,
            curr,
            chan_scroll,
            s.stretch,
            s.extended,
            s.chan_offset,
            step,
            chans_vis,
            co.num_upper,
            co.num_lower,
            row_height,
        );
    }
    if s.chan_nums {
        draw_channel_numbering(v, co.frm_upper_y + 2, chans_vis, 30, step, s.chan_offset);
    }
    let mut row = curr - co.num_upper;
    let mut text_y = co.rows_text_upper;
    for _ in 0..(co.num_upper + 1 + co.num_lower) {
        if row >= 0 && (row as usize) < s.num_rows {
            let color = if row == curr { PAL_FORGRND } else { PAL_PATTEXT };
            draw_row_nums(v, text_y as usize, row as u8, row == curr, s.line_colors, s.hex);
            for j in 0..chans_vis {
                let idx = row as usize * 32 + s.chan_offset + j;
                // C draws missing patterns from its static zeroed
                // emptyPattern, so empty cells still show their marker dots
                let zero = ft2_core::data::PatternNote::default();
                let cell = s.notes.get(idx).unwrap_or(&zero);
                let ctx = CellCtx {
                    color,
                    chans: (s.max_chans as usize).clamp(4, 12),
                    zeroes: s.show_zeroes,
                    alt: s.alt_layout,
                    acc: s.acc,
                    show_vol: s.show_vol,
                    font: s.font,
                };
                draw_cell(v, 29 + j * step, text_y as usize, cell, &ctx);
            }
        }
        row += 1;
        if row >= s.num_rows as i32 {
            break;
        }
        if row == curr {
            text_y = co.mid_text_y;
        } else if row == curr + 1 {
            text_y = co.lower_text_y;
        } else {
            text_y += row_height;
        }
    }
}

/// cursor block (C writeCursor, ft2_pattern_draw.c:180): inverts the
/// palette (idx ^ 4) over a 9-row box whose x/width come from
/// pattCursorXTab/WTab indexed by (vol column, columns visible, object)
/// and whose column offset is (cursor.ch - channelOffset)*chanWidth.
fn pattern_cursor(v: &mut Video, s: &PatternState, band_y: usize, chans_vis: usize, step: usize) {
    let cx_vis = s.cursor_ch.saturating_sub(s.chan_offset);
    if cx_vis < chans_vis {
        // C tabOffset = ptnShowVolColumn*32 + columnModeTab[numChannelsShown-1]*8 + object
        let mode = COLUMN_MODE[chans_vis.clamp(4, 12) - 1];
        let tab = (if s.show_vol { 32 } else { 0 }) + mode * 8 + s.cursor_slot.min(7);
        let wx = CURSOR_XT[tab] as i32;
        let ww = CURSOR_WT[tab] as i32;
        let cx = wx + cx_vis as i32 * step as i32;
        if ww > 0 {
            for y in 0..9usize {
                for x in 0..ww as usize {
                    let px = cx + x as i32;
                    if !(0..632).contains(&px) {
                        continue;
                    }
                    let i = (band_y + y) * SCREEN_W + px as usize;
                    v.fb[i] ^= 4;
                }
            }
        }
    }
}

pub const HEX2DEC: [u8; 256] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 64, 65,
    66, 67, 68, 69, 70, 71, 72, 73, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 112, 113, 114, 115, 116, 117, 118, 119,
    120, 121, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 16, 17, 18, 19, 20,
    21, 22, 23, 24, 25, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 80, 81, 82, 83, 84,
    85, 86, 87, 88, 89, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 128, 129, 130, 131, 132, 133, 134, 135, 136,
    137, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 32, 33, 34, 35, 36, 37, 38, 39, 40,
    41, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 80, 81, 82, 83, 84, 85,
];
