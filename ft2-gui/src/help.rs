//! Help screen — port of C's ft2_help.c: the helpData blob parsed per
//! subject into helpRec lines (word wrap, @L/@X/@C/@T control codes), the
//! writeHelp draw with big-font half-glyph records, subject radios, scroll
//! buttons and the vertical scrollbar.

use crate::framework::{draw_framework, draw_push_button, draw_scrollbar_v, PushButton};
use crate::gfxdata::{FONT2_PIXELS, FONT2_WIDTHS};
use crate::video::{Font, Video, PAL_BCKGRND, PAL_BUTTONS, PAL_DSKTOP2, PAL_FORGRND};

const HELP_LINE_HEIGHT: i32 = 11;
const HELP_COLUMN: i32 = 135;
const HELP_WIDTH: i32 = 596 - HELP_COLUMN;
const HELP_LINES: i32 = 15;
const MAX_HELP_LINES: usize = 768;

/// C helpRec: one laid-out help text line.
#[derive(Clone, Debug)]
pub struct HelpRec {
    pub x_pos: i16,
    pub color: u8,
    pub big: bool,
    pub no_line: bool,
    pub text: String,
}

const fn pb(x: u16, y: u16, w: u16, h: u16, cap1: &'static str) -> PushButton {
    PushButton { x, y, w, h, cap1, cap2: None }
}

pub const HELP_EXIT: PushButton = pb(3, 155, 59, 16, "Exit");
pub const HELP_SCROLL_UP: PushButton = pb(611, 2, 18, 13, "\x01");
pub const HELP_SCROLL_DOWN: PushButton = pb(611, 158, 18, 13, "\x02");

/// C radioButtons[] RB_GROUP_HELP: (x, y, w) circles + label rows.
pub const HELP_RADIOS: [(u16, u16, u16); 6] = [(5, 18, 69), (5, 34, 60), (5, 50, 86), (5, 66, 109), (5, 82, 101), (5, 98, 86)];

pub const HELP_SCROLLBAR: (u16, u16, u16, u16) = (611, 15, 18, 143);

/// Screen state: C fHlp_Num / fHlp_Line / subjLen / subjPtrArr.
#[derive(Default)]
pub struct HelpState {
    pub subj: usize,
    pub line: i32,
    pub recs: Vec<Vec<HelpRec>>,
}

impl HelpState {
    /// C initFTHelp: readHelp + setHelpSubject(0).
    pub fn new(v: &Video) -> Self {
        Self {
            subj: 0,
            line: 0,
            recs: parse_help(v, &crate::help_data::HELP_DATA),
        }
    }
}

// ---------------------------------------------------------------------------
// Blob parsing (C readHelp, ft2_help.c:104)
// ---------------------------------------------------------------------------

fn control_code_to_num(s: &[u8]) -> i32 {
    let d = |i: usize| (s[i].wrapping_sub(b'0') % 10) as i32;
    d(0) * 100 + d(1) * 10 + d(2)
}

fn ltrim(s: &str) -> &str {
    let t = s.trim_start_matches(' ');
    if t.is_empty() {
        ""
    } else {
        t
    }
}

fn rtrim(s: &str) -> &str {
    s.trim_end_matches(' ')
}

fn text_width_f1(_v: &Video, s: &str) -> i32 {
    crate::video::text_width(Font::Font1, s) as i32
}

/// C textNWidth: width of the first n characters.
fn text_n_width(v: &Video, s: &str, n: usize) -> i32 {
    let take = s.char_indices().nth(n).map(|(i, _)| i).unwrap_or(s.len());
    text_width_f1(v, &s[..take])
}

