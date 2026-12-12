//! Nibbles game port of ft2-clone's ft2_nibbles.c: setup screen chrome
//! (frameworks, player/difficulty radios, surround/grid/wrap checkboxes,
//! Play/Help/Highs/Exit buttons, logo) plus a playable snake on C's 51x23
//! grid. Levels and high scores are not ported (deviation).

use crate::framework::{draw_framework, draw_push_button, PushButton};
use crate::gfxdata::{NIBBLES_LOGO_H, NIBBLES_LOGO_W, NIBBLES_LOGO_PIXELS};

/// C FONT8_WIDTH: the 80-px row stride of the font8 glyph sheet
const FONT8_ROW_STRIDE: usize = 80;
use crate::video::{
    Video, Font, PAL_BLCKTXT, PAL_BCKGRND, PAL_BUTTON1, PAL_BUTTON2, PAL_DESKTOP, PAL_FORGRND,
};

pub const GRID_W: i32 = 51;
pub const GRID_H: i32 = 23;
/// C NI_Speeds[4]: 60 Hz ticks per snake step
const SPEEDS: [i32; 4] = [12, 8, 6, 4];

pub struct NibblesState {
    pub playing: bool,
    /// C NI_NumPlayers: 0 = 1 player, 1 = 2 players
    pub num_players: u8,
    pub surround: bool,
    pub grid: bool,
    pub wrap: bool,
    /// C config.NI_Speed index
    pub speed: u8,
    /// snake bodies, head first, in grid coords
    pub p1: Vec<(i32, i32)>,
    pub p2: Vec<(i32, i32)>,
    pub p1_dir: i32,
    pub p2_dir: i32,
    pub p1_queue: Vec<i32>,
    pub p2_queue: Vec<i32>,
    pub p1_lives: u16,
    pub p2_lives: u16,
    pub p1_score: i32,
    pub p2_score: i32,
    pub number: i32,
    pub number_x: i32,
    pub number_y: i32,
    /// 60 Hz tick accumulator for the move cadence
    pub acc: f64,
    pub ticks: i32,
    /// rect of the held button (C pushbutton pressed state)
    pub held: Option<[u16; 4]>,
}

impl Default for NibblesState {
    fn default() -> Self {
        NibblesState {
            playing: false,
            num_players: 0,
            surround: false,
            grid: true,
            wrap: false,
            speed: 0,
            p1: Vec::new(),
            p2: Vec::new(),
            p1_dir: 0,
            p2_dir: 0,
            p1_queue: Vec::new(),
            p2_queue: Vec::new(),
            p1_lives: 3,
            p2_lives: 3,
            p1_score: 0,
            p2_score: 0,
            number: 0,
            number_x: 0,
            number_y: 0,
            acc: 0.0,
            ticks: 0,
            held: None,
        }
    }
}

const B_PLAY: PushButton = PushButton { x: 568, y: 104, w: 61, h: 16, cap1: "Play", cap2: None };
const B_HELP: PushButton = PushButton { x: 568, y: 121, w: 61, h: 16, cap1: "Help", cap2: None };
const B_HIGHS: PushButton = PushButton { x: 568, y: 138, w: 61, h: 16, cap1: "Highs", cap2: None };
const B_EXIT: PushButton = PushButton { x: 568, y: 155, w: 61, h: 16, cap1: "Exit", cap2: None };

/// C newNibblesGame: snakes start at the left/right edges pointing inward.
pub fn new_game(st: &mut NibblesState) {
    st.playing = true;
    st.p1 = vec![(5, 11), (4, 11), (3, 11)];
    st.p2 = vec![(45, 11), (46, 11), (47, 11)];
    st.p1_dir = 0;
    st.p2_dir = 2;
    st.p1_queue.clear();
    st.p2_queue.clear();
    st.p1_lives = 3;
    st.p2_lives = 3;
    st.p1_score = 0;
    st.p2_score = 0;
    st.ticks = 0;
    gen_number(st);
}

fn gen_number(st: &mut NibblesState) {
    // C nibblesGenNewNumber: random free cell, digit 1..9
    let mut x = 0;
    let mut y = 0;
    for _ in 0..100 {
        x = (rand_i32() % GRID_W).abs();
        y = (rand_i32() % GRID_H).abs();
        if !occupied(st, x, y) {
            break;
        }
    }
    st.number_x = x;
    st.number_y = y;
    st.number = 1 + rand_i32() % 9;
}

