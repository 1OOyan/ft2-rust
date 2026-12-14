//! Scream Tracker 3 (.S3M) loader.
//!
//! Port of ft2-clone's `loadS3M` (src/modloaders/ft2_load_s3m.c): header
//! validation, order-table sanitation (254 separators, 255 truncation), the
//! ST3 packed-pattern format including its shared-effect-memory quirks and
//! effect-number conversions, and raw (uncompressed, packFlag rejected)
//! sample loading with mid-C-frequency -> relative-note/finetune conversion.
//!
//! Stereo handling deviates from ft2-clone on purpose (see the delta module's
//! note): real .s3m files store interleaved LRLR; ft2-clone treats stereo as
//! two contiguous blocks. This loader de-interleaves correctly and averages
//! the channels to mono, like the XM path does.

use super::reader::Reader;
use super::{set_sample_c4_hz, LoadError, Result};
use crate::consts::*;
use crate::data::{fix_sample_edges, Instrument, Module, Pattern, PatternNote, SamplePcm};
use std::sync::Arc;

const S3M_HEADER_SIZE: usize = 96;
const SMP_HDR_SIZE: usize = 80;

/// ffi==2 unsigned 8-bit -> signed, with correct interleaved stereo downmix.
fn conv8_bit_raw(buf: &[u8], stereo: bool) -> Vec<i8> {
    if stereo {
        let n = buf.len() / 2;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let l = (buf[2 * i] ^ 0x80) as i8;
            let r = (buf[2 * i + 1] ^ 0x80) as i8;
            out.push(((l as i32 + r as i32) >> 1) as i8);
        }
        out
    } else {
        buf.iter().map(|&b| (b ^ 0x80) as i8).collect()
    }
}

/// ffi==2 unsigned 16-bit -> signed, with correct interleaved stereo downmix.
fn conv16_bit_raw(buf: &[u8], stereo: bool) -> Vec<i16> {
    let vals: Vec<i16> = buf.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    if stereo {
        let n = vals.len() / 2;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let l = (vals[2 * i] as u16 ^ 0x8000) as i16;
            let r = (vals[2 * i + 1] as u16 ^ 0x8000) as i16;
            out.push(((l as i32 + r as i32) >> 1) as i16);
        }
        out
    } else {
        vals.into_iter().map(|v| (v as u16 ^ 0x8000) as i16).collect()
    }
}

/// Interleaved stereo 8/16-bit -> mono average (signed data, ffi==1).
fn downmix_stereo_i8(buf: &[u8]) -> Vec<i8> {
    let n = buf.len() / 2;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let l = buf[2 * i] as i8;
        let r = buf[2 * i + 1] as i8;
        out.push(((l as i32 + r as i32) >> 1) as i8);
    }
    out
}

fn downmix_stereo_i16(buf: &[u8]) -> Vec<i16> {
    let vals: Vec<i16> = buf.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    let n = vals.len() / 2;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let l = vals[2 * i] as i32;
        let r = vals[2 * i + 1] as i32;
        out.push(((l + r) >> 1) as i16);
    }
    out
}

/// Load a .S3M file into a [`Module`].
/// S3M order table: pad with 255, drop 254 separators, truncate at 255.
fn s3m_order_table(r: &mut Reader, num_orders: usize) -> Result<(Vec<u8>, usize)> {
    // pad by 255, read numOrders entries, drop 254 separators, truncate at 255
    let mut orders = vec![255u8; MAX_ORDERS];
    let raw_orders = r.read_bytes(num_orders)?;
    orders[..num_orders].copy_from_slice(raw_orders);

    let mut removed = 0usize;
    let mut offset = 0usize;
    for i in 0..num_orders {
        if orders[i] != 254 {
            orders[offset] = orders[i];
            offset += 1;
        } else {
            removed += 1;
        }
    }
    let mut song_length = num_orders;
    if removed <= song_length {
        song_length -= removed;
    } else {
        song_length = 1;
    }
    for (i, &o) in orders.iter().enumerate().take(song_length).skip(1) {
        if o == 255 {
            song_length = i;
            break;
        }
    }
    // clear unused song table entries
    for o in orders.iter_mut().take(MAX_ORDERS - 1).skip(song_length) {
        *o = 0;
    }

    Ok((orders, song_length))
}

