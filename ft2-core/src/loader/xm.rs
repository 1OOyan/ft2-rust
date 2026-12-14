//! XM (Extended Module) loader.
//!
//! Replicates ft2-clone's `loadXM` parse order and validations:
//!  - v1.02/v1.03: instrument headers → patterns → instrument sample data
//!  - v1.04:       patterns → per-instrument (header + sample data)
//!
//! Sample data is delta-decoded and stereo downmixed to mono (see [`super::delta`]).

use super::delta::{delta_decode_i16, delta_decode_i8, delta_decode_stereo_i16, delta_decode_stereo_i8};
use super::reader::Reader;
use super::{LoadError, Result};
use crate::consts::*;
use crate::data::{fix_sample_edges, Envelope, Instrument, Module, Pattern, PatternNote, Sample, SamplePcm};
use std::sync::Arc;

const XM_ID: &[u8; 17] = b"Extended Module: ";
const INSTR_HEADER_SIZE: usize = 263;
const SMP_HEADER_SIZE: usize = 40;

/// Loader working state: the module being built + per-instrument bookkeeping
/// for sample-data skipping (instruments with >16 samples, and fake >128
/// instruments whose data must still be skipped to keep the stream aligned).
struct Ctx<'a> {
    r: Reader<'a>,
    module: Module,
    /// Indexed by instrument number (0..=255): bytes of sample *data* to skip
    /// during `load_instr_sample`.
    ///  - real instruments (0..127): data length of samples 16..numSamples
    ///  - fake instruments (128..255): total data length of all their samples
    data_skip: Vec<usize>,
}

/// Load an XM module from raw bytes.
pub fn load_xm(data: &[u8]) -> Result<Module> {
    if data.len() < 336 {
        return Err(LoadError::TooSmall);
    }

    let mut ctx = Ctx {
        r: Reader::new(data),
        module: Module::new_empty(),
        data_skip: vec![0; 256],
    };

    let h = read_xm_song_header(&mut ctx.r)?;
    validate_xm_song_header(&h)?;

    // skip extra header data: seek to 60 + header_size (absolute).
    let data_start = (60i64 + h.header_size as i64).max(0) as usize;
    if data.len() != 336 && data_start > data.len() {
        return Err(LoadError::Empty);
    }
    ctx.r.set_pos(data_start);

    xm_song_fields(&mut ctx, &h);
    xm_instruments_and_patterns(&mut ctx, h.version, h.num_patterns as usize, h.num_instr as usize)?;
    xm_sanitize_and_init(&mut ctx, h.num_instr as usize);

    Ok(ctx.module)
}

/// The 336-byte XM song header, read verbatim.
struct XmSongHeader {
    name: [u8; 20],
    version: u16,
    header_size: i32,
    num_orders: u16,
    song_loop_start: u16,
    num_channels: u16,
    num_patterns: u16,
    num_instr: u16,
    flags: u16,
    speed: u16,
    bpm: u16,
    orders: Vec<u8>,
}

fn read_xm_song_header(r: &mut Reader) -> Result<XmSongHeader> {
    let id = r.read_bytes(17)?;
    if id != XM_ID {
        return Err(LoadError::Corrupt);
    }
    let name = read_name::<20>(r, 20)?;
    let _x1a = r.read_u8()?; // 0x1A terminator
    let _prog_name = read_name::<20>(r, 20)?;
    let h = XmSongHeader {
        name,
        version: r.read_u16()?,
        header_size: r.read_i32()?,
        num_orders: r.read_u16()?,
        song_loop_start: r.read_u16()?,
        num_channels: r.read_u16()?,
        num_patterns: r.read_u16()?,
        num_instr: r.read_u16()?,
        flags: r.read_u16()?,
        speed: r.read_u16()?,
        bpm: r.read_u16()?,
        orders: r.read_bytes(256)?.to_vec(),
    };
    debug_assert_eq!(r.pos(), 336);
    Ok(h)
}

fn validate_xm_song_header(h: &XmSongHeader) -> Result<()> {
    if !(0x0102..=0x0104).contains(&h.version) {
        return Err(LoadError::UnsupportedVersion(h.version));
    }
    if h.num_orders > MAX_ORDERS as u16 {
        return Err(LoadError::TooManyOrders);
    }
    if h.num_patterns > MAX_PATTERNS as u16 {
        return Err(LoadError::TooManyPatterns);
    }
    if h.num_channels == 0 || h.num_instr > 256 {
        return Err(LoadError::Corrupt);
    }
    Ok(())
}

