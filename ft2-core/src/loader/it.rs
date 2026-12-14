//! Impulse Tracker (.IT) loader.
//!
//! Port of ft2-clone's `loadIT` (src/modloaders/ft2_load_it.c): header, order
//! list, instrument/sample loading (new + old instrument headers, samples as
//! instruments), the IT packed-pattern format with per-channel repeat masks,
//! the IT -> FT2 effect conversion switch (including the deliberate
//! "disable unsupported effects" writes of efx > 35, which the replayer drops),
//! the IT volume-column translation, and both IT sample decompressors.
//!
//! ft2-clone's own header comment says IT conversion is lossy and exists
//! mainly for sample/pattern extraction; this port reproduces that behavior.

use super::reader::Reader;
use super::{set_sample_c4_hz, LoadError, Result};
use crate::consts::*;
use crate::data::{fix_sample_edges, Envelope, Instrument, Module, Pattern, PatternNote, Sample, SamplePcm};
use std::sync::Arc;

const IT_HEADER_SIZE: usize = 192;
const SMP_HDR_SIZE: usize = 80;
const INS_HDR_SIZE: usize = 550;
const OLD_INS_HDR_SIZE: usize = 554;

/// ST3-style volume-portamento conversion table (C `volPortaConv`).
const VOL_PORTA_CONV: [u8; 9] = [1, 4, 8, 16, 32, 64, 96, 128, 255];

/// Read `len` bytes at `off`, zero-filling when the file is truncated
/// (C's `fread` into stale buffers; zero is the deterministic choice).
fn read_padded(data: &[u8], off: usize, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    if off < data.len() {
        let n = (data.len() - off).min(len);
        v[..n].copy_from_slice(&data[off..off + n]);
    }
    v
}

/// Little-endian u16/u32 reads over a zero-padded window (C reads 4/2 bytes
/// through unaligned pointers past the end of the packed buffer).
fn le_u16(src: &[u8], off: usize) -> u16 {
    let mut b = [0u8; 2];
    for i in 0..2 {
        b[i] = if off + i < src.len() { src[off + i] } else { 0 };
    }
    u16::from_le_bytes(b)
}

fn le_u32(src: &[u8], off: usize) -> u32 {
    let mut b = [0u8; 4];
    for i in 0..4 {
        b[i] = if off + i < src.len() { src[off + i] } else { 0 };
    }
    u32::from_le_bytes(b)
}

/// IT 16-bit sample decompressor (C `decompress16BitData`).
/// IT 16-bit sample decompressor state (C `decompress16BitData`).
struct D16<'a> {
    dst16: &'a mut [i16],
    block_length: usize,
    di: usize,
    so: usize,
    last_val: i16,
    bit_depth: u32,
    bit_depth_inv: u32,
    bits_read: u32,
}

impl D16<'_> {
    /// bitDepth <= 6 branch; always ends the iteration (C continues).
    fn step_low(&mut self, bytes32: u32) {
        let bytes32 = bytes32 << (self.bit_depth_inv & 0x1F);
        let bytes16 = bytes32 as u16;
        if bytes16 != 0x8000 {
            self.last_val = self.last_val.wrapping_add((bytes16 as i16) >> (self.bit_depth_inv & 0x1F));
            self.dst16[self.di] = self.last_val;
            self.di += 1;
            self.block_length -= 1;
        } else {
            let mut byte8 = ((bytes32 >> 16) & 0xF) + 1;
            if byte8 >= self.bit_depth {
                byte8 += 1;
            }
            self.bit_depth = byte8;
            self.bit_depth_inv = 16;
            if self.bit_depth_inv < self.bit_depth {
                self.bit_depth_inv += 1;
            }
            self.bit_depth_inv -= self.bit_depth;
            self.bits_read += 4;
        }
    }

    /// bitDepth <= 16 branch; always ends the iteration (C continues).
    fn step_mid(&mut self, bytes32: u32) {
        let bytes16 = bytes32 as u16;
        let mut tmp16 = 0xFFFFu16 >> (self.bit_depth_inv & 0x1F);
        let mut bytes16 = bytes16 & tmp16;
        tmp16 = (tmp16 >> 1) - 8;
        if bytes16 > tmp16.wrapping_add(16) || bytes16 <= tmp16 {
            bytes16 <<= self.bit_depth_inv & 0x1F;
            self.last_val = self.last_val.wrapping_add((bytes16 as i16) >> (self.bit_depth_inv & 0x1F));
            self.dst16[self.di] = self.last_val;
            self.di += 1;
            self.block_length -= 1;
            return;
        }
        let mut byte8 = bytes16.wrapping_sub(tmp16) as u8;
        if (byte8 as u32) >= self.bit_depth {
            byte8 += 1;
        }
        self.bit_depth = byte8 as u32;
        self.bit_depth_inv = 16;
        if self.bit_depth_inv < self.bit_depth {
            self.bit_depth_inv += 1;
        }
        self.bit_depth_inv -= self.bit_depth;
    }

    /// bitDepth > 16 branch.
    fn step_high(&mut self, bytes32: u32) {
        let bytes16 = bytes32 as u16;
        if bytes32 & 0x10000 != 0 {
            self.bit_depth = (bytes16 as u8 + 1) as u32;
            self.bit_depth_inv = 16 - self.bit_depth;
        } else {
            self.last_val = self.last_val.wrapping_add(bytes16 as i16);
            self.dst16[self.di] = self.last_val;
            self.di += 1;
            self.block_length -= 1;
        }
    }
}

fn decompress16_bit(dst: &mut [i16], src: &[u8]) {
    let src = {
        let mut s = src.to_vec();
        s.resize(s.len() + 16, 0);
        s
    };
    let dst_len = dst.len();
    let mut st = D16 {
        dst16: dst,
        block_length: dst_len,
        di: 0,
        so: 0, // byte offset
        last_val: 0,
        bit_depth: 17,
        bit_depth_inv: 0,
        bits_read: 0,
    };
    while st.block_length != 0 && st.di < st.dst16.len() {
        let bytes32 = le_u32(&src, st.so) >> st.bits_read;
        st.bits_read += st.bit_depth;
        st.so += (st.bits_read >> 3) as usize;
        st.bits_read &= 7;

        if st.bit_depth <= 6 {
            st.step_low(bytes32);
            continue;
        }
        if st.bit_depth <= 16 {
            st.step_mid(bytes32);
            continue;
        }
        st.step_high(bytes32);
    }
}

/// IT 8-bit sample decompressor (C `decompress8BitData`).
/// IT 8-bit sample decompressor state (C `decompress8BitData`).
struct D8<'a> {
    dst8: &'a mut [i8],
    block_length: usize,
    di: usize,
    so: usize,
    last_val: u8,
    bit_depth: u32,
    bit_depth_inv: u32,
    bits_read: u32,
}

