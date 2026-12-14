//! Sample data model.
//!
//! PCM data is stored in a zero-filled, padded buffer so that interpolation
//! taps (which may read a few samples before/after the logical data) stay in
//! bounds and deterministic. The C original uses a byte-offset malloc hack with
//! uninitialized padding; we pad in *sample* units and zero-fill, which is safe
//! in Rust and represents silence beyond the sample end.

use crate::consts::{get_loop_type, LOOP_DISABLED, LOOP_FORWARD, MAX_LEFT_TAPS, MAX_RIGHT_TAPS, MAX_TAPS, SMP_LEFT_PAD, SMP_RIGHT_PAD};
use std::sync::Arc;

/// Owned, padded PCM buffer for one sample.
#[derive(Clone, Debug)]
pub enum SamplePcm {
    /// 8-bit signed samples; logical sample `i` lives at `buf[SMP_LEFT_PAD + i]`.
    I8(Vec<i8>),
    /// 16-bit signed (little-endian) samples.
    I16(Vec<i16>),
}

impl SamplePcm {
    /// Raw sample at a padded buffer index (scope draws read raw points like
    /// C's SCOPE_GET_SMP macros); out of range reads 0.
    pub fn at(&self, idx: i64) -> Option<i32> {
        match self {
            Self::I8(b) => {
                if idx < 0 || idx as usize >= b.len() {
                    None
                } else {
                    Some(b[idx as usize] as i32)
                }
            }
            Self::I16(b) => {
                if idx < 0 || idx as usize >= b.len() {
                    None
                } else {
                    Some(b[idx as usize] as i32)
                }
            }
        }
    }

    /// Allocate an empty (zero-length) padded buffer.
    pub fn empty(is_16bit: bool) -> Self {
        if is_16bit {
            Self::I16(vec![0; SMP_LEFT_PAD + SMP_RIGHT_PAD])
        } else {
            Self::I8(vec![0; SMP_LEFT_PAD + SMP_RIGHT_PAD])
        }
    }

    /// Build a padded 8-bit buffer from logical samples (zero-filled padding).
    pub fn from_i8(data: &[i8]) -> Self {
        let mut buf = vec![0i8; SMP_LEFT_PAD + data.len() + SMP_RIGHT_PAD];
        buf[SMP_LEFT_PAD..SMP_LEFT_PAD + data.len()].copy_from_slice(data);
        Self::I8(buf)
    }

    /// Build a padded 16-bit buffer from logical samples.
    pub fn from_i16(data: &[i16]) -> Self {
        let mut buf = vec![0i16; SMP_LEFT_PAD + data.len() + SMP_RIGHT_PAD];
        buf[SMP_LEFT_PAD..SMP_LEFT_PAD + data.len()].copy_from_slice(data);
        Self::I16(buf)
    }

    pub fn is_16bit(&self) -> bool {
        matches!(self, Self::I16(_))
    }

    /// Logical sample count (excluding padding).
    pub fn logical_len(&self) -> usize {
        match self {
            Self::I8(b) => b.len() - SMP_LEFT_PAD - SMP_RIGHT_PAD,
            Self::I16(b) => b.len() - SMP_LEFT_PAD - SMP_RIGHT_PAD,
        }
    }

    /// Full padded 8-bit buffer (panics if 16-bit).
    pub fn as_i8(&self) -> &[i8] {
        match self {
            Self::I8(b) => b,
            Self::I16(_) => panic!("SamplePcm::as_i8 on 16-bit data"),
        }
    }

    /// Full padded 16-bit buffer (panics if 8-bit).
    pub fn as_i16(&self) -> &[i16] {
        match self {
            Self::I16(b) => b,
            Self::I8(_) => panic!("SamplePcm::as_i16 on 8-bit data"),
        }
    }

    /// Mutable access (used by sample-editor features later).
    pub fn as_i8_mut(&mut self) -> Option<&mut [i8]> {
        match self {
            Self::I8(b) => Some(b),
            Self::I16(_) => None,
        }
    }

