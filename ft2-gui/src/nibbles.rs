//! Nibbles game port of ft2-clone's ft2_nibbles.c: setup chrome plus the
//! game loop transcribed from moveNibblesPlayers / nibblesGenNewNumber /
//! nibblesNewLevel / nibblesDecLives.
//!
//! C semantics kept verbatim:
//!  - NI_NumPlayers: 0 = one player (no second snake at all), 1 = two
//!  - food numbers are SEQUENTIAL (NI_Number++ per generation, reset per
//!    level), placed on a random free cell with C's suitability check
//!  - eating the 9th number finishes the level (bonus + lives +1)
//!  - score decays 17 per move, clamped at 0; eating pays
//!    (number & 15) * 999 * (level + 1)
//!  - growth via NoClear = len >> 1 after eating, skipped in surround mode
//!  - direction buffer holds 8 entries (nibblesAddBuffer)
//!
//! Levels' wall sprites, the level-up box flow and the high-score table
//! are ported; the table's config-file persistence is not (see
//! docs/parity_gaps.md).

use crate::framework::{draw_framework, draw_push_button, PushButton};
use crate::gfxdata::{NIBBLES_LOGO_H, NIBBLES_LOGO_PIXELS, NIBBLES_LOGO_W, NIBBLES_STAGES_PIXELS, NIBBLES_STAGES_W};
use crate::video::{Font, Video, PAL_BCKGRND, PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND};

/// C NI_HelpText (ft2_nibbles.c:16)
pub const HELP_LINES: [&str; 12] = [
    "Player 1 uses cursor keys to control movement.",
    "Player 2 uses the following keys:",
    "",
    "                  (W=Up)",
    "  (A=Left) (S=Down) (D=Right)",
    "",
    "The \"Wrap\" option controls whether it's possible to walk through",
    "the screen edges or not. Turn it on and use your brain to get",
    "the maximum out of this feature.",
    "The \"Surround\" option turns Nibbles into a completely different",
    "game. Don't change this option during play! (you'll see why)",
    "We wish you many hours of fun playing this game.",
];

/// C highScoreType (ft2_config.h:93): name capped at 21 chars by sanitize
#[derive(Clone, Default)]
pub struct HighScore {
    pub name: String,
    pub score: i32,
    pub level: u8,
}

pub fn default_scores() -> Vec<HighScore> {
    vec![HighScore::default(); 10]
}

/// C game-over insert (ft2_nibbles.c:470-495): shift the table down and
/// insert; true when the entry landed at rank 0 (the "cheated" box)
pub fn highscore_insert(scores: &mut [HighScore], name: &str, score: i32, level: u8) -> bool {
    if score <= scores[9].score {
        return false;
    }
    let mut i = 0;
    while score <= scores[i].score {
        i += 1;
    }
    for k in (i..=8).rev() {
        scores[k + 1] = scores[k].clone();
    }
    scores[i] = HighScore {
        name: name.chars().take(21).collect(),
        score,
        level,
    };
    i == 0
}

pub const GRID_W: i32 = 51;
pub const GRID_H: i32 = 23;
/// C NI_Speeds[4]: 60 Hz ticks per snake step
const SPEEDS: [i32; 4] = [12, 8, 6, 4];
/// C nibblesBuffer length cap
pub const BUF_MAX: usize = 8;
/// C FONT8_WIDTH row stride / FONT8_CHAR_W / FONT8_CHAR_H
const FONT8_ROW_STRIDE: usize = 80;
const FONT8_CHAR_W: usize = 5;
const FONT8_CHAR_H: usize = 7;

pub struct NibblesState {
    pub playing: bool,
    /// C NI_NumPlayers: 0 = 1 player, 1 = 2 players
    pub num_players: u8,
    pub surround: bool,
    pub grid: bool,
    /// C nibblesHelp / nibblesHighScore panels shown over the play area
    pub help: bool,
    pub highs: bool,
    pub wrap: bool,
    /// C config.NI_Speed index
    pub speed: u8,
    /// snake bodies, head first, in grid coords (p2 empty in one-player)
    pub p1: Vec<(i32, i32)>,
    pub p2: Vec<(i32, i32)>,
    pub p1_dir: i32,
    pub p2_dir: i32,
    pub p1_queue: Vec<i32>,
    pub p2_queue: Vec<i32>,
    pub p1_lives: i32,
    pub p2_lives: i32,
    pub p1_score: i32,
    pub p2_score: i32,
    /// C NI_Number: sequential food counter (0..9, 9 finishes a level)
    pub number: i32,
    pub number_x: i32,
    pub number_y: i32,
    pub number_live: bool,
    /// C NI_Level
    pub level: i32,
    /// C NI_CurSpeed: the speed-table tick count latched at Play; difficulty
    /// radios change the config only and take effect with the next game
    pub cur_speed: i32,
    /// C nibblesNewLevel's blocking "Level N finished!" okBox: the level
    /// change itself waits until the box is acknowledged (finish_level)
    pub level_box: Option<i32>,
    /// C: after game over the framebuffer keeps the last game frame; the
    /// port tracks it so the board stays painted behind the panels
    pub board_live: bool,
    /// C NI_P1NoClear / NI_P2NoClear growth counters
    pub p1_no_clear: i32,
    pub p2_no_clear: i32,
    /// C NI_Screen wall layer from the stage sprite (0 = free)
    pub walls: Vec<u8>,
    pub p1_start: (i32, i32),
    pub p2_start: (i32, i32),
    /// 60 Hz tick accumulator for the move cadence
    pub acc: f64,
    pub ticks: i32,
    /// C NI_CurTick60Hz: the 60 Hz countdown to the next move step
    pub tick_cd: i32,
    /// C NI_EternalLives (the TRITON cheat outside of a game)
    pub eternal: bool,
    /// C NI_CheatIndex: progress through the SKIP / TRITON code
    pub cheat_index: u8,
    /// C nibblesDecLives message text, drained by the GUI
    pub msg: Option<&'static str>,
    /// rect of the held button (C pushbutton pressed state)
    pub held: Option<[u16; 4]>,
}

