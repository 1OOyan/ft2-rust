//! Polyphase windowed-sinc interpolation LUTs.
//!
//! Transcribed from ft2-clone's `src/mixer/ft2_windowed_sinc.c`. FT2-class
//! resampling uses 4 Kaiser-Bessel-windowed sinc kernels (selected by the
//! resampling ratio) with 256 pre-computed phases; the mixer linearly
//! interpolates between adjacent phases for near-perfect phase precision at
//! low cache cost.
//!
//! Each kernel LUT stores `SINC_OVERSAMPLING` phases of `num_taps` floats
//! (each phase normalized to unity gain), followed by one extra "inverted copy
//! of the first phase" so the mixer can read a next-phase tap even at phase
//! 255 (see the `WSINC_INTRP` macro in ft2_mix_macros.h).

use crate::consts::{INTERPOLATION_SINC16, MIXER_FRAC_BITS, MIXER_FRAC_SCALE};
use std::sync::OnceLock;

/// Number of pre-computed phases (256); linear interpolation between phases.
pub const SINC_OVERSAMPLING: usize = 256;
/// Number of distinct Kaiser-Bessel kernels (selected by resampling ratio).
pub const SINC_KERNELS: usize = 4;
pub const SINC8_TAPS: usize = 8;
pub const SINC16_TAPS: usize = 16;

/// Fractional-position bits used for the phase index: 32 - log2(256) = 24.
pub const SINC_PHASE_SHIFT: u32 = MIXER_FRAC_BITS - 8;
pub const SINC_PHASE_SCALE: u64 = 1u64 << SINC_PHASE_SHIFT;
pub const SINC_PHASE_MASK: u64 = SINC_PHASE_SCALE - 1;

/// Resampling-ratio limits for kernel selection (ft2_windowed_sinc.c).
const KERNEL1_RATIO_LIMIT: f64 = 1.1875;
const KERNEL2_RATIO_LIMIT: f64 = 1.5000;
const KERNEL3_RATIO_LIMIT: f64 = 2.0000;

/// Same value as C's sinc kernel literal PI; std's constant is bit-identical
const MY_PI: f64 = std::f64::consts::PI;

struct SincKernelConfig {
    kaiser_beta: f64,
    cutoff: f64,
}

/// (kaiser-beta, cutoff) per kernel: #1 for ratio <= 1.1875, #2 <= 1.5,
/// #3 <= 2.0, #4 above.
const SINC_KERNEL_CONFIG: [SincKernelConfig; SINC_KERNELS] = [
    SincKernelConfig {
        kaiser_beta: 10.1326,
        cutoff: 1.0000,
    }, // kernel #1
    SincKernelConfig {
        kaiser_beta: 8.3378,
        cutoff: 0.7639,
    }, // kernel #2
    SincKernelConfig {
        kaiser_beta: 7.1979,
        cutoff: 0.5212,
    }, // kernel #3
    SincKernelConfig {
        kaiser_beta: 7.0000,
        cutoff: 0.3333,
    }, // kernel #4
];

/// Zeroth-order modified Bessel function of the first kind (series approx).
fn bessel_i0(z: f64) -> f64 {
    let mut s = 1.0f64;
    let mut ds = 1.0f64;
    let mut d = 2.0f64;
    let zz = z * z;
    loop {
        ds *= zz / (d * d);
        s += ds;
        d += 2.0;
        if !(ds > s * 1e-11) {
            break;
        }
    }
    s
}

#[inline]
fn sinc_fn(x: f64, cutoff: f64) -> f64 {
    if x == 0.0 {
        cutoff
    } else {
        let x = x * MY_PI;
        (cutoff * x).sin() / x
    }
}

/// Generate one polyphase sinc LUT: `num_phases` phases of `num_taps` floats
/// (unity-gain normalized), plus an inverted copy of the first phase appended.
fn calc_polyphase_sinc_lut(
    num_taps: usize,
    num_phases: usize,
    kaiser_beta: f64,
    sinc_cutoff: f64,
) -> Vec<f32> {
    let center_point = (num_taps / 2) as isize - 1;
    let bessel_i0_beta_mul = 1.0 / bessel_i0(kaiser_beta);
    let phase_mul = 1.0 / num_phases as f64;
    let kaiser_x_mul = 1.0 / (num_taps / 2) as f64;

    let mut f_out = Vec::with_capacity((num_phases + 1) * num_taps);
    let mut tap_buffer = vec![0.0f64; num_taps];

    for i in 0..num_phases {
        let phase = i as f64 * phase_mul;
        let mut tap_sum = 0.0;
        for j in 0..num_taps {
            let x = (j as isize - center_point) as f64 - phase;
            let n = x * kaiser_x_mul;
            let window = bessel_i0(kaiser_beta * (1.0 - n * n).sqrt()) * bessel_i0_beta_mul;
            let wsinc = sinc_fn(x, sinc_cutoff) * window;
            tap_buffer[j] = wsinc;
            tap_sum += wsinc;
        }
        // normalize for unity gain before storing taps
        let tap_mul = 1.0 / tap_sum;
        for j in 0..num_taps {
            f_out.push((tap_buffer[j] * tap_mul) as f32);
        }
    }

    // store inverted copy of first phase after end of LUT (for interpolation)
    for i in 0..num_taps {
        let v = f_out[(num_taps - 1) - i];
        f_out.push(v);
    }

    f_out
}

