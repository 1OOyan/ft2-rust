//! Port of ft2-clone's main-screen chrome: framework rectangles, pushbuttons
//! with captions/sprite glyphs, shadowed labels and the numeric readouts.
//!
//! All coordinates transcribed 1:1 from ft2-clone's `pushButtons`/`textBoxes`
//! tables (src/ft2_pushbuttons.c, src/ft2_textboxes.c) and the draw functions
//! in src/ft2_gui.c / src/ft2_pattern_ed.c / src/ft2_pushbuttons.c.

use crate::gfxdata::*;
use crate::video::{
    text_width, Font, Video, PAL_BCKGRND, PAL_BTNTEXT, PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS, PAL_DESKTOP, PAL_DSKTOP1, PAL_DSKTOP2, PAL_FORGRND, PAL_PATTEXT,
};

pub struct PushButton {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub cap1: &'static str,
    pub cap2: Option<&'static str>,
}

const fn pb(x: u16, y: u16, w: u16, h: u16, cap1: &'static str) -> PushButton {
    PushButton { x, y, w, h, cap1, cap2: None }
}

// ------ POSITION EDITOR ------
pub const POSED_POS_UP: PushButton = pb(55, 2, 18, 13, "\x01");
pub const POSED_POS_DOWN: PushButton = pb(55, 36, 18, 13, "\x02");
pub const POSED_INS: PushButton = pb(74, 2, 35, 16, "Ins.");
pub const POSED_PATT_UP: PushButton = pb(74, 19, 18, 13, "\x01");
pub const POSED_PATT_DOWN: PushButton = pb(91, 19, 18, 13, "\x02");
pub const POSED_DEL: PushButton = pb(74, 33, 35, 16, "Del.");
pub const POSED_LEN_UP: PushButton = pb(74, 50, 18, 13, "\x01");
pub const POSED_LEN_DOWN: PushButton = pb(91, 50, 18, 13, "\x02");
pub const POSED_REP_UP: PushButton = pb(74, 62, 18, 13, "\x01");
pub const POSED_REP_DOWN: PushButton = pb(91, 62, 18, 13, "\x02");

// ------ SONG/PATTERN ------
pub const TRANSPS_MENU: PushButton = pb(294, 70, 59, 16, "Transps.");
pub const INST_ED_MENU: PushButton = pb(359, 104, 59, 16, "Instr. Ed.");
pub const ABOUT_MENU: PushButton = pb(294, 2, 59, 16, "About");
pub const EXIT_ABOUT: PushButton = pb(4, 153, 59, 16, "Exit");
// C PB_LOGO / PB_BADGE: bitmapFlag buttons; two sprite frames per variant
// (unpressed = type*2, pressed = type*2+1), toggled by pbToggleLogo/pbToggleBadge
pub const PB_LOGO: PushButton = pb(112, 0, 154, 32, "");
pub const PB_BADGE: PushButton = pb(266, 0, 25, 32, "");
/// Transpose screen buttons (ft2_pushbuttons.c TRANSPOSE table): four scope
/// rows (track/pattern/song/block) x cur-ins/all-ins x up/dn/12up/12dn.
pub static TRANSP_BUTTONS: [PushButton; 32] = [
    pb(56, 110, 21, 16, "up"),
    pb(76, 110, 21, 16, "dn"),
    pb(98, 110, 36, 16, "12up"),
    pb(133, 110, 36, 16, "12dn"),
    pb(175, 110, 21, 16, "up"),
    pb(195, 110, 21, 16, "dn"),
    pb(217, 110, 36, 16, "12up"),
    pb(252, 110, 36, 16, "12dn"),
    pb(56, 125, 21, 16, "up"),
    pb(76, 125, 21, 16, "dn"),
    pb(98, 125, 36, 16, "12up"),
    pb(133, 125, 36, 16, "12dn"),
    pb(175, 125, 21, 16, "up"),
    pb(195, 125, 21, 16, "dn"),
    pb(217, 125, 36, 16, "12up"),
    pb(252, 125, 36, 16, "12dn"),
    pb(56, 140, 21, 16, "up"),
    pb(76, 140, 21, 16, "dn"),
    pb(98, 140, 36, 16, "12up"),
    pb(133, 140, 36, 16, "12dn"),
    pb(175, 140, 21, 16, "up"),
    pb(195, 140, 21, 16, "dn"),
    pb(217, 140, 36, 16, "12up"),
    pb(252, 140, 36, 16, "12dn"),
    pb(56, 155, 21, 16, "up"),
    pb(76, 155, 21, 16, "dn"),
    pb(98, 155, 36, 16, "12up"),
    pb(133, 155, 36, 16, "12dn"),
    pb(175, 155, 21, 16, "up"),
    pb(195, 155, 21, 16, "dn"),
    pb(217, 155, 36, 16, "12up"),
    pb(252, 155, 36, 16, "12dn"),
];
pub const ADD_CHAN: PushButton = pb(294, 155, 30, 16, "Add");
pub const SUB_CHAN: PushButton = pb(323, 155, 30, 16, "Sub");
pub const ADD_ROW_UP: PushButton = pb(168, 62, 18, 13, "\x01");
pub const ADD_ROW_DOWN: PushButton = pb(185, 62, 18, 13, "\x02");
pub const EDIT_PATT_UP: PushButton = pb(253, 34, 18, 13, "\x01");
pub const EDIT_PATT_DOWN: PushButton = pb(270, 34, 18, 13, "\x02");
pub const PTN_LEN_UP: PushButton = pb(253, 48, 18, 13, "\x01");
pub const PTN_LEN_DOWN: PushButton = pb(270, 48, 18, 13, "\x02");
pub const EXPAND_PATT: PushButton = pb(209, 62, 40, 13, "Expd.");
pub const SHRINK_PATT: PushButton = pb(248, 62, 40, 13, "Srnk.");
pub const BPM_UP: PushButton = pb(168, 34, 18, 13, "\x01");
pub const BPM_DOWN: PushButton = pb(185, 34, 18, 13, "\x02");
pub const SPEED_UP: PushButton = pb(168, 48, 18, 13, "\x01");
pub const SPEED_DOWN: PushButton = pb(185, 48, 18, 13, "\x02");
pub const ADD_UP: PushButton = pb(168, 62, 18, 13, "\x01");
pub const ADD_DOWN: PushButton = pb(185, 62, 18, 13, "\x02");
pub const PATT_UP: PushButton = pb(253, 34, 18, 13, "\x01");
pub const PATT_DOWN: PushButton = pb(270, 34, 18, 13, "\x02");
pub const PATTLEN_UP: PushButton = pb(253, 48, 18, 13, "\x01");
pub const PATTLEN_DOWN: PushButton = pb(270, 48, 18, 13, "\x02");
pub const PATT_EXPAND: PushButton = pb(209, 62, 40, 13, "Expd.");
pub const PATT_SHRINK: PushButton = pb(248, 62, 40, 13, "Srnk.");

// ------ LEFT MENU ------
pub const ABOUT: PushButton = pb(294, 2, 59, 16, "About");
pub const NIBBLES: PushButton = pb(294, 19, 59, 16, "Nibbles");
pub const ZAP: PushButton = pb(294, 36, 59, 16, "Zap");
pub const TRIM: PushButton = pb(294, 53, 59, 16, "Trim");
pub const EXTEND_VIEW: PushButton = pb(294, 70, 59, 16, "Extend");
pub const TRANSPOSE: PushButton = pb(294, 87, 59, 16, "Transps.");
pub const INST_ED_EXT: PushButton = pb(294, 104, 59, 16, "I.E.Ext.");
pub const SMP_ED_EXT: PushButton = pb(294, 121, 59, 16, "S.E.Ext.");
pub const ADV_EDIT: PushButton = pb(294, 138, 59, 16, "Adv. Edit");
pub const ADD_CHANNELS: PushButton = pb(294, 155, 30, 16, "Add");
pub const SUB_CHANNELS: PushButton = pb(323, 155, 30, 16, "Sub");

// ------ RIGHT MENU ------
pub const PLAY_SONG: PushButton = pb(359, 2, 59, 16, "Play sng.");
pub const PLAY_PATT: PushButton = pb(359, 19, 59, 16, "Play ptn.");
pub const STOP: PushButton = pb(359, 36, 59, 16, "Stop");
pub const REC_SONG: PushButton = pb(359, 53, 59, 16, "Rec. sng.");
pub const REC_PATT: PushButton = pb(359, 70, 59, 16, "Rec. ptn.");
pub const DISK_OP: PushButton = pb(359, 87, 59, 16, "Disk op.");
pub const INSTR_ED: PushButton = pb(359, 104, 59, 16, "Instr. Ed.");
pub const SMP_ED: PushButton = pb(359, 121, 59, 16, "Smp. Ed.");
pub const CONFIG: PushButton = pb(359, 138, 59, 16, "Config");
pub const HELP: PushButton = pb(359, 155, 59, 16, "Help");