impl D8<'_> {
    /// bitDepth <= 6; None = sample written (C continues), Some = depth update.
    fn step_low(&mut self, bytes16: u16) -> Option<u8> {
        let bytes16 = bytes16 << (self.bit_depth_inv & 0x1F);
        let byte8 = (bytes16 & 0xFF) as u8;
        if byte8 != 0x80 {
            let sh = self.bit_depth_inv & 0x1F;
            let d = (byte8 as i8) >> sh;
            self.last_val = self.last_val.wrapping_add(d as u8);
            self.dst8[self.di] = self.last_val as i8;
            self.di += 1;
            self.block_length -= 1;
            return None;
        }
        let byte8 = ((bytes16 >> 8) & 7) as u8;
        self.bits_read += 3;
        self.so += (self.bits_read >> 3) as usize;
        self.bits_read &= 7;
        Some(byte8)
    }

    /// bitDepth == 8 branch.
    fn step_eq8(&mut self, byte8: u8) -> Option<u8> {
        if !(0x7C..=0x83).contains(&byte8) {
            self.last_val = self.last_val.wrapping_add(byte8);
            self.dst8[self.di] = self.last_val as i8;
            self.di += 1;
            self.block_length -= 1;
            return None;
        }
        Some(byte8 - 0x7C)
    }

    /// bitDepth < 8 branch.
    fn step_lt8(&mut self, byte8: u8) -> Option<u8> {
        let byte8 = byte8.wrapping_shl(1);
        if !(0x78..=0x86).contains(&byte8) {
            let sh = self.bit_depth_inv & 0x1F;
            self.last_val = self.last_val.wrapping_add(((byte8 as i8) >> sh) as u8);
            self.dst8[self.di] = self.last_val as i8;
            self.di += 1;
            self.block_length -= 1;
            return None;
        }
        Some((byte8 >> 1).wrapping_sub(0x3C))
    }

    /// bitDepth > 8 branch.
    fn step_high(&mut self, bytes16: u16, byte8: u8) -> Option<u8> {
        let bytes16 = bytes16 & 0x1FF;
        if (bytes16 & 0x100) == 0 {
            self.last_val = self.last_val.wrapping_add(byte8);
            self.dst8[self.di] = self.last_val as i8;
            self.di += 1;
            self.block_length -= 1;
            return None;
        }
        Some(byte8)
    }
}

fn decompress8_bit(dst: &mut [i8], src: &[u8]) {
    let src = {
        let mut s = src.to_vec();
        s.resize(s.len() + 16, 0);
        s
    };
    let dst_len = dst.len();
    let mut st = D8 {
        dst8: dst,
        block_length: dst_len,
        di: 0,
        so: 0,
        last_val: 0,
        bit_depth: 9,
        bit_depth_inv: 0,
        bits_read: 0,
    };
    while st.block_length != 0 && st.di < dst_len {
        let bytes16 = le_u16(&src, st.so) >> st.bits_read;
        st.bits_read += st.bit_depth;
        st.so += (st.bits_read >> 3) as usize;
        st.bits_read &= 7;

        let byte8 = (bytes16 & 0xFF) as u8;
        let next = if st.bit_depth <= 6 {
            st.step_low(bytes16)
        } else if st.bit_depth == 8 {
            st.step_eq8(byte8)
        } else if st.bit_depth < 8 {
            st.step_lt8(byte8)
        } else {
            st.step_high(bytes16, byte8)
        };
        let mut byte8 = match next {
            None => continue,
            Some(b) => b,
        };

        byte8 += 1;
        if (byte8 as u32) >= st.bit_depth {
            byte8 += 1;
        }
        st.bit_depth = byte8 as u32;
        st.bit_depth_inv = 8;
        if st.bit_depth_inv < st.bit_depth {
            st.bit_depth_inv += 1;
        }
        st.bit_depth_inv -= st.bit_depth;
    }
}

/// IT envelope header -> ft2-clone envelope fields.
struct ItEnv {
    flags: u8,
    num: u8,
    loop_begin: u8,
    loop_end: u8,
    sus_begin: u8,
    sus_end: u8,
    nodes: Vec<(i16, i16)>, // (tick, magnitude)
}

fn read_env(data: &[u8], off: usize) -> ItEnv {
    let mut e = ItEnv {
        flags: 0,
        num: 0,
        loop_begin: 0,
        loop_end: 0,
        sus_begin: 0,
        sus_end: 0,
        nodes: Vec::with_capacity(25),
    };
    if off + 6 > data.len() {
        return e;
    }
    e.flags = data[off];
    e.num = data[off + 1];
    e.loop_begin = data[off + 2];
    e.loop_end = data[off + 3];
    e.sus_begin = data[off + 4];
    e.sus_end = data[off + 5];
    for j in 0..25 {
        let no = off + 6 + j * 3;
        let magnitude = if no < data.len() { data[no] } else { 0 } as i8 as i16;
        let tick = le_u16(data, no + 1) as i16;
        e.nodes.push((tick, magnitude));
    }
    e
}

/// Build an ft2-clone-style Envelope from an IT env header (C's env loading,
/// including the "loop end point tick + 1" hack and the sus-loop-only hack).
fn it_env_to_envelope(env: &ItEnv, pan: bool) -> Envelope {
    let mut out = Envelope::new_empty();
    let enabled = env.flags & 1 != 0;
    if !enabled || env.num == 0 {
        return out;
    }
    let loop_on = env.flags & 2 != 0;
    let sus_on = env.flags & 4 != 0;

    if env.flags & 1 != 0 {
        out.flags |= ENV_ENABLED;
    }
    if loop_on {
        out.flags |= ENV_LOOP;
    }
    if sus_on {
        out.flags |= ENV_SUSTAIN;
    }

    out.length = env.num.min(12);
    out.loop_start = env.loop_begin.min(11);
    out.loop_end = env.loop_end.min(11);
    out.sustain = env.sus_end.min(11);

    // hack: if sus loop only, set as normal loop + set sustain point
    if !loop_on && sus_on {
        out.loop_start = env.sus_begin.min(11);
        out.loop_end = env.sus_end.min(11);
        out.sustain = env.sus_end.min(11);
        out.flags |= ENV_LOOP + ENV_SUSTAIN;
    }

    for j in 0..out.length as usize {
        let (tick, magnitude) = env.nodes[j];
        out.points[j] = (tick, if pan { magnitude + 32 } else { magnitude });
    }

    // increase loop end point tick by one to better match IT style env looping
    if out.flags & ENV_LOOP != 0 {
        let le = out.loop_end as usize;
        if le < 12 {
            out.points[le].0 = env.nodes[le].0.wrapping_add(1);
        }
    }
    let _ = pan;
    out
}