/// S3M packed pattern loop: per-pattern Reader, per-channel ST3 effect memory.
fn s3m_patterns(data: &[u8], pattern_offsets: &[u32], num_patterns: usize) -> Result<(Vec<Option<Pattern>>, [i16; MAX_PATTERNS], usize)> {
    let mut pats: Vec<Option<Pattern>> = vec![None; MAX_PATTERNS];
    let mut patt_rows = [0i16; MAX_PATTERNS];
    let mut highest_channel = 0usize;
    for (i, &poff) in pattern_offsets.iter().enumerate().take(num_patterns) {
        if poff == 0 {
            continue; // empty pattern
        }
        let off = poff as usize;
        if off >= data.len() {
            continue;
        }
        let Some((packed_len, buf)) = s3m_pattern_buf(data, off) else {
            continue;
        };

        // per-channel ST3 effect memory
        let mut mem = S3mMem::default();

        let mut patt = Pattern::new(64, MAX_CHANNELS);
        let mut index = 0usize;
        let mut chn;
        let mut row = 0usize;
        while index < packed_len {
            let bits = buf[index];
            index += 1;

            if bits == 0 {
                row += 1;
                if row >= 64 {
                    break;
                }
                continue;
            }

            chn = (bits & 31) as usize;
            if chn > highest_channel {
                highest_channel = chn;
            }
            let mut tn = PatternNote::default();

            index = s3m_cell_fields(&buf, index, bits, &mut tn);
            index = s3m_efx_block(&mut tn, chn, index, &buf, bits, &mut mem);
            if tn.instr != 0 && tn.efx != 3 {
                mem.alast_gxx_instr[chn] = tn.instr;
            }

            patt.notes[row * MAX_CHANNELS + chn] = tn;
        }

        let idx = i;
        if idx < MAX_PATTERNS {
            pats[idx] = Some(patt);
            patt_rows[idx] = 64;
        }
    }

    Ok((pats, patt_rows, highest_channel))
}

/// Per-channel ST3 effect memory (C load_s3m's alastnfo/alastefx/alastvibnfo/
/// alast_gxx_instr arrays).
#[derive(Default)]
struct S3mMem {
    alastnfo: [u8; MAX_CHANNELS],
    alastefx: [u8; MAX_CHANNELS],
    alastvibnfo: [u8; MAX_CHANNELS],
    alast_gxx_instr: [u8; MAX_CHANNELS],
}

/// Read one pattern's packed length + buffer from its offset.
fn s3m_pattern_buf(data: &[u8], off: usize) -> Option<(usize, Vec<u8>)> {
    if off >= data.len() {
        return None;
    }
    let mut pr = Reader::new(&data[off..]);
    let packed_len = pr.read_u16().ok()? as usize;
    if packed_len == 0 || packed_len > 12288 {
        return None;
    }
    let mut b = pr.read_bytes(packed_len).ok()?.to_vec();
    b.resize(12288, 0);
    Some((packed_len, b))
}

/// Decode one packed cell's note and volume columns (C load_s3m cell decode).
fn s3m_cell_fields(buf: &[u8], index: usize, bits: u8, tn: &mut PatternNote) -> usize {
    let mut index = index;
    // note and sample
    if bits & 32 != 0 {
        let note_byte = buf[index];
        index += 1;
        let instr_byte = buf[index];
        index += 1;
        tn.instr = instr_byte;
        if tn.instr > MAX_INST as u8 {
            tn.instr = 0;
        }
        if note_byte == 254 {
            tn.note = NOTE_OFF;
        } else if note_byte == 255 {
            tn.note = 0;
        } else {
            let n = 1 + (note_byte & 0x0F) + (note_byte >> 4) * 12;
            tn.note = if n > 96 { 0 } else { n };
        }
    }
    // volume column
    if bits & 64 != 0 {
        let vol = buf[index];
        index += 1;
        tn.vol = if vol <= 64 { vol + 0x10 } else { 0 };
    }

    index
}