// ------ INSTRUMENT SWITCHER ------
pub const SAMPLE_LIST_UP: PushButton = pb(566, 99, 18, 13, "\x01");
pub const SAMPLE_LIST_DOWN: PushButton = pb(566, 140, 18, 13, "\x02");
pub const SWAP_BANK: PushButton = PushButton {
    x: 590,
    y: 144,
    w: 39,
    h: 27,
    cap1: "Swap",
    cap2: Some("Bank"),
};

// ------ EXTENDED PATTERN EDITOR widget rects (C updatePatternEditorGUI's
// extended branch, ft2_pattern_ed.c:489-548) ------
pub const POSED_POS_DOWN_EXT: PushButton = pb(55, 38, 18, 13, "\x02");
pub const POSED_PATT_UP_EXT: PushButton = pb(74, 20, 18, 13, "\x01");
pub const POSED_PATT_DOWN_EXT: PushButton = pb(91, 20, 18, 13, "\x02");
pub const POSED_DEL_EXT: PushButton = pb(74, 35, 35, 16, "Del.");
pub const POSED_LEN_UP_EXT: PushButton = pb(180, 3, 18, 13, "\x01");
pub const POSED_LEN_DOWN_EXT: PushButton = pb(197, 3, 18, 13, "\x02");
pub const POSED_REP_UP_EXT: PushButton = pb(180, 17, 18, 13, "\x01");
pub const POSED_REP_DOWN_EXT: PushButton = pb(197, 17, 18, 13, "\x02");
pub const SWAP_BANK_EXT: PushButton = PushButton {
    x: 162,
    y: 35,
    w: 53,
    h: 16,
    cap1: "Swap B.",
    cap2: None,
};
pub const PATT_UP_EXT: PushButton = pb(267, 37, 18, 13, "\x01");
pub const PATT_DOWN_EXT: PushButton = pb(284, 37, 18, 13, "\x02");
pub const PTN_LEN_UP_EXT: PushButton = pb(348, 37, 18, 13, "\x01");
pub const PTN_LEN_DOWN_EXT: PushButton = pb(365, 37, 18, 13, "\x02");
pub const EXIT_EXT_PATT: PushButton = pb(115, 35, 46, 16, "Exit");
/// Every button the extended chrome draws with a pressed frame: the pos-ed
/// arrows, swap, pattern arrows, pattern length, exit and the eight bank
/// buttons. The held-state scan walks this list in extended mode so each of
/// them animates on press like the normal chrome's do.
pub static CHROME_BUTTONS: [&PushButton; 52] = [
    &DISK_OP,
    &PB_LOGO,
    &PB_BADGE,
    &CONFIG,
    &NIBBLES,
    &PLAY_SONG,
    &PLAY_PATT,
    &REC_SONG,
    &REC_PATT,
    &STOP,
    &POSED_POS_UP,
    &POSED_POS_DOWN_EXT,
    &POSED_POS_DOWN,
    &POSED_INS,
    &POSED_DEL,
    &POSED_PATT_UP,
    &POSED_PATT_DOWN_EXT,
    &POSED_PATT_DOWN,
    &POSED_LEN_UP,
    &POSED_LEN_DOWN_EXT,
    &POSED_LEN_DOWN,
    &POSED_REP_UP,
    &POSED_REP_DOWN_EXT,
    &POSED_REP_DOWN,
    &BPM_UP,
    &BPM_DOWN,
    &SPEED_UP,
    &SPEED_DOWN,
    &EDIT_PATT_UP,
    &EDIT_PATT_DOWN,
    &PTN_LEN_UP,
    &PTN_LEN_DOWN,
    &TRANSPOSE,
    &INST_ED_EXT,
    &SMP_ED_EXT,
    &ADV_EDIT,
    &ABOUT_MENU,
    &INST_ED_MENU,
    &HELP,
    &SMP_ED,
    &ADD_CHAN,
    &SUB_CHAN,
    &ADD_ROW_UP,
    &ADD_ROW_DOWN,
    &SAMPLE_LIST_UP,
    &SAMPLE_LIST_DOWN,
    &TRIM,
    &EXTEND_VIEW,
    &EXIT_EXT_PATT,
    &ZAP,
    &EXPAND_PATT,
    &SHRINK_PATT,
];

pub static EXT_CHROME_BUTTONS: [&PushButton; 32] = [
    &POSED_POS_UP,
    &POSED_POS_DOWN_EXT,
    &POSED_INS,
    &POSED_PATT_UP_EXT,
    &POSED_PATT_DOWN_EXT,
    &POSED_DEL_EXT,
    &POSED_LEN_UP_EXT,
    &POSED_LEN_DOWN_EXT,
    &POSED_REP_UP_EXT,
    &POSED_REP_DOWN_EXT,
    &SWAP_BANK_EXT,
    &PATT_UP_EXT,
    &PATT_DOWN_EXT,
    &PTN_LEN_UP_EXT,
    &PTN_LEN_DOWN_EXT,
    &EXIT_EXT_PATT,
    &BANK_BUTTONS_EXT[0],
    &BANK_BUTTONS_EXT[1],
    &BANK_BUTTONS_EXT[2],
    &BANK_BUTTONS_EXT[3],
    &BANK_BUTTONS_EXT[4],
    &BANK_BUTTONS_EXT[5],
    &BANK_BUTTONS_EXT[6],
    &BANK_BUTTONS_EXT[7],
    &BANK_BUTTONS_EXT[8],
    &BANK_BUTTONS_EXT[9],
    &BANK_BUTTONS_EXT[10],
    &BANK_BUTTONS_EXT[11],
    &BANK_BUTTONS_EXT[12],
    &BANK_BUTTONS_EXT[13],
    &BANK_BUTTONS_EXT[14],
    &BANK_BUTTONS_EXT[15],
];
/// C iSwitchExtX/Y/W: bank buttons in two rows of four across the top
pub static BANK_BUTTONS_EXT: [PushButton; 16] = [
    pb(221, 2, 40, 16, "01-08"),
    pb(262, 2, 40, 16, "09-10"),
    pb(303, 2, 40, 16, "11-18"),
    pb(344, 2, 39, 16, "19-20"),
    pb(221, 19, 40, 16, "21-28"),
    pb(262, 19, 40, 16, "29-30"),
    pb(303, 19, 40, 16, "31-38"),
    pb(344, 19, 39, 16, "39-40"),
    pb(221, 2, 40, 16, "41-48"),
    pb(262, 2, 40, 16, "49-50"),
    pb(303, 2, 40, 16, "51-58"),
    pb(344, 2, 39, 16, "59-60"),
    pb(221, 19, 40, 16, "61-68"),
    pb(262, 19, 40, 16, "69-70"),
    pb(303, 19, 40, 16, "71-78"),
    pb(344, 19, 39, 16, "79-80"),
];

/// Instrument bank buttons (01-08 .. 79-80), two columns of eight.
pub static BANK_BUTTONS: [PushButton; 16] = [
    pb(590, 2, 39, 16, "01-08"),
    pb(590, 19, 39, 16, "09-10"),
    pb(590, 36, 39, 16, "11-18"),
    pb(590, 53, 39, 16, "19-20"),
    pb(590, 73, 39, 16, "21-28"),
    pb(590, 90, 39, 16, "29-30"),
    pb(590, 107, 39, 16, "31-38"),
    pb(590, 124, 39, 16, "39-40"),
    pb(590, 2, 39, 16, "41-48"),
    pb(590, 19, 39, 16, "49-50"),
    pb(590, 36, 39, 16, "51-58"),
    pb(590, 53, 39, 16, "59-60"),
    pb(590, 73, 39, 16, "61-68"),
    pb(590, 90, 39, 16, "69-70"),
    pb(590, 107, 39, 16, "71-78"),
    pb(590, 124, 39, 16, "79-80"),
];

/// State the chrome readouts display.
/// which name textbox is being edited: (kind, idx, scroll window, mark)
pub type NameEdit = (u8, usize, usize, Option<(usize, usize)>);