/// IT sample auto-vibrato -> instrument auto-vib (C `setAutoVibrato`).
fn set_auto_vibrato(ins: &mut Instrument, av_speed: u8, av_depth: u8, av_rate: u8, av_wave: u8) {
    ins.auto_vib.typ = av_wave;
    if ins.auto_vib.typ > 3 || av_rate == 0 {
        ins.auto_vib = Default::default();
        return;
    }
    ins.auto_vib.rate = av_speed.min(63);
    let sweep = ((av_depth as i32 * 256) + 128) / av_rate as i32;
    ins.auto_vib.sweep = sweep.min(255) as u8;
    ins.auto_vib.depth = av_depth.min(15);
}

/// Load one IT sample (C `loadSample`), including the compressed paths.
/// C IT sample header fields: flags, geometry, volume, panning and C4 rate
/// (ft2_load_it.c sample loop head)
fn it_sample_header(hdr: &[u8]) -> Sample {
    let mut s = Sample::new_empty();
    let sample_is_16bit = hdr[18] & 2 != 0;
    let has_loop = hdr[18] & 16 != 0;
    let pingpong_loop = hdr[18] & 64 != 0;
    if sample_is_16bit {
        s.flags |= SAMPLE_16BIT;
    }
    if has_loop {
        s.flags |= if pingpong_loop { LOOP_PINGPONG } else { LOOP_FORWARD };
    }
    s.length = le_u32(hdr, 48) as i32;
    let loop_begin = le_u32(hdr, 52);
    s.loop_start = loop_begin as i32;
    s.loop_length = le_u32(hdr, 56).wrapping_sub(loop_begin) as i32;
    s.volume = hdr[19];
    s.panning = 128;
    if hdr[47] & 128 != 0 {
        s.panning = (hdr[47] & 127) * 4; // 0..64 -> 0..256
    }
    set_sample_c4_hz(&mut s, le_u32(hdr, 60) as i32);
    s
}

/// C one compressed IT block: packed length + payload at *so, decoded into a
/// byte-soup chunk of `block` samples (delta applied when the header asks)
fn it_decomp_block(data: &[u8], so: &mut usize, is16: bool, delta: bool, block: usize) -> Vec<u8> {
    let packed_len = le_u16(data, *so) as usize;
    *so += 2;
    let packed = read_padded(data, *so, packed_len);
    *so += packed_len;
    if is16 {
        let mut dst16 = vec![0i16; block / 2];
        decompress16_bit(&mut dst16, &packed);
        if delta {
            let mut last: i16 = 0;
            for v in dst16.iter_mut() {
                last = last.wrapping_add(*v);
                *v = last;
            }
        }
        let mut out = vec![0u8; block];
        for (i, v) in dst16.into_iter().enumerate() {
            let o = i * 2;
            out[o] = (v & 0xFF) as u8;
            out[o + 1] = ((v >> 8) & 0xFF) as u8;
        }
        out
    } else {
        let mut dst = vec![0i8; block];
        decompress8_bit(&mut dst, &packed);
        if delta {
            let mut last: i8 = 0;
            for v in dst.iter_mut() {
                last = last.wrapping_add(*v);
                *v = last;
            }
        }
        dst.iter().map(|&v| v as u8).collect()
    }
}

/// C byte soup back to typed PCM (the compressed path's tail)
fn it_pcm_from_soup(soup: &[u8], is16: bool) -> Arc<SamplePcm> {
    if is16 {
        let vals: Vec<i16> = soup.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        Arc::new(SamplePcm::from_i16(&vals))
    } else {
        Arc::new(SamplePcm::from_i8(&soup.iter().map(|&b| b as i8).collect::<Vec<i8>>()[..]))
    }
}

/// C uncompressed IT payload: raw bytes, unsigned samples flipped to signed
fn it_raw_pcm(data: &[u8], offset: usize, is16: bool, signed: bool, out_len: usize) -> Arc<SamplePcm> {
    let raw = read_padded(data, offset, if is16 { out_len * 2 } else { out_len });
    if is16 {
        let mut vals: Vec<i16> = raw.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        if !signed {
            for v in vals.iter_mut() {
                *v = (*v as u16 ^ 0x8000) as i16;
            }
        }
        Arc::new(SamplePcm::from_i16(&vals))
    } else {
        let mut vals: Vec<i8> = raw.iter().map(|&b| b as i8).collect();
        if !signed {
            for v in vals.iter_mut() {
                *v ^= -128i8;
            }
        }
        Arc::new(SamplePcm::from_i8(&vals))
    }
}

fn load_it_sample(data: &[u8], hdr: &[u8]) -> Sample {
    let mut s = it_sample_header(hdr);
    let sample_is_16bit = hdr[18] & 2 != 0;
    let compressed = hdr[18] & 8 != 0;
    let signed_samples = hdr[46] & 1 != 0;
    let delta_encoded = hdr[46] & 4 != 0;
    let offset_in_file = le_u32(hdr, 72) as usize;
    if s.length <= 0 || offset_in_file == 0 {
        return s; // empty sample
    }
    let out_len = s.length as usize;
    if compressed {
        let mut dst8: Vec<u8> = vec![0; out_len];
        let mut so = offset_in_file;
        let mut done = 0usize;
        while done < out_len {
            let block = 32768usize.min(out_len - done);
            let chunk = it_decomp_block(data, &mut so, sample_is_16bit, delta_encoded, block);
            dst8[done..done + chunk.len()].copy_from_slice(&chunk);
            done += block;
        }
        s.pcm = Some(it_pcm_from_soup(&dst8, sample_is_16bit));
    } else {
        s.pcm = Some(it_raw_pcm(data, offset_in_file, sample_is_16bit, signed_samples, out_len));
    }
    s
}

fn it_efx_speed(p: &mut PatternNote) {
    // set speed
    if p.efx_data == 0 {
        p.efx = 0;
        p.efx_data = 0;
    } else {
        p.efx = 0xF;
        if p.efx_data > 31 {
            p.efx_data = 31;
        }
    }
}

fn it_efx_volume_slide(p: &mut PatternNote, mem: &mut ItMem) {
    // volume slide
    if p.efx_data == 0 {
        let last = mem.last_dxy[mem.chn];
        let last_was_fine = (last & 0x0F) == 0x0F || (last >> 4) == 0x0F;
        if last_was_fine {
            p.efx_data = last;
        }
    } else {
        mem.last_dxy[mem.chn] = p.efx_data;
    }
    if (p.efx_data & 0x0F) == 0x0F && (p.efx_data >> 4) > 0 {
        p.efx = 0xE;
        p.efx_data = 0xA0 + (p.efx_data >> 4);
    } else if (p.efx_data >> 4) == 0x0F && (p.efx_data & 0x0F) > 0 {
        p.efx = 0xE;
        p.efx_data = 0xB0 + (p.efx_data & 0x0F);
    } else {
        p.efx = 0xA;
    }
}