/// The effect byte, its data and the ST3 shared-memory rules (C load_s3m).
fn s3m_efx_block(tn: &mut PatternNote, chn: usize, index: usize, buf: &[u8], bits: u8, mem: &mut S3mMem) -> usize {
    let mut index = index;
    // effect
    if bits & 128 != 0 {
        tn.efx = buf[index];
        index += 1;
        tn.efx_data = buf[index];
        index += 1;

        if tn.efx_data > 0 {
            mem.alastnfo[chn] = tn.efx_data;
            if tn.efx == 8 || tn.efx == 21 {
                mem.alastvibnfo[chn] = tn.efx_data; // H/U
            }
        }

        // in ST3, a lot of effects directly share the same memory!
        if tn.efx_data == 0 && tn.efx != 7 {
            // G
            let efx = tn.efx;
            if efx == 8 || efx == 21 {
                tn.efx_data = mem.alastvibnfo[chn];
            } else if (4..=12).contains(&efx) || (17..=19).contains(&efx) {
                tn.efx_data = mem.alastnfo[chn];
            }
            // same effect as last one -> clear data unless J/S or fine slides
            if efx == mem.alastefx[chn] && tn.efx != 10 && tn.efx != 19 {
                let nfo = tn.efx_data;
                let fine_pitch = (efx == 5 || efx == 6) && (nfo & 0xF0) == 0xF0;
                let extra_fine_pitch = (efx == 5 || efx == 6) && (nfo & 0xF0) == 0xE0;
                let fine_vol = (efx == 4 || efx == 11) && ((nfo > 0xF0) || ((nfo & 0xF) == 0xF && (nfo & 0xF0) > 0));
                if !fine_pitch && !extra_fine_pitch && !fine_vol {
                    tn.efx_data = 0;
                }
            }
        }

        if tn.efx > 0 {
            mem.alastefx[chn] = tn.efx;
        }

        convert_st3_effect(tn, mem.alast_gxx_instr[chn]);
    }

    index
}

/// S3M sample loop: headers become instruments 1..num_samples (C load_s3m).
fn s3m_samples(data: &[u8], sample_offsets: &[u32], num_samples: usize, ffi: u16, module: &mut Module) -> Result<()> {
    // ---- samples ----
    for (i, &soff) in sample_offsets.iter().enumerate().take(num_samples) {
        if soff == 0 {
            continue;
        }
        let off = soff as usize;
        if off + SMP_HDR_SIZE > data.len() {
            continue;
        }
        let mut sr = Reader::new(&data[off..off + SMP_HDR_SIZE]);
        let Some(info) = s3m_read_smp_info(&mut sr)? else {
            continue;
        };
        if info.offset_in_file >= data.len() as u32 {
            continue;
        }
        if (info.flags & (255 - 1 - 2 - 4)) != 0 || info.pack_flag != 0 {
            return Err(LoadError::Corrupt);
        }
        if info.offset_in_file == 0 || info.length <= 0 {
            continue;
        }
        let ins_idx = i + 1;
        if ins_idx > MAX_INST {
            continue;
        }

        let mut mid_c_freq = info.mid_c_freq;
        if mid_c_freq > 65535 {
            mid_c_freq = 65535; // ST3 (and OpenMPT) does this
        }
        // fix "miracle man.s3m" and other broken S3Ms
        let off_us = info.offset_in_file as usize;
        let mut length = info.length;
        if off_us + length as usize > data.len() {
            length = (data.len() - off_us) as i32;
        }
        if info.stereo() {
            length <<= 1;
        }

        let raw_len = length as usize;
        let raw = if off_us + raw_len > data.len() {
            &data[off_us..]
        } else {
            &data[off_us..off_us + raw_len]
        };

        let pcm = s3m_smp_pcm(raw, info.stereo(), info.sample_16bit(), ffi);
        let (loop_start_v, mut loop_length) = s3m_smp_loop(length, info.loop_start, info.loop_end);

        let mut smp_flags = 0u8;
        if info.has_loop() && loop_length > 0 {
            smp_flags |= LOOP_FORWARD;
        }
        if info.sample_16bit() {
            smp_flags |= SAMPLE_16BIT;
        }

        let mut ins = Instrument::new_empty();
        ins.name.copy_from_slice(&info.name);
        let s = &mut ins.samples[0];
        s.name.copy_from_slice(&info.name);
        s.length = (pcm.logical_len()) as i32;
        s.volume = info.volume;
        s.loop_start = loop_start_v;
        s.loop_length = loop_length;
        s.flags = smp_flags;
        set_sample_c4_hz(s, mid_c_freq);

        let mut pcm = pcm;
        let left_edge_taps = fix_sample_edges(&mut pcm, s.length, loop_start_v, loop_length, smp_flags);
        s.left_edge_taps = left_edge_taps;
        s.pcm = Some(Arc::new(pcm));

        module.instruments[ins_idx] = Some(ins);
    }

    Ok(())
}