    pub fn as_i16_mut(&mut self) -> Option<&mut [i16]> {
        match self {
            Self::I16(b) => Some(b),
            Self::I8(_) => None,
        }
    }
}

/// A tracker sample: header fields + optional PCM data.
#[derive(Clone, Debug)]
pub struct Sample {
    /// 22-byte name (raw XM bytes; may contain spaces / 0x1A).
    pub name: [u8; 22],
    /// -128..127, in 1/16 semitone steps (only 5 bits used by the replayer).
    pub finetune: i8,
    /// Semitones added to the played note.
    pub relative_note: i8,
    /// Default volume 0..64.
    pub volume: u8,
    /// Bit flags: SAMPLE_16BIT / SAMPLE_STEREO / (loader) SAMPLE_ADPCM + loop bits.
    pub flags: u8,
    /// 0..255 pan (128 = center).
    pub panning: u8,
    /// Length in *samples* (not bytes). Stereo samples are downmixed to mono on
    /// load, so this is the mono sample count.
    pub length: i32,
    pub loop_start: i32,
    pub loop_length: i32,
    /// PCM data; `None` for empty samples.
    pub pcm: Option<Arc<SamplePcm>>,
    /// Precomputed loop tap-fix window (ft2-clone `leftEdgeTapSamples`), indexed
    /// as `[MAX_LEFT_TAPS + (pos - loop_start)]`. Empty for non-looped samples.
    pub left_edge_taps: Vec<i32>,
}

impl Sample {
    /// An empty sample (matches FT2 defaults: pan center, vol 64, no loop).
    pub fn new_empty() -> Self {
        Self {
            name: [0; 22],
            finetune: 0,
            relative_note: 0,
            volume: 64,
            flags: 0,
            panning: 128,
            length: 0,
            loop_start: 0,
            loop_length: 0,
            pcm: None,
            left_edge_taps: Vec::new(),
        }
    }

    #[inline]
    pub fn is_16bit(&self) -> bool {
        self.flags & crate::consts::SAMPLE_16BIT != 0
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.length <= 0 || self.pcm.is_none()
    }
}

impl Default for Sample {
    fn default() -> Self {
        Self::new_empty()
    }
}

/// Replicate ft2-clone's `fixSample()`: prepare a freshly-decoded sample buffer
/// for the mixer's interpolation taps.
///
/// * every sample: the left pad is filled with a copy of the first sample, so
///   negative interpolation taps read the first sample (not silence) at trigger;
/// * non-looped samples: the right pad is filled with a copy of the last sample;
/// * looped samples: the data past `loopEnd` is overwritten with wrapped loop
///   data (right edge), and a `leftEdgeTapSamples` window is precomputed for the
///   mixer's loop-point tap fix (left edge).
///
/// Returns the precomputed tap window (empty for non-looped samples).
pub fn fix_sample_edges(pcm: &mut SamplePcm, length: i32, loop_start: i32, loop_length: i32, flags: u8) -> Vec<i32> {
    if length <= 0 {
        return Vec::new(); // empty sample (ft2-clone: dataPtr == NULL || length <= 0)
    }

    let loop_type0 = get_loop_type(flags);
    // FT2 treats a loop with loopLength <= 0 as disabled.
    let (loop_type, ls, ll, le) = if loop_type0 != LOOP_DISABLED && loop_length <= 0 {
        (LOOP_DISABLED, 0, 0, 0)
    } else {
        // ft2-clone: loopEnd = loopStart + loopLength
        (loop_type0, loop_start, loop_length, loop_start + loop_length)
    };

    // Left edge: all negative taps equal the first sample point.
    let first = pcm_read(pcm, 0);
    for i in 0..MAX_LEFT_TAPS {
        pcm_write(pcm, (i as i32) - (MAX_LEFT_TAPS as i32), first);
    }

    if loop_type == LOOP_DISABLED {
        // Right edge: taps past the end equal the last sample point.
        let last = pcm_read(pcm, length - 1);
        for i in 0..MAX_RIGHT_TAPS {
            pcm_write(pcm, length + (i as i32), last);
        }
        return Vec::new();
    }

    let mut taps = vec![0i32; MAX_TAPS * 2];
    if loop_type == LOOP_FORWARD {
        fix_edges_forward(pcm, ls, ll, le, &mut taps);
    } else {
        fix_edges_pingpong(pcm, ls, le, &mut taps);
    }

    taps
}

