//! Instrument editor screen — port of C's `showInstEditor` surface
//! (src/ft2_inst_ed.c). v1 draws the static chrome plus live values from the
//! engine instrument: frameworks, shadow labels, the seven horizontal
//! fixed-thumb scrollbars, 46 pushbuttons, six checkboxes, the four
//! auto-vibrato waveforms + radio circles, both envelope graphs
//! (writeEnvelope incl. loop/sustain markers and the invert-on-draw line
//! renderer), and the numeric readouts (volume/pan/F.tune/fadeout/vib.*/
//! C-4 Hz/relative note). The piano and envelope-point editing are
//! deferred; the mouse-hover coordinate readouts (drawVolEnvCoords) need
//! editor state the headless capture does not have.

use ft2_core::consts::{ENV_ENABLED, ENV_LOOP, ENV_SUSTAIN};
use ft2_core::data::Module;
use ft2_core::tables::{AMIGA_PERIOD_LUT, LINEAR_PERIOD_LUT};

use crate::framework::{draw_framework, draw_push_button, PushButton};
use crate::video::{
    Video, Font, PAL_BLCKMRK, PAL_BLCKTXT, PAL_BUTTON1, PAL_BUTTON2, PAL_BUTTONS,
    PAL_BCKGRND, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND, PAL_PATTEXT,
};

// ---------------------------------------------------------------------------
// Bitmap assets extracted through C's loadBMPs (one byte per pixel, palette
// index): vibratoWaveforms 4 x (12*10), radiobuttonGfx 2 x (11*11),
// checkboxGfx 4 x (13*12).
// ---------------------------------------------------------------------------

pub const VIB_WAVEFORMS: [u8; 480] = [
    0x04, 0x04, 0x05, 0x05, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x04, 0x08,
    0x05, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x05, 0x08, 0x04, 0x04,
    0x04, 0x04, 0x04, 0x04, 0x05, 0x04, 0x08, 0x04, 0x04, 0x05, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x04, 0x04, 0x08, 0x04, 0x04,
    0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x04,
    0x04, 0x05, 0x04, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x05, 0x08, 0x04,
    0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x05, 0x04, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x04, 0x04, 0x04, 0x08, 0x08, 0x04, 0x04, 0x05, 0x05, 0x05, 0x05, 0x05, 0x05, 0x04, 0x04,
    0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x08, 0x08, 0x08, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04,
    0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04,
    0x04, 0x04, 0x05, 0x04, 0x04, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08,
    0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x05, 0x05,
    0x05, 0x05, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08,
    0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x05, 0x05, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x05,
    0x04, 0x04, 0x04, 0x04, 0x05, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x05, 0x04, 0x04, 0x04,
    0x04, 0x05, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x05, 0x04, 0x04, 0x04, 0x04, 0x05, 0x04,
    0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x04, 0x04, 0x04, 0x04, 0x05, 0x04, 0x05, 0x08, 0x04,
    0x04, 0x04, 0x04, 0x08, 0x04, 0x04, 0x04, 0x04, 0x05, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x04, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x04, 0x04,
    0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x04, 0x04, 0x05, 0x04, 0x05, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x04,
    0x08, 0x05, 0x08, 0x04, 0x04, 0x04, 0x05, 0x04, 0x04, 0x05, 0x04, 0x08, 0x04, 0x05, 0x08, 0x04,
    0x04, 0x05, 0x04, 0x08, 0x05, 0x04, 0x08, 0x04, 0x04, 0x05, 0x08, 0x04, 0x05, 0x04, 0x08, 0x04,
    0x04, 0x08, 0x04, 0x04, 0x04, 0x05, 0x08, 0x05, 0x04, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x05, 0x05, 0x04, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x05, 0x08, 0x08,
    0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04,
];