impl Default for NibblesState {
    fn default() -> Self {
        Self {
            playing: false,
            num_players: 0,
            surround: false,
            grid: true,
            help: false,
            highs: false,
            wrap: false,
            speed: 0,
            p1: Vec::new(),
            p2: Vec::new(),
            p1_dir: 0,
            p2_dir: 0,
            p1_queue: Vec::new(),
            p2_queue: Vec::new(),
            p1_lives: 5,
            p2_lives: 5,
            p1_score: 0,
            p2_score: 0,
            number: 0,
            number_x: 0,
            number_y: 0,
            number_live: false,
            level: 0,
            cur_speed: SPEEDS[0],
            level_box: None,
            board_live: false,
            p1_no_clear: 0,
            p2_no_clear: 0,
            walls: Vec::new(),
            p1_start: (5, 11),
            p2_start: (45, 11),
            acc: 0.0,
            ticks: 0,
            tick_cd: 0,
            eternal: false,
            cheat_index: 0,
            msg: None,
            held: None,
        }
    }
}

const B_PLAY: PushButton = PushButton {
    x: 568,
    y: 104,
    w: 61,
    h: 16,
    cap1: "Play",
    cap2: None,
};
const B_HELP: PushButton = PushButton {
    x: 568,
    y: 121,
    w: 61,
    h: 16,
    cap1: "Help",
    cap2: None,
};
const B_HIGHS: PushButton = PushButton {
    x: 568,
    y: 138,
    w: 61,
    h: 16,
    cap1: "Highs",
    cap2: None,
};
const B_EXIT: PushButton = PushButton {
    x: 568,
    y: 155,
    w: 61,
    h: 16,
    cap1: "Exit",
    cap2: None,
};

/// C newNibblesGame: recreate the CURRENT level (score, lives and level
/// survive), redraw the head dots onto the screen and seed the first number.
/// C calls this after every death box while lives remain (nibblesDecLives
/// else-branch, ft2_nibbles.c:524-529), so a dead snake respawns at the
/// level start instead of continuing on its trail.
pub fn respawn_round(st: &mut NibblesState) {
    st.board_live = true;
    create_level(st, st.level);
    // C 402-404: the head dots are written onto the screen; they stay
    // behind as the body trail, which is what makes bodies lethal
    st.walls[(st.p1_start.1 * GRID_W + st.p1_start.0) as usize] = 6;
    if st.num_players == 1 {
        st.walls[(st.p2_start.1 * GRID_W + st.p2_start.0) as usize] = 7;
    }
    // C: surround mode runs without a food number
    st.number_live = false;
    if !st.surround {
        gen_number(st);
    }
}

/// C startNibbles (the Play button): full reset, then newNibblesGame.
pub fn new_game(st: &mut NibblesState) {
    st.playing = true;
    // C nibblesPlay: five lives per player
    st.p1_lives = 5;
    st.p2_lives = 5;
    // C latches NI_CurSpeed at start; radio changes only hit config.NI_Speed
    // and take effect with the NEXT game, never mid-run
    st.cur_speed = SPEEDS[st.speed as usize & 3];
    // C seeds the first countdown from NI_Speeds[2] regardless of the
    // configured difficulty, then every move reloads NI_CurSpeed60Hz
    st.tick_cd = scale60(6);
    // NI_EternalLives is NOT reset here: the TRITON cheat persists across
    // games until toggled again (ft2_nibbles.c:1032)
    st.p1_score = 0;
    st.p2_score = 0;
    st.level = 0;
    st.ticks = 0;
    st.highs = false;
    respawn_round(st);
}