/// The S3M sample header fields the loader needs.
struct S3mSmpInfo {
    name: [u8; 22],
    offset_in_file: u32,
    length: i32,
    loop_start: i32,
    loop_end: i32,
    volume: u8,
    pack_flag: u8,
    flags: u8,
    mid_c_freq: i32,
}

impl S3mSmpInfo {
    fn has_loop(&self) -> bool {
        self.flags & 1 != 0
    }
    fn stereo(&self) -> bool {
        self.flags & 2 != 0
    }
    fn sample_16bit(&self) -> bool {
        self.flags & 4 != 0
    }
}

/// Read one S3M sample header; None for AdLib (type 2) and non-sample (not 1)
/// types, which C skips with a warning only.
fn s3m_read_smp_info(sr: &mut Reader) -> Result<Option<S3mSmpInfo>> {
    let smp_type = sr.read_u8()?; // 1 = sample, 2 = AdLib
    if smp_type == 2 || smp_type != 1 {
        return Ok(None);
    }

    sr.skip(12); // junk1
    let offset_h = sr.read_u8()? as u32;
    let offset_l = sr.read_u16()? as u32;
    let length = sr.read_i32()?;
    let loop_start = sr.read_i32()?;
    let loop_end = sr.read_i32()?;
    let volume = sr.read_u8()?;
    sr.skip(1); // junk2
    let pack_flag = sr.read_u8()?;
    let flags = sr.read_u8()?;
    let mid_c_freq = sr.read_i32()?;
    sr.skip(4); // junk3
    sr.skip(2); // junk4
    sr.skip(6); // junk5
    let name: [u8; 22] = {
        let n = sr.read_bytes(28)?;
        let mut a = [0u8; 22];
        a.copy_from_slice(&n[..22]);
        a
    };

    let offset_in_file = ((offset_h << 16) | offset_l) << 4;
    Ok(Some(S3mSmpInfo {
        name,
        offset_in_file,
        length,
        loop_start,
        loop_end,
        volume,
        pack_flag,
        flags,
        mid_c_freq,
    }))
}

/// Raw S3M bytes -> SamplePcm (8/16-bit, mono/stereo, FFI downmix).
fn s3m_smp_pcm(raw: &[u8], stereo: bool, sample_16bit: bool, ffi: u16) -> SamplePcm {
    if sample_16bit {
        if ffi == 2 {
            SamplePcm::from_i16(&conv16_bit_raw(raw, stereo))
        } else if stereo {
            SamplePcm::from_i16(&downmix_stereo_i16(raw))
        } else {
            let vals: Vec<i16> = raw.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
            SamplePcm::from_i16(&vals)
        }
    } else if ffi == 2 {
        SamplePcm::from_i8(&conv8_bit_raw(raw, stereo))
    } else if stereo {
        SamplePcm::from_i8(&downmix_stereo_i8(raw))
    } else {
        SamplePcm::from_i8(&raw.iter().map(|&b| b as i8).collect::<Vec<i8>>())
    }
}

/// C's loop fixup: an unusable loop is dropped.
fn s3m_smp_loop(length: i32, loop_start: i32, loop_end: i32) -> (i32, i32) {
    let mut loop_length = loop_end - loop_start;
    let mut loop_start_v = loop_start;
    if loop_length <= 1 || loop_start_v + loop_length > length || loop_length == 0 {
        loop_start_v = 0;
        loop_length = 0;
    }
    (loop_start_v, loop_length)
}

/// S3M header fields after the fixed-size walk and validation.
struct S3mHeader {
    name: Vec<u8>,
    num_orders: i32,
    num_samples: i32,
    num_patterns: i32,
    ffi: u16,
    speed: u8,
    bpm: u8,
}