pub const RADIOBUTTON_GFX: [u8; 242] = [
    0x04, 0x04, 0x04, 0x04, 0x09, 0x09, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x09, 0x09,
    0x08, 0x09, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x09, 0x09, 0x08, 0x04, 0x08, 0x09, 0x04, 0x04,
    0x04, 0x04, 0x09, 0x09, 0x08, 0x04, 0x04, 0x04, 0x08, 0x09, 0x04, 0x04, 0x09, 0x09, 0x08, 0x04,
    0x04, 0x04, 0x04, 0x04, 0x08, 0x09, 0x04, 0x08, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x08, 0x08, 0x04, 0x08, 0x00, 0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x08, 0x08, 0x04, 0x04, 0x08,
    0x00, 0x04, 0x04, 0x04, 0x00, 0x08, 0x08, 0x04, 0x04, 0x04, 0x04, 0x08, 0x00, 0x04, 0x00, 0x08,
    0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x08, 0x00, 0x08, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x04, 0x04, 0x08, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x08, 0x08, 0x04,
    0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x08, 0x08, 0x00, 0x08, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x08, 0x08, 0x00, 0x04, 0x00, 0x08, 0x04, 0x04, 0x04, 0x04, 0x08, 0x08, 0x00, 0x04, 0x05,
    0x04, 0x00, 0x08, 0x04, 0x04, 0x08, 0x08, 0x00, 0x04, 0x05, 0x05, 0x05, 0x04, 0x00, 0x08, 0x04,
    0x08, 0x00, 0x04, 0x05, 0x05, 0x05, 0x05, 0x05, 0x04, 0x08, 0x08, 0x04, 0x09, 0x08, 0x04, 0x05,
    0x05, 0x05, 0x04, 0x08, 0x09, 0x09, 0x04, 0x04, 0x09, 0x08, 0x04, 0x05, 0x04, 0x08, 0x09, 0x09,
    0x04, 0x04, 0x04, 0x04, 0x09, 0x08, 0x04, 0x08, 0x09, 0x09, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x09, 0x08, 0x09, 0x09, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x09, 0x09, 0x04, 0x04,
    0x04, 0x04,
];

pub const CHECKBOX_GFX: [u8; 624] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0b, 0x0b,
    0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x0a,
    0x00, 0x00, 0x0b, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x0a, 0x00, 0x00, 0x0b,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x06, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06,
    0x0a, 0x00, 0x00, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00,
    0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06,
    0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b, 0x0b,
    0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x0a, 0x00, 0x00,
    0x0b, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x06, 0x06, 0x06, 0x06,
    0x06, 0x00, 0x00, 0x06, 0x0a, 0x00, 0x00, 0x0b, 0x00, 0x00, 0x06, 0x06, 0x06, 0x00, 0x00, 0x06,
    0x06, 0x0a, 0x00, 0x00, 0x0b, 0x06, 0x00, 0x00, 0x06, 0x00, 0x00, 0x06, 0x06, 0x06, 0x0a, 0x00,
    0x00, 0x0b, 0x06, 0x06, 0x00, 0x00, 0x00, 0x06, 0x06, 0x06, 0x06, 0x0a, 0x00, 0x00, 0x0b, 0x06,
    0x06, 0x06, 0x00, 0x06, 0x06, 0x06, 0x06, 0x06, 0x0a, 0x00, 0x00, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x00, 0x00, 0x0a,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x06, 0x00, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00,
    0x00, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x06, 0x00, 0x00,
    0x0a, 0x06, 0x00, 0x00, 0x06, 0x06, 0x06, 0x00, 0x00, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06,
    0x00, 0x00, 0x06, 0x00, 0x00, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x00, 0x00,
    0x00, 0x06, 0x06, 0x06, 0x06, 0x00, 0x00, 0x0a, 0x06, 0x06, 0x06, 0x06, 0x00, 0x06, 0x06, 0x06,
    0x06, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

// ---------------------------------------------------------------------------
// Widget tables (ft2_pushbuttons.c / ft2_checkboxes.c / ft2_scrollbars.c /
// ft2_radiobuttons.c, transcribed by function name).
// ---------------------------------------------------------------------------

const fn pb(x: u16, y: u16, w: u16, h: u16, cap1: &'static str) -> PushButton {
    PushButton { x, y, w, h, cap1, cap2: None }
}

