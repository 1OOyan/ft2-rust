//! Song / pattern / module data model. Mirrors ft2-clone's `song_t`, `note_t`
//! and the global `song` / `pattern[]` / `patternNumRows[]` state, gathered into
//! a single owned [`Module`].

use super::channel::Channel;
use super::instrument::Instrument;
use crate::consts::*;

/// One pattern row cell (5 bytes in the XM pack stream).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PatternNote {
    pub note: u8,
    pub instr: u8,
    pub vol: u8,
    /// Extended effect number (0..=35, the "more effects" index).
    pub efx: u8,
    pub efx_data: u8,
}

/// A pattern: `num_rows` rows × `MAX_CHANNELS` cells, row-major.
#[derive(Clone, Debug)]
pub struct Pattern {
    pub num_rows: usize,
    pub notes: Vec<PatternNote>,
}

impl Pattern {
    /// Rows are always stored `MAX_CHANNELS` wide (matching FT2's TRACK_WIDTH);
    /// `num_channels` only limits how many cells the loader fills.
    pub fn new(num_rows: usize, _num_channels: usize) -> Self {
        Pattern {
            num_rows,
            notes: vec![PatternNote::default(); num_rows * MAX_CHANNELS],
        }
    }

    #[inline]
    pub fn get(&self, row: usize, ch: usize) -> PatternNote {
        debug_assert!(ch < MAX_CHANNELS);
        self.notes[row * MAX_CHANNELS + ch]
    }
}

/// Song header + playback state (the C `song` global).
#[derive(Clone, Debug)]
pub struct Song {
    // --- static header data ---
    pub name: [u8; 20],
    pub orders: [u8; MAX_ORDERS],
    pub song_length: u16,
    pub song_loop_start: u16,
    pub num_channels: usize,

    // --- tempo / mix defaults ---
    pub bpm: u16,
    pub speed: u16,
    pub initial_speed: u16,
    pub global_volume: u16,

    // --- playback position / tick state ---
    pub tick: u16,
    pub song_pos: i16,
    pub patt_num: i16,
    pub row: i16,
    pub curr_num_rows: i16,

    // --- replayer transient state ---
    pub p_break_flag: bool,
    pub pos_jump_flag: bool,
    pub p_break_pos: u8,
    pub patt_del_time: u8,
    pub patt_del_time2: u8,
    pub is_modified: bool,

    // --- playback counter (hh:mm:ss) ---
    pub playback_seconds: u32,
    pub playback_seconds_frac56fp: u64,
}

impl Song {
    /// Default empty song, matching `setupReplayer()`'s initial values.
    pub fn new_empty() -> Self {
        Song {
            name: [0; 20],
            orders: [0; MAX_ORDERS],
            song_length: 1,
            song_loop_start: 0,
            num_channels: 8,
            bpm: 125,
            speed: 6,
            initial_speed: 6,
            global_volume: 64,
            tick: 1,
            song_pos: 0,
            patt_num: 0,
            row: 0,
            curr_num_rows: 64,
            p_break_flag: false,
            pos_jump_flag: false,
            p_break_pos: 0,
            patt_del_time: 0,
            patt_del_time2: 0,
            is_modified: false,
            playback_seconds: 0,
            playback_seconds_frac56fp: 0,
        }
    }
}

/// The whole module: song + instruments + patterns.
#[derive(Clone, Debug)]
pub struct Module {
    pub song: Song,
    /// Linear (XM) vs Amiga period table selection, from the XM header flags
    /// bit 0. Set by the loader; consumed by the engine/replayer.
    pub linear_periods: bool,
    /// Index 0 is the reserved placeholder instrument; 1..=MAX_INST are real.
    pub instruments: Vec<Option<Instrument>>,
    /// Index 0..MAX_PATTERNS. `None` = empty pattern.
    pub patterns: Vec<Option<Pattern>>,
    pub pattern_num_rows: [i16; MAX_PATTERNS],
}

impl Module {
    /// An empty module with FT2's default settings (8 channels, 125 BPM, speed 6).
    pub fn new_empty() -> Self {
        Module {
            song: Song::new_empty(),
            linear_periods: true,
            instruments: {
                let mut v: Vec<Option<Instrument>> = (0..=MAX_INST).map(|_| None).collect();
                v[0] = Some(placeholder_instrument());
                v
            },
            patterns: (0..MAX_PATTERNS).map(|_| None).collect(),
            pattern_num_rows: [64; MAX_PATTERNS],
        }
    }

    #[inline]
    pub fn instrument(&self, n: usize) -> Option<&Instrument> {
        self.instruments.get(n).and_then(|o| o.as_ref())
    }

    #[inline]
    pub fn instrument_mut(&mut self, n: usize) -> Option<&mut Instrument> {
        self.instruments.get_mut(n).and_then(|o| o.as_mut())
    }

    #[inline]
    pub fn pattern(&self, n: usize) -> Option<&Pattern> {
        self.patterns.get(n).and_then(|o| o.as_ref())
    }

    #[inline]
    pub fn pattern_mut(&mut self, n: usize) -> Option<&mut Pattern> {
        self.patterns.get_mut(n).and_then(|o| o.as_mut())
    }

    /// Reset all channel state (the `resetChannels()` equivalent).
    pub fn reset_channels(&self) -> Vec<Channel> {
        (0..MAX_CHANNELS).map(|_| Channel::new()).collect()
    }
}

/// The reserved instrument 0 used as a fallback (empty, sample volume 0).
fn placeholder_instrument() -> Instrument {
    let mut ins = Instrument::new_empty();
    ins.samples[0].volume = 0;
    ins
}