fn it_efx_porta_down(p: &mut PatternNote, mem: &mut ItMem) {
    // portamento down
    if p.efx_data == 0 {
        let last = mem.last_exy[mem.chn];
        let fine = (last & 0x0F) == 0x0F || (last >> 4) == 0x0F;
        let extra = (last & 0x0F) == 0x0E || (last >> 4) == 0x0E;
        if fine || extra {
            p.efx_data = last;
        }
    } else {
        mem.last_exy[mem.chn] = p.efx_data;
    }
    if (p.efx_data as i16) < 224 {
        p.efx = 0x2;
    } else if (p.efx_data >> 4) == 0x0E {
        p.efx = 16 + (b'X' - b'G');
        p.efx_data = 0x20 + (p.efx_data & 0x0F);
    } else if (p.efx_data >> 4) == 0x0F {
        p.efx = 0xE;
        p.efx_data = 0x20 + (p.efx_data & 0x0F);
    }
}

fn it_efx_porta_up(p: &mut PatternNote, mem: &mut ItMem) {
    // portamento up
    if p.efx_data == 0 {
        let last = mem.last_fxy[mem.chn];
        let fine = (last & 0x0F) == 0x0F || (last >> 4) == 0x0F;
        let extra = (last & 0x0F) == 0x0E || (last >> 4) == 0x0E;
        if fine || extra {
            p.efx_data = last;
        }
    } else {
        mem.last_fxy[mem.chn] = p.efx_data;
    }
    if (p.efx_data as i16) < 224 {
        p.efx = 0x1;
    } else if (p.efx_data >> 4) == 0x0E {
        p.efx = 16 + (b'X' - b'G');
        p.efx_data = 0x10 + (p.efx_data & 0x0F);
    } else if (p.efx_data >> 4) == 0x0F {
        p.efx = 0xE;
        p.efx_data = 0x10 + (p.efx_data & 0x0F);
    }
}

fn it_efx_tone_porta(p: &mut PatternNote, mem: &ItMem, compat_gxx: bool) {
    // tone portamento
    p.efx = 3;
    // remove illegal slides (this is not quite right, but good enough)
    if !compat_gxx && p.instr != 0 && p.instr != mem.last_g_instr[mem.chn] {
        p.efx = 0;
        p.efx_data = 0;
    }
}

fn it_efx_vibrato(p: &mut PatternNote, old_effects: bool) {
    // vibrato
    p.efx = 4;
    if !old_effects && p.efx_data > 0 {
        p.efx_data = (p.efx_data & 0xF0) | ((p.efx_data & 0x0F) >> 1);
    }
}

fn it_efx_tremor(p: &mut PatternNote) {
    // tremor
    p.efx = 16 + (b'T' - b'G');
    let mut on_time = (p.efx_data >> 4) as i8;
    if on_time > 0 {
        on_time -= 1; // closer to IT2 (but still off)
    }
    let mut off_time = (p.efx_data & 0x0F) as i8;
    if off_time > 0 {
        off_time -= 1;
    }
    p.efx_data = ((on_time as u8) << 4) | (off_time as u8);
}

fn it_efx_arpeggio(p: &mut PatternNote, mem: &mut ItMem) {
    // arpeggio (FT2 = reversed order)
    p.efx = 0;
    if p.efx_data != 0 {
        let swapped = p.efx_data.rotate_left(4);
        mem.last_jxy[mem.chn] = swapped;
        p.efx_data = swapped;
    } else {
        p.efx_data = mem.last_jxy[mem.chn];
    }
}

fn it_efx_vol_slide_vib(p: &mut PatternNote, mem: &mut ItMem) {
    // volume slide + vibrato
    if p.efx_data == 0 {
        let last = mem.last_kxy[mem.chn];
        let last_was_fine = (last & 0x0F) == 0x0F || (last >> 4) == 0x0F;
        if last_was_fine {
            p.efx_data = last;
        }
    } else {
        mem.last_kxy[mem.chn] = p.efx_data;
    }
    if (p.efx_data & 0x0F) == 0x0F && (p.efx_data >> 4) > 0 {
        if p.vol == 0 {
            p.vol = 1 + 203; // IT2 vibrato of param 0 (to be converted)
        }
        p.efx = 0xE;
        p.efx_data = 0xA0 + (p.efx_data >> 4);
    } else if (p.efx_data >> 4) == 0x0F && (p.efx_data & 0x0F) > 0 {
        if p.vol == 0 {
            p.vol = 1 + 203;
        }
        p.efx = 0xE;
        p.efx_data = 0xB0 + (p.efx_data & 0x0F);
    } else {
        p.efx = 0x6;
    }
}

fn it_efx_vol_slide_tp(p: &mut PatternNote, mem: &mut ItMem) {
    // volume slide + tone portamento
    if p.efx_data == 0 {
        let last = mem.last_lxy[mem.chn];
        let last_was_fine = (last & 0x0F) == 0x0F || (last >> 4) == 0x0F;
        if last_was_fine {
            p.efx_data = last;
        }
    } else {
        mem.last_lxy[mem.chn] = p.efx_data;
    }
    if (p.efx_data & 0x0F) == 0x0F && (p.efx_data >> 4) > 0 {
        if p.vol == 0 {
            p.vol = 1 + 193; // IT2 tone portamento of param 0
        }
        p.efx = 0xE;
        p.efx_data = 0xA0 + (p.efx_data >> 4);
    } else if (p.efx_data >> 4) == 0x0F && (p.efx_data & 0x0F) > 0 {
        if p.vol == 0 {
            p.vol = 1 + 193;
        }
        p.efx = 0xE;
        p.efx_data = 0xB0 + (p.efx_data & 0x0F);
    } else {
        p.efx = 0x5;
    }
}

fn it_efx_set_offset(p: &mut PatternNote, mem: &mut ItMem, instruments: &[Option<Instrument>], old_effects: bool) {
    // set sample offset
    p.efx = 0x9;
    if p.efx_data > 0 {
        mem.last_oxx[mem.chn] = p.efx_data;
    }
    // handle offsets past the end of the sample
    if mem.last_instr[mem.chn] > 0 && mem.last_oxx[mem.chn] > 0 && p.note > 0 && p.note <= 96 {
        if let Some(ins) = instruments.get(mem.last_instr[mem.chn] as usize).and_then(|i| i.as_ref()) {
            let sample = ins.note2sample_lut[(p.note - 1) as usize];
            if (sample as usize) < MAX_SMP_PER_INST {
                let s = &ins.samples[sample as usize];
                if s.length > 0 {
                    let loop_enabled = (s.flags & (LOOP_FORWARD | LOOP_PINGPONG)) != 0;
                    let sample_end = if loop_enabled { s.loop_start + s.loop_length } else { s.length };
                    if (mem.last_oxx[mem.chn] as u64) * 256 >= sample_end as u64 {
                        if old_effects {
                            if loop_enabled {
                                p.efx_data = (sample_end >> 8) as u8;
                            }
                        } else {
                            p.efx = 0;
                            p.efx_data = 0;
                        }
                    }
                }
            }
        }
    }
}