/// Song-level fields plus the order list: copy, strip the trailing 0xFF
/// padding, clamp to 255.
fn xm_song_fields(ctx: &mut Ctx, h: &XmSongHeader) {
    ctx.module.song.name = h.name;
    ctx.module.song.song_loop_start = h.song_loop_start;
    ctx.module.song.bpm = h.bpm;
    ctx.module.song.speed = h.speed;
    ctx.module.song.initial_speed = h.speed;
    ctx.module.song.global_volume = 64;
    ctx.module.linear_periods = h.flags & 1 != 0;
    ctx.module.song.num_channels = (h.num_channels as usize).min(MAX_CHANNELS);
    let song_length = xm_order_list(ctx, &h.orders, h.num_orders);
    ctx.module.song.song_length = song_length as u16;
}

fn xm_order_list(ctx: &mut Ctx, orders: &[u8], declared: u16) -> usize {
    let mut song_length = declared as usize;
    if song_length == 0 {
        return 1;
    }
    let n = song_length.min(256);
    ctx.module.song.orders[..n].copy_from_slice(&orders[..n]);
    // C trims the trailing 0xFF padding over song.orders, whose tail past the
    // declared count stays zero, so a short declared list is never trimmed
    let mut i = 255i32;
    while i >= 0 {
        if ctx.module.song.orders[i as usize] != 0xFF {
            break;
        }
        if song_length > i as usize {
            song_length = i as usize;
        }
        i -= 1;
    }
    song_length.min(255)
}