pub fn parse_help(_v: &Video, data: &[u8]) -> Vec<Vec<HelpRec>> {
    let mut subjects: Vec<Vec<HelpRec>> = Vec::new();
    let mut pos = 0usize;
    // line iterator: length-prefixed lines
    loop {
        if pos >= data.len() {
            break;
        }
        let len = data[pos] as usize;
        pos += 1;
        if pos + len > data.len() {
            break;
        }
        let line = String::from_utf8_lossy(&data[pos..pos + len]).to_string();
        pos += len;

        if subjects.len() >= 6 {
            break; // MAX_SUBJ covers the six real subjects
        }
        if line.starts_with("END") {
            continue;
        }
        // subject body starts here; gather lines until END
        let mut s = line;
        let mut subj_recs: Vec<HelpRec> = Vec::new();
        let mut s2 = String::new();
        let mut curr_column: i16 = 0;
        let mut curr_color: u8 = PAL_FORGRND;
        loop {
            if s.starts_with(';') {
                // comment line: read next
                if pos >= data.len() {
                    break;
                }
                let len2 = data[pos] as usize;
                pos += 1;
                if pos + len2 > data.len() {
                    break;
                }
                s = String::from_utf8_lossy(&data[pos..pos + len2]).to_string();
                pos += len2;
                continue;
            }
            if s.starts_with("END") {
                break;
            }
            let b = s.as_bytes();
            if b.len() >= 2 && b[0] == b'@' && b[1] == b'L' {
                // @L big font: flush, build the big record
                add_text(&mut subj_recs, curr_column, curr_color, &mut s2, _v);
                let rest = &s[2..];
                let mut rest = rest.to_string();
                let rb = rest.as_bytes();
                if rb.len() >= 5 && rb[0] == b'@' && rb[1] == b'X' {
                    curr_column = control_code_to_num(&rb[2..]) as i16;
                    rest = rest[5..].to_string();
                }
                let rb = rest.as_bytes();
                if rb.len() >= 5 && rb[0] == b'@' && rb[1] == b'C' {
                    let c = control_code_to_num(&rb[2..]);
                    curr_color = if c < 2 { PAL_FORGRND } else { PAL_BUTTONS };
                    rest = rest[5..].to_string();
                }
                subj_recs.push(HelpRec {
                    x_pos: curr_column,
                    color: curr_color,
                    big: true,
                    no_line: false,
                    text: rest.clone(),
                });
                subj_recs.push(HelpRec {
                    x_pos: 0,
                    color: curr_color,
                    big: false,
                    no_line: true,
                    text: rest,
                });
            } else {
                if b.first() == Some(&b'>') {
                    add_text(&mut subj_recs, curr_column, curr_color, &mut s2, _v);
                    s = s[1..].to_string();
                }
                let rb = s.as_bytes();
                if rb.len() >= 5 && rb[0] == b'@' && rb[1] == b'X' {
                    curr_column = control_code_to_num(&rb[2..]) as i16;
                    s = s[5..].to_string();
                }
                let rb = s.as_bytes();
                if rb.len() >= 5 && rb[0] == b'@' && rb[1] == b'C' {
                    let c = control_code_to_num(&rb[2..]);
                    curr_color = if c < 2 { PAL_FORGRND } else { PAL_BUTTONS };
                    s = s[5..].to_string();
                }
                let t = ltrim(rtrim(&s)).to_string();
                if t.is_empty() {
                    add_text(&mut subj_recs, curr_column, curr_color, &mut s2, _v);
                    s2 = " ".to_string();
                    add_text(&mut subj_recs, curr_column, curr_color, &mut s2, _v);
                    s = String::new();
                } else {
                    s = t;
                }
                // word-wrap loop with @T absolute-position spacers
                let s_len = s.len();
                let mut off = 0usize;
                while off < s_len {
                    let rest = &s[off..];
                    let mut i = rest.find(' ').unwrap_or(rest.len());
                    i += 1;
                    let word = &rest[..i.min(rest.len())];
                    let rb = rest.as_bytes();
                    if rb.len() >= 5 && rb[0] == b'@' && rb[1] == b'T' {
                        let k = control_code_to_num(&rb[2..]);
                        off += 5;
                        // pad s2 with spaces until text width reaches k
                        while text_width_f1(_v, &s2) + text_width_f1(_v, " ") + 1 < k - curr_column as i32 {
                            s2.push(' ');
                        }
                        let b = text_width_f1(_v, &s2) + 1;
                        if b < k - curr_column as i32 {
                            for _ in 0..(k - b - curr_column as i32) {
                                s2.push('\u{7f}'); // one-pixel spacer glyph
                            }
                        }
                        continue;
                    }
                    if text_width_f1(_v, &s2) + text_n_width(_v, word, i) + 2 > HELP_WIDTH - curr_column as i32 {
                        add_text(&mut subj_recs, curr_column, curr_color, &mut s2, _v);
                    }
                    s2.push_str(word);
                    off += i;
                    if off >= s_len {
                        s2.push(' ');
                    }
                }
            }
            if subj_recs.len() >= MAX_HELP_LINES || pos >= data.len() {
                break;
            }
            let len2 = data[pos] as usize;
            pos += 1;
            if pos + len2 > data.len() {
                break;
            }
            s = String::from_utf8_lossy(&data[pos..pos + len2]).to_string();
            pos += len2;
        }
        subjects.push(subj_recs);
    }
    subjects
}