fn it_efx_pan_slide(p: &mut PatternNote) {
    // panning slide
    p.efx = 16 + (b'P' - b'G');
    if (p.efx_data >> 4) == 0 {
        let mut param = (((p.efx_data & 0x0F) * 255) + 32) / 64;
        if param > 15 {
            param = 15;
        }
        p.efx_data = param << 4;
    } else if (p.efx_data & 0x0F) == 0 {
        let mut param = (((p.efx_data >> 4) * 255) + 32) / 64;
        if param > 15 {
            param = 15;
        }
        p.efx_data = param;
    }
}

fn it_efx_retrigger(p: &mut PatternNote) {
    // note retrigger
    p.efx = 16 + (b'R' - b'G');
    if (p.efx_data & 0xF0) == 0x00 {
        p.efx_data |= 0x80;
    }
}

fn it_efx_special(p: &mut PatternNote) {
    // special effects
    match p.efx_data >> 4 {
        0x1 => p.efx = 0xE3, // set glissando control
        0x3 => {
            if (p.efx_data & 0x0F) > 2 {
                p.efx = 0;
                p.efx_data = 0;
            } else {
                p.efx = 0xE4;
            }
        }
        0x4 => {
            if (p.efx_data & 0x0F) > 2 {
                p.efx = 0;
                p.efx_data = 0;
            } else {
                p.efx = 0xE7;
            }
        }
        0x8 => {
            p.efx = 0x08;
            p.efx_data = (p.efx_data << 4) | (p.efx_data & 0x0F);
        }
        0xB => p.efx = 0xE6, // pattern loop
        0xC => p.efx = 0xEC, // note cut
        0xD => p.efx = 0xED, // note delay
        0xE => p.efx = 0xEE, // pattern delay
        _ => {
            p.efx = 0;
            p.efx_data = 0;
        }
    }
}

fn it_efx_tempo(p: &mut PatternNote) {
    // set tempo (BPM); tempo slide is not supported
    p.efx = 0xF;
    if p.efx_data < 32 {
        p.efx = 0;
        p.efx_data = 0;
    }
}

fn it_efx_global_slide(p: &mut PatternNote) {
    // global volume slide (IT2 0..128 -> FT2 0..64)
    p.efx = 16 + (b'H' - b'G');
    if (p.efx_data >> 4) == 0 {
        let param = p.efx_data & 0x0F;
        if param > 1 {
            p.efx_data = param >> 1;
        }
    } else if (p.efx_data & 0x0F) == 0 {
        let param = p.efx_data >> 4;
        if param > 1 {
            p.efx_data = (param >> 1) << 4;
        }
    }
}

/// Convert one pattern cell's effect (C's IT -> FT2 switch on 'A'+(efx-1));
/// the arms live in their own helpers so the switch stays a dispatcher
fn convert_it_effect(p: &mut PatternNote, old_effects: bool, compat_gxx: bool, mem: &mut ItMem, instruments: &[Option<Instrument>]) {
    if p.efx == 0 {
        p.efx_data = 0;
    } else {
        let it_efx = b'A'.wrapping_add(p.efx.wrapping_sub(1));
        match it_efx {
            b'A' => it_efx_speed(p),
            b'B' => p.efx = 0xB, // position jump
            b'C' => p.efx = 0xD, // pattern break
            b'D' => it_efx_volume_slide(p, mem),
            b'E' => it_efx_porta_down(p, mem),
            b'F' => it_efx_porta_up(p, mem),
            b'G' => it_efx_tone_porta(p, mem, compat_gxx),
            b'H' => it_efx_vibrato(p, old_effects),
            b'I' => it_efx_tremor(p),
            b'J' => it_efx_arpeggio(p, mem),
            b'K' => it_efx_vol_slide_vib(p, mem),
            b'L' => it_efx_vol_slide_tp(p, mem),
            b'O' => it_efx_set_offset(p, mem, instruments, old_effects),
            b'P' => it_efx_pan_slide(p),
            b'Q' => it_efx_retrigger(p),
            b'R' => {
                // tremolo
                p.efx = 7;
                p.efx_data = (p.efx_data & 0xF0) | ((p.efx_data & 0x0F) >> 1);
            }
            b'S' => it_efx_special(p),
            b'T' => it_efx_tempo(p),
            // C's ft2_load_it.c:1064 carries the same
            // 16 + ('G' - 'G') template leftover, so the port
            // mirrors it byte for byte
            #[allow(clippy::eq_op)]
            b'V' => {
                // set global volume (IT2 0..128 -> FT2 0..64)
                p.efx = 16;
                p.efx_data >>= 1;
                if p.efx_data > 64 {
                    p.efx_data = 64;
                }
            }
            b'W' => it_efx_global_slide(p),
            b'X' => p.efx = 8, // set 8-bit panning
            _ => {
                p.efx = 0;
                p.efx_data = 0;
            }
        }
    }

    if p.instr != 0 && p.efx != 0x3 {
        mem.last_g_instr[mem.chn] = p.instr;
    }
}

/// Per-channel effect memory for the IT conversion pass.
pub(crate) struct ItMem {
    pub chn: usize,
    pub last_instr: [u8; MAX_CHANNELS],
    pub last_g_instr: [u8; MAX_CHANNELS],
    pub last_dxy: [u8; MAX_CHANNELS],
    pub last_exy: [u8; MAX_CHANNELS],
    pub last_fxy: [u8; MAX_CHANNELS],
    pub last_jxy: [u8; MAX_CHANNELS],
    pub last_kxy: [u8; MAX_CHANNELS],
    pub last_lxy: [u8; MAX_CHANNELS],
    pub last_oxx: [u8; MAX_CHANNELS],
}

impl ItMem {
    fn new() -> Self {
        Self {
            chn: 0,
            last_instr: [0; MAX_CHANNELS],
            last_g_instr: [0; MAX_CHANNELS],
            last_dxy: [0; MAX_CHANNELS],
            last_exy: [0; MAX_CHANNELS],
            last_fxy: [0; MAX_CHANNELS],
            last_jxy: [0; MAX_CHANNELS],
            last_kxy: [0; MAX_CHANNELS],
            last_lxy: [0; MAX_CHANNELS],
            last_oxx: [0; MAX_CHANNELS],
        }
    }
}