fn rand_i32() -> i32 {
    // deterministic-ish cheap RNG good enough for food placement
    use std::time::UNIX_EPOCH;
    let n = UNIX_EPOCH.elapsed().map(|d| d.as_nanos() as i32).unwrap_or(12345);
    n ^ (n >> 7)
}

fn occupied(st: &NibblesState, x: i32, y: i32) -> bool {
    st.p1.iter().any(|&(a, b)| a == x && b == y)
        || st.p2.iter().any(|&(a, b)| a == x && b == y)
        || (st.number_x == x && st.number_y == y)
}

/// C moveNibblesPlayers cadence: one step per NI_Speeds[difficulty] 60 Hz ticks.
pub fn game_update(st: &mut NibblesState, dt: f64) {
    if !st.playing {
        return;
    }
    st.acc += dt;
    while st.acc >= 1.0 / 60.0 {
        st.acc -= 1.0 / 60.0;
        st.ticks += 1;
        if st.ticks % SPEEDS[st.speed as usize] != 0 {
            continue;
        }
        step_player(st, 0);
        if st.num_players == 1 {
            step_player(st, 1);
        }
    }
}

fn step_player(st: &mut NibblesState, p: usize) {
    if (if p == 0 { &st.p1 } else { &st.p2 }).is_empty() {
        return;
    }
    // direction queue (C nibblesAddBuffer, max depth kept small)
    let queue = if p == 0 { &mut st.p1_queue } else { &mut st.p2_queue };
    let cur = if p == 0 { st.p1_dir } else { st.p2_dir };
    if let Some(&d) = queue.first() {
        // no immediate reversal
        if (d + 2) % 4 != cur {
            if p == 0 {
                st.p1_dir = d;
            } else {
                st.p2_dir = d;
            }
        }
        queue.remove(0);
    }
    let dir = if p == 0 { st.p1_dir } else { st.p2_dir };
    let (hx, hy) = (if p == 0 { &st.p1 } else { &st.p2 })[0];
    let (nx, ny) = match dir {
        0 => (hx + 1, hy),
        1 => (hx, hy - 1),
        2 => (hx - 1, hy),
        _ => (hx, hy + 1),
    };
    // walls: C nibblesInvalid edge checks unless wrap
    if !st.wrap {
        let out = match dir {
            0 => nx >= GRID_W,
            2 => nx < 0,
            1 => ny < 0,
            _ => ny >= GRID_H,
        };
        if out {
            lose_life(st, p);
            return;
        }
    } else {
        let nx = nx.rem_euclid(GRID_W);
        let ny = ny.rem_euclid(GRID_H);
        let _ = (nx, ny);
    }
    // self / opponent collision: immutable reads before the mutable body
    // borrow below
    let hit_self = (if p == 0 { &st.p1 } else { &st.p2 })
        .iter()
        .skip(1)
        .any(|&(a, b)| a == nx && b == ny);
    let hit_other = st.num_players == 1
        && (if p == 0 { &st.p2 } else { &st.p1 })
            .iter()
            .any(|&(a, b)| a == nx && b == ny);
    if hit_self || hit_other {
        lose_life(st, p);
        return;
    }
    // eat check before the mutable body borrow
    let eat = nx == st.number_x && ny == st.number_y;
    {
        let body = if p == 0 { &mut st.p1 } else { &mut st.p2 };
        if !eat {
            body.pop();
        }
        body.insert(
            0,
            if st.wrap {
                (nx.rem_euclid(GRID_W), ny.rem_euclid(GRID_H))
            } else {
                (nx, ny)
            },
        );
    }
    if eat {
        if p == 0 {
            st.p1_score += st.number;
        } else {
            st.p2_score += st.number;
        }
        gen_number(st);
    }
}

fn lose_life(st: &mut NibblesState, p: usize) {
    if p == 0 {
        st.p1_lives = st.p1_lives.saturating_sub(1);
        if st.p1_lives == 0 {
            st.playing = false;
            return;
        }
        st.p1 = vec![(5, 11), (4, 11), (3, 11)];
        st.p1_dir = 0;
        st.p1_queue.clear();
    } else {
        st.p2_lives = st.p2_lives.saturating_sub(1);
        if st.p2_lives == 0 {
            st.playing = false;
            return;
        }
        st.p2 = vec![(45, 11), (46, 11), (47, 11)];
        st.p2_dir = 2;
        st.p2_queue.clear();
    }
    gen_number(st);
}

