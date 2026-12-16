//! Module loaders. XM is the native FT2 format; MOD (ProTracker/NoiseTracker/
//! StarTrekker) follows. S3M/IT come later.

pub mod delta;
pub mod it;
pub mod mod_loader;
mod reader;
pub mod s3m;
pub mod sanitize;
pub mod smp_load;
pub mod xi;
mod xm;
pub mod xpat;

pub use it::load_it;
pub use reader::{ReadError, Reader};
pub use s3m::load_s3m;
pub use smp_load::{detect_sample, load_iff, load_raw, load_wav, wav_is_stereo};
pub use xi::load_xi;
pub use xm::load_xm;
pub use xpat::{load_pattern_file, load_track_file};

/// S3M/IT sample mid-C frequency -> relative note + finetune
/// (ft2-clone's `setSampleC4Hz`, 5-bit finetune precision).
pub(crate) fn set_sample_c4_hz(s: &mut crate::data::Sample, d_c4_hz: i32) {
    let mut hz = d_c4_hz as f64;
    if hz <= 0.0 {
        hz = 44100.0;
    }
    let d_c4_period_offset = (crate::consts::NOTE_C4 as f64 * 16.0) + 16.0;
    let mut note = (d_c4_period_offset + ((hz / 8363.0).log2() * (12.0 * 16.0))).round() as i32;
    // hi-limit is A#9 at highest finetune; B-9 is bugged in FT2
    note = note.clamp(0, (10 * 12 * 16) - 1);
    s.finetune = (((note & 31) - 16) << 3) as i8; // 0..31 -> -128..120
    s.relative_note = (((note & !31) >> 4) - crate::consts::NOTE_C4 as i32) as i8;
}

/// C setupLoadedModule (ft2_module_loader.c:431-477): every successful load
/// passes through these fixups before the song is usable.
pub fn setup_loaded_module(m: &mut crate::data::Module) {
    // "support non-even channel numbers": odd -> even, then clamp 2..32
    let mut n = m.song.num_channels;
    if n & 1 == 1 {
        n += 1;
        if n > crate::consts::MAX_CHANNELS {
            n = crate::consts::MAX_CHANNELS;
        }
    }
    m.song.num_channels = n.clamp(2, crate::consts::MAX_CHANNELS);
    m.song.song_length = m.song.song_length.clamp(1, crate::consts::MAX_ORDERS as u16);
    m.song.bpm = m.song.bpm.clamp(32, 255);
    let sp = m.song.speed.clamp(1, 31);
    m.song.speed = sp;
    m.song.initial_speed = sp;
    if m.song.song_loop_start >= m.song.song_length {
        m.song.song_loop_start = 0;
    }
    m.song.global_volume = 64;

    // "remove overflown stuff in pattern data (FT2 doesn't do this)"
    for p in &mut m.patterns {
        let Some(patt) = p.as_mut() else { continue };
        if patt.num_rows == 0 || patt.num_rows > 256 {
            patt.num_rows = patt.num_rows.clamp(1, 256).max(if patt.num_rows == 0 { 64 } else { 1 });
        }
        for cell in &mut patt.notes {
            if cell.note > 97 {
                cell.note = 0;
            }
            if cell.instr > 128 {
                cell.instr = 0;
            }
            if cell.efx > 35 {
                cell.efx = 0;
                cell.efx_data = 0;
            }
        }
    }
}

/// Format sniffing: load XM, S3M, IT or MOD based on the file's magic bytes.
pub fn load_module_auto(data: &[u8]) -> Result<crate::data::Module> {
    // XM: "Extended Module: " signature at offset 0
    if data.len() >= 17 && &data[..17] == b"Extended Module: " {
        return after_load(load_xm(data));
    }
    // IT: "IMPM" signature at offset 0
    if data.len() >= 4 && &data[..4] == b"IMPM" {
        return after_load(load_it(data));
    }
    // S3M: "SCRM" ID at offset 44 and type byte 16 at offset 29
    // (ft2-clone's detectModule: memcmp("SCRM", &D[0x2C], 4) && D[0x1D] == 16)
    if data.len() >= 48 && &data[44..48] == b"SCRM" && data[29] == 16 {
        return after_load(load_s3m(data));
    }
    // Everything else big enough: let the MOD loader sniff its ID table
    // (it rejects unknown IDs itself).
    if data.len() >= 1084 {
        return after_load(load_mod(data));
    }
    Err(LoadError::TooSmall)
}

fn after_load(r: Result<crate::data::Module>) -> Result<crate::data::Module> {
    r.map(|mut m| {
        setup_loaded_module(&mut m);
        m
    })
}

pub use mod_loader::load_mod;

/// Errors that can occur while loading a module file.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadError {
    /// File smaller than the smallest valid header.
    TooSmall,
    /// Unsupported XM version (outside 0x0102..=0x0104).
    UnsupportedVersion(u16),
    /// More than 256 orders.
    TooManyOrders,
    /// More than 256 patterns.
    TooManyPatterns,
    /// Corrupt / unsupported file.
    Corrupt,
    /// The module contains no data.
    Empty,
    /// Ran out of data mid-parse.
    UnexpectedEof,
}

impl core::fmt::Display for LoadError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooSmall => write!(f, "file is not a module, or is not supported"),
            Self::UnsupportedVersion(v) => {
                write!(f, "unsupported XM version (v{}.{:02})", (v >> 8) & 15, v & 0xFF)
            }
            Self::TooManyOrders => write!(f, "the song has more than 256 orders"),
            Self::TooManyPatterns => write!(f, "the song has more than 256 patterns"),
            Self::Corrupt => write!(f, "this file is corrupt (or not supported)"),
            Self::Empty => write!(f, "the module is empty"),
            Self::UnexpectedEof => write!(f, "unexpected end of file"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<reader::ReadError> for LoadError {
    fn from(_: reader::ReadError) -> Self {
        Self::UnexpectedEof
    }
}

pub type Result<T> = std::result::Result<T, LoadError>;