/// C showInstEditor's 46 pushbuttons, in draw order.
pub const INST_BUTTONS: [PushButton; 47] = [
    pb(200, 175, 23, 12, "\x05"), pb(222, 175, 24, 12, "\x06"), pb(245, 175, 24, 12, "\x07"),
    pb(268, 175, 24, 12, "\x08"), pb(291, 175, 24, 12, "\x09"), pb(314, 175, 24, 12, "\x0a"),
    pb(200, 262, 23, 12, "\x05"), pb(222, 262, 24, 12, "\x06"), pb(245, 262, 24, 12, "\x07"),
    pb(268, 262, 24, 12, "\x08"), pb(291, 262, 24, 12, "\x09"), pb(314, 262, 24, 12, "\x0a"),
    pb(341, 175, 47, 16, "Add"), pb(389, 175, 46, 16, "Del"),
    pb(398, 204, 19, 13, "\x01"), pb(416, 204, 19, 13, "\x02"),
    pb(398, 231, 19, 13, "\x01"), pb(416, 231, 19, 13, "\x02"),
    pb(398, 245, 19, 13, "\x01"), pb(416, 245, 19, 13, "\x02"),
    pb(341, 262, 47, 16, "Add"), pb(389, 262, 46, 16, "Del"),
    pb(398, 291, 19, 13, "\x01"), pb(416, 291, 19, 13, "\x02"),
    pb(398, 318, 19, 13, "\x01"), pb(416, 318, 19, 13, "\x02"),
    pb(398, 332, 19, 13, "\x01"), pb(416, 332, 19, 13, "\x02"),
    pb(521, 175, 23, 13, "\x03"), pb(606, 175, 23, 13, "\x04"),
    pb(521, 189, 23, 13, "\x03"), pb(606, 189, 23, 13, "\x04"),
    pb(521, 203, 23, 13, "\x03"), pb(606, 203, 23, 13, "\x04"),
    pb(521, 220, 23, 13, "\x03"), pb(606, 220, 23, 13, "\x04"),
    pb(521, 234, 23, 13, "\x03"), pb(606, 234, 23, 13, "\x04"),
    pb(521, 248, 23, 13, "\x03"), pb(606, 248, 23, 13, "\x04"),
    pb(521, 262, 23, 13, "\x03"), pb(606, 262, 23, 13, "\x04"),
    pb(570, 276, 59, 16, "Exit"),
    pb(441, 312, 94, 16, "Octave up"), pb(536, 312, 93, 16, "Halftone up"),
    pb(441, 329, 94, 16, "Octave down"), pb(536, 329, 93, 16, "Halftone down"),
];

/// Index of the Exit button (570, 276) inside INST_BUTTONS.
pub const INST_EXIT_IDX: usize = 42;

/// C checkBoxes[]: (x, y, w, h) for VENV, VENV_SUS, VENV_LOOP, PENV,
/// PENV_SUS, PENV_LOOP.
pub const INST_CHECKBOXES: [(u16, u16, u16, u16); 6] = [
    (3, 175, 118, 12), (341, 192, 64, 12), (341, 217, 70, 12),
    (3, 262, 123, 12), (341, 279, 64, 12), (341, 304, 70, 12),
];

/// C scrollBars[] instrument-editor rows: (x, y, w, h, end). page is 1 and
/// the thumb size fixed at 15 for all seven.
pub const INST_SCROLLBARS: [(u16, u16, u16, u16, u32); 7] = [
    (544, 175, 62, 13, 64), (544, 189, 62, 13, 255), (544, 203, 62, 13, 255),
    (544, 220, 62, 13, 0xfff), (544, 234, 62, 13, 0x3f), (544, 248, 62, 13, 0xf),
    (544, 262, 62, 13, 0xff),
];

/// C radioButtons[] RB_GROUP_INST_WAVEFORM: (x, y) of the four circles.
pub const INST_RADIOS: [(u16, u16); 4] = [
    (442, 279), (472, 279), (502, 279), (532, 279),
];

const FIXED_THUMB_SIZE: usize = 15;
const CHECKBOX_W: usize = 13;
const CHECKBOX_H: usize = 12;
const RADIOBUTTON_W: usize = 11;
const RADIOBUTTON_H: usize = 11;

const SHARP_NOTE1: [u8; 12] = *b"CCDDFFGGAAAB";
const SHARP_NOTE2: [u8; 12] = *b"-#-#--#-#-#-";

// ---------------------------------------------------------------------------
// Envelope graph primitives (C writeEnvelope helpers).
// ---------------------------------------------------------------------------

fn env_y_off(env_num: i32) -> i32 {
    if env_num == 0 { 189 } else { 276 }
}

fn envelope_pixel(v: &mut Video, env_num: i32, x: i32, y: i32, pal: u8) {
    v.px((x) as usize, (y + env_y_off(env_num)) as usize, pal);
}

/// C envelopeDot: 3x3 block of PAL_BLCKTXT.
fn envelope_dot(v: &mut Video, env_num: i32, x: i32, y: i32) {
    let y = y + env_y_off(env_num);
    for dy in 0..3 {
        for dx in 0..3 {
            v.px((x + dx) as usize, (y + dy) as usize, PAL_BLCKTXT);
        }
    }
}