/// IT volume column -> XM volume column byte (C's vol column block).
fn convert_it_vol_column(p: &mut PatternNote) {
    if p.vol == 0 {
        return;
    }
    let vol = p.vol.wrapping_sub(1);
    match vol {
        0..=64 => p.vol = vol + 0x10,
        65..=74 => p.vol = 0x90 + vol.wrapping_sub(65),
        75..=84 => p.vol = 0x80 + vol.wrapping_sub(75),
        85..=94 => p.vol = 0x70 + vol.wrapping_sub(85),
        95..=104 => p.vol = 0x60 + vol.wrapping_sub(95),
        105..=114 => {
            let param = vol.wrapping_sub(105);
            p.vol = 0;
            if p.efx == 0 && p.efx_data == 0 {
                p.efx = 2;
                p.efx_data = param.wrapping_mul(4);
            }
        }
        115..=124 => {
            let param = vol.wrapping_sub(115);
            p.vol = 0;
            if p.efx == 0 && p.efx_data == 0 {
                p.efx = 1;
                p.efx_data = param.wrapping_mul(4);
            }
        }
        125..=192 => p.vol = 0xC0 + (((vol.wrapping_sub(128)) * 15) / 64),
        193..=202 => {
            let param = vol.wrapping_sub(193);
            if p.efx == 0 && p.efx_data == 0 {
                p.vol = 0;
                p.efx = 3;
                p.efx_data = if param == 0 { 0 } else { VOL_PORTA_CONV[(param - 1) as usize] };
            } else {
                p.vol = 0xF0 + param;
            }
        }
        203..=212 => p.vol = 0xB0 + vol.wrapping_sub(203),
        _ => {}
    }
}

/// C IT header fields kept by the loader (the ID, row highlight, created
/// with tracker version and the global/mixing volume bytes are read and
/// dropped exactly like C)
struct ItHdr {
    name: [u8; 20],
    ord_num: u16,
    ins_num: u16,
    smp_num: u16,
    pat_num: u16,
    cmwt: u16,
    flags: u16,
    speed: u8,
    bpm: u8,
}

/// C header walk with the size validations (ft2_load_it.c header)
fn it_header(data: &[u8]) -> Result<ItHdr> {
    if data.len() < IT_HEADER_SIZE {
        return Err(LoadError::TooSmall);
    }
    let mut r = Reader::new(data);
    let _id: Vec<u8> = r.read_bytes(4)?.to_vec();
    let name: Vec<u8> = r.read_bytes(26)?.to_vec();
    let _row_highlight = r.read_u16()?;
    let ord_num = r.read_u16()?;
    let ins_num = r.read_u16()?;
    let smp_num = r.read_u16()?;
    let pat_num = r.read_u16()?;
    let _cwtv = r.read_u16()?;
    let cmwt = r.read_u16()?;
    let flags = r.read_u16()?;
    let _special = r.read_u16()?;
    let _global_vol = r.read_u8()?;
    let _mixing_vol = r.read_u8()?;
    let speed = r.read_u8()?;
    let bpm = r.read_u8()?;
    if ord_num > 257 || ins_num > 256 || smp_num > 256 || pat_num > 256 {
        return Err(LoadError::Corrupt);
    }
    let mut n20 = [0u8; 20];
    n20.copy_from_slice(&name[..20]);
    Ok(ItHdr {
        name: n20,
        ord_num,
        ins_num,
        smp_num,
        pat_num,
        cmwt,
        flags,
        speed,
        bpm,
    })
}

/// C order list walk: 254 separators skipped, 255 terminates
fn it_orders(data: &[u8]) -> Vec<u8> {
    let mut orders = vec![0u8; MAX_ORDERS];
    let mut song_length = 0usize;
    let mut o = IT_HEADER_SIZE;
    while o < data.len() && song_length < MAX_ORDERS - 1 {
        let patt = data[o];
        o += 1;
        if patt == 254 {
            continue;
        }
        if patt == 255 {
            break;
        }
        orders[song_length] = patt;
        song_length += 1;
    }
    orders.truncate(song_length);
    orders
}

/// C instrument/sample/pattern offset tables plus the sample headers
fn it_tables(data: &[u8], h: &ItHdr) -> (Vec<usize>, Vec<usize>, Vec<Vec<u8>>) {
    let tables_off = IT_HEADER_SIZE + h.ord_num as usize;
    let ins_offs: Vec<usize> = (0..h.ins_num as usize).map(|i| le_u32(data, tables_off + i * 4) as usize).collect();
    let smp_offs_base = tables_off + h.ins_num as usize * 4;
    let smp_offs: Vec<usize> = (0..h.smp_num as usize).map(|i| le_u32(data, smp_offs_base + i * 4) as usize).collect();
    let pat_offs_base = smp_offs_base + h.smp_num as usize * 4;
    let pat_offs: Vec<usize> = (0..h.pat_num as usize).map(|i| le_u32(data, pat_offs_base + i * 4) as usize).collect();
    let smp_hdrs: Vec<Vec<u8>> = smp_offs.iter().take(h.smp_num as usize).map(|&o| read_padded(data, o, SMP_HDR_SIZE)).collect();
    (ins_offs, pat_offs, smp_hdrs)
}

/// C instrument loop: samples-as-instruments when the song carries no
/// instruments, real instruments otherwise (old and new header formats)
fn it_instruments(module: &mut Module, data: &[u8], smp_hdrs: &[Vec<u8>], ins_offs: &[usize], h: &ItHdr, song_uses_instruments: bool, old_format: bool) {
    if !song_uses_instruments {
        it_instruments_from_samples(module, data, smp_hdrs, h);
    } else {
        it_instruments_real(module, data, smp_hdrs, ins_offs, h, old_format);
    }
}

/// C samples-as-instruments: every sample becomes its own one-sample
/// instrument when the song carries no instruments
fn it_instruments_from_samples(module: &mut Module, data: &[u8], smp_hdrs: &[Vec<u8>], h: &ItHdr) {
    {
        let n = (h.smp_num as usize).min(MAX_INST);
        for i in 0..n {
            let hdr = &smp_hdrs[i];
            let mut ins = Instrument::new_empty();
            ins.name[..22].copy_from_slice(&hdr[20..42]);
            let length = le_u32(hdr, 48);
            if length > 0 {
                set_auto_vibrato(&mut ins, hdr[76], hdr[77], hdr[78], hdr[79]);
                let mut s = load_it_sample(data, hdr);
                s.name[..22].copy_from_slice(&hdr[20..42]);
                fix_sample_edges_for(&mut s);
                ins.samples[0] = s;
            } else {
                ins.samples[0].length = 0;
            }
            module.instruments[1 + i] = Some(ins);
        }
    }
}