/// Forward loop: wrapped tap window around loopStart, then data past
/// loopEnd overwritten with wrapped loop data.
fn fix_edges_forward(pcm: &mut SamplePcm, ls: i32, ll: i32, le: i32, taps: &mut [i32]) {
    // Left edge: wrapped tap window around loopStart.
    for i in (-(MAX_LEFT_TAPS as i32))..(MAX_TAPS as i32) {
        let pos = ls + my_mod(i, ll);
        taps[(MAX_LEFT_TAPS as i32 + i) as usize] = pcm_read(pcm, pos);
    }
    // Right edge: overwrite data past loopEnd with wrapped loop data.
    let mut pos = ls;
    for i in 0..MAX_RIGHT_TAPS {
        let v = pcm_read(pcm, pos);
        pcm_write(pcm, le + (i as i32), v);
        pos += 1;
        if pos >= le {
            pos -= ll;
        }
    }
}

/// Ping-pong loop: bounce simulation for the positive taps, mirror for the
/// negative taps, bounce again for the right edge.
fn fix_edges_pingpong(pcm: &mut SamplePcm, ls: i32, le: i32, taps: &mut [i32]) {
    // Left edge (positive taps): simulate the bounce from loopStart.
    let mut pos = ls;
    let mut backwards = false;
    for i in 0..MAX_TAPS {
        let (p, b) = bounce_clamp(pos, backwards, ls, le);
        pos = p;
        backwards = b;
        taps[MAX_LEFT_TAPS + i] = pcm_read(pcm, pos);
        if backwards {
            pos -= 1;
        } else {
            pos += 1;
        }
    }
    // Left edge (negative taps): mirror the positive taps around the center.
    for i in 0..MAX_LEFT_TAPS {
        taps[(MAX_LEFT_TAPS - 1) - i] = taps[MAX_LEFT_TAPS + 1 + i];
    }
    // Right edge: simulate the bounce (starting backwards at loopEnd-1).
    let mut pos = le - 1;
    let mut backwards = true;
    for i in 0..MAX_RIGHT_TAPS {
        let (p, b) = bounce_clamp(pos, backwards, ls, le);
        pos = p;
        backwards = b;
        let v = pcm_read(pcm, pos);
        pcm_write(pcm, le + (i as i32), v);
        if backwards {
            pos -= 1;
        } else {
            pos += 1;
        }
    }
}

/// The ping-pong bounce clamp: hitting loopStart ends the backward run, the
/// loop end flips direction.
fn bounce_clamp(pos: i32, backwards: bool, ls: i32, le: i32) -> (i32, bool) {
    if backwards {
        if pos < ls {
            (ls, false)
        } else {
            (pos, backwards)
        }
    } else if pos >= le {
        (le - 1, true)
    } else {
        (pos, backwards)
    }
}

/// ft2-clone `myMod`: modulo returning a non-negative result for negative `a`.
fn my_mod(a: i32, b: i32) -> i32 {
    let c = a % b;
    if c < 0 {
        c + b
    } else {
        c
    }
}

/// Read a logical sample position from the padded buffer (0 if out of bounds).
fn pcm_read(pcm: &SamplePcm, pos: i32) -> i32 {
    let idx = SMP_LEFT_PAD as i32 + pos;
    if idx < 0 {
        return 0;
    }
    match pcm {
        SamplePcm::I8(b) => {
            if (idx as usize) < b.len() {
                b[idx as usize] as i32
            } else {
                0
            }
        }
        SamplePcm::I16(b) => {
            if (idx as usize) < b.len() {
                b[idx as usize] as i32
            } else {
                0
            }
        }
    }
}