/// C envelopeLine: Bresenham with the invert-on-draw color rules
/// (BLCKTXT pixels stay, BLCKMRK pixels flip to BLCKTXT, others take pal).
fn envelope_line(v: &mut Video, env_num: i32, x1_in: i32, y1_in: i32, x2_in: i32, y2_in: i32, pal: u8) {
    let x1 = x1_in.clamp(0, 335);
    let x2 = x2_in.clamp(0, 335);
    let y1 = y1_in.clamp(0, 66) + env_y_off(env_num);
    let y2 = y2_in.clamp(0, 66) + env_y_off(env_num);

    let dx = x2 - x1;
    let ax = (dx.unsigned_abs()) << 1;
    let sx = dx.signum() as i32;
    let dy = y2 - y1;
    let ay = (dy.unsigned_abs()) << 1;
    let sy = dy.signum() as i32;
    let mut x = x1;
    let mut y = y1;

    if ax > ay {
        let mut d = (ay - (ax >> 1)) as i32;
        loop {
            let cur = v.fb[y as usize * 632 + x as usize];
            if cur != PAL_BLCKTXT {
                v.px(x as usize, y as usize, if cur == PAL_BLCKMRK { PAL_BLCKTXT } else { pal });
            }
            if x == x2 {
                break;
            }
            if d >= 0 {
                d -= ax as i32;
                y += sy;
            }
            x += sx;
            d += ay as i32;
        }
    } else {
        let mut d = (ax - (ay >> 1)) as i32;
        loop {
            let cur = v.fb[y as usize * 632 + x as usize];
            if cur != PAL_BLCKTXT {
                v.px(x as usize, y as usize, if cur == PAL_BLCKMRK { PAL_BLCKTXT } else { pal });
            }
            if y == y2 {
                break;
            }
            if d >= 0 {
                d -= ay as i32;
                x += sx;
            }
            y += sy;
            d += ax as i32;
        }
    }
    let _ = (x1, x2);
}

/// C envelopeVertLine: every other row over 33 rows, same invert rule.
fn envelope_vert_line(v: &mut Video, env_num: i32, x: i32, y: i32, pal: u8) {
    let mut y = y + env_y_off(env_num);
    for _ in 0..33 {
        let cur = v.fb[y as usize * 632 + x as usize];
        if cur != PAL_BLCKTXT {
            v.px(x as usize, y as usize, pal);
        }
        y += 2;
    }
}

/// C writeEnvelope(envNum): dotted grid, optional center line, points,
/// markers and segment lines for one envelope.
fn write_envelope(v: &mut Video, module: &Module, env_num: i32, cur_instr: u16) {
    let off = env_y_off(env_num);
    if env_num == 0 {
        v.fill_rect(5, 189, 333, 67, PAL_BCKGRND);
    } else {
        v.fill_rect(5, 276, 333, 67, PAL_BCKGRND);
    }

    // dotted x/y grid
    for i in 0..=32 {
        envelope_pixel(v, env_num, 5, 1 + i * 2, PAL_PATTEXT);
    }
    for i in 0..=8 {
        envelope_pixel(v, env_num, 4, 1 + i * 8, PAL_PATTEXT);
    }
    for i in 0..=162 {
        envelope_pixel(v, env_num, 8 + i * 2, 65, PAL_PATTEXT);
    }
    for i in 0..=6 {
        envelope_pixel(v, env_num, 8 + i * 50, 66, PAL_PATTEXT);
    }

    if env_num == 1 {
        envelope_line(v, env_num, 8, 33, 332, 33, PAL_BLCKMRK);
    }

    let ins = match module.instruments.get(cur_instr as usize) {
        Some(Some(ins)) => ins,
        _ => return,
    };

    let (nd_raw, flags, sustain, ls, le, y_max) = if env_num == 0 {
        (
            ins.vol_env.length,
            ins.vol_env.flags,
            ins.vol_env.sustain,
            ins.vol_env.loop_start,
            ins.vol_env.loop_end,
            64,
        )
    } else {
        (
            ins.pan_env.length,
            ins.pan_env.flags,
            ins.pan_env.sustain,
            ins.pan_env.loop_start,
            ins.pan_env.loop_end,
            63,
        )
    };
    let sp = if flags & ENV_SUSTAIN != 0 { sustain as i32 } else { -1 };
    let (ls, le) = if flags & ENV_LOOP != 0 {
        (ls as i32, le as i32)
    } else {
        (-1, -1)
    };
    let points = if env_num == 0 { &ins.vol_env.points } else { &ins.pan_env.points };
    let nd = (nd_raw as i32).min(12);

    let mut lx = 0i32;
    let mut ly = 0i32;
    for i in 0..nd {
        let raw_x = points[i as usize].0;
        let raw_y = points[i as usize].1;
        let x = raw_x.clamp(0, 324) as i32;
        let y = raw_y.clamp(0, y_max) as i32;

        if raw_x <= 324 {
            envelope_dot(v, env_num, 7 + x, 64 - y);

            if i == 0 {
                // selected point (editor.currVolEnvPoint starts at 0)
                envelope_line(v, env_num, 5 + x, 64 - y, 5 + x, 66 - y, PAL_BLCKTXT);
                envelope_line(v, env_num, 11 + x, 64 - y, 11 + x, 66 - y, PAL_BLCKTXT);
                envelope_pixel(v, env_num, 5, 65 - y, PAL_BLCKTXT);
                envelope_pixel(v, env_num, 8 + x, 65, PAL_BLCKTXT);
            }
            if i == ls {
                envelope_line(v, env_num, x + 6, 1, x + 10, 1, PAL_PATTEXT);
                envelope_line(v, env_num, x + 7, 2, x + 9, 2, PAL_PATTEXT);
                envelope_vert_line(v, env_num, x + 8, 1, PAL_PATTEXT);
            }
            if i == sp {
                envelope_vert_line(v, env_num, x + 8, 1, PAL_BLCKTXT);
            }
            if i == le {
                envelope_line(v, env_num, x + 6, 65, x + 10, 65, PAL_PATTEXT);
                envelope_line(v, env_num, x + 7, 64, x + 9, 64, PAL_PATTEXT);
                envelope_vert_line(v, env_num, x + 8, 1, PAL_PATTEXT);
            }
        }

        if i > 0 && lx < x {
            envelope_line(v, env_num, lx + 8, 65 - ly, x + 8, 65 - y, PAL_PATTEXT);
        }
        lx = x;
        ly = y;
    }
    let _ = off;
}