/// C nibblesGetLevel + nibblesCreateLevel: copy the 51x23 stage window from
/// the sprite sheet, markers 3/1 become the P1/P2 starts (cleared), every
/// other non-zero cell stays a wall, initial directions come from the stage
/// pixels left of the window, bodies seed collapsed at length 5.
fn create_level(st: &mut NibblesState, level: i32) {
    let level = level.clamp(0, 29);
    let read_x = 1 + 53 * (level % 10);
    let read_y = 1 + 25 * (level / 10);
    let dir_x = 53 * (level % 10);
    let dir_y = 25 * (level / 10);
    st.walls = vec![0u8; (GRID_W * GRID_H) as usize];
    let mut p1_start = (0, 0);
    let mut p2_start = (0, 0);
    for y in 0..GRID_H {
        for x in 0..GRID_W {
            let v = NIBBLES_STAGES_PIXELS[((read_y + y) as usize) * NIBBLES_STAGES_W + (read_x + x) as usize];
            if v == 3 {
                p1_start = (x, y);
            } else if v == 1 {
                p2_start = (x, y);
            } else {
                st.walls[(y * GRID_W + x) as usize] = v;
            }
        }
    }
    st.p1_start = p1_start;
    st.p2_start = p2_start;
    st.p1 = vec![p1_start; 5];
    // C fills the P2 array unconditionally (the spawn markers are parsed
    // even in one-player mode), so switching to 2 players mid-game has a
    // live second body waiting
    st.p2 = vec![p2_start; 5];
    if st.num_players != 1 {
        // C keeps the second snake entirely unhandled in one-player mode
        // (the array exists, only the player logic skips it)
    }
    st.p1_dir = NIBBLES_STAGES_PIXELS[(dir_y as usize) * NIBBLES_STAGES_W + dir_x as usize + 1] as i32;
    st.p2_dir = NIBBLES_STAGES_PIXELS[(dir_y as usize) * NIBBLES_STAGES_W + dir_x as usize] as i32;
    st.p1_no_clear = 0;
    st.p2_no_clear = 0;
    st.p1_queue.clear();
    st.p2_queue.clear();
    st.number = 0;
}

/// C nibblesGenNewNumber: sequential counter, random free cell with the
/// suitability check (cell + the cell below free, or the last row alone).
/// The check reads the screen layer, which now carries bodies too -- so a
/// number never spawns on a snake, exactly like C
fn gen_number(st: &mut NibblesState) {
    for _ in 0..10000 {
        let x = rand_i32() % GRID_W;
        let y = rand_i32() % GRID_H;
        let wall = |st: &NibblesState, x: i32, y: i32| x >= 0 && y >= 0 && x < GRID_W && y < GRID_H && st.walls[(y * GRID_W + x) as usize] != 0;
        let suitable = if y < GRID_H - 1 { !wall(st, x, y) && !wall(st, x, y + 1) } else { !wall(st, x, y) };
        if suitable {
            st.number += 1;
            st.number_x = x;
            st.number_y = y;
            st.number_live = true;
            return;
        }
    }
    // grid full: leave the number off rather than overflow
    st.number_live = false;
}

fn rand_i32() -> i32 {
    use std::time::UNIX_EPOCH;
    let n = UNIX_EPOCH.elapsed().map(|d| d.as_nanos() as i32).unwrap_or(12345);
    n ^ (n >> 7)
}

/// C nibblesAddBuffer: direction queue, capped at 8 entries.
pub fn queue_dir(st: &mut NibblesState, p: usize, dir: i32) {
    let q = if p == 0 { &mut st.p1_queue } else { &mut st.p2_queue };
    if q.len() < BUF_MAX {
        q.push(dir);
    }
}

/// C SCALE_VBLANK_DELTA_REV: 70 Hz frame deltas rescaled to 60 Hz ticks
pub fn scale60(x: i32) -> i32 {
    ((x as f64) * (60.0 / 70.086302895323) + 0.5) as i32
}

/// C moveNibblesPlayers cadence: one step per NI_Speeds[difficulty] 60 Hz ticks.
pub fn game_update(st: &mut NibblesState, dt: f64) {
    if !st.playing {
        return;
    }
    st.acc += dt;
    let period = scale60(st.cur_speed.max(1));
    while st.acc >= 1.0 / 60.0 {
        st.acc -= 1.0 / 60.0;
        st.tick_cd -= 1;
        if st.tick_cd == 0 {
            move_tick(st);
            st.tick_cd = period;
        }
    }
}

/// C moveNibblesPlayers: one move tick for BOTH players in C's order: buffers,
/// move both heads, the collision block (P1 invalid -> dec(1,0), P2 invalid ->
/// dec(0,1), heads equal -> dec(1,1), all NoMove skipping eat/growth), then
/// eating, decay, growth, head dots, number/level.
fn move_tick(st: &mut NibblesState) {
    apply_buf(st, 0);
    if st.num_players == 1 {
        apply_buf(st, 1);
    }
    shift_move(st, 0);
    if st.num_players == 1 {
        shift_move(st, 1);
    }
    let inv1 = invalid(st, st.p1[0].0, st.p1[0].1, st.p1_dir);
    if st.num_players == 1 {
        let inv2 = invalid(st, st.p2[0].0, st.p2[0].1, st.p2_dir);
        // C checks the PAIR first: both heads in the wall bleeds both lives
        if inv1 && inv2 {
            dec_lives(st, 1, 1);
            return;
        }
        if inv1 {
            dec_lives(st, 1, 0);
            return;
        }
        if inv2 {
            dec_lives(st, 0, 1);
            return;
        }
        if st.p1[0] == st.p2[0] {
            dec_lives(st, 1, 1);
            return;
        }
    } else if inv1 {
        dec_lives(st, 1, 0);
        return;
    }
    // eating (C: NI_Screen >= 16, pays (i&15)*999*(level+1))
    let live = st.number_live;
    let p1_hit = live && st.p1[0] == (st.number_x, st.number_y);
    let p2_hit = live && st.num_players == 1 && st.p2[0] == (st.number_x, st.number_y) && !p1_hit;
    if p1_hit {
        st.p1_score += (st.number & 15) * 999 * (st.level + 1);
        st.number_live = false;
        st.p1_no_clear = st.p1.len() as i32 >> 1;
    }
    if p2_hit {
        st.p2_score += (st.number & 15) * 999 * (st.level + 1);
        st.number_live = false;
        st.p2_no_clear = st.p2.len() as i32 >> 1;
    }
    let j = if p1_hit || p2_hit { 1 } else { 0 };
    // C nibblesEraseNumber (!Surround): the eaten cell is written back to 0
    // on the screen layer
    if j == 1 && !st.surround {
        st.walls[(st.number_y * GRID_W + st.number_x) as usize] = 0;
    }
    // C: score decays 17 per move, clamped at 0
    st.p1_score = (st.p1_score - 17).max(0);
    if st.num_players == 1 {
        st.p2_score = (st.p2_score - 17).max(0);
    }
    // growth (C skips growth entirely in surround mode)
    grow(st, 0);
    if st.num_players == 1 {
        grow(st, 1);
    }
    // C 716-718: the head dots are written to the screen after growth. The
    // value STAYS where the head was, so the snake body is a trail of head
    // values on NI_Screen -- and nibblesInvalid's 1..=15 range covers them,
    // which is exactly why running into one's own body is fatal in C
    st.walls[(st.p1[0].1 * GRID_W + st.p1[0].0) as usize] = 6;
    if st.num_players == 1 {
        st.walls[(st.p2[0].1 * GRID_W + st.p2[0].0) as usize] = 5;
    }
    if j == 1 && !st.surround {
        if st.number == 9 {
            new_level(st);
        } else {
            gen_number(st);
        }
    }
}