/// Write a logical sample position into the padded buffer (ignored if OOB).
fn pcm_write(pcm: &mut SamplePcm, pos: i32, val: i32) {
    let idx = SMP_LEFT_PAD as i32 + pos;
    if idx < 0 {
        return;
    }
    match pcm {
        SamplePcm::I8(b) => {
            if (idx as usize) < b.len() {
                b[idx as usize] = val as i8;
            }
        }
        SamplePcm::I16(b) => {
            if (idx as usize) < b.len() {
                b[idx as usize] = val as i16;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fix_sample_edges, my_mod, pcm_read, SamplePcm};
    use crate::consts::{MAX_LEFT_TAPS, MAX_RIGHT_TAPS};

    #[test]
    fn left_pad_is_first_sample_and_nonloop_right_pad_is_last() {
        let data = [10i8, 20, 30, 40, 50];
        let mut pcm = SamplePcm::from_i8(&data);
        let taps = fix_sample_edges(&mut pcm, 5, 0, 0, 0);
        assert!(taps.is_empty());
        for i in 0..MAX_LEFT_TAPS {
            assert_eq!(pcm_read(&pcm, (i as i32) - (MAX_LEFT_TAPS as i32)), 10);
        }
        for i in 0..MAX_RIGHT_TAPS {
            assert_eq!(pcm_read(&pcm, 5 + i as i32), 50);
        }
    }

    #[test]
    fn forward_loop_tap_window_and_right_edge() {
        let data = [10i8, 20, 30, 40, 50, 60, 70, 80, 90, 100];
        let mut pcm = SamplePcm::from_i8(&data);
        let taps = fix_sample_edges(&mut pcm, 10, 2, 4, 1); // LOOP_FORWARD
        for i in -7i32..15 {
            let expect = data[(2 + my_mod(i, 4)) as usize] as i32;
            assert_eq!(taps[(7 + i) as usize], expect, "i={}", i);
        }
        // right edge wraps loop data past loopEnd=6
        assert_eq!(pcm_read(&pcm, 6), 30);
        assert_eq!(pcm_read(&pcm, 7), 40);
        assert_eq!(pcm_read(&pcm, 8), 50);
        assert_eq!(pcm_read(&pcm, 9), 60);
        assert_eq!(pcm_read(&pcm, 10), 30);
        // loop region untouched
        assert_eq!(pcm_read(&pcm, 2), 30);
        assert_eq!(pcm_read(&pcm, 5), 60);
    }

    #[test]
    fn zero_loop_length_disables_loop() {
        let data = [10i8, 20, 30, 40];
        let mut pcm = SamplePcm::from_i8(&data);
        let taps = fix_sample_edges(&mut pcm, 4, 0, 0, 1); // LOOP_FORWARD but loopLength=0
        assert!(taps.is_empty());
        assert_eq!(pcm_read(&pcm, 4), 40); // right pad = last sample
    }

    #[test]
    fn pingpong_bounce_and_mirror() {
        let data = [10i8, 20, 30, 40, 50, 60, 70, 80];
        let mut pcm = SamplePcm::from_i8(&data);
        let taps = fix_sample_edges(&mut pcm, 8, 1, 4, 2); // LOOP_PINGPONG
                                                           // positive taps simulate the bounce from loopStart=1
        assert_eq!(taps[7], 20);
        assert_eq!(taps[8], 30);
        assert_eq!(taps[11], 50); // bounces at loopEnd-1 = 4
                                  // negative taps mirror the positive taps around the center (index 7)
        for i in 0..MAX_LEFT_TAPS {
            assert_eq!(taps[(MAX_LEFT_TAPS - 1) - i], taps[MAX_LEFT_TAPS + 1 + i]);
        }
        assert_eq!(taps[6], taps[8]);
        assert_eq!(taps[0], taps[14]);
    }
}
