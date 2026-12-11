//! Module loaders. XM is the native FT2 format; MOD (ProTracker/NoiseTracker/
//! StarTrekker) follows. S3M/IT come later.

pub mod delta;
pub mod mod_loader;
pub mod s3m;
mod reader;
mod xm;

pub use reader::{Reader, ReadError};
pub use s3m::load_s3m;
pub use xm::load_xm;

/// Format sniffing: load XM, S3M or MOD based on the file's magic bytes.
pub fn load_module_auto(data: &[u8]) -> Result<crate::data::Module> {
    // XM: "Extended Module: " signature at offset 0
    if data.len() >= 17 && &data[..17] == b"Extended Module: " {
        return load_xm(data);
    }
    // S3M: "SCRM" ID at offset 44 and type byte 16 at offset 29
    // (ft2-clone's detectModule: memcmp("SCRM", &D[0x2C], 4) && D[0x1D] == 16)
    if data.len() >= 48 && &data[44..48] == b"SCRM" && data[29] == 16 {
        return load_s3m(data);
    }
    // Everything else big enough: let the MOD loader sniff its ID table
    // (it rejects unknown IDs itself).
    if data.len() >= 1084 {
        return load_mod(data);
    }
    Err(LoadError::TooSmall)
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
            LoadError::TooSmall => write!(f, "file is not a module, or is not supported"),
            LoadError::UnsupportedVersion(v) => {
                write!(f, "unsupported XM version (v{}.{:02})", (v >> 8) & 15, v & 0xFF)
            }
            LoadError::TooManyOrders => write!(f, "the song has more than 256 orders"),
            LoadError::TooManyPatterns => write!(f, "the song has more than 256 patterns"),
            LoadError::Corrupt => write!(f, "this file is corrupt (or not supported)"),
            LoadError::Empty => write!(f, "the module is empty"),
            LoadError::UnexpectedEof => write!(f, "unexpected end of file"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<reader::ReadError> for LoadError {
    fn from(_: reader::ReadError) -> Self {
        LoadError::UnexpectedEof
    }
}

pub type Result<T> = std::result::Result<T, LoadError>;