/// C addText: flush the wrapped buffer into a record (empty buffer no-ops and
/// clears it).
fn add_text(recs: &mut Vec<HelpRec>, x_pos: i16, color: u8, s2: &mut String, _v: &Video) {
    if s2.is_empty() {
        return;
    }
    recs.push(HelpRec {
        x_pos,
        color,
        big: false,
        no_line: false,
        text: std::mem::take(s2),
    });
}

// ---------------------------------------------------------------------------
// Drawing (C writeHelp + bigTextOutHalf)
// ---------------------------------------------------------------------------

fn big_text_out_half(v: &mut Video, x_pos: i32, y_pos: i32, color: u8, lower_half: bool, text: &str) {
    let mut curr_x = x_pos;
    for ch in text.chars() {
        let chr = (ch as u8) & 0x7F;
        if chr == 0 {
            break;
        }
        if chr != b' ' {
            // C: !lowerHalf starts the source at row FONT2_CHAR_H/2, i.e.
            // draws the bottom half of the 20-row glyph
            let start_row = if lower_half { 0usize } else { 10usize };
            let base = chr as usize * 16;
            for row in 0..10usize {
                for col in 0..16usize {
                    if FONT2_PIXELS[base + col + (start_row + row) * 2048] != 0 {
                        v.px((curr_x + col as i32) as usize, (y_pos + row as i32) as usize, color);
                    }
                }
            }
        }
        curr_x += FONT2_WIDTHS[chr as usize] as i32;
    }
}

