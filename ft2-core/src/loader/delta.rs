//! Delta encode/decode for tracker sample data.
//!
//! XM (and compatible) formats store 8-bit and 16-bit sample data as *delta*
//! values; the loader integrates them back to PCM (`delta2Samp`). Stereo
//! samples are interleaved (L R L R ...) and downmixed to mono.
//!
//! NOTE: ft2-clone's `delta2Samp` treats stereo as two contiguous blocks (all L
//! then all R), which does not match the interleaved layout real module files
//! use. Since FT2 itself is mono, stereo downmix is a ft2-clone extension rather
//! than core FT2 behavior; this rewrite decodes interleaved stereo correctly.
//! Mono decoding matches ft2-clone/FT2 exactly.

/// Integrate a mono 8-bit delta stream into PCM (wrapping i8, like the C
/// `int8_t` arithmetic).
pub fn delta_decode_i8(src: &[i8]) -> Vec<i8> {
    let mut out = Vec::with_capacity(src.len());
    let mut prev: i8 = 0;
    for &s in src {
        prev = prev.wrapping_add(s);
        out.push(prev);
    }
    out
}

/// Integrate a mono 16-bit delta stream into PCM (wrapping i16).
pub fn delta_decode_i16(src: &[i16]) -> Vec<i16> {
    let mut out = Vec::with_capacity(src.len());
    let mut prev: i16 = 0;
    for &s in src {
        prev = prev.wrapping_add(s);
        out.push(prev);
    }
    out
}

/// Decode an interleaved stereo 8-bit delta stream and downmix to mono.
/// `interleaved` is `[L0, R0, L1, R1, ...]`; returns `len / 2` mono samples.
pub fn delta_decode_stereo_i8(interleaved: &[i8]) -> Vec<i8> {
    let n = interleaved.len() / 2;
    let mut pl: i8 = 0;
    let mut pr: i8 = 0;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        pl = pl.wrapping_add(interleaved[2 * i]);
        pr = pr.wrapping_add(interleaved[2 * i + 1]);
        // average (C promotes to int, arithmetic >>1, back to i8)
        out.push(((pl as i32 + pr as i32) >> 1) as i8);
    }
    out
}

/// Decode an interleaved stereo 16-bit delta stream and downmix to mono.
pub fn delta_decode_stereo_i16(interleaved: &[i16]) -> Vec<i16> {
    let n = interleaved.len() / 2;
    let mut pl: i16 = 0;
    let mut pr: i16 = 0;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        pl = pl.wrapping_add(interleaved[2 * i]);
        pr = pr.wrapping_add(interleaved[2 * i + 1]);
        out.push(((pl as i32 + pr as i32) >> 1) as i16);
    }
    out
}

/// Encode mono 8-bit PCM back to a delta stream (for saving).
pub fn delta_encode_i8(pcm: &[i8]) -> Vec<i8> {
    let mut out = Vec::with_capacity(pcm.len());
    let mut prev: i8 = 0;
    for &s in pcm {
        out.push(s.wrapping_sub(prev));
        prev = s;
    }
    out
}

/// Encode mono 16-bit PCM back to a delta stream (for saving).
pub fn delta_encode_i16(pcm: &[i16]) -> Vec<i16> {
    let mut out = Vec::with_capacity(pcm.len());
    let mut prev: i16 = 0;
    for &s in pcm {
        out.push(s.wrapping_sub(prev));
        prev = s;
    }
    out
}