/// Patterns and instruments in the order each XM version demands. A truncated
/// file can run out of data partway through the instrument section (it declares
/// more instruments than the file actually holds): keep the instruments that
/// are present and stop at EOF instead of rejecting the whole module — ft2-clone
/// and libxmp load the valid prefix. Genuine (non-EOF) errors still propagate.
fn xm_instruments_and_patterns(ctx: &mut Ctx, version: u16, num_patterns: usize, num_instr: usize) -> Result<()> {
    if version < 0x0104 {
        for i in 0..num_instr {
            match load_instr_header(ctx, i) {
                Ok(()) => {}
                Err(LoadError::UnexpectedEof) => break,
                Err(e) => return Err(e),
            }
        }
        load_patterns(ctx, num_patterns, version, ctx.module.song.num_channels)?;
        for i in 0..num_instr {
            match load_instr_sample(ctx, i) {
                Ok(()) => {}
                Err(LoadError::UnexpectedEof) => break,
                Err(e) => return Err(e),
            }
        }
    } else {
        load_patterns(ctx, num_patterns, version, ctx.module.song.num_channels)?;
        for i in 0..num_instr {
            let res = load_instr_header(ctx, i).and_then(|()| load_instr_sample(ctx, i));
            match res {
                Ok(()) => {}
                Err(LoadError::UnexpectedEof) => break,
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

/// Clamp instruments to FT2 limits, seed the song position and run the same
/// sanitize pass ft2_module_loader.c applies after every load.
fn xm_sanitize_and_init(ctx: &mut Ctx, num_instr: usize) {
    for i in 0..num_instr.min(MAX_INST) {
        if let Some(ins) = ctx.module.instruments.get_mut(1 + i).and_then(|o| o.as_mut()) {
            if ins.samples.len() > MAX_SMP_PER_INST {
                ins.samples.truncate(MAX_SMP_PER_INST);
            }
        }
    }

    ctx.module.song.song_pos = 0;
    ctx.module.song.patt_num = ctx.module.song.orders[0] as i16;
    ctx.module.song.curr_num_rows = ctx.module.pattern_num_rows[(ctx.module.song.patt_num as usize) & 0xFF] as i16;
    ctx.module.song.tick = 1;

    crate::loader::sanitize::sanitize_module(&mut ctx.module);
}

fn read_name<const N: usize>(r: &mut Reader, src_len: usize) -> Result<[u8; N]> {
    let mut name = [0u8; N];
    let src = r.read_bytes(src_len)?;
    let len = src_len.min(N);
    name[..len].copy_from_slice(&src[..len]);
    Ok(name)
}

// --- little-endian field readers over a fixed header buffer ---
fn u16_at(buf: &[u8; INSTR_HEADER_SIZE], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}
fn i32_at(buf: &[u8; INSTR_HEADER_SIZE], off: usize) -> i32 {
    i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

/// Read one instrument header + its sample headers.
fn load_instr_header(ctx: &mut Ctx, ins_num: usize) -> Result<()> {
    let hdr = read_xm_instr_header(&mut ctx.r)?;

    let num_samples = u16_at(&hdr, 27) as i16;
    if !(0..=32).contains(&num_samples) {
        return Err(LoadError::Corrupt);
    }
    if num_samples == 0 {
        // no instrument allocated, no sample headers/data
        return Ok(());
    }

    let is_fake = ins_num >= MAX_INST;
    let num_samples_us = num_samples as usize;
    let kept = num_samples_us.min(MAX_SMP_PER_INST);

    if is_fake {
        // Consume sample headers + extra headers, recording data lengths so the
        // sample-data stage can skip them. Nothing is stored.
        let extra = num_samples_us.saturating_sub(MAX_SMP_PER_INST);
        ctx.data_skip[ins_num] = xm_skip_sample_headers(&mut ctx.r, kept + extra)?;
        return Ok(());
    }

    // real instrument
    let mut ins = xm_instrument_fields(&hdr);

    // read the sample headers we keep (first min(numSamples,16))
    for j in 0..kept {
        let sh = read_smp_header(&mut ctx.r)?;
        if let Some(s) = ins.samples.get_mut(j) {
            apply_smp_header(s, &sh);
        }
    }

    // instruments with >16 samples: read+skip extra headers, recording their
    // data lengths for the sample-data skip.
    ctx.data_skip[ins_num] = xm_skip_sample_headers(&mut ctx.r, num_samples_us.saturating_sub(MAX_SMP_PER_INST))?;

    ctx.module.instruments[1 + ins_num] = Some(ins);
    Ok(())
}

/// The declared-size peek, the zero-filled header read and the FT2-bugfix skip
/// of extra instrument-header data when instrSize > 263.
fn read_xm_instr_header(r: &mut Reader) -> Result<[u8; INSTR_HEADER_SIZE]> {
    // peek the declared size, then re-read it as part of the header
    let read_size_peek = r.read_u32()?;
    r.set_pos(r.pos() - 4);
    let mut read_size = read_size_peek as usize;
    if read_size == 0 || read_size > INSTR_HEADER_SIZE {
        read_size = INSTR_HEADER_SIZE;
    }

    // read the (possibly short) header into a zero-filled 263-byte buffer
    let mut hdr = [0u8; INSTR_HEADER_SIZE];
    let n = r.read_bytes(read_size)?;
    hdr[..n.len()].copy_from_slice(n);

    let instr_size = i32_at(&hdr, 0);
    // FT2 bugfix: skip extra instrument-header data if instrSize > 263.
    if instr_size > INSTR_HEADER_SIZE as i32 {
        r.skip((instr_size - INSTR_HEADER_SIZE as i32) as usize);
    }
    Ok(hdr)
}

/// Consume `count` sample headers, returning the summed sample-data lengths.
fn xm_skip_sample_headers(r: &mut Reader, count: usize) -> Result<usize> {
    let mut total = 0usize;
    for _ in 0..count {
        let len = r.read_u32()?; // length field
        r.skip(SMP_HEADER_SIZE - 4);
        total += len as usize;
    }
    Ok(total)
}

/// The instrument fields of an XM header buffer, copied verbatim.
fn xm_instrument_fields(hdr: &[u8; INSTR_HEADER_SIZE]) -> Instrument {
    let mut ins = Instrument::new_empty();
    ins.name = {
        let mut name = [0u8; 22];
        name.copy_from_slice(&hdr[4..26]);
        name
    };
    ins.note2sample_lut.copy_from_slice(&hdr[33..129]);
    ins.vol_env = Envelope {
        points: read_env_points_buf(hdr, 129),
        length: hdr[225],
        sustain: hdr[227],
        loop_start: hdr[228],
        loop_end: hdr[229],
        flags: hdr[233],
    };
    ins.pan_env = Envelope {
        points: read_env_points_buf(hdr, 177),
        length: hdr[226],
        sustain: hdr[230],
        loop_start: hdr[231],
        loop_end: hdr[232],
        flags: hdr[234],
    };
    ins.auto_vib.typ = hdr[235];
    ins.auto_vib.sweep = hdr[236];
    ins.auto_vib.depth = hdr[237];
    ins.auto_vib.rate = hdr[238];
    ins.fadeout = u16_at(hdr, 239);
    ins.midi_on = hdr[241] == 1;
    ins.midi_channel = hdr[242];
    ins.midi_program = u16_at(hdr, 243) as i16;
    ins.midi_bend = u16_at(hdr, 245) as i16;
    ins.mute = hdr[247] == 1; // correct logic, don't change this!
    ins
}

fn read_env_points_buf(hdr: &[u8; INSTR_HEADER_SIZE], off: usize) -> [(i16, i16); 12] {
    let mut pts = [(0i16, 0i16); 12];
    for (k, p) in pts.iter_mut().enumerate() {
        let x = u16_at(hdr, off + k * 4) as i16;
        let y = u16_at(hdr, off + k * 4 + 2) as i16;
        *p = (x, y);
    }
    pts
}

struct SmpHeader {
    length: u32,
    loop_start: u32,
    loop_length: u32,
    volume: u8,
    finetune: i8,
    flags: u8,
    panning: u8,
    relative_note: i8,
    name_length: u8,
    name: [u8; 22],
}

fn read_smp_header(r: &mut Reader) -> Result<SmpHeader> {
    Ok(SmpHeader {
        length: r.read_u32()?,
        loop_start: r.read_u32()?,
        loop_length: r.read_u32()?,
        volume: r.read_u8()?,
        finetune: r.read_i8()?,
        flags: r.read_u8()?,
        panning: r.read_u8()?,
        relative_note: r.read_i8()?,
        name_length: r.read_u8()?,
        name: read_name::<22>(r, 22)?,
    })
}

fn apply_smp_header(s: &mut Sample, sh: &SmpHeader) {
    s.length = sh.length as i32;
    s.loop_start = sh.loop_start as i32;
    s.loop_length = sh.loop_length as i32;
    s.volume = sh.volume;
    s.finetune = sh.finetune;
    s.flags = sh.flags;
    s.panning = sh.panning;
    s.relative_note = sh.relative_note;
    s.name = sh.name;

    // ModPlug 4-bit ADPCM detection: 8-bit mono with reserved byte 0xAD.
    if sh.name_length == 0xAD && (sh.flags & (SAMPLE_16BIT | SAMPLE_STEREO)) == 0 {
        s.flags |= SAMPLE_ADPCM;
    }
}

/// Load one instrument's sample data (called after its header).
fn load_instr_sample(ctx: &mut Ctx, ins_num: usize) -> Result<()> {
    let r = &mut ctx.r;

    // fake instrument (>=128): skip all its sample data, store nothing.
    if ins_num >= MAX_INST {
        r.skip(ctx.data_skip[ins_num]);
        return Ok(());
    }

    let ins = match ctx.module.instruments.get_mut(1 + ins_num).and_then(|o| o.as_mut()) {
        Some(ins) => ins,
        None => return Ok(()), // empty instrument
    };

    let num_samples = ins.samples.len().min(MAX_SMP_PER_INST);

    for s in ins.samples.iter_mut().take(num_samples) {
        let (length, flags) = (s.length, s.flags);

        if length <= 0 {
            s.length = 0;
            s.loop_start = 0;
            s.loop_length = 0;
            s.flags = 0;
            s.pcm = None;
            continue;
        }

        let length_in_file = length;
        let sample_16bit = flags & SAMPLE_16BIT != 0;
        let stereo_sample = flags & SAMPLE_STEREO != 0;
        let adpcm_sample = flags & SAMPLE_ADPCM != 0;

        // work in sample units (not bytes)
        let mut smp_len = length;
        let mut loop_start = s.loop_start;
        let mut loop_length = s.loop_length;
        if sample_16bit {
            smp_len >>= 1;
            loop_start >>= 1;
            loop_length >>= 1;
        }
        if smp_len > MAX_SAMPLE_LEN {
            smp_len = MAX_SAMPLE_LEN;
        }

        let (pcm_len, pcm) = if adpcm_sample {
            // ModPlug 4-bit ADPCM (8-bit mono): 16-byte delta LUT + nibbles.
            xm_adpcm_read(r, smp_len as usize)?
        } else {
            xm_raw_read(r, smp_len as usize, length_in_file, sample_16bit, stereo_sample)?
        };

        // Finalize the buffer for the mixer: pad the edges and precompute the
        // loop tap-fix window (ft2-clone's fixSample).
        xm_finalize_sample(s, pcm, pcm_len, loop_start, loop_length, flags);
    }

    // skip sample data for samples beyond the first 16 (>16-sample instruments)
    r.skip(ctx.data_skip[ins_num]);

    Ok(())
}

/// ModPlug 4-bit ADPCM (8-bit mono): 16-byte delta LUT + nibbles.
fn xm_adpcm_read(r: &mut Reader, smp_len: usize) -> Result<(usize, SamplePcm)> {
    let mut lut = [0i8; 16];
    let b = r.read_bytes(16)?;
    for (k, v) in lut.iter_mut().enumerate() {
        *v = b[k] as i8;
    }
    let data_length = (smp_len + 1) / 2;
    let mut out = Vec::with_capacity((data_length as usize) * 2);
    let mut curr: i8 = 0;
    for _ in 0..data_length {
        let nibbles = r.read_u8()?;
        curr = curr.wrapping_add(lut[(nibbles & 0x0F) as usize]);
        out.push(curr);
        curr = curr.wrapping_add(lut[(nibbles >> 4) as usize]);
        out.push(curr);
    }
    Ok((out.len(), SamplePcm::from_i8(&out)))
}

/// Plain PCM sample body: read, skip surplus, delta-decode, downmix stereo.
fn xm_raw_read(r: &mut Reader, smp_len: usize, length_in_file: i32, sample_16bit: bool, stereo_sample: bool) -> Result<(usize, SamplePcm)> {
    let bytes_to_read = if sample_16bit { (smp_len * 2) as usize } else { smp_len as usize };
    let raw = r.read_bytes(bytes_to_read)?.to_vec();

    // skip surplus the file declared but we didn't read
    if bytes_to_read < length_in_file as usize {
        r.skip(length_in_file as usize - bytes_to_read);
    }

    if sample_16bit {
        let values: Vec<i16> = raw.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        if stereo_sample {
            let m = delta_decode_stereo_i16(&values);
            Ok((m.len(), SamplePcm::from_i16(&m)))
        } else {
            let m = delta_decode_i16(&values);
            Ok((m.len(), SamplePcm::from_i16(&m)))
        }
    } else {
        let values: Vec<i8> = raw.iter().map(|&b| b as i8).collect();
        if stereo_sample {
            let m = delta_decode_stereo_i8(&values);
            Ok((m.len(), SamplePcm::from_i8(&m)))
        } else {
            let m = delta_decode_i8(&values);
            Ok((m.len(), SamplePcm::from_i8(&m)))
        }
    }
}

/// Finalize the buffer for the mixer: pad the edges and precompute the
/// loop tap-fix window (ft2-clone's fixSample); stereo is already
/// downmixed so the flag clears.
fn xm_finalize_sample(s: &mut Sample, pcm: SamplePcm, pcm_len: usize, loop_start: i32, loop_length: i32, flags: u8) {
    let mut pcm = pcm;
    let left_edge_taps = fix_sample_edges(&mut pcm, pcm_len as i32, loop_start, loop_length, flags);

    s.length = pcm_len as i32;
    s.loop_start = loop_start;
    s.loop_length = loop_length;
    s.left_edge_taps = left_edge_taps;
    s.pcm = Some(Arc::new(pcm));
    // stereo already downmixed; clear the flag
    s.flags &= !SAMPLE_STEREO;
}

fn load_patterns(ctx: &mut Ctx, num_patterns: usize, xm_version: u16, num_channels: usize) -> Result<()> {
    for i in 0..num_patterns {
        let header_size = ctx.r.read_i32()?;
        let _type = ctx.r.read_u8()?;

        let num_rows: usize;
        let data_size: usize;
        if xm_version == 0x0102 {
            let tmp_len = ctx.r.read_u8()?;
            data_size = ctx.r.read_u16()? as usize;
            num_rows = (tmp_len + 1) as usize; // +1 in v1.02
            if header_size > 8 {
                ctx.r.skip((header_size - 8) as usize);
            }
        } else {
            num_rows = ctx.r.read_u16()? as usize;
            data_size = ctx.r.read_u16()? as usize;
            if header_size > 9 {
                ctx.r.skip((header_size - 9) as usize);
            }
        }

        if data_size > 0 && ctx.r.remaining() < data_size {
            return Err(LoadError::Corrupt);
        }

        let mut rows = num_rows;
        if rows > MAX_PATT_LEN {
            rows = MAX_PATT_LEN;
        }
        ctx.module.pattern_num_rows[i] = rows as i16;

        if data_size > 0 {
            let src = ctx.r.read_bytes(data_size)?;
            let patt = unpack_pattern(src, rows, num_channels)?;
            ctx.module.patterns[i] = Some(patt);
        }

        // empty pattern → drop it, default 64 rows
        let is_empty = ctx.module.patterns[i].as_ref().map(pattern_empty).unwrap_or(true);
        if is_empty {
            ctx.module.patterns[i] = None;
            ctx.module.pattern_num_rows[i] = 64;
        }
    }

    Ok(())
}

fn pattern_empty(p: &Pattern) -> bool {
    p.notes.iter().all(|n| *n == PatternNote::default())
}

/// Unpack one pattern's packed row data into `rows × MAX_CHANNELS` cells.
fn unpack_pattern(src: &[u8], rows: usize, num_channels: usize) -> Result<Pattern> {
    let mut patt = Pattern::new(rows, num_channels);
    let channels_to_load = num_channels.min(MAX_CHANNELS);
    let unpacked_bytes = rows * 5 * num_channels;

    let mut src_pos = 0usize;
    let mut bytes_written = 0usize;

    for row in 0..rows {
        for j in 0..channels_to_load {
            if bytes_written >= unpacked_bytes || src_pos >= src.len() {
                return Ok(patt); // pack error / truncated: stop early
            }
            let (note, instr, vol, efx, efx_data) = unpack_cell(src, &mut src_pos);
            patt.notes[row * MAX_CHANNELS + j] = PatternNote { note, instr, vol, efx, efx_data };
            bytes_written += 5;
        }

        // skip channel data beyond the loaded set (files declaring >num_channels)
        if !unpack_skip_extra(src, &mut src_pos, bytes_written, unpacked_bytes, channels_to_load, num_channels) {
            return Ok(patt);
        }
        // cells [num_channels..MAX_CHANNELS] remain default (zero)
    }

    Ok(patt)
}

/// One packed XM cell: the 128-bit presence mask picks take_if vs take.
fn unpack_cell(src: &[u8], src_pos: &mut usize) -> (u8, u8, u8, u8, u8) {
    let byte = src[*src_pos];
    *src_pos += 1;
    if byte & 128 != 0 {
        (
            take_if(src, src_pos, byte & 1 != 0),
            take_if(src, src_pos, byte & 2 != 0),
            take_if(src, src_pos, byte & 4 != 0),
            take_if(src, src_pos, byte & 8 != 0),
            take_if(src, src_pos, byte & 16 != 0),
        )
    } else {
        (byte, take(src, src_pos), take(src, src_pos), take(src, src_pos), take(src, src_pos))
    }
}

/// Skip channel data beyond the loaded set; false when the stream ended
/// early (pack error / truncated file).
fn unpack_skip_extra(src: &[u8], src_pos: &mut usize, bytes_written: usize, unpacked_bytes: usize, channels_to_load: usize, num_channels: usize) -> bool {
    let mut j = channels_to_load;
    let mut bytes_written = bytes_written;
    while j < num_channels {
        if bytes_written >= unpacked_bytes || *src_pos >= src.len() {
            return false;
        }
        let byte = src[*src_pos];
        *src_pos += 1;
        if byte & 128 != 0 {
            for bit in [1u8, 2, 4, 8, 16] {
                if byte & bit != 0 {
                    *src_pos += 1;
                }
            }
        } else {
            *src_pos += 4;
        }
        bytes_written += 5;
        j += 1;
    }
    true
}

#[inline]
fn take(src: &[u8], pos: &mut usize) -> u8 {
    let v = src.get(*pos).copied().unwrap_or(0);
    *pos += 1;
    v
}

#[inline]
fn take_if(src: &[u8], pos: &mut usize, cond: bool) -> u8 {
    if cond {
        take(src, pos)
    } else {
        0
    }
}