// ---------------------------------------------------------------------------
// Scrollbar (horizontal, fixed thumb) — C setScrollBarThumbCoords +
// drawScrollBar fixed-thumb branch.
// ---------------------------------------------------------------------------

fn draw_scrollbar_h(v: &mut Video, x: usize, y: usize, w: usize, h: usize, end: u32, pos: u32) {
    v.fill_rect(x, y, w, h, PAL_BCKGRND);
    let thumb_x: usize;
    let thumb_w: usize;
    if end == 0 {
        thumb_x = x + 1;
        thumb_w = w - 2;
    } else {
        let pos = pos.min(end);
        let length = (w - FIXED_THUMB_SIZE) as f64;
        let d = (length / end as f64) * pos as f64;
        let tx = x + (d + 0.5) as usize;
        thumb_x = tx.min(x + w - FIXED_THUMB_SIZE);
        thumb_w = FIXED_THUMB_SIZE;
    }
    let (thumb_y, thumb_h) = (y + 1, h - 2);
    v.fill_rect(thumb_x, thumb_y, thumb_w, thumb_h, PAL_BUTTONS);
    // unpressed inner borders
    v.h_line(thumb_x, thumb_y, thumb_w - 1, PAL_BUTTON1);
    v.v_line(thumb_x, thumb_y + 1, thumb_h - 2, PAL_BUTTON1);
    v.h_line(thumb_x, thumb_y + thumb_h - 1, thumb_w - 1, PAL_BUTTON2);
    v.v_line(thumb_x + thumb_w - 1, thumb_y, thumb_h, PAL_BUTTON2);
}

// ---------------------------------------------------------------------------
// Checkbox / radio blits
// ---------------------------------------------------------------------------

fn draw_checkbox(v: &mut Video, x: usize, y: usize, checked: bool) {
    let base = if checked { 2 } else { 0 };
    for row in 0..CHECKBOX_H {
        for col in 0..CHECKBOX_W {
            let idx = CHECKBOX_GFX[base * CHECKBOX_W * CHECKBOX_H + row * CHECKBOX_W + col];
            v.px(x + col, y + row, idx);
        }
    }
}

fn draw_radio(v: &mut Video, x: usize, y: usize, checked: bool) {
    let base = if checked { 1 } else { 0 };
    for row in 0..RADIOBUTTON_H {
        for col in 0..RADIOBUTTON_W {
            let idx = RADIOBUTTON_GFX[base * RADIOBUTTON_W * RADIOBUTTON_H + row * RADIOBUTTON_W + col];
            v.px(x + col, y + row, idx);
        }
    }
}

fn blit_wave(v: &mut Video, x: usize, y: usize, frame: usize) {
    for row in 0..10 {
        for col in 0..12 {
            let idx = VIB_WAVEFORMS[frame * 120 + row * 12 + col];
            v.px(x + col, y + row, idx);
        }
    }
}

// ---------------------------------------------------------------------------
// C-4 Hz readout (C getSampleC4Hz, ft2_replayer.c:286)
// ---------------------------------------------------------------------------