/// C nibblesGetBuffer with the reversal gate.
fn apply_buf(st: &mut NibblesState, p: usize) {
    let queue = if p == 0 { &mut st.p1_queue } else { &mut st.p2_queue };
    if let Some(&d) = queue.first() {
        let cur = if p == 0 { st.p1_dir } else { st.p2_dir };
        if (d + 2) % 4 != cur {
            if p == 0 {
                st.p1_dir = d;
            } else {
                st.p2_dir = d;
            }
        }
        queue.remove(0);
    }
}

/// C: memmove the body, step the head, then the unconditional uint8
/// overflow clamps (255 -> 50 / 22); wrap mode mods all four edges.
fn step_head(x: i32, y: i32, d: i32) -> (i32, i32) {
    match d {
        0 => (x + 1, y),
        1 => (x, y - 1),
        2 => (x - 1, y),
        _ => (x, y + 1),
    }
}

fn shift_move(st: &mut NibblesState, p: usize) {
    let dir = if p == 0 { st.p1_dir } else { st.p2_dir };
    let body = if p == 0 { &mut st.p1 } else { &mut st.p2 };
    let (hx, hy) = body[0];
    let (nx, ny) = step_head(hx, hy, dir);
    // C's %= 51 / %= 23 run unconditionally, so even with wrap off a fatal
    // step lands the head on the opposite edge, where nibblesInvalid's
    // edge-direction arms read it as the warp death; the head stays there
    // after the death box so the next move continues from it (C NoMove)
    body.insert(0, (nx.rem_euclid(GRID_W), ny.rem_euclid(GRID_H)));
}

/// C growth: NoClear countdown keeps the tail, else the tail cell clears --
/// and writes 0 onto the screen layer, which is what makes the body a
/// finite trail (and lets the other snake's tail wipe a shared cell).
fn grow(st: &mut NibblesState, p: usize) {
    if st.surround {
        return;
    }
    let tail = {
        let body = if p == 0 { &mut st.p1 } else { &mut st.p2 };
        let nc = if p == 0 { &mut st.p1_no_clear } else { &mut st.p2_no_clear };
        if *nc > 0 && body.len() < 255 {
            *nc -= 1;
            None
        } else {
            body.pop()
        }
    };
    if let Some((tx, ty)) = tail {
        st.walls[(ty * GRID_W + tx) as usize] = 0;
    }
}

/// C nibblesInvalid: edges when wrap is off, then NI_Screen 1..15. Walls
/// and snake bodies share the screen layer, and the body trail keeps the
/// head values 5/6/7, all inside 1..15 -- so a head entering any body cell
/// (own or enemy) is fatal, exactly like C.
fn invalid(st: &NibblesState, x: i32, y: i32, d: i32) -> bool {
    if !st.wrap && ((x == 0 && d == 0) || (x == 50 && d == 2) || (y == 0 && d == 3) || (y == 22 && d == 1)) {
        return true;
    }
    if !(0..GRID_W).contains(&x) || !(0..GRID_H).contains(&y) {
        return true;
    }
    let v = st.walls[(y * GRID_W + x) as usize];
    (1..=15).contains(&v)
}

/// C nibblesNewLevel: raises the blocking "Level N finished!" request; the
/// actual level change happens in finish_level once the box is dismissed
/// (C's okBox blocks before any of the bookkeeping runs).
fn new_level(st: &mut NibblesState) {
    st.level_box = Some(st.level + 1);
}

