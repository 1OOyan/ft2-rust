//! Lookup tables.
//!
//! - Bit-exact extracts (period LUTs, vibrato/arpeggio/auto-vib) live in
//!   [`generated`] (produced by `tools/gen_tables.py` from the C source).
//! - The sqrt-panning and log tables are computed at runtime (they depend on
//!   floating point), mirroring `calcPanningTable()` / `calcMiscReplayerVars()`.

pub mod generated;

pub use generated::{
    AMIGA_PERIOD_LUT, ARPEGGIO_TAB, AUTOVIB_SINE_TAB, LINEAR_PERIOD_LUT, MOD_PERIODS,
    PT_PERIODS, VIBRATO_TAB,
};

/// FT2's panning table, scaled to 0.0..1.0 for the float mixer.
/// Bit-accurate to FT2: `round(65536 * sqrt(i / 256)) / 65536`.
/// Index 0..=256.
pub fn calc_panning_table() -> Vec<f32> {
    let mut tab = vec![0.0f32; 257];
    for i in 0..=256 {
        let ft2_sqrt_pan = (65536.0 * ((i as f32) * (1.0 / 256.0)).sqrt()).round() as i32;
        tab[i] = (ft2_sqrt_pan as f32) * (1.0 / 65536.0);
    }
    tab
}

/// Log table for the linear-period FT2 delta calculation:
/// `logTab[i] = round(16777216 * exp2(i / 768))`, for i in 0..768.
pub fn calc_log_table() -> Vec<u32> {
    (0..(4 * 12 * 16))
        .map(|i| (16777216.0 * (2.0f64).powf(i as f64 * (1.0 / 768.0))).round() as u32)
        .collect()
}

/// Note-name helpers used by the pattern editor / UI later.
/// `note` is 1..96 (0 = no note, 97 = key off).
pub fn note_to_name(note: u8) -> Option<(&'static str, u8)> {
    const NAMES: [&str; 12] = [
        "C-", "C#", "D-", "D#", "E-", "F-", "F#", "G-", "G#", "A-", "A#", "H-",
    ];
    if note == 0 || note > 96 {
        return None;
    }
    let octave = ((note - 1) / 12) as u8;
    let name = &NAMES[((note - 1) % 12) as usize];
    Some((name, octave))
}