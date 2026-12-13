//! Port of ft2-clone's About screen (src/ft2_about.c): starfield over a
//! black-key region, the FT2 logo blit, credit texts and the Exit button.
//!
//! C's starfield is seeded from SDL ticks (`randomize()` at startup), so the
//! star positions are non-deterministic by design in the original too; this
//! port replicates the algorithm (LCG `randoml`, 2048 stars, rotation matrix,
//! shine blending with the STAR_PIXEL_ID marker) rather than the exact field.

use crate::about_logo::ABOUT_LOGO_RGB;
use crate::framework::draw_framework;
use crate::gfxdata::FONT1_WIDTHS;
use crate::video::{Font, Video, PAL_FORGRND};

pub const NUM_STARS: usize = 2048;
pub const ABOUT_SCREEN_X: i32 = 3;
pub const ABOUT_SCREEN_Y: i32 = 3;
pub const ABOUT_SCREEN_W: i32 = 626;
pub const ABOUT_SCREEN_H: i32 = 167;
pub use crate::about_logo::{ABOUT_LOGO_H, ABOUT_LOGO_W};
const BG_COLORKEY: u32 = 0;
const STAR_PIXEL_ID: u32 = 0xFE00_0000;
const STAR_Z_SPEED: i32 = 3;
const SCALE: f32 = 32767.0;
const STAR_SHINE_ALPHA: u32 = (65535 * 33) / 100;

pub struct AboutState {
    pub stars: Vec<[i16; 3]>,
    pub last_star_pos: Vec<i32>,
    pub rot: [f32; 3],
    pub matrix: [[i16; 3]; 3],
    pub rand_seed: u32,
    pub inited: bool,
}

impl AboutState {
    pub fn new() -> Self {
        AboutState {
            stars: vec![[0; 3]; NUM_STARS],
            last_star_pos: vec![-1; NUM_STARS],
            rot: [0.0; 3],
            matrix: [[0; 3]; 3],
            rand_seed: 0,
            inited: false,
        }
    }

    /// C randoml: randSeed *= 134775813; randSeed++; (seed * limit) >> 32.
    fn randoml(&mut self, limit: i32) -> i32 {
        self.rand_seed = self.rand_seed.wrapping_mul(134775813).wrapping_add(1);
        (((self.rand_seed as i64) * limit as i64) >> 32) as i32
    }
}

fn put_pixel(ov: &mut [u32], x: i32, y: i32, color: u32) {
    if x >= ABOUT_SCREEN_X + ABOUT_SCREEN_W || y >= ABOUT_SCREEN_Y + ABOUT_SCREEN_H {
        return;
    }
    let pos = (y * 632 + x) as usize;
    if ov[pos] == BG_COLORKEY {
        ov[pos] = color | STAR_PIXEL_ID;
    }
}

fn clear_pixel(ov: &mut [u32], x: i32, y: i32) {
    if x >= ABOUT_SCREEN_X + ABOUT_SCREEN_W || y >= ABOUT_SCREEN_Y + ABOUT_SCREEN_H {
        return;
    }
    let pos = (y * 632 + x) as usize;
    if ov[pos] & 0xFF00_0000 == STAR_PIXEL_ID {
        ov[pos] = BG_COLORKEY;
    }
}

fn blend_pixels(ov: &mut [u32], x: i32, y: i32, b_r: i32, b_g: i32, b_b: i32, alpha: u32) {
    let pos = (y * 632 + x) as usize;
    let pixel_a = ov[pos];
    let inv_alpha = alpha ^ 0xFFFF;
    let r = ((((pixel_a >> 16) & 0xFF) as i32 * inv_alpha as i32) + (b_r * alpha as i32)) >> 16;
    let g = ((((pixel_a >> 8) & 0xFF) as i32 * inv_alpha as i32) + (b_g * alpha as i32)) >> 16;
    let b = (((pixel_a & 0xFF) as i32 * inv_alpha as i32) + (b_b * alpha as i32)) >> 16;
    if pixel_a == BG_COLORKEY {
        ov[pos] = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32) | STAR_PIXEL_ID;
    }
}

fn rotate_starfield_matrix(st: &mut AboutState) {
    let f_2pi = std::f32::consts::TAU;
    let rx2p = st.rot[0] * f_2pi;
    let xsin = rx2p.sin();
    let xcos = rx2p.cos();
    let ry2p = st.rot[1] * f_2pi;
    let ysin = ry2p.sin();
    let ycos = ry2p.cos();
    let rz2p = st.rot[2] * f_2pi;
    let zsin = rz2p.sin();
    let zcos = rz2p.cos();

    st.matrix[0][0] = (SCALE * ((xcos * zcos) + (zsin * xsin * ysin))) as i16;
    st.matrix[1][0] = (SCALE * (xsin * ycos)) as i16;
    st.matrix[2][0] = (SCALE * ((zcos * xsin * ysin) - (xcos * zsin))) as i16;

    st.matrix[0][1] = (SCALE * ((zsin * xcos * ysin) - (xsin * zcos))) as i16;
    st.matrix[1][1] = (SCALE * (xcos * ycos)) as i16;
    st.matrix[2][1] = (SCALE * ((xsin * zsin) + (zcos * xcos * ysin))) as i16;

    st.matrix[0][2] = (SCALE * (ycos * zsin)) as i16;
    st.matrix[1][2] = (SCALE * (0.0f32 - ysin)) as i16;
    st.matrix[2][2] = (SCALE * (ycos * zcos)) as i16;
}