/// S3M header walk + C's validity gates (smp type 16, ffi 1..2, counts).
fn s3m_header(r: &mut Reader) -> Result<S3mHeader> {
    let name = r.read_bytes(28)?.to_vec();
    r.skip(1); // _magic_pinit
    let smp_type = r.read_u8()?;
    r.skip(2); // _reserved1
    let num_orders = r.read_i16()? as i32;
    let num_samples = r.read_i16()? as i32;
    let num_patterns = r.read_i16()? as i32;
    r.skip(2); // flags
    r.skip(2); // junk3
    let ffi = r.read_u16()?;
    let id: Vec<u8> = r.read_bytes(4)?.to_vec();
    let _global_vol = r.read_u8()?;
    let speed = r.read_u8()?;
    let bpm = r.read_u8()?;
    r.set_pos(S3M_HEADER_SIZE); // skip mastermul/ultraclick/pan/reserved/chnSettings

    if smp_type != 16 {
        return Err(LoadError::Corrupt);
    }
    if !(1..=2).contains(&ffi) {
        return Err(LoadError::Corrupt);
    }
    if num_samples > MAX_INST as i32 {
        return Err(LoadError::Corrupt);
    }
    if num_orders > MAX_ORDERS as i32 {
        return Err(LoadError::TooManyOrders);
    }
    if num_patterns > MAX_PATTERNS as i32 {
        return Err(LoadError::TooManyPatterns);
    }
    let _ = &id;
    Ok(S3mHeader {
        name,
        num_orders,
        num_samples,
        num_patterns,
        ffi,
        speed,
        bpm,
    })
}

pub fn load_s3m(data: &[u8]) -> Result<Module> {
    if data.len() < S3M_HEADER_SIZE {
        return Err(LoadError::TooSmall);
    }
    let mut r = Reader::new(data);

    let h = s3m_header(&mut r)?;

    // ---- order table ----
    let (orders, song_length) = s3m_order_table(&mut r, h.num_orders as usize)?;
    let mut module = Module::new_empty();
    // S3M uses Amiga periods
    module.linear_periods = false;
    module.song.name[..20].copy_from_slice(&h.name[..20]);
    module.song.song_length = song_length as u16;
    module.song.bpm = h.bpm as u16;
    module.song.speed = h.speed as u16;
    module.song.initial_speed = h.speed as u16;
    module.song.orders.copy_from_slice(&orders);
    // ---- offset tables ----
    let mut sample_offsets = vec![0u32; h.num_samples.max(0) as usize];
    for so in sample_offsets.iter_mut().take(h.num_samples as usize) {
        let u16v = r.read_u16()?;
        *so = (u16v as u32) << 4;
    }
    let mut pattern_offsets = vec![0u32; h.num_patterns.max(0) as usize];
    for po in pattern_offsets.iter_mut().take(h.num_patterns as usize) {
        let u16v = r.read_u16()?;
        *po = (u16v as u32) << 4;
    }

    // ---- patterns ----
    let (pats, patt_rows, highest_channel) = s3m_patterns(data, &pattern_offsets, h.num_patterns as usize)?;
    for (idx, p) in pats.into_iter().enumerate().take(MAX_PATTERNS) {
        module.patterns[idx] = p;
    }
    module.pattern_num_rows = patt_rows;
    module.song.num_channels = (highest_channel + 1).min(MAX_CHANNELS);

    // ---- samples ----
    s3m_samples(data, &sample_offsets, h.num_samples as usize, h.ffi, &mut module)?;
    // C ft2_module_loader.c load tail: sanitize every instrument/sample
    crate::loader::sanitize::sanitize_module(&mut module);
    Ok(module)
}

