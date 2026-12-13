//! FT2 engine constants (transcribed from ft2-clone's `ft2_replayer.h` /
//! `ft2_header.h` / `ft2_audio.h`). These values define the format limits and
//! must not be changed for bit-accurate behavior.

/// Reference FT2 audio rate (tracker live mode, matches FT2 + SB16 max rate).
pub const FT2_REF_AUDIO_RATE: i32 = 44_000;

pub const MIN_BPM: u8 = 32;
pub const MAX_BPM: u8 = 255;
pub const MAX_SPEED: u8 = 31;
pub const MAX_CHANNELS: usize = 32;
/// 5 bytes per channel note (note, inst, vol, efx, efxData).
pub const TRACK_WIDTH: usize = 5 * MAX_CHANNELS;
pub const C4_FREQ: u16 = 8363;
pub const NOTE_C4: u8 = 4 * 12;
pub const NOTE_OFF: u8 = 97;
/// (10 octaves * 12) * 16 finetune steps + 16.
pub const MAX_NOTES: usize = (10 * 12 * 16) + 16;
pub const MAX_PATTERNS: usize = 256;
pub const MAX_PATT_LEN: usize = 256;
pub const MAX_INST: usize = 128;
pub const MAX_SMP_PER_INST: usize = 16;
pub const MAX_ORDERS: usize = 256;
/// Max sample length (in samples) the loader will accept.
pub const MAX_SAMPLE_LEN: i32 = 0x3FFF_FFFF;

/// Quick volume-ramp duration target (milliseconds).
pub const FT2_QUICK_VOLRAMP_MILLISECONDS: i32 = 5;

// --- sample flags (bit positions match the XM format) ---
pub const SAMPLE_16BIT: u8 = 16;
pub const SAMPLE_STEREO: u8 = 32;
/// Not an XM flag; set by the loader for ModPlug 4-bit ADPCM samples.
pub const SAMPLE_ADPCM: u8 = 64;

// --- envelope flags ---
pub const ENV_ENABLED: u8 = 1;
pub const ENV_SUSTAIN: u8 = 2;
pub const ENV_LOOP: u8 = 4;

// --- loop types ---
pub const LOOP_DISABLED: u8 = 0;
pub const LOOP_FORWARD: u8 = 1;
pub const LOOP_PINGPONG: u8 = 2;

// --- playback modes ---
pub const PLAYMODE_IDLE: i8 = 0;
pub const PLAYMODE_EDIT: i8 = 1;
pub const PLAYMODE_SONG: i8 = 2;
pub const PLAYMODE_PATT: i8 = 3;
pub const PLAYMODE_RECSONG: i8 = 4;
pub const PLAYMODE_RECPATT: i8 = 5;

// --- channel status flags (set by replayer, consumed by mixer) ---
pub const CS_UPDATE_VOL: u8 = 1;
pub const CF_UPDATE_PERIOD: u8 = 2;
pub const CS_TRIGGER_VOICE: u8 = 4;
pub const CS_UPDATE_PAN: u8 = 8;
/// Use the 5ms quick volume ramp instead of a full tick's duration.
pub const CS_USE_QUICK_VOLRAMP: u8 = 16;

// --- mixer fixed-point ---
/// Fractional bits for the mixer position accumulator. Hardcoded; changing it
/// breaks bit-exactness.
pub const MIXER_FRAC_BITS: u32 = 32;
pub const MIXER_FRAC_SCALE: u64 = 1u64 << MIXER_FRAC_BITS;
pub const MIXER_FRAC_MASK: u64 = MIXER_FRAC_SCALE - 1;

/// Max interpolation taps (windowed sinc 16).
pub const MAX_TAPS: usize = 16;
pub const MAX_LEFT_TAPS: usize = (MAX_TAPS / 2) - 1; // 7
pub const MAX_RIGHT_TAPS: usize = MAX_TAPS / 2; // 8

/// Padding (in *samples*, not bytes) prepended/appended to every sample buffer
/// so interpolation taps can read out-of-bounds safely. The C original uses a
/// byte offset hack (`SMP_DAT_OFFSET`); we pad in sample units and zero-fill,
/// which is safe in Rust and avoids reading uninitialized memory.
pub const SMP_LEFT_PAD: usize = MAX_LEFT_TAPS + 1;
pub const SMP_RIGHT_PAD: usize = MAX_RIGHT_TAPS + 1;

// --- audio device limits ---
pub const DEFAULT_AUDIO_FREQ: u32 = 48_000;
pub const MIN_AUDIO_FREQ: u32 = 44_100;
pub const MAX_AUDIO_FREQ: u32 = 96_000;

// --- BPM / tick-time fixed-point scales ---
pub const BPM_FRAC_BITS: u32 = 56;
pub const BPM_FRAC_SCALE: u64 = 1u64 << BPM_FRAC_BITS;
pub const BPM_FRAC_MASK: u64 = BPM_FRAC_SCALE - 1;

pub const TICK_TIME_FRAC_BITS: u32 = 56;
pub const TICK_TIME_FRAC_SCALE: u64 = 1u64 << TICK_TIME_FRAC_BITS;

// --- interpolation types (order matters: matches ft2_mix.h) ---
pub const INTERPOLATION_DISABLED: u8 = 0;
pub const INTERPOLATION_SINC8: u8 = 1;
pub const INTERPOLATION_LINEAR: u8 = 2;
pub const INTERPOLATION_SINC16: u8 = 3;
pub const INTERPOLATION_CUBIC: u8 = 4;
pub const INTERPOLATION_QUADRATIC: u8 = 5;
pub const NUM_INTERPOLATORS: usize = 6;

pub const MY_PI: f64 = std::f64::consts::PI;

#[inline]
pub fn clamp<T: Ord>(x: T, lo: T, hi: T) -> T {
    if x > hi {
        hi
    } else if x < lo {
        lo
    } else {
        x
    }
}

/// GET_LOOPTYPE(smpFlags)
#[inline]
pub fn get_loop_type(smp_flags: u8) -> u8 {
    smp_flags & (LOOP_FORWARD | LOOP_PINGPONG)
}

/// Sample length expressed in bytes (for a given sample-length-in-samples).
#[inline]
pub fn sample_length_bytes(length: i32, is_16bit: bool) -> i32 {
    if is_16bit {
        length * 2
    } else {
        length
    }
}