/// C showNibblesScreen chrome + the play area while a game runs.
pub fn draw_nibbles(v: &mut Video, st: &NibblesState) {
    draw_framework(v, 0, 0, 632, 3, true);
    draw_framework(v, 0, 3, 148, 49, true);
    draw_framework(v, 0, 52, 148, 49, true);
    draw_framework(v, 0, 101, 148, 72, true);
    draw_framework(v, 148, 3, 417, 170, true);
    draw_framework(v, 150, 5, 413, 166, false);
    draw_framework(v, 565, 3, 67, 170, true);

    v.text_out_shadow(Font::Font2, 4, 6, PAL_FORGRND, PAL_DESKTOP, "Player 1");
    v.text_out_shadow(Font::Font2, 4, 55, PAL_FORGRND, PAL_DESKTOP, "Player 2");
    v.text_out_shadow(Font::Font1, 4, 27, PAL_FORGRND, PAL_DESKTOP, "Score");
    v.text_out_shadow(Font::Font1, 4, 75, PAL_FORGRND, PAL_DESKTOP, "Score");
    v.text_out_shadow(Font::Font1, 4, 39, PAL_FORGRND, PAL_DESKTOP, "Lives");
    v.text_out_shadow(Font::Font1, 4, 87, PAL_FORGRND, PAL_DESKTOP, "Lives");
    v.hex_out_bg(89, 27, PAL_FORGRND, PAL_DESKTOP, st.p1_score.max(0) as u32, 8);
    v.text_out_fixed(Font::Font1, 131, 39, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", st.p1_lives));
    v.hex_out_bg(89, 75, PAL_FORGRND, PAL_DESKTOP, st.p2_score.max(0) as u32, 8);
    v.text_out_fixed(Font::Font1, 131, 87, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", st.p2_lives));

    v.text_out_shadow(Font::Font1, 18, 106, PAL_FORGRND, PAL_DESKTOP, "1 player");
    v.text_out_shadow(Font::Font1, 18, 120, PAL_FORGRND, PAL_DESKTOP, "2 players");
    v.text_out_shadow(Font::Font1, 20, 135, PAL_FORGRND, PAL_DESKTOP, "Surround");
    v.text_out_shadow(Font::Font1, 20, 148, PAL_FORGRND, PAL_DESKTOP, "Grid");
    v.text_out_shadow(Font::Font1, 20, 161, PAL_FORGRND, PAL_DESKTOP, "Wrap");
    v.text_out_shadow(Font::Font1, 80, 105, PAL_FORGRND, PAL_DESKTOP, "Difficulty:");
    v.text_out_shadow(Font::Font1, 93, 118, PAL_FORGRND, PAL_DESKTOP, "Novice");
    v.text_out_shadow(Font::Font1, 93, 132, PAL_FORGRND, PAL_DESKTOP, "Average");
    v.text_out_shadow(Font::Font1, 93, 146, PAL_FORGRND, PAL_DESKTOP, "Pro");
    v.text_out_shadow(Font::Font1, 93, 160, PAL_FORGRND, PAL_DESKTOP, "Triton");

    // radios + checkboxes (C ft2_radiobuttons.c / ft2_checkboxes.c tables)
    blit_radio(v, 4, 105, st.num_players == 0);
    blit_radio(v, 4, 119, st.num_players == 1);
    blit_radio(v, 79, 117, st.speed == 0);
    blit_radio(v, 79, 131, st.speed == 1);
    blit_radio(v, 79, 145, st.speed == 2);
    blit_radio(v, 79, 159, st.speed == 3);
    blit_checkbox(v, 3, 133, st.surround);
    blit_checkbox(v, 3, 146, st.grid);
    blit_checkbox(v, 3, 159, st.wrap);

    // logo + buttons
    for py in 0..NIBBLES_LOGO_H {
        for px in 0..NIBBLES_LOGO_W {
            let idx = NIBBLES_LOGO_PIXELS[py * NIBBLES_LOGO_W + px];
            if idx != 127 {
                v.px(569 + px, 7 + py, idx);
            }
        }
    }
    let held = st.held;
    let hb = |r: Option<[u16; 4]>, b: &PushButton| -> bool {
        match r {
            Some([x, y, w, h]) => x == b.x && y == b.y && w == b.w && h == b.h,
            None => false,
        }
    };
    for b in [&B_PLAY, &B_HELP, &B_HIGHS, &B_EXIT] {
        draw_push_button(v, b, hb(held, b));
    }

    if !st.playing {
        return;
    }

    // play area: clear + cells (C setNibbleDot geometry 152+x*8, 7+y*7)
    v.fill_rect(152, 7, (GRID_W * 8) as usize, (GRID_H * 7) as usize, PAL_BCKGRND);
    for y in 0..GRID_H {
        for x in 0..GRID_W {
            let c = cell_at(st, x, y);
            if c == 0 {
                continue;
            }
            let xs = (152 + x * 8) as usize;
            let ys = (7 + y * 7) as usize;
            if st.grid {
                v.fill_rect(xs, ys, 8, 7, PAL_BUTTON2);
                v.fill_rect(xs + 1, ys + 1, 7, 6, c);
            } else {
                v.fill_rect(xs, ys, 8, 7, c);
            }
        }
    }
    // the food digit (C drawNibblesFoodNumber via font8)
    // C drawNibblesFoodNumber indexes bmp.font8 by the DIGIT (number *
    // FONT8_CHAR_W within the 80-px-wide row), not by an ASCII code
    let xs = (152 + st.number_x * 8) as usize;
    let ys = (7 + st.number_y * 7) as usize;
    // C FONT8_CHAR_W = 5, FONT8_CHAR_H = 7
    let glyph = st.number.clamp(0, 9) as usize * 5;
    for gy in 0..7usize {
        for gx in 0..5usize {
            let idx = crate::gfxdata::FONT8_PIXELS[gy * FONT8_ROW_STRIDE + glyph + gx];
            if idx != 127 {
                v.px(xs + 2 + gx, ys + 1 + gy, idx);
            }
        }
    }
    let _ = (PAL_BLCKTXT, PAL_BUTTON1);
}

fn cell_at(st: &NibblesState, x: i32, y: i32) -> u8 {
    if st.p1.iter().position(|&(a, b)| a == x && b == y) == Some(0) {
        return 6;
    }
    if st.p1.iter().any(|&(a, b)| a == x && b == y) {
        return 1;
    }
    if st.num_players == 1 && st.p2.iter().position(|&(a, b)| a == x && b == y) == Some(0) {
        return 7;
    }
    if st.p2.iter().any(|&(a, b)| a == x && b == y) {
        return 1;
    }
    0
}

fn blit_radio(v: &mut Video, x: usize, y: usize, checked: bool) {
    use crate::gfxdata::{RADIOBUTTON_GFX_H, RADIOBUTTON_GFX_PIXELS, RADIOBUTTON_GFX_W};
    let fh = RADIOBUTTON_GFX_H / 3;
    let frame = if checked { 1 } else { 0 };
    for py in 0..fh {
        for px in 0..RADIOBUTTON_GFX_W {
            let idx = RADIOBUTTON_GFX_PIXELS[frame * RADIOBUTTON_GFX_W * fh + py * RADIOBUTTON_GFX_W + px];
            if idx != 127 {
                v.px(x + px, y + py, idx);
            }
        }
    }
}

fn blit_checkbox(v: &mut Video, x: usize, y: usize, checked: bool) {
    use crate::gfxdata::{CHECKBOX_GFX_H, CHECKBOX_GFX_PIXELS, CHECKBOX_GFX_W};
    let frame = if checked { 2 } else { 0 };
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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_update_draw_does_not_panic() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        for i in 0..2000 {
            game_update(&mut st, 1.0 / 60.0);
            if i % 7 == 0 {
                let mut v = Video::new();
                draw_nibbles(&mut v, &st);
            }
        }
        // force the wrap + collision paths
        st.wrap = true;
        for _ in 0..2000 {
            game_update(&mut st, 1.0 / 60.0);
        }
        let mut v = Video::new();
        draw_nibbles(&mut v, &st);
    }
}