/// The bookkeeping half of C nibblesNewLevel, run when the box closes:
/// bonus, level++, one life back per player (max 99), fresh level board
/// and the first number of the new level.
pub fn finish_level(st: &mut NibblesState) {
    st.level_box = None;
    // C: 0x10000 + (int16_t)((12 - NI_CurSpeed) * 0x2000) -- the cast wraps
    // the product at 16 bits (Average pays LESS than Novice in FT2)
    let bonus = ((12 - st.cur_speed) * 0x2000) as i16 as i32 + 0x10000;
    st.p1_score += bonus;
    if st.num_players == 1 {
        st.p2_score += 0x10000;
    }
    st.level += 1;
    create_level(st, st.level);
    if st.p1_lives < 99 {
        st.p1_lives += 1;
    }
    if st.num_players == 1 && st.p2_lives < 99 {
        st.p2_lives += 1;
    }
    st.number = 0;
    st.number_live = false;
    gen_number(st);
    st.board_live = true;
}

/// C nibblesDecLives: lives drop with no reposition; at zero the game ends
/// and the GUI raises the death / GAME OVER message chain
fn dec_lives(st: &mut NibblesState, l1: i32, l2: i32) {
    if !st.eternal {
        st.p1_lives -= l1;
        st.p2_lives -= l2;
    }
    st.msg = Some(if l1 + l2 == 2 {
        "Both players died!"
    } else if l2 == 0 {
        "Player 1 died!"
    } else {
        "Player 2 died!"
    });
    if st.p1_lives <= 0 || st.p2_lives <= 0 {
        st.playing = false;
    }
}

/// C cheat buffer fed while SHIFT+CTRL+ALT is held: SKIP skips to the next
/// level while a game runs, TRITON toggles eternal lives outside of one
pub fn cheat_feed(st: &mut NibblesState, ch: u8) -> Option<&'static str> {
    let code: &[u8] = if st.playing { b"SKIP" } else { b"TRITON" };
    let i = st.cheat_index as usize;
    if i >= code.len() || ch != code[i] {
        st.cheat_index = u8::try_from(usize::from(ch == code[0])).unwrap_or(0);
        return None;
    }
    st.cheat_index += 1;
    if st.cheat_index as usize == code.len() {
        st.cheat_index = 0;
        if st.playing {
            new_level(st);
            return None;
        }
        st.eternal = !st.eternal;
        return Some(if st.eternal { "Eternal lives activated!" } else { "Eternal lives deactivated!" });
    }
    None
}

/// C showNibblesScreen chrome + the play area while a game runs.
pub fn draw_nibbles(v: &mut Video, st: &NibblesState, scores: &[HighScore]) {
    nibbles_chrome(v, st);

    // C nibblesHelp / nibblesHighScore: clear the play area and draw the
    // panel over it
    if st.help {
        nibbles_help_panel(v);
        return;
    }
    if st.highs {
        nibbles_highs_panel(v, scores);
        return;
    }

    if !st.playing && !st.board_live {
        return;
    }
    nibbles_play_area(v, st);
}