fn sample_c4_hz(module: &Module, rel_note: i8, finetune: i8) -> i32 {
    let note = 48i32 + rel_note as i32;
    if note < 0 || note >= (10 * 12) - 1 {
        return 0;
    }
    let c4_period = (note << 4) + (((finetune as i8 >> 3) as i32) + 16);
    if c4_period < 0 || c4_period >= 1936 {
        return 0;
    }
    let period = if module.linear_periods {
        LINEAR_PERIOD_LUT[c4_period as usize] as i32
    } else {
        AMIGA_PERIOD_LUT[c4_period as usize] as i32
    };
    if period == 0 {
        return 0;
    }
    let hz = if module.linear_periods {
        let inv = (6 * 12 * 16 * 4) - period;
        (8363.0 * (inv as f64 / (12.0 * 16.0 * 4.0)).exp2()).round() as i32
    } else {
        ((8363.0 * 1712.0) / period as f64).round() as i32
    };
    hz.min(999999)
}

// ---------------------------------------------------------------------------
// The screen
// ---------------------------------------------------------------------------

/// Draw the instrument editor surface for instrument `cur_instr` (C
/// editor.curInstr; sample 0 always in v1).
pub fn draw_inst_editor(v: &mut Video, module: &Module, cur_instr: u16) {
    // frameworks (C showInstEditor drawFramework calls)
    draw_framework(v, 0, 173, 438, 87, true);
    draw_framework(v, 0, 260, 438, 87, true);
    draw_framework(v, 0, 347, 632, 53, true);
    draw_framework(v, 438, 173, 194, 45, true);
    draw_framework(v, 438, 218, 194, 76, true);
    draw_framework(v, 438, 294, 194, 53, true);
    draw_framework(v, 2, 188, 337, 70, false);
    draw_framework(v, 2, 275, 337, 70, false);
    draw_framework(v, 2, 349, 628, 49, false);
    draw_framework(v, 593, 296, 36, 15, false);

    // shadow labels
    v.text_out_shadow(Font::Font1, 20, 176, PAL_FORGRND, PAL_DSKTOP2, "Volume envelope:");
    v.text_out_shadow(Font::Font1, 153, 176, PAL_FORGRND, PAL_DSKTOP2, "Predef.");
    v.text_out_shadow(Font::Font1, 358, 194, PAL_FORGRND, PAL_DSKTOP2, "Sustain:");
    v.text_out_shadow(Font::Font1, 342, 206, PAL_FORGRND, PAL_DSKTOP2, "Point");
    v.text_out_shadow(Font::Font1, 358, 219, PAL_FORGRND, PAL_DSKTOP2, "Env.loop:");
    v.text_out_shadow(Font::Font1, 342, 233, PAL_FORGRND, PAL_DSKTOP2, "Start");
    v.text_out_shadow(Font::Font1, 342, 247, PAL_FORGRND, PAL_DSKTOP2, "End");
    v.text_out_shadow(Font::Font1, 20, 263, PAL_FORGRND, PAL_DSKTOP2, "Panning envelope:");
    v.text_out_shadow(Font::Font1, 152, 263, PAL_FORGRND, PAL_DSKTOP2, "Predef.");
    v.text_out_shadow(Font::Font1, 358, 281, PAL_FORGRND, PAL_DSKTOP2, "Sustain:");
    v.text_out_shadow(Font::Font1, 342, 293, PAL_FORGRND, PAL_DSKTOP2, "Point");
    v.text_out_shadow(Font::Font1, 358, 306, PAL_FORGRND, PAL_DSKTOP2, "Env.loop:");
    v.text_out_shadow(Font::Font1, 342, 320, PAL_FORGRND, PAL_DSKTOP2, "Start");
    v.text_out_shadow(Font::Font1, 342, 334, PAL_FORGRND, PAL_DSKTOP2, "End");
    v.text_out_shadow(Font::Font1, 443, 177, PAL_FORGRND, PAL_DSKTOP2, "Volume");
    v.text_out_shadow(Font::Font1, 443, 191, PAL_FORGRND, PAL_DSKTOP2, "Panning");
    v.text_out_shadow(Font::Font1, 443, 205, PAL_FORGRND, PAL_DSKTOP2, "F.tune");
    v.text_out_shadow(Font::Font1, 442, 222, PAL_FORGRND, PAL_DSKTOP2, "Fadeout");
    v.text_out_shadow(Font::Font1, 442, 236, PAL_FORGRND, PAL_DSKTOP2, "Vib.speed");
    v.text_out_shadow(Font::Font1, 442, 250, PAL_FORGRND, PAL_DSKTOP2, "Vib.depth");
    v.text_out_shadow(Font::Font1, 442, 264, PAL_FORGRND, PAL_DSKTOP2, "Vib.sweep");
    v.text_out_shadow(Font::Font1, 442, 299, PAL_FORGRND, PAL_DSKTOP2, "C-4=");
    v.text_out_shadow(Font::Font1, 537, 299, PAL_FORGRND, PAL_DSKTOP2, "Rel. note");

    let ins = module.instruments.get(cur_instr as usize).and_then(|o| o.as_ref());

    // scrollbars
    let smp = ins.and_then(|i| i.samples.first());
    let (vol, pan, ftune_pos) = match smp {
        Some(s) => (s.volume as u32, s.panning as u32, (128i32 + s.finetune as i32) as u32),
        None => (0, 0, 128),
    };
    let positions = [
        vol,
        pan,
        ftune_pos,
        ins.map_or(0, |i| i.fadeout as u32),
        ins.map_or(0, |i| i.auto_vib.rate as u32),
        ins.map_or(0, |i| i.auto_vib.depth as u32),
        ins.map_or(0, |i| i.auto_vib.sweep as u32),
    ];
    for (i, &(x, y, w, h, end)) in INST_SCROLLBARS.iter().enumerate() {
        draw_scrollbar_h(v, x as usize, y as usize, w as usize, h as usize, end, positions[i]);
    }

    // pushbuttons
    for b in INST_BUTTONS.iter() {
        draw_push_button(v, b, false);
    }

    // checkboxes
    let (venv, vsus, vloop, penv, psus, ploop) = match ins {
        Some(i) => (
            i.vol_env.flags & ENV_ENABLED != 0,
            i.vol_env.flags & ENV_SUSTAIN != 0,
            i.vol_env.flags & ENV_LOOP != 0,
            i.pan_env.flags & ENV_ENABLED != 0,
            i.pan_env.flags & ENV_SUSTAIN != 0,
            i.pan_env.flags & ENV_LOOP != 0,
        ),
        None => (false, false, false, false, false, false),
    };
    let checked = [venv, vsus, vloop, penv, psus, ploop];
    for (i, &(x, y, _w, _h)) in INST_CHECKBOXES.iter().enumerate() {
        draw_checkbox(v, x as usize, y as usize, checked[i]);
    }

    // auto-vibrato waveforms + radio circles
    for frame in 0..4 {
        blit_wave(v, 455 + frame * 30, 279, frame);
    }
    let wave = ins.map_or(0, |i| (i.auto_vib.typ % 4) as usize);
    for (i, &(x, y)) in INST_RADIOS.iter().enumerate() {
        draw_radio(v, x as usize, y as usize, i == wave);
    }

    // envelope graphs
    write_envelope(v, module, 0, cur_instr);
    write_envelope(v, module, 1, cur_instr);

    // numeric readouts
    if let Some(s) = smp {
        v.hex_out_bg(505, 177, PAL_FORGRND, PAL_DESKTOP, s.volume as u32, 2);
        v.hex_out_bg(505, 191, PAL_FORGRND, PAL_DESKTOP, s.panning as u32, 2);

        // F.tune with sign (C drawFineTune)
        v.fill_rect(491, 205, 27, 8, PAL_DESKTOP);
        let ftune = s.finetune;
        if ftune == 0 {
            v.char_out(Font::Font1, 512, 205, PAL_FORGRND, b'0');
        } else {
            let sign = if ftune < 0 { b'-' } else { b'+' };
            let a = ftune.unsigned_abs();
            if a >= 100 {
                v.char_out(Font::Font1, 491, 205, PAL_FORGRND, sign);
                v.char_out(Font::Font1, 498, 205, PAL_FORGRND, b'0' + ((a / 100) % 10) as u8);
                v.char_out(Font::Font1, 505, 205, PAL_FORGRND, b'0' + ((a / 10) % 10) as u8);
                v.char_out(Font::Font1, 512, 205, PAL_FORGRND, b'0' + (a % 10) as u8);
            } else if a >= 10 {
                v.char_out(Font::Font1, 498, 205, PAL_FORGRND, sign);
                v.char_out(Font::Font1, 505, 205, PAL_FORGRND, b'0' + ((a / 10) % 10) as u8);
                v.char_out(Font::Font1, 512, 205, PAL_FORGRND, b'0' + (a % 10) as u8);
            } else {
                v.char_out(Font::Font1, 505, 205, PAL_FORGRND, sign);
                v.char_out(Font::Font1, 512, 205, PAL_FORGRND, b'0' + (a % 10) as u8);
            }
        }
    }
    if let Some(i) = ins {
        v.hex_out_bg(498, 222, PAL_FORGRND, PAL_DESKTOP, i.fadeout as u32, 3);
        v.hex_out_bg(505, 236, PAL_FORGRND, PAL_DESKTOP, i.auto_vib.rate as u32, 2);
        v.hex_out_bg(512, 250, PAL_FORGRND, PAL_DESKTOP, i.auto_vib.depth as u32, 1);
        v.hex_out_bg(505, 264, PAL_FORGRND, PAL_DESKTOP, i.auto_vib.sweep as u32, 2);

        // C-4 Hz
        v.fill_rect(472, 299, 56, 8, PAL_DESKTOP);
        let hz = match i.samples.first() {
            Some(s) => sample_c4_hz(module, s.relative_note, s.finetune),
            None => 0,
        };
        v.text_out(Font::Font1, 472, 299, PAL_FORGRND, &format!("{}Hz", hz));

        // relative note (C drawRelativeNote, sharp spelling: config.ptnAcc 0)
        let rel = i.samples.first().map_or(0i8, |s| s.relative_note);
        let note2 = 48i32 + rel as i32;
        let note_idx = (note2 % 12) as usize;
        let octa = (note2 / 12) as u8 + b'0';
        v.char_out_bg(Font::Font1, 600, 299, PAL_FORGRND, PAL_BCKGRND, SHARP_NOTE1[note_idx]);
        v.char_out_bg(Font::Font1, 608, 299, PAL_FORGRND, PAL_BCKGRND, SHARP_NOTE2[note_idx]);
        v.char_out_bg(Font::Font1, 616, 299, PAL_FORGRND, PAL_BCKGRND, octa);
    } else {
        v.fill_rect(600, 299, 24, 8, PAL_BCKGRND);
    }

    // envelope point readouts (Sustain/Start/End numbers)
    if let Some(i) = ins {
        let dec = |n: u8| format!("{}", n);
        v.text_out_fixed(Font::Font1, 382, 206, PAL_FORGRND, PAL_DESKTOP, &dec(i.vol_env.sustain));
        v.text_out_fixed(Font::Font1, 382, 233, PAL_FORGRND, PAL_DESKTOP, &dec(i.vol_env.loop_start));
        v.text_out_fixed(Font::Font1, 382, 247, PAL_FORGRND, PAL_DESKTOP, &dec(i.vol_env.loop_end));
        v.text_out_fixed(Font::Font1, 382, 293, PAL_FORGRND, PAL_DESKTOP, &dec(i.pan_env.sustain));
        v.text_out_fixed(Font::Font1, 382, 320, PAL_FORGRND, PAL_DESKTOP, &dec(i.pan_env.loop_start));
        v.text_out_fixed(Font::Font1, 382, 334, PAL_FORGRND, PAL_DESKTOP, &dec(i.pan_env.loop_end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ft2_core::data::Module;

    fn test_module() -> Module {
        let mut m = Module::new_empty();
        let mut ins = ft2_core::data::Instrument::new_empty();
        ins.vol_env.points = [(0, 64), (10, 64), (20, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0)];
        ins.vol_env.length = 4;
        ins.vol_env.sustain = 2;
        ins.vol_env.loop_start = 1;
        ins.vol_env.loop_end = 2;
        ins.vol_env.flags = ENV_ENABLED | ENV_SUSTAIN | ENV_LOOP;
        ins.auto_vib = ft2_core::data::AutoVibrato { typ: 2, sweep: 40, depth: 8, rate: 12 };
        ins.fadeout = 300;
        let mut smp = ft2_core::data::Sample::new_empty();
        smp.volume = 50;
        smp.panning = 200;
        smp.finetune = -6;
        smp.relative_note = 2;
        ins.samples.push(smp);
        m.instruments[1] = Some(ins);
        m
    }

    #[test]
    fn draws_without_panic_and_marks_pixels() {
        let m = test_module();
        let mut v = Video::new();
        draw_inst_editor(&mut v, &m, 1);
        // envelope dot at point (0,64): 7+0=7, 64-64=0 +189 => (7,189)
        assert_eq!(v.fb[189 * 632 + 7], PAL_BLCKTXT);
        // checkbox gfx pixel (0,0) of the checked VENV box at (3,175)
        assert_eq!(v.fb[175 * 632 + 3], CHECKBOX_GFX[0]);
        // scrollbar thumb present inside the volume bar (thumb row = y+1;
        // the unpressed top border overpaints it with PAL_BUTTON1)
        let row = &v.fb[176 * 632 + 544..176 * 632 + 544 + 62];
        assert!(row.contains(&PAL_BUTTON1));
    }

    #[test]
    fn c4_hz_matches_amiga_formula() {
        let mut m = test_module();
        m.linear_periods = false;
        // rel 0, ftune 0 -> note 48 -> period AMIGA_PERIOD_LUT[768] = 4x C4
        let hz = sample_c4_hz(&m, 0, 0);
        assert!(hz > 8000 && hz < 8700, "hz={}", hz);
    }
}