const TEXT0: &str = "Original FT2 by Magnus \"Vogue\" H\u{E4}gdahl & Fredrik \"Mr.H\" Huss";
const TEXT1: &str = "Clone by Olav \"8bitbubsy\" S\u{ED}rensen";
const TEXT2: &str = "https://16-bits.org";

/// (x, y, w, h) rects the starfield must stay behind: C's putPixel only
/// paints where the frame buffer is still BG_COLORKEY, so stars never
/// cross the logo, the credit texts or the exit button.
#[derive(Debug)]
pub struct StarSkipRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

fn starfield(ov: &mut [u32], st: &mut AboutState, skip: &[StarSkipRect]) {
    for i in 0..NUM_STARS {
        if st.last_star_pos[i] != -1 {
            let x = st.last_star_pos[i] >> 16;
            let y = st.last_star_pos[i] & 0xFFFF;
            st.last_star_pos[i] = -1;
            clear_pixel(ov, x, y);
            clear_pixel(ov, x - 1, y);
            clear_pixel(ov, x + 1, y);
            clear_pixel(ov, x, y - 1);
            clear_pixel(ov, x, y + 1);
        }

        let mut z = st.stars[i][2] as i32 + STAR_Z_SPEED;
        if z > 16384 {
            z -= 32768;
        }
        st.stars[i][2] = z as i16;

        let m = st.matrix;
        let z =
            (((m[0][2] as i32) * (st.stars[i][0] as i32) + (m[1][2] as i32) * (st.stars[i][1] as i32) + (m[2][2] as i32) * (st.stars[i][2] as i32)) >> 15) + 16384;
        if z <= 0 {
            continue;
        }

        let mut y = ((((m[0][1] as i32) * (st.stars[i][0] as i32) + (m[1][1] as i32) * (st.stars[i][1] as i32) + (m[2][1] as i32) * (st.stars[i][2] as i32)) >> 15) * 400) / z;
        y += ABOUT_SCREEN_H / 2;
        if y < 0 || (y as u32) >= ABOUT_SCREEN_H as u32 {
            continue;
        }

        let mut x = ((((m[0][0] as i32) * (st.stars[i][0] as i32) + (m[1][0] as i32) * (st.stars[i][1] as i32) + (m[2][0] as i32) * (st.stars[i][2] as i32)) >> 15) * 400) / z;
        x += ABOUT_SCREEN_W / 2;
        if x < 0 || (x as u32) >= ABOUT_SCREEN_W as u32 {
            continue;
        }

        let out_x = ABOUT_SCREEN_X + x;
        let out_y = ABOUT_SCREEN_Y + y;

        // only draw a star where it's not over the logo or texts
        if ov[(out_y * 632 + out_x) as usize] != BG_COLORKEY {
            continue;
        }
        let skipped = |x: i32, y: i32| {
            skip.iter()
                .any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
        };
        if skipped(out_x, out_y) {
            continue;
        }

        let mut intensity255 = z >> 7;
        if intensity255 > 255 {
            intensity255 = 255;
        }
        intensity255 ^= 255;

        let r = (intensity255 - 96).max(0);
        let g = (intensity255 - 48).max(0);
        let b = (intensity255 + 64).min(255);

        put_pixel(ov, out_x, out_y, ((r as u32) << 16) | ((g as u32) << 8) | (b as u32));

        if out_x - 1 >= ABOUT_SCREEN_X && !skipped(out_x - 1, out_y) {
            blend_pixels(ov, out_x - 1, out_y, r, g, b, STAR_SHINE_ALPHA);
        }
        if out_x + 1 < ABOUT_SCREEN_X + ABOUT_SCREEN_W && !skipped(out_x + 1, out_y) {
            blend_pixels(ov, out_x + 1, out_y, r, g, b, STAR_SHINE_ALPHA);
        }
        if out_y - 1 >= ABOUT_SCREEN_Y && !skipped(out_x, out_y - 1) {
            blend_pixels(ov, out_x, out_y - 1, r, g, b, STAR_SHINE_ALPHA);
        }
        if out_y + 1 < ABOUT_SCREEN_Y + ABOUT_SCREEN_H && !skipped(out_x, out_y + 1) {
            blend_pixels(ov, out_x, out_y + 1, r, g, b, STAR_SHINE_ALPHA);
        }

        st.last_star_pos[i] = (out_x << 16) | out_y;
    }
}