fn nibbles_chrome(v: &mut Video, st: &NibblesState) {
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
    v.text_out_fixed(Font::Font1, 131, 39, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", st.p1_lives.clamp(0, 99)));
    v.hex_out_bg(89, 75, PAL_FORGRND, PAL_DESKTOP, st.p2_score.max(0) as u32, 8);
    v.text_out_fixed(Font::Font1, 131, 87, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", st.p2_lives.clamp(0, 99)));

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

    nibbles_logo(v);
    nibbles_buttons(v, st);
}

fn nibbles_buttons(v: &mut Video, st: &NibblesState) {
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
}

fn nibbles_logo(v: &mut Video) {
    for py in 0..NIBBLES_LOGO_H {
        for px in 0..NIBBLES_LOGO_W {
            let idx = NIBBLES_LOGO_PIXELS[py * NIBBLES_LOGO_W + px];
            if idx != 127 {
                v.px(569 + px, 7 + py, idx);
            }
        }
    }
}

fn nibbles_help_panel(v: &mut Video) {
    v.fill_rect(152, 7, 409, 162, PAL_BCKGRND);
    v.text_out(Font::Font2, 160, 10, PAL_FORGRND, "Fasttracker Nibbles Help");
    for (i, line) in HELP_LINES.iter().enumerate() {
        v.text_out(Font::Font1, 160, 36 + i * 11, PAL_BUTTONS, line);
    }
}

fn nibbles_highs_panel(v: &mut Video, scores: &[HighScore]) {
    v.fill_rect(152, 7, 409, 162, PAL_BCKGRND);
    v.text_out(Font::Font2, 160, 10, PAL_FORGRND, "Fasttracker Nibbles Highscore");
    for i in 0..5 {
        for col in 0..2 {
            let hs = &scores[col * 5 + i];
            let nx = if col == 0 { 160 } else { 360 };
            let y = 42 + i * 26;
            // C highScoreTextOutClipX clips the name at +70 px
            let mut name = String::new();
            let mut acc = 0;
            for c in hs.name.chars() {
                let w = crate::video::text_width(Font::Font1, &c.to_string());
                if acc + w > 70 {
                    break;
                }
                acc += w;
                name.push(c);
            }
            v.text_out_shadow(Font::Font1, nx, y, PAL_FORGRND, PAL_DSKTOP2, &name);
            // C hexOutShadow (ft2_nibbles.c:329): drop-shadow, not a bg box
            v.hex_out_shadow(nx + 76, y, PAL_FORGRND, PAL_DSKTOP2, hs.score.max(0) as u32, 8);
            // C nibbleWriteLevelSprite: 53x25 window of the stage sheet
            let lvl = (hs.level as usize).clamp(0, 29);
            let read_x = 53 * (lvl % 10);
            let read_y = 25 * (lvl / 10);
            for ly in 0..25usize {
                for lx in 0..53usize {
                    let idx = crate::gfxdata::NIBBLES_STAGES_PIXELS[(read_y + ly) * 530 + read_x + lx];
                    if idx != 127 {
                        v.px(nx + 136 + lx, y - 9 + ly, idx);
                    }
                }
            }
            // C overwrites the two spawn-marker pixels with FORGRND
            v.px(nx + 136, y - 9, PAL_FORGRND);
            v.px(nx + 136 + 1, y - 9, PAL_FORGRND);
        }
    }
}

/// play area: clear + cells (C setNibbleDot geometry 152+x*8, 7+y*7)
fn nibbles_play_area(v: &mut Video, st: &NibblesState) {
    v.fill_rect(152, 7, (GRID_W * 8) as usize, (GRID_H * 7) as usize, PAL_BCKGRND);
    for y in 0..GRID_H {
        for x in 0..GRID_W {
            let c = cell_color(st, x, y);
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
    // C drawNibblesFoodNumber at (x*8+154, y*7+7): font8 is a 1-bit mask,
    // every set pixel paints PAL_FORGRND (numbers above 9 are not drawn)
    if st.number_live && st.number <= 9 {
        let xs = (st.number_x * 8 + 154) as usize;
        let ys = (st.number_y * 7 + 7) as usize;
        let glyph = (st.number.max(0) as usize) * FONT8_CHAR_W;
        for gy in 0..FONT8_CHAR_H {
            for gx in 0..FONT8_CHAR_W {
                let idx = crate::gfxdata::FONT8_PIXELS[gy * FONT8_ROW_STRIDE + glyph + gx];
                if idx != 0 {
                    v.px(xs + gx, ys + gy, PAL_FORGRND);
                }
            }
        }
    }
    // C redrawNibblesScreen's boundary fix: the grid variant paints the
    // play area's right and bottom edge in BUTTON2, the plain one erases
    // them back to the background
    let fix = if st.grid { PAL_BUTTON2 } else { PAL_BCKGRND };
    v.v_line(560, 7, 161, fix);
    v.h_line(152, 168, 409, fix);
    let _ = (PAL_BUTTON1,);
}

/// C NI_Screen values: 6 = P1 head and trail, 5/7 = P2, 1..15 walls.
fn cell_color(st: &NibblesState, x: i32, y: i32) -> u8 {
    // C redrawNibblesScreen paints the NI_Screen value directly: the body
    // trail IS the screen layer (head values left behind by setNibbleDot,
    // tail cells cleared to 0), so no separate body overlay exists
    st.walls[(y * GRID_W + x) as usize]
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
                draw_nibbles(&mut v, &st, &default_scores());
            }
        }
        st.wrap = true;
        for _ in 0..2000 {
            game_update(&mut st, 1.0 / 60.0);
        }
        let mut v = Video::new();
        draw_nibbles(&mut v, &st, &default_scores());
    }

    #[test]
    fn one_player_has_no_second_snake() {
        let mut st = NibblesState {
            num_players: 0,
            ..NibblesState::default()
        };
        new_game(&mut st);
        // C fills the P2 array even in one-player mode (the spawn markers
        // are parsed unconditionally); the player logic simply never moves
        // or draws it, so it sits on the spawn point forever
        let spawn = st.p2_start;
        assert!(st.p2.iter().all(|&c| c == spawn));
        for _ in 0..600 {
            game_update(&mut st, 1.0 / 60.0);
        }
        assert!(st.p2.iter().all(|&c| c == spawn), "the second snake must stay untouched");
        // two players does spawn it
        st.num_players = 1;
        new_game(&mut st);
        assert!(!st.p2.is_empty());
    }

    #[test]
    fn numbers_are_sequential() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        assert_eq!(st.number, 1, "first number is 1, not random");
        // place each number on a free cell next to the head and eat it;
        // the counter must run 1..9 and the 9th must finish the level
        for expected in 1..=9i32 {
            assert_eq!(st.number, expected);
            let (hx, hy) = st.p1[0];
            let cur = st.p1_dir;
            let spot = [(0, hx + 1, hy), (2, hx - 1, hy), (3, hx, hy + 1), (1, hx, hy - 1)]
                .into_iter()
                // C's buffer gate rejects the reversal of the current dir
                .filter(|&(d, _, _)| (d + 2) % 4 != cur)
                .find(|&(_, x, y)| {
                    x >= 0 && y >= 0 && x < GRID_W && y < GRID_H && st.walls[(y * GRID_W + x) as usize] == 0 && !st.p1.iter().any(|&(a, b)| a == x && b == y)
                })
                .map(|(_, x, y)| (x, y));
            let (nx, ny) = spot.expect("free neighbor for the number");
            st.number_x = nx;
            st.number_y = ny;
            st.number_live = true;
            let n0 = st.number;
            for _ in 0..200 {
                // eating regenerates the next number, so watch the counter
                if st.number != n0 {
                    break;
                }
                // steer one step toward the number
                let (hx, hy) = st.p1[0];
                let d = if hx < nx {
                    0
                } else if hx > nx {
                    2
                } else if hy < ny {
                    3
                } else {
                    1
                };
                st.p1_queue.clear();
                st.p1_queue.push(d);
                game_update(&mut st, 1.0 / 60.0);
                // C pops the blocking "Level finished!" box first, then
                // finish_level applies the level change
                if st.level_box.is_some() {
                    finish_level(&mut st);
                }
            }
            if expected == 9 {
                // eating the 9th finishes the level: counter resets to 1
                assert_eq!(st.level, 1);
                assert_eq!(st.number, 1);
            } else {
                assert_eq!(st.number, n0 + 1, "number {} was not eaten", expected);
            }
        }
        assert_eq!(st.level, 1, "the 9th number finishes the level");
        assert_eq!(st.number, 1, "the new level starts its numbers at 1");
    }

    #[test]
    /// user report 2026-12-16 "the snake can pass through it's own body":
    /// C's nibblesInvalid tests NI_Screen 1..15 and the body trail keeps the
    /// head values 5/6/7 on that layer, so running into any body cell is
    /// fatal. Drive a straight trail and fold the head back into it.
    #[test]
    fn running_into_ones_own_body_kills_like_c() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        st.num_players = 2;
        st.wrap = true;
        st.walls.iter_mut().for_each(|v| *v = 0);
        st.p1 = vec![(10, 10), (9, 10), (8, 10)];
        st.p1_no_clear = 4; // hold the tail so the trail persists
        for (x, y) in [(10, 10), (9, 10), (8, 10)] {
            st.walls[(y * GRID_W + x) as usize] = 6;
        }
        st.p1_dir = 1; // up, off the trail line
        move_tick(&mut st);
        assert_eq!(st.p1[0], (10, 9), "a free step survives");
        assert_eq!(st.msg, None);
        let lives = st.p1_lives;
        st.p1_dir = 3; // down: straight back into the trail cell (10,10)
        move_tick(&mut st);
        assert_eq!(st.p1_lives, lives - 1, "the own-body hit bleeds a life");
        assert_eq!(st.p1[0], (10, 10), "C's NoMove keeps the head on the fatal cell");
        assert_eq!(st.msg, Some("Player 1 died!"));
        // user report 2026-12-16 + C nibblesDecLives else-branch: after the
        // death box newNibblesGame respawns at the level start, keeping the
        // bled lives, the score and the level
        st.msg = None; // the GUI consumes it when the box opens
        st.p1_score = 5000;
        respawn_round(&mut st);
        assert_eq!(st.p1[0], st.p1_start, "the snake respawns at the level start");
        assert_eq!(st.p1_lives, lives - 1, "the bled life stays bled");
        assert_eq!(st.p1_score, 5000, "the score survives the respawn");
        assert!(st.playing, "the game continues from a fresh round");
        assert!(st.number_live, "a fresh number is seeded");
        assert_eq!(
            st.walls.iter().filter(|&&v| v == 6).count(),
            1,
            "the old trail is gone: only the respawned head dot remains"
        );
    }

    #[test]
    fn death_warps_the_head_and_bleeds_a_life() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        st.num_players = 2;
        st.wrap = false;
        let lives = st.p1_lives;
        // C moves first, then the edge check: the fatal step warps the head
        // to the far edge (the %= lines run unconditionally), where the
        // edge-direction arm of nibblesInvalid reads it as the warp death
        st.p1[0] = (25, 0);
        st.p1_dir = 1;
        move_tick(&mut st);
        assert_eq!(st.p1_lives, lives - 1);
        assert_eq!(st.p1[0].1, 22, "the head warps to the opposite edge");
        assert!(st.playing, "lives remain: the game continues");
        for _ in 0..(lives - 1) {
            st.p1[0] = (25, 0);
            st.p1_dir = 1;
            move_tick(&mut st);
        }
        assert!(!st.playing, "the last life ends the game");
    }

    /// wrap off: an edge step warps the head to the far edge and kills;
    /// wrap on: the same step wraps through the far edge alive
    #[test]
    fn edge_step_warps_and_kills_without_wrap_only_wraps_with_it() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        st.num_players = 2;
        st.p1[0] = (0, 10);
        st.p1_dir = 2;
        let lives = st.p1_lives;
        move_tick(&mut st);
        assert_eq!(st.p1[0], (50, 10), "wrap off: the fatal step warps and kills");
        assert_eq!(st.p1_lives, lives - 1);
        st.wrap = true;
        st.p1_lives = lives;
        st.p1[0] = (0, 10);
        move_tick(&mut st);
        assert_eq!(st.p1[0], (50, 10), "wrap on steps through the left edge");
    }

    #[test]
    fn level_layouts_come_from_the_stage_sheet() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        // level 0 is an open maze: no wall cells; after C 402-404 the only
        // non-zero cells are the head dots written at game start
        assert!(
            st.walls.iter().all(|&v| v == 0 || v == 6 || v == 7),
            "level 0 is open in C (only the start head dots are on screen)"
        );
        assert_eq!(st.walls[(st.p1_start.1 * GRID_W + st.p1_start.0) as usize], 6);
        assert_ne!(st.p1_start, st.p2_start, "markers seed distinct starts");
        assert_eq!(st.p1.len(), 5, "C seeds the bodies at length 5");
        assert_eq!(st.p1[0], st.p1_start);
        // level 1 has a real wall layout (different stage window)
        st.level = 1;
        create_level(&mut st, 1);
        assert!(st.walls.iter().filter(|&&v| v != 0).count() >= 20);
    }
}