/// Draw the help screen chrome + content over the main chrome region.
pub fn draw_help_screen(v: &mut Video, st: &HelpState, held: Option<[u16; 4]>) {
    draw_framework(v, 0, 0, 128, 173, true);
    draw_framework(v, 128, 0, 504, 173, true);
    draw_framework(v, 130, 2, 479, 169, false);

    draw_push_button(v, &HELP_EXIT, crate::framework::btn_is_held(held, &HELP_EXIT));
    draw_push_button(v, &HELP_SCROLL_UP, crate::framework::btn_is_held(held, &HELP_SCROLL_UP));
    draw_push_button(v, &HELP_SCROLL_DOWN, crate::framework::btn_is_held(held, &HELP_SCROLL_DOWN));

    // subject radios (C showRadioButtonGroup RB_GROUP_HELP)
    for (i, &(x, y, w)) in HELP_RADIOS.iter().take(6).enumerate() {
        crate::inst_ed::draw_radio(v, x as usize, y as usize, i == st.subj, crate::framework::rect_held(held, [x, y, w, 11]));
    }

    v.text_out_shadow(Font::Font1, 4, 4, PAL_FORGRND, PAL_DSKTOP2, "Subjects:");
    v.text_out_shadow(Font::Font1, 21, 19, PAL_FORGRND, PAL_DSKTOP2, "Features");
    v.text_out_shadow(Font::Font1, 21, 35, PAL_FORGRND, PAL_DSKTOP2, "Effects");
    v.text_out_shadow(Font::Font1, 21, 51, PAL_FORGRND, PAL_DSKTOP2, "Keybindings");
    v.text_out_shadow(Font::Font1, 21, 67, PAL_FORGRND, PAL_DSKTOP2, "How to use FT2");
    v.text_out_shadow(Font::Font1, 21, 83, PAL_FORGRND, PAL_DSKTOP2, "Problems/FAQ");
    v.text_out_shadow(Font::Font1, 21, 99, PAL_FORGRND, PAL_DSKTOP2, "Known bugs");

    let subj_len = st.recs.get(st.subj).map(|r| r.len()).unwrap_or(0) as i32;
    let page = 15u32;
    let end = subj_len.max(1) as u32;
    let pos = st.line.clamp(0, subj_len.max(1)) as u32;
    draw_scrollbar_v(
        v,
        HELP_SCROLLBAR.0 as usize,
        HELP_SCROLLBAR.1 as usize,
        HELP_SCROLLBAR.2 as usize,
        HELP_SCROLLBAR.3 as usize,
        page,
        end,
        pos,
    );

    // writeHelp
    let recs = match st.recs.get(st.subj) {
        Some(r) => r,
        None => return,
    };
    let mut i = 0i32;
    while i < HELP_LINES {
        let k = i + st.line;
        if k >= subj_len {
            break;
        }
        let y = 5 + i * HELP_LINE_HEIGHT;
        v.fill_rect(HELP_COLUMN as usize, y as usize, HELP_WIDTH as usize, HELP_LINE_HEIGHT as usize, PAL_BCKGRND);
        let rec = &recs[k as usize];
        if rec.no_line {
            if i == 0 && k > 0 {
                let prev = &recs[(k - 1) as usize];
                big_text_out_half(v, HELP_COLUMN + prev.x_pos as i32, y, PAL_FORGRND, false, &prev.text);
            }
        } else if rec.big {
            if i == HELP_LINES - 1 {
                big_text_out_half(v, HELP_COLUMN + rec.x_pos as i32, y, PAL_FORGRND, true, &rec.text);
                return;
            } else {
                v.fill_rect(
                    HELP_COLUMN as usize,
                    (y + HELP_LINE_HEIGHT) as usize,
                    HELP_WIDTH as usize,
                    HELP_LINE_HEIGHT as usize,
                    PAL_BCKGRND,
                );
                v.text_out(Font::Font2, (HELP_COLUMN + rec.x_pos as i32) as usize, y as usize, PAL_FORGRND, &rec.text);
                i += 1;
            }
        } else {
            v.text_out(Font::Font1, (HELP_COLUMN + rec.x_pos as i32) as usize, y as usize, rec.color, &rec.text);
        }
        i += 1;
    }
}

pub fn help_scroll_up(st: &mut HelpState) {
    if st.line > 0 {
        st.line -= 1;
    }
}

pub fn help_scroll_down(st: &mut HelpState) {
    let subj_len = st.recs.get(st.subj).map(|r| r.len()).unwrap_or(0) as i32;
    // C scrollBarScrollDown(SB_HELP_SCROLL): endPos = end - page, the page
    // being the 15 visible rows (ft2_scrollbars.c:682), so the last click
    // still shows a full page
    let hi = (subj_len - 15).max(0);
    if st.line < subj_len - 1 && st.line < hi {
        st.line += 1;
    }
}

pub fn help_scroll_set_pos(st: &mut HelpState, pos: i32) {
    let subj_len = st.recs.get(st.subj).map(|r| r.len()).unwrap_or(0) as i32;
    // setScrollBarPos clamps the same way (end - page)
    let hi = (subj_len - 15).max(0);
    let pos = pos.clamp(0, hi.max(0));
    st.line = pos;
}

pub fn set_help_subject(st: &mut HelpState, nr: usize) {
    st.subj = nr;
    st.line = 0;
}