/// C real instruments, old and new header formats
fn it_instruments_real(module: &mut Module, data: &[u8], smp_hdrs: &[Vec<u8>], ins_offs: &[usize], h: &ItHdr, old_format: bool) {
    {
        let num_ins = (h.ins_num as usize).min(MAX_INST);
        for i in 0..num_ins {
            let mut ins = Instrument::new_empty();
            let (sample_list, note_lut) = if old_format {
                let h = read_padded(data, ins_offs[i], OLD_INS_HDR_SIZE);
                ins.name[..22].copy_from_slice(&h[32..54]);
                ins.fadeout = ((le_u16(&h, 24) as u32) * 64).min(4095) as u16;
                // sample list: unique smpNoteTable[12+j]>>8 for j in 0..96
                let list = build_sample_list(&h);
                let lut = build_note_lut(&h, &list);
                // volume envelope (old format: packed u16 points)
                load_old_vol_env(&mut ins, &h);
                (list, lut)
            } else {
                let h = read_padded(data, ins_offs[i], INS_HDR_SIZE);
                ins.name[..22].copy_from_slice(&h[32..54]);
                ins.fadeout = ((le_u16(&h, 20) as u32) * 32).min(4095) as u16;
                let list = build_sample_list(&h);
                let lut = build_note_lut(&h, &list);
                ins.vol_env = it_env_to_envelope(&read_env(&h, 304), false);
                ins.pan_env = it_env_to_envelope(&read_env(&h, 386), true);
                (list, lut)
            };
            ins.note2sample_lut.copy_from_slice(&note_lut);

            // single-sample instruments inherit the sample's auto-vibrato
            if sample_list.len() == 1 {
                let hdr = &smp_hdrs[sample_list[0] as usize];
                set_auto_vibrato(&mut ins, hdr[76], hdr[77], hdr[78], hdr[79]);
            }

            for (j, smp_idx) in sample_list.iter().enumerate() {
                let hdr = &smp_hdrs[*smp_idx as usize];
                let mut s = load_it_sample(data, hdr);
                s.name[..22].copy_from_slice(&hdr[20..42]);
                fix_sample_edges_for(&mut s);
                ins.samples[j] = s;
            }
            module.instruments[1 + i] = Some(ins);
        }
    }
}

/// C one packed cell's masked field decode against the per-channel last
/// note; false = the packed buffer ran out mid-cell (C breaks out)
fn it_cell(buf: &[u8], bo: &mut usize, ch: usize, mask: u8, cell: &mut PatternNote, last: &mut [PatternNote]) -> bool {
    it_cell_repeat(mask, cell, last, ch);
    it_cell_fields(buf, bo, ch, mask, cell, last)
}

/// C copies the repeated fields from the per-channel last note where the
/// mask says so (bits 16/32/64/128)
fn it_cell_repeat(mask: u8, cell: &mut PatternNote, last: &[PatternNote], ch: usize) {
    if mask & 16 != 0 {
        cell.note = last[ch].note;
    }
    if mask & 32 != 0 {
        cell.instr = last[ch].instr;
    }
    if mask & 64 != 0 {
        cell.vol = last[ch].vol;
    }
    if mask & 128 != 0 {
        cell.efx = last[ch].efx;
        cell.efx_data = last[ch].efx_data;
    }
}

/// C reads the present fields (bits 1/2/4/8) into the cell and the
/// per-channel last note; false = the packed buffer ran out mid-cell
fn it_cell_fields(buf: &[u8], bo: &mut usize, ch: usize, mask: u8, cell: &mut PatternNote, last: &mut [PatternNote]) -> bool {
    if !it_cell_note(buf, bo, ch, mask, cell, last) {
        return false;
    }
    it_cell_rest(buf, bo, ch, mask, cell, last)
}

/// C note byte decode: the packed note table plus the off/empty sentinels
fn it_cell_note(buf: &[u8], bo: &mut usize, ch: usize, mask: u8, cell: &mut PatternNote, last: &mut [PatternNote]) -> bool {
    if mask & 1 != 0 {
        if *bo >= buf.len() {
            return false;
        }
        let note_byte = buf[*bo];
        *bo += 1;
        let mut note = note_byte;
        if note < 120 {
            note += 1;
            if !(12..96 + 12).contains(&note) {
                note = 0;
            } else {
                note -= 12;
            }
        } else if note != 254 {
            note = NOTE_OFF;
        }
        if note > NOTE_OFF && note != 254 {
            note = 0;
        }
        cell.note = note;
        last[ch].note = note;
    }
    true
}

/// C instrument, volume and effect bytes with their last-note updates
fn it_cell_rest(buf: &[u8], bo: &mut usize, ch: usize, mask: u8, cell: &mut PatternNote, last: &mut [PatternNote]) -> bool {
    if mask & 2 != 0 {
        if *bo >= buf.len() {
            return false;
        }
        let ins = buf[*bo];
        *bo += 1;
        cell.instr = if ins > MAX_INST as u8 { 0 } else { ins };
        last[ch].instr = cell.instr;
    }
    if mask & 4 != 0 {
        if *bo >= buf.len() {
            return false;
        }
        let v = buf[*bo];
        *bo += 1;
        cell.vol = 1 + v;
        last[ch].vol = cell.vol;
    }
    if mask & 8 != 0 {
        if *bo + 1 >= buf.len() {
            return false;
        }
        cell.efx = buf[*bo];
        *bo += 1;
        cell.efx_data = buf[*bo];
        *bo += 1;
        last[ch].efx = cell.efx;
        last[ch].efx_data = cell.efx_data;
    }
    true
}

/// C packed pattern walk: token pump over the packed buffer into patterns,
/// returning the highest channel seen
fn it_patterns(module: &mut Module, data: &[u8], pat_offs: &[usize], num_patts: usize) -> usize {
    let mut max_ch: usize = 0;
    for i in 0..num_patts {
        if pat_offs[i] == 0 {
            continue;
        }
        let off = pat_offs[i];
        if off + 8 > data.len() {
            continue;
        }
        let length = le_u16(data, off) as usize;
        let num_rows = le_u16(data, off + 2).min(MAX_PATT_LEN as u16) as usize;
        if num_rows == 0 {
            continue;
        }

        let buf = read_padded(data, off + 8, length);
        let (patt, ch_max) = it_pattern_tokens(&buf, length, num_rows);
        if ch_max > max_ch {
            max_ch = ch_max;
        }
        if i < MAX_PATTERNS {
            module.patterns[i] = Some(patt);
            module.pattern_num_rows[i] = num_rows as i16;
        }
    }
    max_ch
}

/// C packed token pump: rows and masked cells out of one pattern buffer
fn it_pattern_tokens(buf: &[u8], length: usize, num_rows: usize) -> (Pattern, usize) {
    let mut max_ch: usize = 0;
    let mut last_mask = [0u8; 64];
    let mut last_note: Vec<PatternNote> = vec![PatternNote::default(); 64];
    let mut patt = Pattern::new(num_rows, MAX_CHANNELS);

    let mut bytes_read = 0usize;
    let mut row = 0usize;
    let mut bo = 0usize;
    while bytes_read < length && row < num_rows {
        let byte = buf[bo];
        bo += 1;
        bytes_read += 1;

        if byte == 0 {
            row += 1;
            continue;
        }

        let ch = ((byte - 1) & 63) as usize;
        if ch > max_ch {
            max_ch = ch;
        }

        if byte & 128 != 0 {
            if bo >= buf.len() {
                break;
            }
            last_mask[ch] = buf[bo];
            bo += 1;
            bytes_read += 1;
        }

        let mut cell = PatternNote::default();
        if !it_cell(buf, &mut bo, ch, last_mask[ch], &mut cell, &mut last_note) {
            break;
        }

        if ch < MAX_CHANNELS {
            patt.notes[row * MAX_CHANNELS + ch] = cell;
        }
    }
    (patt, max_ch)
}

