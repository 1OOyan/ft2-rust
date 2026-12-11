//! Module loaders. Phase 1: XM (the native FT2 format). MOD/S3M/STM/etc. come
//! later.

pub mod delta;
mod reader;
mod xm;

pub use reader::{Reader, ReadError};
pub use xm::load_xm;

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