pub struct ChromeState<'a> {
    pub song_pos: u16,
    pub song_length: u16,
    pub loop_start: u16,
    pub orders: &'a [u8],
    pub bpm: u16,
    pub speed: u16,
    pub row_skip: u16,
    pub edit_pattern: u16,
    pub patt_len: u16,
    pub global_vol: u16,
    pub time_h: u8,
    pub time_m: u8,
    pub time_s: u8,
    pub song_name: &'a str,
    pub instr_names: [&'a str; 8],
    pub sample_names: [&'a str; 5],
    /// which name textbox is being edited right now (kind, idx, scroll
    /// window, mark): the name boxes scroll with the caret like C's
    /// textbox family, so the drawer needs the same window the caret uses
    pub name_edit: Option<NameEdit>,
    /// editor.srcInstr / curInstr / instrBankOffset (instrument list selection)
    pub src_instr: u16,
    pub cur_instr: u16,
    /// editor.srcSmp / curSmp / sampleBankOffset (sample list selection)
    pub src_smp: u16,
    pub cur_smp: u16,
    /// editor.instrBankOffset / sampleBankOffset (which bank the lists show)
    pub instr_bank_offset: u16,
    /// editor.instrBankSwapped: which eight bank buttons are visible
    pub instr_bank_swapped: bool,
    /// C extendedPatternEditor: hides the right chrome but re-shows the
    /// normal swap button (ft2_pattern_ed.c:623/656)
    pub extended: bool,
    pub sample_bank_offset: u16,
    /// rect of the mouse-held button (C pushbutton pressed state)
    pub held_btn: Option<[u16; 4]>,
    /// C's hideTopScreen hides the chrome widget classes under the panel
    /// screens (ft2_gui.c:1168-1186); the frameworks, labels and readouts
    /// keep drawing, only the widgets themselves vanish. Filled from
    /// Ft2App::main_controls_live so draw and dispatch read one stack.
    pub live: bool,
    /// C playMode: the status bar shows "> Editing <" etc. (ft2_video.c:1049)
    pub play_mode: u8,
    /// C config.id_FastLogo / id_TritonProd logo+badge variants
    pub logo_type: u8,
    pub badge_type: u8,
}

/// C `drawFramework` (src/ft2_gui.c:922).
pub fn draw_framework(v: &mut Video, x: u16, y: u16, w: u16, h: u16, type1: bool) {
    let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
    // C's call sites pass heights that assume the port's inclusive-edge
    // convention, so the box lines land on y+h-1 / x+w-1
    let (w, h) = (w - 1, h - 1);
    if type1 {
        v.h_line(x, y, w, PAL_DSKTOP1);
        v.v_line(x, y + 1, h - 1, PAL_DSKTOP1);
        v.h_line(x, y + h, w, PAL_DSKTOP2);
        v.v_line(x + w, y, h + 1, PAL_DSKTOP2);
        v.fill_rect(x + 1, y + 1, w - 1, h - 1, PAL_DESKTOP);
    } else {
        v.h_line(x, y, w + 1, PAL_DSKTOP2);
        v.v_line(x, y + 1, h, PAL_DSKTOP2);
        v.h_line(x + 1, y + h, w, PAL_DSKTOP1);
        v.v_line(x + w, y + 1, h - 1, PAL_DSKTOP1);
        // C clearRect = memset 0 = palette index 0 (black)
        v.fill_rect(x + 1, y + 1, w - 1, h - 1, PAL_BCKGRND);
    }
}

/// C setScrollBarThumbCoords horizontal dynamic branch (ft2_scrollbars.c:
/// 213-235): proportional thumb size floored at MIN_THUMB_SIZE, position
/// scaled by end-page over the length, and the right-edge clamp that shrinks
/// the thumb. Returns (thumb_x, thumb_w, original_thumb_size); the drag
/// length uses the pre-MIN size like C's handleScrollBarsWhileMouseDown.
pub fn sb_thumb_h(x: i32, w: i32, pos: i32, page: i32, end: i32) -> (i32, i32, i32) {
    let orig = if end > 0 {
        ((((w as f64 / end as f64) * page as f64) + 0.5) as i32).clamp(1, w)
    } else {
        1
    };
    let mut thumb_w = orig.max(5);
    let scroll_end = x + w;
    let mut thumb_x = if end > page {
        let length = w - thumb_w;
        let span = end - page;
        x + ((length as f64 / span as f64) * pos as f64 + 0.5) as i32
    } else {
        x
    };
    thumb_x = thumb_x.clamp(x, scroll_end - 1);
    if thumb_x + thumb_w > scroll_end {
        thumb_w = scroll_end - thumb_x;
    }
    (thumb_x, thumb_w, orig)
}

/// C setScrollBarThumbCoords fixed-thumb horizontal placement
/// (ft2_scrollbars.c:196-210): the thumb is FIXED_THUMB_SIZE wide and its x
/// is (w - thumb) * pos / end rounded, clamped inside the bar.
pub fn sb_thumb_fixed_h(x: i32, w: i32, pos: i32, end: i32) -> i32 {
    let scroll_end = x + w;
    let thumb_x = if end > 0 {
        x + (((w - 15) as f64 / end as f64) * pos as f64 + 0.5) as i32
    } else {
        x
    };
    thumb_x.clamp(x, scroll_end - 1)
}

/// C handleScrollBarsWhileMouseDown mouse-to-pos mapping: the pointer minus
/// the grab bias, clamped to the bar, scaled by end over the drag length
/// (fixed: w - thumb; dynamic: w + (original - thumb)), rounded like C's
/// (int32)(dTmp + 0.5). `scroll` is the pointer minus the bias.
pub fn sb_pos_from_scroll(scroll: i32, x: i32, w: i32, thumb_w: i32, orig: i32, end: i32, fixed: bool) -> i32 {
    let sp = (scroll - x).clamp(0, w);
    let length = if fixed { w - thumb_w } else { w + (orig - thumb_w) };
    let length = length.max(1);
    ((sp as f64 * end as f64) / length as f64 + 0.5) as i32
}

/// C drawScrollBar fixed-thumb branch (ft2_scrollbars.c:222-243): the thumb
/// is a PAL_BUTTONS block with a 3D bevel - light top-left / dark
/// bottom-right while unpressed, a dark border on all sides while the bar
/// is pressed (C's SCROLLBAR_PRESSED state).
#[allow(clippy::too_many_arguments)]
pub fn draw_scrollbar_fixed_h(v: &mut Video, x: usize, y: usize, w: usize, h: usize, pos: i32, end: i32, pressed: bool) {
    v.fill_rect(x, y, w, h, PAL_BCKGRND);
    let tx = sb_thumb_fixed_h(x as i32, w as i32, pos, end);
    let tw = (15.min(w as i32)).min(w as i32 + x as i32 - tx);
    let ty = y + 1;
    let th = h - 2;
    if tw <= 0 || th == 0 {
        return;
    }
    v.fill_rect(tx as usize, ty, tw as usize, th, PAL_BUTTONS);
    if !pressed {
        v.h_line(tx as usize, ty, (tw - 1) as usize, PAL_BUTTON1);
        v.v_line(tx as usize, ty + 1, th - 2, PAL_BUTTON1);
        v.h_line(tx as usize, ty + th - 1, (tw - 1) as usize, PAL_BUTTON2);
        v.v_line((tx + tw - 1) as usize, ty, th, PAL_BUTTON2);
    } else {
        v.h_line(tx as usize, ty, tw as usize, PAL_BUTTON2);
        v.v_line(tx as usize, ty + 1, th - 1, PAL_BUTTON2);
    }
}

/// C `drawScrollBar` dynamic horizontal thumb (ft2_scrollbars.c:198-257).
#[allow(clippy::too_many_arguments)]
pub fn draw_scrollbar_h(v: &mut Video, x: usize, y: usize, w: usize, h: usize, pos: u32, page: u32, end: u32) {
    v.fill_rect(x, y, w, h, PAL_BCKGRND); // clearRect
    let thumb_y = y + 1;
    let thumb_h = h - 2;
    let scroll_end = x + w;
    let orig = if end > 0 {
        ((((w as f64 / end as f64) * page as f64) + 0.5) as i32).clamp(1, w as i32) as usize
    } else {
        1
    };
    let mut thumb_w = orig.max(5); // MIN_THUMB_SIZE
    let mut thumb_x = if end > page {
        let length = w - thumb_w;
        let span = end - page;
        x + ((length as f64 / span as f64) * pos as f64 + 0.5) as usize
    } else {
        x
    };
    thumb_x = thumb_x.clamp(x, scroll_end - 1);
    if thumb_x + thumb_w > scroll_end {
        thumb_w = scroll_end - thumb_x;
    }
    v.fill_rect(thumb_x, thumb_y, thumb_w, thumb_h, PAL_PATTEXT);
}

/// C drawScrollBar dynamic vertical thumb (src/ft2_scrollbars.c:258+).
#[allow(clippy::too_many_arguments)]
pub fn draw_scrollbar_v(v: &mut Video, x: usize, y: usize, w: usize, h: usize, page: u32, end: u32, pos: u32) {
    v.fill_rect(x, y, w, h, PAL_BCKGRND); // clearRect
    let thumb_x = x + 1;
    let thumb_w = w - 2;
    let (ty, th, _orig) = scrollbar_v_thumb(y, h, page, end, pos);
    v.fill_rect(thumb_x, ty, thumb_w, th, PAL_PATTEXT);
}

/// C's dynamic vertical thumb geometry (ft2_scrollbars.c:266-292): the
/// proportional thumb size (never below MIN_THUMB_SIZE 5), its y from the
/// position span, and the clamps that keep it inside the bar. Returns
/// (thumb_y, thumb_h, original_thumb_size); the drag handler needs all
/// three because C's drag length uses the pre-MIN size.
/// C scrollBarMouseDown grab bias: the press offset inside the thumb when
/// the grab lands on it, or the thumb half when it lands on the track so
/// the thumb centers under the cursor exactly like C
pub fn grab_bias(mouse: i32, thumb: i32, th: i32) -> i32 {
    if mouse >= thumb && mouse < thumb + th {
        mouse - thumb
    } else {
        th / 2
    }
}

pub fn scrollbar_v_thumb(y: usize, h: usize, page: u32, end: u32, pos: u32) -> (usize, usize, usize) {
    let orig = if end > 0 {
        ((((h as f64 / end as f64) * page as f64) + 0.5) as i32).clamp(1, h as i32) as usize
    } else {
        1
    };
    let mut thumb_h = orig.max(5);
    let mut thumb_y = if end > page {
        let length = h.saturating_sub(thumb_h);
        let span = end - page;
        y + ((length as f64 / span as f64) * pos as f64 + 0.5) as usize
    } else {
        y
    };
    thumb_y = thumb_y.clamp(y, y + h.saturating_sub(1));
    if thumb_y + thumb_h > y + h {
        thumb_h = y + h - thumb_y;
    }
    (thumb_y, thumb_h, orig)
}

/// C `drawPushButton` (src/ft2_pushbuttons.c:422), unpressed/pressed states.
pub fn draw_push_button(v: &mut Video, b: &PushButton, pressed: bool) {
    let (x, y, w, h) = (b.x as usize, b.y as usize, b.w as usize, b.h as usize);
    v.fill_rect(x + 1, y + 1, w - 2, h - 2, PAL_BUTTONS);
    v.h_line(x, y, w, PAL_BCKGRND);
    v.h_line(x, y + h - 1, w, PAL_BCKGRND);
    v.v_line(x, y, h, PAL_BCKGRND);
    v.v_line(x + w - 1, y, h, PAL_BCKGRND);
    if !pressed {
        v.h_line(x + 1, y + 1, w - 3, PAL_BUTTON1);
        v.v_line(x + 1, y + 2, h - 4, PAL_BUTTON1);
        v.h_line(x + 1, y + h - 2, w - 2, PAL_BUTTON2);
        v.v_line(x + w - 2, y + 1, h - 3, PAL_BUTTON2);
    } else {
        v.h_line(x + 1, y + 1, w - 2, PAL_BUTTON2);
        v.v_line(x + 1, y + 2, h - 3, PAL_BUTTON2);
    }

    if b.cap1.is_empty() {
        return;
    }

    // sprite-glyph captions (\x01..\x04 arrows, \x05.. small numbers, \x0A disk)
    let bytes = b.cap1.as_bytes();
    if bytes.len() == 1 && bytes[0] < 32 {
        let ch = bytes[0];
        let text_w = match ch {
            0x01 | 0x02 => 6,
            0x03 | 0x04 => 7,
            0x05..=0x0A => 5,
            0x0B => 10,
            _ => 8,
        };
        let mut tx = x + (w - text_w) / 2;
        let mut ty = y + (h - 8) / 2;
        if pressed {
            tx += 1;
            ty += 1;
        }
        let base = (ch as usize - 1) * 8;
        for row in 0..8 {
            for col in 0..text_w {
                if BUTTONGFX_PIXELS[base + col + row * BUTTONGFX_W] != 0 {
                    v.px(tx + col, ty + row, PAL_BTNTEXT);
                }
            }
        }
        return;
    }

    // normal text captions, centered
    let mut ty = y + (h - (FONT1_H - 2)) / 2;
    if let Some(cap2) = b.cap2 {
        let tw = text_width(Font::Font1, cap2);
        let tx = x + (w - tw) / 2;
        let ty2 = ty + 6;
        if pressed {
            v.text_out(Font::Font1, tx + 1, ty2 + 1, PAL_BTNTEXT, cap2);
        } else {
            v.text_out(Font::Font1, tx, ty2, PAL_BTNTEXT, cap2);
        }
        ty = ty.wrapping_sub(5);
    }
    let tw = text_width(Font::Font1, b.cap1);
    let tx = x + (w - tw) / 2;
    if pressed {
        v.text_out(Font::Font1, tx + 1, ty + 1, PAL_BTNTEXT, b.cap1);
    } else {
        v.text_out(Font::Font1, tx, ty, PAL_BTNTEXT, b.cap1);
    }
}

fn dec2(val: u16) -> String {
    format!("{:02}", val.min(99))
}
fn dec3(val: u16) -> String {
    format!("{:03}", val.min(999))
}

/// C `drawPosEdNums` (src/ft2_pattern_ed.c:1980); ext switches to C's
/// extended geometry: 9px rows at 4/13/23/33/42 and taller clears.
fn draw_pos_ed_nums(v: &mut Video, s: &ChromeState, ext: bool) {
    // C clearRect = black for the two order boxes, DESKTOP for the middle row
    if ext {
        v.fill_rect(8, 4, 39, 16, PAL_BCKGRND);
        v.fill_rect(8, 23, 39, 7, PAL_DESKTOP);
        v.fill_rect(8, 33, 39, 16, PAL_BCKGRND);
    } else {
        v.fill_rect(8, 4, 39, 15, PAL_BCKGRND);
        v.fill_rect(8, 22, 39, 7, PAL_DESKTOP);
        v.fill_rect(8, 32, 39, 15, PAL_BCKGRND);
    }
    let song_pos = s.song_pos.min(s.song_length.saturating_sub(1));

    for y in 0..2u16 {
        let entry = song_pos.wrapping_sub(2 - y);
        if entry >= s.song_length || entry as usize >= s.orders.len() {
            continue;
        }
        let py = if ext { 4 + y * 9 } else { 4 + y * 8 };
        v.patt_two_hex_out(8, py as usize, entry as u8, PAL_PATTEXT);
        v.patt_two_hex_out(32, py as usize, s.orders[entry as usize], PAL_PATTEXT);
    }
    let my = if ext { 23 } else { 22 };
    v.patt_two_hex_out(8, my, song_pos as u8, PAL_FORGRND);
    if (song_pos as usize) < s.orders.len() {
        v.patt_two_hex_out(32, my, s.orders[song_pos as usize], PAL_FORGRND);
    }
    for y in 0..2u16 {
        let entry = song_pos + 1 + y;
        if entry >= s.song_length || entry as usize >= s.orders.len() {
            break;
        }
        let py = if ext { 33 + y * 9 } else { 32 + y * 8 };
        v.patt_two_hex_out(8, py as usize, entry as u8, PAL_PATTEXT);
        v.patt_two_hex_out(32, py as usize, s.orders[entry as usize], PAL_PATTEXT);
    }
}

/// The FT2 logo + "by" badge sprite blits (C `drawPushButton` bitmapFlag
/// path via `blitFast`: plain palette-index copies, no colorkey).
pub fn draw_logo_area(v: &mut Video, logo_type: u8, badge_type: u8, held_logo: bool, held_badge: bool) {
    let lbase = ((logo_type as usize) * 2 + held_logo as usize) * 32 * LOGO_BADGES_W;
    for y in 0..32usize {
        for x in 0..LOGO_BADGES_W {
            v.px(112 + x, y, LOGO_BADGES_PIXELS[lbase + y * LOGO_BADGES_W + x]);
        }
    }
    let bbase = ((badge_type as usize) * 2 + held_badge as usize) * 32 * BY_BADGES_W;
    for y in 0..32usize {
        for x in 0..BY_BADGES_W {
            v.px(266 + x, y, BY_BADGES_PIXELS[bbase + y * BY_BADGES_W + x]);
        }
    }
}

/// The full main-screen chrome above the pattern editor (non-extended).
pub fn draw_main_chrome(v: &mut Video, s: &ChromeState, cc: &mut Option<usize>) {
    chrome_pos_ed(v, s);

    // logo + badge (C hideTopScreen hides PB_LOGO/PB_BADGE with the pages)
    if s.live {
        draw_logo_area(v, s.logo_type, s.badge_type, btn_is_held(s.held_btn, &PB_LOGO), btn_is_held(s.held_btn, &PB_BADGE));
    }

    chrome_left_menu(v, s);
    chrome_song_box(v, s);
    chrome_status_bar(v, s);
    chrome_right_menu(v, s);
    chrome_switcher_frame(v, s);
    chrome_name_list(v, s, cc, 0);
    chrome_name_list(v, s, cc, 1);
    chrome_banks_songname(v, s, cc);
}

/// position editor box + buttons + pos scrollbar + songlen/repstart hexes
fn chrome_pos_ed(v: &mut Video, s: &ChromeState) {
    draw_framework(v, 0, 0, 112, 77, true);
    draw_framework(v, 2, 2, 51, 19, false);
    draw_framework(v, 2, 30, 51, 19, false);
    // hideTopLeftMainScreen hides the pos-ed pushbuttons with the top
    // screens; the framework, labels, song-list and hexes keep drawing
    if s.live {
        for b in [
            &POSED_POS_UP,
            &POSED_POS_DOWN,
            &POSED_INS,
            &POSED_PATT_UP,
            &POSED_PATT_DOWN,
            &POSED_DEL,
            &POSED_LEN_UP,
            &POSED_LEN_DOWN,
            &POSED_REP_UP,
            &POSED_REP_DOWN,
        ] {
            draw_push_button(v, b, btn_is_held(s.held_btn, b));
        }
    }
    // runtime end = song length (static table value 5 is overwritten at draw time)
    // C: setScrollBarEnd(SB_POS_ED, (song.songLength - 1) + 5)
    // hideTopLeftMainScreen hides the pos scrollbar with the top-left screens
    if s.live {
        draw_scrollbar_v(v, 55, 15, 18, 21, 5, (s.song_length as u32) + 4, s.song_pos as u32);
    }
    v.text_out_shadow(Font::Font1, 4, 52, PAL_FORGRND, PAL_DSKTOP2, "Songlen.");
    v.text_out_shadow(Font::Font1, 4, 64, PAL_FORGRND, PAL_DSKTOP2, "Repstart");
    draw_pos_ed_nums(v, s, false);
    v.hex_out_bg(59, 52, PAL_FORGRND, PAL_DESKTOP, s.song_length as u32, 2);
    v.hex_out_bg(59, 64, PAL_FORGRND, PAL_DESKTOP, s.loop_start as u32, 2);
}

fn chrome_left_menu(v: &mut Video, s: &ChromeState) {
    // left menu: C hideTopScreen hides these eleven buttons together with
    // the right menu's ten; the framework row itself keeps drawing
    draw_framework(v, 291, 0, 65, 173, true);
    if s.live {
        for b in [
            &ABOUT,
            &NIBBLES,
            &ZAP,
            &TRIM,
            &EXTEND_VIEW,
            &TRANSPOSE,
            &INST_ED_EXT,
            &SMP_ED_EXT,
            &ADV_EDIT,
            &ADD_CHANNELS,
            &SUB_CHANNELS,
        ] {
            draw_push_button(v, b, btn_is_held(s.held_btn, b));
        }
    }
}

/// song/pattern box: BPM/spd/add arrows + ptn/len hexes
fn chrome_song_box(v: &mut Video, s: &ChromeState) {
    // song/pattern box
    draw_framework(v, 112, 32, 94, 45, true);
    draw_framework(v, 206, 32, 85, 45, true);
    // hideTopLeftMainScreen hides the arrow pairs and Expd./Srnk. as well
    if s.live {
        for b in [
            &BPM_UP,
            &BPM_DOWN,
            &SPEED_UP,
            &SPEED_DOWN,
            &ADD_UP,
            &ADD_DOWN,
            &PATT_UP,
            &PATT_DOWN,
            &PATTLEN_UP,
            &PATTLEN_DOWN,
            &PATT_EXPAND,
            &PATT_SHRINK,
        ] {
            draw_push_button(v, b, btn_is_held(s.held_btn, b));
        }
    }
    v.text_out_shadow(Font::Font1, 116, 36, PAL_FORGRND, PAL_DSKTOP2, "BPM");
    v.text_out_shadow(Font::Font1, 116, 50, PAL_FORGRND, PAL_DSKTOP2, "Spd.");
    v.text_out_shadow(Font::Font1, 116, 64, PAL_FORGRND, PAL_DSKTOP2, "Add.");
    v.text_out_shadow(Font::Font1, 210, 36, PAL_FORGRND, PAL_DSKTOP2, "Ptn.");
    v.text_out_shadow(Font::Font1, 210, 50, PAL_FORGRND, PAL_DSKTOP2, "Ln.");
    v.text_out_fixed(Font::Font1, 145, 36, PAL_FORGRND, PAL_DESKTOP, &dec3(s.bpm));
    v.text_out_fixed(Font::Font1, 152, 50, PAL_FORGRND, PAL_DESKTOP, &dec2(s.speed));
    v.text_out_fixed(Font::Font1, 152, 64, PAL_FORGRND, PAL_DESKTOP, &dec2(s.row_skip));
    v.hex_out_bg(237, 36, PAL_FORGRND, PAL_DESKTOP, s.edit_pattern as u32, 2);
    v.hex_out_bg(230, 50, PAL_FORGRND, PAL_DESKTOP, s.patt_len as u32, 3);
}

/// status bar: global volume, mode text, playback time
fn chrome_status_bar(v: &mut Video, s: &ChromeState) {
    // status bar
    draw_framework(v, 0, 77, 291, 15, true);
    v.text_out_shadow(Font::Font1, 4, 80, PAL_FORGRND, PAL_DSKTOP2, "Global volume");
    v.text_out_fixed(Font::Font1, 87, 80, PAL_FORGRND, PAL_DESKTOP, &dec2(s.global_vol));
    // C ft2_video.c:1049: mode text area (101,80,w102): clear a 76px strip
    // and center the string in the area
    {
        let clr_x = 101 + (102 - 76) / 2;
        v.fill_rect(clr_x, 80, 76, 11, PAL_DESKTOP);
        let str = match s.play_mode {
            3 => Some("> Play ptn. <"),
            1 => Some("> Editing <"),
            4 => Some("> Rec. sng. <"),
            5 => Some("> Rec. ptn. <"),
            _ => None,
        };
        if let Some(t) = str {
            let x = 101 + (102 - crate::video::text_width(Font::Font1, t) as i32) / 2;
            v.text_out(Font::Font1, x as usize, 80, PAL_FORGRND, t);
        }
    }
    v.text_out_shadow(Font::Font1, 204, 80, PAL_FORGRND, PAL_DSKTOP2, "Time");
    v.char_out_shadow(Font::Font1, 250, 80, PAL_FORGRND, PAL_DSKTOP2, b':');
    v.char_out_shadow(Font::Font1, 270, 80, PAL_FORGRND, PAL_DSKTOP2, b':');
    // C drawPlaybackTime: textOutFixed at x+0 / x+20 / x+40 with x=235
    v.text_out_fixed(Font::Font1, 235, 80, PAL_FORGRND, PAL_DESKTOP, &dec2(s.time_h as u16));
    v.text_out_fixed(Font::Font1, 255, 80, PAL_FORGRND, PAL_DESKTOP, &dec2(s.time_m as u16));
    v.text_out_fixed(Font::Font1, 275, 80, PAL_FORGRND, PAL_DESKTOP, &dec2(s.time_s as u16));
}

fn chrome_right_menu(v: &mut Video, s: &ChromeState) {
    // right menu: C hideTopScreen (ft2_gui.c:1213 ->
    // hideTopRightMainScreen :1168-1186) hides the ten pushbuttons under
    // every top screen, the top-left residents' set re-shows them via
    // showTopScreen, the extended editor keeps them hidden. The framework
    // row keeps drawing either way. (The 2026-12-15 "always drawn" user
    // order was revoked 2026-12-16 in favour of strict C parity.)
    draw_framework(v, 356, 0, 65, 173, true);
    if s.live {
        for b in [&PLAY_SONG, &PLAY_PATT, &STOP, &REC_SONG, &REC_PATT, &DISK_OP, &INSTR_ED, &SMP_ED, &CONFIG, &HELP] {
            draw_push_button(v, b, btn_is_held(s.held_btn, b));
        }
    }
}

/// instrument switcher frame + sample list arrows
fn chrome_switcher_frame(v: &mut Video, s: &ChromeState) {
    // instrument switcher
    draw_framework(v, 421, 0, 166, 3, true);
    draw_framework(v, 442, 3, 3, 91, true);
    draw_framework(v, 421, 94, 166, 3, true);
    draw_framework(v, 442, 97, 3, 58, true);
    draw_framework(v, 563, 97, 24, 58, true);
    draw_framework(v, 587, 0, 45, 71, true);
    draw_framework(v, 587, 71, 45, 71, true);
    draw_framework(v, 587, 142, 45, 31, true);
    v.fill_rect(421, 3, 21, 91, PAL_BCKGRND);
    v.fill_rect(445, 3, 142, 91, PAL_BCKGRND);
    v.fill_rect(421, 97, 21, 58, PAL_BCKGRND);
    v.fill_rect(445, 97, 118, 58, PAL_BCKGRND);
    // C hideTopRightMainScreen hides the switcher (arrows and its list
    // scrollbar inside hideInstrumentSwitcher) with the right menu
    if s.live {
        draw_push_button(v, &SAMPLE_LIST_UP, btn_is_held(s.held_btn, &SAMPLE_LIST_UP));
        draw_push_button(v, &SAMPLE_LIST_DOWN, btn_is_held(s.held_btn, &SAMPLE_LIST_DOWN));
        draw_scrollbar_v(v, 566, 112, 18, 28, 5, 16, s.sample_bank_offset as u32);
    }
}

/// instrument list (C non-extended branch, src/ft2_pattern_ed.c:2298+)
fn chrome_name_list(v: &mut Video, s: &ChromeState, cc: &mut Option<usize>, kind: u8) {
    let (base_y, rows, y_max, name_w, off, delta) = if kind == 0 {
        (5usize, 8usize, 82usize, 138usize, s.instr_bank_offset, 1u16)
    } else {
        (99, 5, 143, 114, s.sample_bank_offset, 0u16)
    };
    let (name_col_w, list_h) = if kind == 0 { (139, 87) } else { (115, 54) };
    v.fill_rect(424, base_y, 15, list_h, PAL_BCKGRND);
    v.fill_rect(446, base_y, name_col_w, list_h, PAL_BCKGRND);
    let (sel, cur) = if kind == 0 { (s.src_instr, s.cur_instr) } else { (s.src_smp, s.cur_smp) };
    for (sv, hx, hw) in [(sel, 424usize, 15usize), (cur, 446, name_col_w)] {
        if (off..=off + rows as u16).contains(&sv) {
            let y = base_y + ((sv - off - delta) * 11) as usize;
            if (base_y..=y_max).contains(&y) {
                v.fill_rect(hx, y, hw, 10, PAL_BUTTONS);
            }
        }
    }
    let names: &[&str] = if kind == 0 { &s.instr_names } else { &s.sample_names };
    for (i, name) in names.iter().take(rows).enumerate() {
        v.hex_out_fg(424, base_y + i * 11, PAL_FORGRND, (off + delta + i as u16) as u32, 2);
        // name_edit carries the REAL instrument/sample index (C rebinds the
        // box pointer through the bank offset every frame)
        let real = (off + delta) as usize + i;
        let (offs, mark) = match s.name_edit {
            Some((k, j, o, m)) if k == kind && j == real => (o, m),
            _ => (0, None),
        };
        let l = crate::box_text_scrolled(v, 447, base_y + i * 11, name, offs, name_w, PAL_FORGRND, 10, mark);
        if matches!(s.name_edit, Some((k, j, _, _)) if k == kind && j == real) {
            *cc = Some(l);
        }
    }
}

/// bank buttons 1-8 / 9-16 + swap, then the song name box
fn chrome_banks_songname(v: &mut Video, s: &ChromeState, cc: &mut Option<usize>) {
    // C updateInstrumentSwitcher (ft2_pattern_ed.c:2405) shows buttons 1-8
    // unswapped and 9-16 swapped, at shared rects
    let bstart = if s.instr_bank_swapped { 8 } else { 0 };
    for b in BANK_BUTTONS[bstart..bstart + 8].iter() {
        if s.live {
            draw_push_button(v, b, btn_is_held(s.held_btn, b));
        }
    }
    // C patternEditorExtended re-shows only the swap button
    // (showPushButton(PB_SWAP_BANK), ft2_pattern_ed.c:656)
    if s.live || s.extended {
        draw_push_button(v, &SWAP_BANK, btn_is_held(s.held_btn, &SWAP_BANK));
    }

    // song name
    if s.live {
        draw_framework(v, 421, 155, 166, 18, true);
        draw_framework(v, 423, 157, 162, 14, false);
    }
    let (offs, mark) = match s.name_edit {
        Some((2, 0, o, m)) => (o, m),
        _ => (0, None),
    };
    let l = if s.live {
        crate::box_text_scrolled(v, 426, 159, s.song_name, offs, 156, PAL_FORGRND, 12, mark)
    } else {
        0
    };
    if s.live && matches!(s.name_edit, Some((2, 0, _, _))) {
        *cc = Some(l);
    }
}
/// C patternEditorExtended chrome (ft2_pattern_ed.c:630-680): the extended
/// editor's own top area replaces the normal chrome.
pub fn draw_main_chrome_ext(v: &mut Video, s: &ChromeState) {
    draw_framework(v, 0, 0, 112, 53, true);
    draw_framework(v, 112, 0, 106, 33, true);
    draw_framework(v, 112, 33, 106, 20, true);
    draw_framework(v, 218, 0, 168, 53, true);
    draw_framework(v, 2, 2, 51, 20, false);
    draw_framework(v, 2, 31, 51, 20, false);
    for b in [
        &POSED_POS_UP,
        &POSED_POS_DOWN_EXT,
        &POSED_INS,
        &POSED_PATT_UP_EXT,
        &POSED_PATT_DOWN_EXT,
        &POSED_DEL_EXT,
        &POSED_LEN_UP_EXT,
        &POSED_LEN_DOWN_EXT,
        &POSED_REP_UP_EXT,
        &POSED_REP_DOWN_EXT,
    ] {
        draw_push_button(v, b, btn_is_held(s.held_btn, b));
    }
    // C: SB_POS_ED height 23 in the extended editor
    draw_scrollbar_v(v, 55, 15, 18, 23, 5, (s.song_length as u32) + 4, s.song_pos as u32);
    // C drawPosEdNums fills both pos lists in the extended editor too
    draw_pos_ed_nums(v, s, true);
    v.text_out_shadow(Font::Font1, 116, 5, PAL_FORGRND, PAL_DSKTOP2, "Sng.len.");
    v.text_out_shadow(Font::Font1, 116, 19, PAL_FORGRND, PAL_DSKTOP2, "Repst.");
    v.hex_out_fg(165, 5, PAL_FORGRND, s.song_length as u32, 2);
    v.hex_out_fg(165, 19, PAL_FORGRND, s.loop_start as u32, 2);
    draw_push_button(v, &SWAP_BANK_EXT, btn_is_held(s.held_btn, &SWAP_BANK_EXT));
    draw_push_button(v, &PATT_UP_EXT, btn_is_held(s.held_btn, &PATT_UP_EXT));
    draw_push_button(v, &PATT_DOWN_EXT, btn_is_held(s.held_btn, &PATT_DOWN_EXT));
    draw_push_button(v, &PTN_LEN_UP_EXT, btn_is_held(s.held_btn, &PTN_LEN_UP_EXT));
    draw_push_button(v, &PTN_LEN_DOWN_EXT, btn_is_held(s.held_btn, &PTN_LEN_DOWN_EXT));
    draw_push_button(v, &EXIT_EXT_PATT, btn_is_held(s.held_btn, &EXIT_EXT_PATT));
    v.text_out_shadow(Font::Font1, 222, 39, PAL_FORGRND, PAL_DSKTOP2, "Ptn.");
    v.text_out_shadow(Font::Font1, 305, 39, PAL_FORGRND, PAL_DSKTOP2, "Ln.");
    v.hex_out_bg(252, 39, PAL_FORGRND, PAL_DESKTOP, s.edit_pattern as u32, 2);
    v.hex_out_bg(326, 39, PAL_FORGRND, PAL_DESKTOP, s.patt_len as u32, 3);
    // C patternEditorExtended shows only the pos-ed / switcher / exit
    // buttons: hideTopScreen plus its showPushButton list excludes the whole
    // menu stack, so drawing it here overwrote the banks and the Ptn./Ln.
    // fields with the normal column's faces
    // status row
    draw_framework(v, 0, 53, 632, 15, true);
    v.text_out_shadow(Font::Font1, 4, 56, PAL_FORGRND, PAL_DSKTOP2, "Global volume");
    v.text_out_fixed(Font::Font1, 87, 56, PAL_FORGRND, PAL_DESKTOP, &dec2(s.global_vol));
    // C ft2_video.c:1060: the extended editor moves the mode text to y=56
    // with a 443px centering area
    {
        let clr_x = 101 + (443 - 76) / 2;
        v.fill_rect(clr_x, 56, 76, 11, PAL_DESKTOP);
        let str = match s.play_mode {
            3 => Some("> Play ptn. <"),
            1 => Some("> Editing <"),
            4 => Some("> Rec. sng. <"),
            5 => Some("> Rec. ptn. <"),
            _ => None,
        };
        if let Some(t) = str {
            let x = 101 + (443 - crate::video::text_width(Font::Font1, t) as i32) / 2;
            v.text_out(Font::Font1, x as usize, 56, PAL_FORGRND, t);
        }
    }
    v.text_out_shadow(Font::Font1, 545, 56, PAL_FORGRND, PAL_DSKTOP2, "Time");
    v.char_out_shadow(Font::Font1, 591, 56, PAL_FORGRND, PAL_DSKTOP2, b':');
    v.char_out_shadow(Font::Font1, 611, 56, PAL_FORGRND, PAL_DSKTOP2, b':');
    v.text_out_fixed(Font::Font1, 576, 56, PAL_FORGRND, PAL_DESKTOP, &dec2(s.time_h as u16));
    v.text_out_fixed(Font::Font1, 596, 56, PAL_FORGRND, PAL_DESKTOP, &dec2(s.time_m as u16));
    v.text_out_fixed(Font::Font1, 616, 56, PAL_FORGRND, PAL_DESKTOP, &dec2(s.time_s as u16));
    // instrument switcher: C showInstrumentSwitcher frames the list pair
    // with four type-1 strips and clears the two 120px boxes before
    // updateInstrumentSwitcher paints highlights, indices and names
    draw_framework(v, 386, 0, 246, 3, true);
    draw_framework(v, 506, 3, 3, 47, true);
    draw_framework(v, 386, 50, 246, 3, true);
    draw_framework(v, 629, 3, 3, 47, true);
    v.fill_rect(386, 3, 120, 47, PAL_BCKGRND);
    v.fill_rect(509, 3, 120, 47, PAL_BCKGRND);
    // C clears 388/511 x 116 x 43, marks the src
    // instrument with a 15px box over its index and the dst name box with
    // 98px, indices at 388/511 and names in the repositioned textboxes
    v.fill_rect(388, 5, 116, 43, PAL_BCKGRND);
    v.fill_rect(511, 5, 116, 43, PAL_BCKGRND);
    let ioff = s.instr_bank_offset;
    if (ioff..=ioff + 8).contains(&s.src_instr) {
        let y = 5 + ((s.src_instr - ioff - 1) * 11) as i32;
        if (5..=82).contains(&y) {
            if y <= 47 {
                v.fill_rect(388, y as usize, 15, 10, PAL_BUTTONS);
            } else {
                v.fill_rect(511, (y - 44) as usize, 15, 10, PAL_BUTTONS);
            }
        }
    }
    if (ioff..=ioff + 8).contains(&s.cur_instr) {
        let y = 5 + ((s.cur_instr - ioff - 1) * 11) as i32;
        if (5..=82).contains(&y) {
            if y <= 47 {
                v.fill_rect(406, y as usize, 98, 10, PAL_BUTTONS);
            } else {
                v.fill_rect(529, (y - 44) as usize, 98, 10, PAL_BUTTONS);
            }
        }
    }
    for (i, name) in s.instr_names.iter().take(4).enumerate() {
        let y = 5 + i * 11;
        v.hex_out_fg(388, y, PAL_FORGRND, (1 + ioff + i as u16) as u32, 2);
        // C draws the names through the repositioned textboxes (w 99, tx 1),
        // whose blitClipX keeps them inside the box: clip the same way
        crate::box_text_scrolled(v, 407, y, name, 0, 97, PAL_FORGRND, 10, None);
    }
    for (i, name) in s.instr_names.iter().skip(4).take(4).enumerate() {
        let y = 5 + i * 11;
        v.hex_out_fg(511, y, PAL_FORGRND, (5 + ioff + i as u16) as u32, 2);
        crate::box_text_scrolled(v, 530, y, name, 0, 97, PAL_FORGRND, 10, None);
    }
    let bstart = if s.instr_bank_swapped { 8 } else { 0 };
    for b in BANK_BUTTONS_EXT[bstart..bstart + 8].iter() {
        draw_push_button(v, b, btn_is_held(s.held_btn, b));
    }
    // C patternEditorExtended re-shows PB_SWAP_BANK repositioned to
    // (162,35,53,16) with the caption "Swap B." (ft2_pattern_ed.c:518-521,
    // 656) while the bank numbers stay hidden
    draw_push_button(v, &SWAP_BANK_EXT, btn_is_held(s.held_btn, &SWAP_BANK_EXT));
}

/// Every clickable pushbutton in the app, for pressed-state hit-testing.
/// C trim screen Calculate/Trim buttons (drawTrimScreen)
pub const TRIM_BUTTONS: [PushButton; 2] = [
    PushButton {
        x: 139,
        y: 155,
        w: 74,
        h: 16,
        cap1: "Calculate",
        cap2: None,
    },
    PushButton {
        x: 214,
        y: 155,
        w: 74,
        h: 16,
        cap1: "Trim",
        cap2: None,
    },
];

pub static ALL_BUTTONS: [&PushButton; 243] = [
    &PB_LOGO,
    &PB_BADGE,
    &POSED_POS_UP,
    &POSED_POS_DOWN,
    &POSED_INS,
    &POSED_PATT_UP,
    &POSED_PATT_DOWN,
    &POSED_DEL,
    &POSED_LEN_UP,
    &POSED_LEN_DOWN,
    &POSED_REP_UP,
    &POSED_REP_DOWN,
    &TRANSPS_MENU,
    &INST_ED_MENU,
    &ABOUT_MENU,
    &EXIT_ABOUT,
    &ADD_CHAN,
    &SUB_CHAN,
    &ADD_ROW_UP,
    &ADD_ROW_DOWN,
    &EDIT_PATT_UP,
    &EDIT_PATT_DOWN,
    &PTN_LEN_UP,
    &PTN_LEN_DOWN,
    &EXPAND_PATT,
    &SHRINK_PATT,
    &BPM_UP,
    &BPM_DOWN,
    &SPEED_UP,
    &SPEED_DOWN,
    &ADD_UP,
    &ADD_DOWN,
    &PATT_UP,
    &PATT_DOWN,
    &PATTLEN_UP,
    &PATTLEN_DOWN,
    &PATT_EXPAND,
    &PATT_SHRINK,
    &ABOUT,
    &NIBBLES,
    &ZAP,
    &TRIM,
    &EXTEND_VIEW,
    &TRANSPOSE,
    &INST_ED_EXT,
    &SMP_ED_EXT,
    &ADV_EDIT,
    &ADD_CHANNELS,
    &SUB_CHANNELS,
    &PLAY_SONG,
    &PLAY_PATT,
    &STOP,
    &REC_SONG,
    &REC_PATT,
    &DISK_OP,
    &INSTR_ED,
    &SMP_ED,
    &CONFIG,
    &HELP,
    &SAMPLE_LIST_UP,
    &SAMPLE_LIST_DOWN,
    &BANK_BUTTONS[0],
    &BANK_BUTTONS[1],
    &BANK_BUTTONS[2],
    &BANK_BUTTONS[3],
    &BANK_BUTTONS[4],
    &BANK_BUTTONS[5],
    &BANK_BUTTONS[6],
    &BANK_BUTTONS[7],
    &BANK_BUTTONS[8],
    &BANK_BUTTONS[9],
    &BANK_BUTTONS[10],
    &BANK_BUTTONS[11],
    &BANK_BUTTONS[12],
    &BANK_BUTTONS[13],
    &BANK_BUTTONS[14],
    &BANK_BUTTONS[15],
    &TRANSP_BUTTONS[0],
    &TRANSP_BUTTONS[1],
    &TRANSP_BUTTONS[2],
    &TRANSP_BUTTONS[3],
    &TRANSP_BUTTONS[4],
    &TRANSP_BUTTONS[5],
    &TRANSP_BUTTONS[6],
    &TRANSP_BUTTONS[7],
    &TRANSP_BUTTONS[8],
    &TRANSP_BUTTONS[9],
    &TRANSP_BUTTONS[10],
    &TRANSP_BUTTONS[11],
    &TRANSP_BUTTONS[12],
    &TRANSP_BUTTONS[13],
    &TRANSP_BUTTONS[14],
    &TRANSP_BUTTONS[15],
    &TRANSP_BUTTONS[16],
    &TRANSP_BUTTONS[17],
    &TRANSP_BUTTONS[18],
    &TRANSP_BUTTONS[19],
    &TRANSP_BUTTONS[20],
    &TRANSP_BUTTONS[21],
    &TRANSP_BUTTONS[22],
    &TRANSP_BUTTONS[23],
    &TRANSP_BUTTONS[24],
    &TRANSP_BUTTONS[25],
    &TRANSP_BUTTONS[26],
    &TRANSP_BUTTONS[27],
    &TRANSP_BUTTONS[28],
    &TRANSP_BUTTONS[29],
    &TRANSP_BUTTONS[30],
    &TRANSP_BUTTONS[31],
    &crate::inst_ed::INST_BUTTONS[0],
    &crate::inst_ed::INST_BUTTONS[1],
    &crate::inst_ed::INST_BUTTONS[2],
    &crate::inst_ed::INST_BUTTONS[3],
    &crate::inst_ed::INST_BUTTONS[4],
    &crate::inst_ed::INST_BUTTONS[5],
    &crate::inst_ed::INST_BUTTONS[6],
    &crate::inst_ed::INST_BUTTONS[7],
    &crate::inst_ed::INST_BUTTONS[8],
    &crate::inst_ed::INST_BUTTONS[9],
    &crate::inst_ed::INST_BUTTONS[10],
    &crate::inst_ed::INST_BUTTONS[11],
    &crate::inst_ed::INST_BUTTONS[12],
    &crate::inst_ed::INST_BUTTONS[13],
    &crate::inst_ed::INST_BUTTONS[14],
    &crate::inst_ed::INST_BUTTONS[15],
    &crate::inst_ed::INST_BUTTONS[16],
    &crate::inst_ed::INST_BUTTONS[17],
    &crate::inst_ed::INST_BUTTONS[18],
    &crate::inst_ed::INST_BUTTONS[19],
    &crate::inst_ed::INST_BUTTONS[20],
    &crate::inst_ed::INST_BUTTONS[21],
    &crate::inst_ed::INST_BUTTONS[22],
    &crate::inst_ed::INST_BUTTONS[23],
    &crate::inst_ed::INST_BUTTONS[24],
    &crate::inst_ed::INST_BUTTONS[25],
    &crate::inst_ed::INST_BUTTONS[26],
    &crate::inst_ed::INST_BUTTONS[27],
    &crate::inst_ed::INST_BUTTONS[28],
    &crate::inst_ed::INST_BUTTONS[29],
    &crate::inst_ed::INST_BUTTONS[30],
    &crate::inst_ed::INST_BUTTONS[31],
    &crate::inst_ed::INST_BUTTONS[32],
    &crate::inst_ed::INST_BUTTONS[33],
    &crate::inst_ed::INST_BUTTONS[34],
    &crate::inst_ed::INST_BUTTONS[35],
    &crate::inst_ed::INST_BUTTONS[36],
    &crate::inst_ed::INST_BUTTONS[37],
    &crate::inst_ed::INST_BUTTONS[38],
    &crate::inst_ed::INST_BUTTONS[39],
    &crate::inst_ed::INST_BUTTONS[40],
    &crate::inst_ed::INST_BUTTONS[41],
    &crate::inst_ed::INST_BUTTONS[42],
    &crate::inst_ed::INST_BUTTONS[43],
    &crate::inst_ed::INST_BUTTONS[44],
    &crate::inst_ed::INST_BUTTONS[45],
    &crate::inst_ed::INST_BUTTONS[46],
    &crate::help::HELP_EXIT,
    &crate::help::HELP_SCROLL_UP,
    &crate::help::HELP_SCROLL_DOWN,
    &crate::samp_ed::VOL_APPLY,
    &crate::samp_ed::VOL_GETMAX,
    &crate::samp_ed::VOL_EXIT,
    &crate::samp_ed::VOL_ARROWS[0],
    &crate::samp_ed::VOL_ARROWS[1],
    &crate::samp_ed::VOL_ARROWS[2],
    &crate::samp_ed::VOL_ARROWS[3],
    // C's pushButtons table covers every screen; the universe list keeps
    // each screen's buttons in the pressed-state hit test
    &crate::samp_ed::SAMP_BUTTONS[0],
    &crate::samp_ed::SAMP_BUTTONS[1],
    &crate::samp_ed::SAMP_BUTTONS[2],
    &crate::samp_ed::SAMP_BUTTONS[3],
    &crate::samp_ed::SAMP_BUTTONS[4],
    &crate::samp_ed::SAMP_BUTTONS[5],
    &crate::samp_ed::SAMP_BUTTONS[6],
    &crate::samp_ed::SAMP_BUTTONS[7],
    &crate::samp_ed::SAMP_BUTTONS[8],
    &crate::samp_ed::SAMP_BUTTONS[9],
    &crate::samp_ed::SAMP_BUTTONS[10],
    &crate::samp_ed::SAMP_BUTTONS[11],
    &crate::samp_ed::SAMP_BUTTONS[12],
    &crate::samp_ed::SAMP_BUTTONS[13],
    &crate::samp_ed::SAMP_BUTTONS[14],
    &crate::samp_ed::SAMP_BUTTONS[15],
    &crate::samp_ed::SAMP_BUTTONS[16],
    &crate::samp_ed::SAMP_BUTTONS[17],
    &crate::samp_ed::SAMP_BUTTONS[18],
    &crate::samp_ed::SAMP_BUTTONS[19],
    &crate::samp_ed::SAMP_BUTTONS[20],
    &crate::samp_ed::SAMP_BUTTONS[21],
    &crate::samp_ed::SAMP_BUTTONS[22],
    &crate::samp_ed::SAMP_BUTTONS[23],
    &crate::samp_ed::SAMP_BUTTONS[24],
    &crate::samp_ed::SAMP_BUTTONS[25],
    &crate::samp_ed::SAMP_BUTTONS[26],
    &crate::pattern::ADV_REMAP_BUTTONS[0],
    &crate::pattern::ADV_REMAP_BUTTONS[1],
    &crate::pattern::ADV_REMAP_BUTTONS[2],
    &crate::pattern::ADV_REMAP_BUTTONS[3],
    &crate::pattern::SE_EXT_BUTTONS[0],
    &crate::pattern::SE_EXT_BUTTONS[1],
    &crate::pattern::SE_EXT_BUTTONS[2],
    &crate::pattern::SE_EXT_BUTTONS[3],
    &crate::pattern::SE_EXT_BUTTONS[4],
    &crate::pattern::SE_EXT_BUTTONS[5],
    &crate::pattern::SE_EXT_BUTTONS[6],
    &crate::pattern::SE_EXT_BUTTONS[7],
    &crate::pattern::SE_EXT_BUTTONS[8],
    &crate::pattern::SE_EXT_BUTTONS[9],
    &crate::pattern::SE_EXT_BUTTONS[10],
    &crate::pattern::SE_EXT_BUTTONS[11],
    &crate::pattern::IE_EXT_MIDI_ARROWS[0],
    &crate::pattern::IE_EXT_MIDI_ARROWS[1],
    &crate::pattern::IE_EXT_MIDI_ARROWS[2],
    &crate::pattern::IE_EXT_MIDI_ARROWS[3],
    &crate::pattern::IE_EXT_MIDI_ARROWS[4],
    &crate::pattern::IE_EXT_MIDI_ARROWS[5],
    &crate::smp_tools::RES_BUTTONS[0],
    &crate::smp_tools::RES_BUTTONS[1],
    &crate::smp_tools::RES_BUTTONS[2],
    &crate::smp_tools::RES_BUTTONS[3],
    &crate::smp_tools::ECHO_BUTTONS[0],
    &crate::smp_tools::ECHO_BUTTONS[1],
    &crate::smp_tools::ECHO_BUTTONS[2],
    &crate::smp_tools::ECHO_BUTTONS[3],
    &crate::smp_tools::ECHO_BUTTONS[4],
    &crate::smp_tools::ECHO_BUTTONS[5],
    &crate::smp_tools::ECHO_BUTTONS[6],
    &crate::smp_tools::ECHO_BUTTONS[7],
    &crate::smp_tools::MIX_BUTTONS[0],
    &crate::smp_tools::MIX_BUTTONS[1],
    &crate::smp_tools::MIX_BUTTONS[2],
    &crate::smp_tools::MIX_BUTTONS[3],
    &crate::wav::WAV_BUTTONS[0],
    &crate::wav::WAV_BUTTONS[1],
    &crate::wav::WAV_BUTTONS[2],
    &crate::wav::WAV_BUTTONS[3],
    &crate::wav::WAV_BUTTONS[4],
    &crate::wav::WAV_BUTTONS[5],
    &crate::wav::WAV_BUTTONS[6],
    &crate::wav::WAV_BUTTONS[7],
    &crate::wav::WAV_BUTTONS[8],
    &crate::wav::WAV_BUTTONS[9],
    &TRIM_BUTTONS[0],
    &TRIM_BUTTONS[1],
];

/// Pressed-state test: C pushbuttons stay visually pressed while
/// the mouse is held over them.
pub fn btn_is_held(held: Option<[u16; 4]>, b: &PushButton) -> bool {
    held == Some([b.x, b.y, b.w, b.h])
}

/// C checkboxes and radios carry a pressed frame too (ft2_checkboxes.c:152
/// adds one sprite row while CHECKBOX_PRESSED; ft2_radiobuttons.h:205-207
/// makes RADIOBUTTON_PRESSED its own frame). They are not pushbuttons, so
/// the held scan matches these raw rects instead of the button tables.
pub fn rect_held(held: Option<[u16; 4]>, r: [u16; 4]) -> bool {
    held == Some(r)
}