/// C effect + volume column conversion pass over every loaded pattern
fn it_convert_pass(module: &mut Module, num_patts: usize, num_channels: usize, old_effects: bool, compat_gxx: bool) {
    let mut mem = ItMem::new();
    for i in 0..num_patts {
        let Some(patt) = module.patterns[i].as_mut() else {
            continue;
        };
        let rows = module.pattern_num_rows[i] as usize;
        for row in 0..rows {
            for ch in 0..num_channels {
                mem.chn = ch;
                let p = &mut patt.notes[row * MAX_CHANNELS + ch];

                if p.instr > 0 {
                    mem.last_instr[ch] = p.instr;
                }

                convert_it_effect(p, old_effects, compat_gxx, &mut mem, &module.instruments);
                convert_it_vol_column(p);

                // note cut
                if p.note == 254 {
                    p.note = 0;
                    if p.efx == 0 && p.efx_data == 0 {
                        p.efx = 0xE;
                        p.efx_data = 0xC0;
                    } else if p.vol == 0 {
                        p.vol = 0x10;
                    }
                }
            }
        }
    }
}

/// Load an .IT file into a [`Module`].
pub fn load_it(data: &[u8]) -> Result<Module> {
    let h = it_header(data)?;
    let old_format = h.cmwt < 0x200;
    let song_uses_instruments = h.flags & 4 != 0;
    let old_effects = h.flags & 16 != 0;
    let compat_gxx = h.flags & 32 != 0;

    let mut module = Module::new_empty();
    module.linear_periods = h.flags & 8 != 0;
    module.song.name[..20].copy_from_slice(&h.name);
    module.song.speed = h.speed as u16;
    module.song.initial_speed = h.speed as u16;
    module.song.bpm = h.bpm as u16;

    let orders = it_orders(data);
    module.song.song_length = orders.len() as u16;
    module.song.orders[..orders.len()].copy_from_slice(&orders);

    let (ins_offs, pat_offs, smp_hdrs) = it_tables(data, &h);
    it_instruments(&mut module, data, &smp_hdrs, &ins_offs, &h, song_uses_instruments, old_format);
    let max_ch = it_patterns(&mut module, data, &pat_offs, h.pat_num as usize);
    let num_channels = (((max_ch + 1) + 1) & !1).min(MAX_CHANNELS);
    module.song.num_channels = num_channels;

    // ---- effect + volume column conversion pass ----
    it_convert_pass(&mut module, h.pat_num as usize, num_channels, old_effects, compat_gxx);
    // C ft2_module_loader.c load tail: sanitize every instrument/sample
    crate::loader::sanitize::sanitize_module(&mut module);
    Ok(module)
}

/// Unique sample indices from an instrument header's note table (C's
/// sampleList construction): smpNoteTable[12+j] >> 8 for j in 0..96.
fn build_sample_list(hdr: &[u8]) -> Vec<u8> {
    let mut list: Vec<u8> = Vec::new();
    let mut added = [false; 256];
    for j in 0..96 {
        let sample = (le_u16(hdr, 64 + (12 + j) * 2) >> 8) as u8;
        if sample > 0 && !added[(sample - 1) as usize] && list.len() < MAX_SMP_PER_INST {
            added[(sample - 1) as usize] = true;
            list.push(sample - 1);
        }
    }
    list
}

/// New note-to-sample table mapped onto the sample list (C's LUT rebuild).
fn build_note_lut(hdr: &[u8], list: &[u8]) -> [u8; 96] {
    let mut lut = [0u8; 96];
    for (j, out_slot) in lut.iter_mut().enumerate().take(96) {
        let mut in_smp = (le_u16(hdr, 64 + (12 + j) * 2) >> 8) as u8;
        let mut out_smp = 0u8;
        if in_smp > 0 {
            in_smp -= 1;
            out_smp = 0;
            while (out_smp as usize) < list.len() && list[out_smp as usize] != in_smp {
                out_smp += 1;
            }
            if out_smp as usize >= list.len() {
                out_smp = 0;
            }
        }
        *out_slot = out_smp;
    }
    lut
}

/// Old-format (pre-2.00) volume envelope: packed u16 points, tick in the low
/// byte, magnitude in the high byte, 0xFF-terminated.
fn load_old_vol_env(ins: &mut Instrument, h: &[u8]) {
    let vol_env_flags = h[17];
    if vol_env_flags & 1 == 0 {
        return;
    }
    let loop_on = vol_env_flags & 2 != 0;
    let sus_on = vol_env_flags & 4 != 0;

    let mut env = Envelope::new_empty();
    env.flags |= ENV_ENABLED;
    if loop_on {
        env.flags |= ENV_LOOP;
    }
    if sus_on {
        env.flags |= ENV_SUSTAIN;
    }

    let mut j = 0usize;
    while j < 12 {
        let pt = le_u16(h, 504 + j * 2);
        if (pt >> 8) as u8 == 0xFF {
            break; // end of volume envelope
        }
        env.points[j] = ((pt & 0xFF) as i16, (pt >> 8) as i8 as i16);
        j += 1;
    }
    env.length = j as u8;

    env.loop_start = h[18].min(11);
    env.loop_end = h[19].min(11);
    env.sustain = h[21].min(11);

    // hack: if sus loop only, set as normal loop + set sustain point
    if !loop_on && sus_on {
        env.loop_start = h[20].min(11);
        env.loop_end = h[21].min(11);
        env.sustain = h[21].min(11);
        env.flags |= ENV_LOOP + ENV_SUSTAIN;
    }

    // increase loop end point tick by one to better match IT style env looping
    if env.flags & ENV_LOOP != 0 && (env.loop_end as usize) < 12 {
        env.points[env.loop_end as usize].0 += 1;
    }

    ins.vol_env = env;
}

/// fix_sample_edges wrapper working on the Sample's PCM buffer.
fn fix_sample_edges_for(s: &mut Sample) {
    if let Some(arc) = s.pcm.as_mut() {
        // Arc has no DerefMut; the buffer is uniquely owned here
        if let Some(pcm) = Arc::get_mut(arc) {
            let taps = fix_sample_edges(pcm, s.length, s.loop_start, s.loop_length, s.flags);
            s.left_edge_taps = taps;
        }
    }
}