fn text_width(text: &str) -> usize {
    text.bytes()
        .map(|c| FONT1_WIDTHS[(c & 0x7F) as usize] as usize)
        .sum()
}

fn text_out(v: &mut Video, x: usize, y: usize, text: &str) {
    let mut cx = x;
    for chr in text.bytes() {
        v.char_out(Font::Font1, cx, y, PAL_FORGRND, chr);
        cx += FONT1_WIDTHS[(chr & 0x7F) as usize] as usize;
    }
}

/// Draw one About-screen frame: static chrome (framework boxes, black-key
/// region, logo, credits, Exit button) plus the animated starfield step.
/// Logo, the four credit texts and the exit push button: the starfield
/// stays behind all of them.
pub fn skip_rects(text3: &str) -> Vec<StarSkipRect> {
    use crate::video::{text_width, Font};
    let mut rects = vec![StarSkipRect {
        x: ((632 - ABOUT_LOGO_W) / 2) as i32,
        y: 30,
        w: ABOUT_LOGO_W as i32,
        h: ABOUT_LOGO_H as i32,
    }];
    let texts = [TEXT0, TEXT1, TEXT2, text3];
    let ys = [157 - 34, 157 - 12, 157 - 12, 157];
    for (i, t) in texts.iter().enumerate() {
        let w = text_width(Font::Font1, t);
        let x = if i == 2 || i == 3 {
            (632 - 8) - w
        } else {
            (632 - w) / 2
        };
        rects.push(StarSkipRect {
            x: x as i32,
            y: ys[i],
            w: w as i32,
            h: 8,
        });
    }
    let b = crate::framework::EXIT_ABOUT;
    rects.push(StarSkipRect {
        x: b.x as i32,
        y: b.y as i32,
        w: b.w as i32,
        h: b.h as i32,
    });
    rects
}

pub fn draw_about_screen(v: &mut Video, st: &mut AboutState, text3: &str) {
    if !st.inited {
        st.inited = true;
        st.rand_seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u32)
            .unwrap_or(0);
        for i in 0..NUM_STARS {
            st.stars[i][0] = (st.randoml(32768) - 16384) as i16;
            st.stars[i][1] = (st.randoml(32768) - 16384) as i16;
            st.stars[i][2] = (st.randoml(32768) - 16384) as i16;
        }
    }

    // framework boxes (C showAboutScreen)
    draw_framework(v, 0, 0, 632, 173, true);
    draw_framework(v, 2, 2, 628, 169, false);

    // black-key region (fb shows PAL_BCKGRND where the overlay is empty)
    for y in ABOUT_SCREEN_Y..ABOUT_SCREEN_Y + ABOUT_SCREEN_H {
        for x in ABOUT_SCREEN_X..ABOUT_SCREEN_X + ABOUT_SCREEN_W {
            let pos = (y * 632 + x) as usize;
            v.fb[pos] = crate::video::PAL_BCKGRND;
        }
    }
    for y in ABOUT_SCREEN_Y..ABOUT_SCREEN_Y + ABOUT_SCREEN_H {
        for x in ABOUT_SCREEN_X..ABOUT_SCREEN_X + ABOUT_SCREEN_W {
            v.rgb_overlay[(y * 632 + x) as usize] = BG_COLORKEY;
        }
    }

    // starfield step; stars stay behind the logo, credit texts and exit
    // button (C putPixel's BG_COLORKEY gate, split across two buffers here)
    rotate_starfield_matrix(st);
    starfield(&mut v.rgb_overlay, st, &skip_rects(text3));
    st.rot[0] -= 0.0003;
    st.rot[1] -= 0.0002;
    st.rot[2] += 0.0001;

    // FT2 logo
    {
        let ov = &mut v.rgb_overlay;
        for y in 0..ABOUT_LOGO_H {
            for x in 0..ABOUT_LOGO_W {
                let src = (y * ABOUT_LOGO_W + x) * 3;
                let r = ABOUT_LOGO_RGB[src] as u32;
                let g = ABOUT_LOGO_RGB[src + 1] as u32;
                let b = ABOUT_LOGO_RGB[src + 2] as u32;
                // C blit32 skips the 0x00FF00 colorkey pixels (ft2_gui.c:742)
                if (r << 16) | (g << 8) | b == 0x00FF00 {
                    continue;
                }
                ov[((30 + y as i32) * 632) as usize + ((632 - ABOUT_LOGO_W) / 2) + x] =
                    (r << 16) | (g << 8) | b;
            }
        }
    }

    // credit texts
    let text0 = TEXT0;
    let text1 = TEXT1;
    let text2 = TEXT2;
    let x0 = (632 - text_width(text0)) / 2;
    let x1 = (632 - text_width(text1)) / 2;
    let x2 = (632 - 8) - text_width(text2);
    let x3 = (632 - 8) - text_width(text3);
    text_out(v, x0, 157 - 34, text0);
    text_out(v, x1, 157 - 12, text1);
    text_out(v, x2, 157 - 12, text2);
    text_out(v, x3, 157, text3);

}