/// ST3 effect-number conversion + shared-memory rules (C `switch (efx)`).
fn convert_st3_effect(tn: &mut PatternNote, last_gxx: u8) {
    match tn.efx {
        1 => {
            // A -> F (speed); A00 does nothing, cap at 0x1F
            tn.efx = 0xF;
            if tn.efx_data == 0 {
                tn.efx = 0;
                tn.efx_data = 0;
            } else if tn.efx_data > 0x1F {
                tn.efx_data = 0x1F;
            }
        }
        2 => tn.efx = 0xB, // B -> position jump
        3 => tn.efx = 0xD, // C -> pattern break
        4 => {
            // D -> vol slide / fine slide up/down
            if tn.efx_data > 0xF0 {
                tn.efx = 0xE;
                tn.efx_data = 0xB0 | (tn.efx_data & 0xF);
            } else if (tn.efx_data & 0x0F) == 0x0F && (tn.efx_data & 0xF0) > 0 {
                tn.efx = 0xE;
                tn.efx_data = 0xA0 | (tn.efx_data >> 4);
            } else {
                tn.efx = 0xA;
                if tn.efx_data & 0x0F != 0 {
                    // on D/K, last nybble has first priority in ST3
                    tn.efx_data &= 0x0F;
                }
            }
        }
        5 | 6 => {
            // E/F -> fine or normal pitch slides
            if (tn.efx_data & 0xF0) >= 0xE0 {
                let tmp = if (tn.efx_data & 0xF0) == 0xE0 { 0x21 } else { 0xE };
                tn.efx_data &= 0x0F;
                if tn.efx == 5 {
                    tn.efx_data |= 0x20;
                } else {
                    tn.efx_data |= 0x10;
                }
                tn.efx = tmp;
                if tn.efx == 0x21 && tn.efx_data == 0 {
                    tn.efx = 0;
                }
            } else {
                // convert to normal 1xx/2xx slide
                tn.efx = 7 - tn.efx;
            }
        }
        7 => {
            // G -> porta ctrl
            tn.efx = 3;
            // fix illegal slides (to new instruments)
            if tn.instr != 0 && tn.instr != last_gxx {
                tn.instr = last_gxx;
            }
        }
        11 => {
            // K -> vol slide / fine slide with vibrato fallback
            if tn.efx_data > 0xF0 {
                tn.efx = 0xE;
                tn.efx_data = 0xB0 | (tn.efx_data & 0xF);
                if tn.vol == 0 {
                    tn.vol = 0xB0;
                }
            } else if (tn.efx_data & 0x0F) == 0x0F && (tn.efx_data & 0xF0) > 0 {
                tn.efx = 0xE;
                tn.efx_data = 0xA0 | (tn.efx_data >> 4);
                if tn.vol == 0 {
                    tn.vol = 0xB0;
                }
            } else {
                tn.efx = 6;
                if tn.efx_data & 0x0F != 0 {
                    tn.efx_data &= 0x0F;
                }
            }
        }
        8 => tn.efx = 0x04,  // H -> vibrato
        9 => tn.efx = 0x1D,  // I -> ?
        10 => tn.efx = 0x00, // J -> none
        12 => tn.efx = 0x05, // L -> ?
        15 => tn.efx = 0x09, // O -> sample offset
        17 => tn.efx = 0x1B, // Q -> ?
        18 => tn.efx = 0x07, // R -> multi-retrig
        19 => {
            // S -> extended effect letter
            tn.efx = 0xE;
            let tmp = tn.efx_data >> 4;
            tn.efx_data &= 0x0F;
            match tmp {
                0x1 => tn.efx_data |= 0x30,
                0x2 => tn.efx_data |= 0x50,
                0x3 => tn.efx_data |= 0x40,
                0x4 => tn.efx_data |= 0x70,
                0x8 => {
                    tn.efx = 8;
                    tn.efx_data = ((tn.efx_data & 0x0F) << 4) | (tn.efx_data & 0x0F);
                }
                0xB => tn.efx_data |= 0x60,
                0xC => {
                    // note cut
                    tn.efx_data |= 0xC0;
                    if tn.efx_data == 0xC0 {
                        // EC0 does nothing in ST3 but cuts voice in FT2
                        tn.efx = 0;
                        tn.efx_data = 0;
                    }
                }
                0xD => {
                    // note delay
                    tn.efx_data |= 0xD0;
                    if tn.note == 0 || tn.note == NOTE_OFF {
                        // EDx without a note does nothing in ST3
                        tn.efx = 0;
                        tn.efx_data = 0;
                    } else if tn.efx_data == 0xD0 {
                        // ED0 prevents note/smp/vol from updating in ST3
                        tn.note = 0;
                        tn.instr = 0;
                        tn.vol = 0;
                        tn.efx = 0;
                        tn.efx_data = 0;
                    }
                }
                0xE => tn.efx_data |= 0xE0,
                0xF => tn.efx_data |= 0xF0,
                _ => {
                    tn.efx = 0;
                    tn.efx_data = 0;
                }
            }
        }
        20 => {
            // T -> speed
            tn.efx = 0xF;
            if tn.efx_data < 0x21 {
                // Txx < 33 does nothing in ST3
                tn.efx = 0;
                tn.efx_data = 0;
            }
        }
        22 => {
            // V -> global volume
            if tn.efx_data > 0x40 {
                tn.efx = 0;
                tn.efx_data = 0;
            } else {
                tn.efx = 0x10;
            }
        }
        24 => {
            // X -> 7-bit panning + surround
            if tn.efx_data > 0x80 {
                tn.efx = 0;
                tn.efx_data = 0;
            } else {
                tn.efx = 8;
                let pan = tn.efx_data as i32 * 2;
                tn.efx_data = pan.min(255) as u8;
            }
        }
        _ => {
            tn.efx = 0;
            tn.efx_data = 0;
        }
    }
}