#[cfg(test)]
mod crosscheck_tests {
    use super::*;

    /// C SCALE_VBLANK_DELTA_REV on the four difficulties
    #[test]
    fn speed_scale_matches_c_vblank_rescale() {
        assert_eq!(scale60(12), 10);
        assert_eq!(scale60(8), 7);
        assert_eq!(scale60(6), 5);
        assert_eq!(scale60(4), 3);
    }

    /// C nibblesPlay seeds the first countdown from NI_Speeds[2] and lives
    /// at five; the first move lands five 60 Hz ticks in regardless of speed
    #[test]
    fn new_game_seeds_five_lives_and_the_c_first_tick() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        assert_eq!(st.p1_lives, 5);
        assert_eq!(st.p2_lives, 5);
        let head = st.p1[0];
        game_update(&mut st, 4.0 / 60.0);
        assert_eq!(st.p1[0], head, "four ticks in the head has not moved");
        game_update(&mut st, 1.0 / 60.0);
        assert_ne!(st.p1[0], head, "the fifth tick is the C first move");
    }

    /// C decLives message text and the eternal-lives cheat gate
    #[test]
    fn dec_lives_messages_and_eternal_gate() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        dec_lives(&mut st, 1, 0);
        assert_eq!(st.msg, Some("Player 1 died!"));
        assert_eq!(st.p1_lives, 4);
        st.eternal = true;
        dec_lives(&mut st, 1, 1);
        assert_eq!(st.msg, Some("Both players died!"));
        assert_eq!(st.p1_lives, 4, "eternal lives freeze the counter");
    }

    /// C moveNibblesPlayers: a fatal edge step warps the head to the
    /// opposite edge (the %= lines run unconditionally), raises the death
    /// message and keeps the game running while lives remain
    #[test]
    fn wall_death_warps_the_head_and_keeps_playing() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        st.wrap = false;
        st.num_players = 2;
        st.p1[0] = (50, 5);
        st.p1_dir = 0;
        move_tick(&mut st);
        assert_eq!(st.msg, Some("Player 1 died!"));
        assert_eq!(st.p1[0].0, 0, "the head warps to the opposite edge");
        assert!(st.playing, "lives remain: the game continues");
    }

    /// C cheat codes: TRITON outside a game toggles eternal lives with the
    /// Triton declarations box, SKIP inside a game skips to the next level
    #[test]
    fn cheat_codes_match_c() {
        let mut st = NibblesState::default();
        new_game(&mut st);
        // C picks the TRITON code only while no game runs (editor.NI_Play false)
        st.playing = false;
        let lvl = st.level;
        for ch in b"TRIT".iter().copied() {
            assert_eq!(cheat_feed(&mut st, ch), None);
        }
        assert_eq!(cheat_feed(&mut st, b'O'), None);
        assert_eq!(
            cheat_feed(&mut st, b'N'),
            Some("Eternal lives activated!"),
            "the last letter raises the declarations box"
        );
        assert!(st.eternal);
        assert_eq!(cheat_feed(&mut st, b'X'), None);
        for ch in b"TRITON".iter().copied().take(5) {
            assert_eq!(cheat_feed(&mut st, ch), None);
        }
        assert_eq!(cheat_feed(&mut st, b'N'), Some("Eternal lives deactivated!"));
        assert!(!st.eternal, "the code toggles back");
        st.playing = true;
        for ch in b"SKIP" {
            assert_eq!(cheat_feed(&mut st, *ch), None);
        }
        // C nibblesNewLevel blocks on its okBox; the level lands after it
        assert_eq!(st.level_box, Some(lvl + 1), "SKIP pops the level box");
        finish_level(&mut st);
        assert_eq!(st.level, lvl + 1, "SKIP skips to the next level");
    }

    #[test]
    fn pair_death_and_wrapped_level_bonus_match_c() {
        // C moveNibblesPlayers checks the PAIR first: both heads in a wall
        // in the same tick bleeds both lives
        let mut st = NibblesState {
            num_players: 1,
            ..NibblesState::default()
        };
        new_game(&mut st);
        st.surround = true; // no tail writes, keeps the geometry simple
        let h1 = st.p1[0];
        let h2 = st.p2[0];
        for (x, y) in [(h1.0 + 1, h1.1), (h2.0 + 1, h2.1)] {
            if x < GRID_W {
                st.walls[(y * GRID_W + x) as usize] = 4;
            }
        }
        st.p1_dir = 0;
        st.p2_dir = 0;
        move_tick(&mut st);
        assert_eq!(st.p1_lives, 4);
        assert_eq!(st.p2_lives, 4, "both heads in walls bleeds BOTH lives (C pair check)");
        assert_eq!(st.msg, Some("Both players died!"));

        // C level bonus: 0x10000 + (int16_t)((12 - NI_CurSpeed) * 0x2000)
        // -- Average (8) wraps the int16 and pays LESS than Novice
        let mut st = NibblesState {
            speed: 1,
            ..NibblesState::default()
        };
        new_game(&mut st);
        st.level_box = Some(1);
        finish_level(&mut st);
        assert_eq!(st.p1_score, 0x10000 - 32768, "Average bonus must wrap like C");
        let mut st = NibblesState::default();
        new_game(&mut st); // Novice (12): bonus is exactly 0x10000
        st.level_box = Some(1);
        finish_level(&mut st);
        assert_eq!(st.p1_score, 0x10000);
    }
}
