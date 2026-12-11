//! Instrument data model (envelopes, auto-vibrato, note→sample map, samples).

use super::sample::Sample;

/// A volume or panning envelope: up to 12 (tick, value) points.
#[derive(Clone, Debug)]
pub struct Envelope {
    /// (tick, value) pairs; value is 0..64 for volume, 0..64 for pan.
    pub points: [(i16, i16); 12],
    pub length: u8,
    pub sustain: u8,
    pub loop_start: u8,
    pub loop_end: u8,
    /// ENV_ENABLED / ENV_SUSTAIN / ENV_LOOP bits.
    pub flags: u8,
}

impl Envelope {
    pub fn new_empty() -> Self {
        Envelope {
            points: [(0, 0); 12],
            length: 0,
            sustain: 0,
            loop_start: 0,
            loop_end: 0,
            flags: 0,
        }
    }

    #[inline]
    pub fn enabled(&self) -> bool {
        self.flags & crate::consts::ENV_ENABLED != 0
    }
    #[inline]
    pub fn sustain_on(&self) -> bool {
        self.flags & crate::consts::ENV_SUSTAIN != 0
    }
    #[inline]
    pub fn looping(&self) -> bool {
        self.flags & crate::consts::ENV_LOOP != 0
    }
}

/// Instrument auto-vibrato settings.
#[derive(Clone, Debug, Default)]
pub struct AutoVibrato {
    /// 0 = sine, 1 = square, 2 = ramp up, 3 = ramp down.
    pub typ: u8,
    pub sweep: u8,
    pub depth: u8,
    pub rate: u8,
}

/// A tracker instrument.
#[derive(Clone, Debug)]
pub struct Instrument {
    pub name: [u8; 22],
    pub midi_on: bool,
    pub mute: bool,
    pub midi_channel: u8,
    /// note (1..96) → sample index (0..15).
    pub note2sample_lut: [u8; 96],
    pub vol_env: Envelope,
    pub pan_env: Envelope,
    pub auto_vib: AutoVibrato,
    pub fadeout: u16,
    pub midi_program: i16,
    pub midi_bend: i16,
    /// Up to 16 samples.
    pub samples: Vec<Sample>,
}

impl Instrument {
    pub fn new_empty() -> Self {
        Instrument {
            name: [0; 22],
            midi_on: false,
            mute: false,
            midi_channel: 0,
            note2sample_lut: [0; 96],
            vol_env: Envelope::new_empty(),
            pan_env: Envelope::new_empty(),
            auto_vib: AutoVibrato::default(),
            fadeout: 0,
            midi_program: 0,
            midi_bend: 0,
            samples: vec![Sample::new_empty(); crate::consts::MAX_SMP_PER_INST],
        }
    }
}

impl Default for Instrument {
    fn default() -> Self {
        Instrument::new_empty()
    }
}