/// All sinc kernels (SINC8 and SINC16), indexed by kernel number.
pub struct SincTables {
    sinc8: Vec<Vec<f32>>,
    sinc16: Vec<Vec<f32>>,
}

impl SincTables {
    fn new() -> Self {
        let mut sinc8 = Vec::with_capacity(SINC_KERNELS);
        let mut sinc16 = Vec::with_capacity(SINC_KERNELS);
        for cfg in &SINC_KERNEL_CONFIG {
            sinc8.push(calc_polyphase_sinc_lut(
                SINC8_TAPS,
                SINC_OVERSAMPLING,
                cfg.kaiser_beta,
                cfg.cutoff,
            ));
            sinc16.push(calc_polyphase_sinc_lut(
                SINC16_TAPS,
                SINC_OVERSAMPLING,
                cfg.kaiser_beta,
                cfg.cutoff,
            ));
        }
        SincTables { sinc8, sinc16 }
    }

    /// Select the kernel by resampling delta (ft2-clone `setWindowedSincIntrpTable`).
    #[inline]
    pub fn kernel_for_delta(&self, delta: u64) -> usize {
        let scale = MIXER_FRAC_SCALE as f64;
        if delta <= (KERNEL1_RATIO_LIMIT * scale) as u64 {
            0
        } else if delta <= (KERNEL2_RATIO_LIMIT * scale) as u64 {
            1
        } else if delta <= (KERNEL3_RATIO_LIMIT * scale) as u64 {
            2
        } else {
            3
        }
    }

    /// LUT for the given interpolation type (SINC16 vs SINC8) and kernel.
    #[inline]
    pub fn lut_for(&self, interp: u8, kernel: usize) -> &[f32] {
        if interp == INTERPOLATION_SINC16 {
            &self.sinc16[kernel]
        } else {
            &self.sinc8[kernel]
        }
    }
}

static SINC_TABLES: OnceLock<SincTables> = OnceLock::new();

/// Process-wide sinc tables (generated once on first use).
#[inline]
pub fn sinc_tables() -> &'static SincTables {
    SINC_TABLES.get_or_init(SincTables::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lut_lengths() {
        let t = SincTables::new();
        for k in 0..SINC_KERNELS {
            assert_eq!(t.sinc8[k].len(), (SINC_OVERSAMPLING + 1) * SINC8_TAPS);
            assert_eq!(t.sinc16[k].len(), (SINC_OVERSAMPLING + 1) * SINC16_TAPS);
        }
    }

    #[test]
    fn phase0_unity_gain() {
        let t = SincTables::new();
        for k in 0..SINC_KERNELS {
            let sum8: f32 = t.sinc8[k][..SINC8_TAPS].iter().sum();
            let sum16: f32 = t.sinc16[k][..SINC16_TAPS].iter().sum();
            assert!((sum8 - 1.0).abs() < 1e-3, "sinc8 kernel {k}: {sum8}");
            assert!((sum16 - 1.0).abs() < 1e-3, "sinc16 kernel {k}: {sum16}");
        }
    }

    #[test]
    fn inverted_copy_is_reversed_first_phase() {
        let t = SincTables::new();
        for k in 0..SINC_KERNELS {
            for (taps, lut) in [
                (SINC8_TAPS, t.sinc8[k].as_slice()),
                (SINC16_TAPS, t.sinc16[k].as_slice()),
            ] {
                let first = &lut[..taps];
                let inv = &lut[SINC_OVERSAMPLING * taps..];
                for i in 0..taps {
                    assert_eq!(inv[i], first[taps - 1 - i]);
                }
            }
        }
    }

    #[test]
    fn kernel_selection_by_ratio() {
        let t = SincTables::new();
        assert_eq!(t.kernel_for_delta(MIXER_FRAC_SCALE), 0); // ratio 1.0
        assert_eq!(t.kernel_for_delta(MIXER_FRAC_SCALE * 2), 2); // ratio 2.0
        assert_eq!(t.kernel_for_delta(MIXER_FRAC_SCALE * 3), 3); // ratio 3.0
    }
}