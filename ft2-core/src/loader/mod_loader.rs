//! ProTracker/NoiseTracker/StarTrekker (.MOD) loader.
//!
//! Port of ft2-clone's `loadMOD` (src/modloaders/ft2_load_mod.c): same header
//! layout, same format detection via the 4-byte ID, same pattern unpacking
//! (including the StarTrekker FLT8 interleaved layout), same sample header
//! fixes, and the same per-format effect sanitation. Sample data is 8-bit
//! delta encoded and decoded straight to PCM here (ft2-clone defers that to
//! its sanitation stage; the result is identical).

use super::delta::delta_decode_i8;
use super::reader::Reader;
use super::{LoadError, Result};
use crate::consts::*;
use crate::data::{fix_sample_edges, Instrument, Module, Pattern, PatternNote, SamplePcm};
use crate::tables::MOD_PERIODS;
use std::sync::Arc;

/// Read into `buf`, zero-filling the tail when the file is truncated
/// (C's `fread` leaves the rest of the buffer untouched; zero is the safe
/// deterministic choice and matches every real MOD).
fn read_zero_filled(r: &mut Reader<'_>, buf: &mut [u8]) -> Result<()> {
    let n = r.remaining().min(buf.len());
    if n > 0 {
        buf[..n].copy_from_slice(r.read_bytes(n)?);
    }
    Ok(())
}

/// Supported 31-sample .MOD types (ft2-clone's `modFormat`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ModFormat {
    Unknown,
    Mk,     // ProTracker or compatible
    Flt4,   // StarTrekker (4ch modules)
    Flt8,   // StarTrekker (8ch modules)
    Ft2,    // FT2 or compatible (multi-channel)
    Nt,     // NoiseTracker
    Hmnt,   // His Master's NoiseTracker (special one)
}

fn id_is(id: &[u8], at: usize, s: &[u8; 4]) -> bool {
    id[at..at + 4] == *s
}

fn digit(c: u8) -> bool {
    c.is_ascii_digit()
}

/// Format detection + channel count from the 4-byte MOD ID (C `getModType`).
fn get_mod_type(id: &[u8]) -> (ModFormat, u8) {
    let mut num_channels = 4u8;

    if id_is(id, 0, b"M.K.")
        || id_is(id, 0, b"M!K!")
        || id_is(id, 0, b"NSMS")
        || id_is(id, 0, b"LARD")
        || id_is(id, 0, b"PATT")
    {
        (ModFormat::Mk, num_channels)
    } else if digit(id[0]) && id[1] == b'C' && id[2] == b'H' && id[3] == b'N' {
        // xCHN
        num_channels = id[0].wrapping_sub(b'0');
        (ModFormat::Ft2, num_channels)
    } else if digit(id[0]) && digit(id[1]) && id[2] == b'C' && id[3] == b'H' {
        // xxCH
        num_channels = (id[0].wrapping_sub(b'0') * 10) + id[1].wrapping_sub(b'0');
        (ModFormat::Ft2, num_channels)
    } else if digit(id[0]) && digit(id[1]) && id[2] == b'C' && id[3] == b'N' {
        // xxCN (load as xxCH)
        num_channels = (id[0].wrapping_sub(b'0') * 10) + id[1].wrapping_sub(b'0');
        (ModFormat::Ft2, num_channels)
    } else if id_is(id, 0, b"CD61") || id_is(id, 0, b"CD81") {
        // Octalyser (Atari)
        num_channels = id[2].wrapping_sub(b'0');
        (ModFormat::Ft2, num_channels)
    } else if id[0] == b'F' && id[1] == b'A' && id[2] == b'0' && (b'4'..=b'8').contains(&id[3]) {
        // FA0x (Digital Tracker, Atari)
        num_channels = id[3].wrapping_sub(b'0');
        (ModFormat::Ft2, num_channels)
    } else if id_is(id, 0, b"OKTA") || id_is(id, 0, b"OCTA") {
        // Oktalyzer (as .MOD format)
        (ModFormat::Ft2, 8)
    } else if id_is(id, 0, b"FLT4") || id_is(id, 0, b"EXO4") {
        // StarTrekker 4ch
        (ModFormat::Flt4, num_channels)
    } else if id_is(id, 0, b"FLT8") || id_is(id, 0, b"EXO8") {
        // StarTrekker 8ch
        (ModFormat::Flt8, 8)
    } else if id_is(id, 0, b"N.T.") {
        (ModFormat::Nt, num_channels)
    } else if id_is(id, 0, b"M&K!") || id_is(id, 0, b"FEST") {
        (ModFormat::Hmnt, num_channels)
    } else {
        (ModFormat::Unknown, num_channels)
    }
}

/// Per-format effect sanitation (C `convertPatternEffect`).
fn convert_pattern_effect(p: &mut PatternNote, format: ModFormat) {
    match p.efx {
        0xC => {
            if p.efx_data > 64 {
                p.efx_data = 64;
            }
        }
        0x1 | 0x2 | 0xA => {
            if p.efx_data == 0 {
                p.efx = 0;
            }
        }
        0x5 => {
            if p.efx_data == 0 {
                p.efx = 0x3;
            }
        }
        0x6 => {
            if p.efx_data == 0 {
                p.efx = 0x4;
            }
        }
        0xE => {
            // check if certain E commands are empty
            if p.efx_data == 0x10 || p.efx_data == 0x20 || p.efx_data == 0xA0 || p.efx_data == 0xB0
            {
                p.efx = 0;
                p.efx_data = 0;
            }
        }
        _ => {}
    }

    if format == ModFormat::Nt || format == ModFormat::Hmnt {
        // any Dxx == D00 in NT/HMNT
        if p.efx == 0xD {
            p.efx_data = 0;
        }
        // effect F with param 0x00 does nothing in NT/HMNT
        if p.efx == 0xF && p.efx_data == 0 {
            p.efx = 0;
        }
    } else if format == ModFormat::Flt4 || format == ModFormat::Flt8 {
        // Startrekker: remove unsupported "assembly macros" command
        if p.efx == 0xE {
            p.efx = 0;
            p.efx_data = 0;
        }
        // Startrekker is always in vblank mode, and limits speed to 0x1F
        if p.efx == 0xF && p.efx_data > 0x1F {
            p.efx_data = 0x1F;
        }
    }
}

/// MOD pattern cell (4 bytes) -> note row entry.
fn parse_cell(bytes: &[u8], format: ModFormat) -> PatternNote {
    let mut p = PatternNote::default();
    let period = (((bytes[0] & 0x0F) as u16) << 8) | bytes[1] as u16;
    for note in 0..8 * 12 {
        if period >= MOD_PERIODS[note] {
            p.note = (note as u8) + 1;
            break;
        }
    }
    p.instr = (bytes[0] & 0xF0) | (bytes[2] >> 4);
    p.efx = bytes[2] & 0x0F;
    p.efx_data = bytes[3];
    convert_pattern_effect(&mut p, format);
    p
}

const MOD_HEADER_SIZE: usize = 1084;
const SMP_HDR_SIZE: usize = 30;
const SMP_HDR_OFFSET: usize = 20;
const NUMORDERS_OFFSET: usize = 950;
const ORDERS_OFFSET: usize = 952;
const ID_OFFSET: usize = 1080;

/// Load a .MOD file into a [`Module`].
pub fn load_mod(data: &[u8]) -> Result<Module> {
    if data.len() < MOD_HEADER_SIZE {
        return Err(LoadError::TooSmall);
    }
    let mut r = Reader::new(data);

    let name = r.read_bytes(20)?.to_vec();

    // sample headers are read twice in C (names up front, data later); parse
    // them once into a local array here
    let mut smp_len = [0u32; 31];
    let mut smp_finetune = [0u8; 31];
    let mut smp_volume = [0u8; 31];
    let mut smp_loop_start = [0u32; 31];
    let mut smp_loop_length = [0u32; 31];
    let mut smp_names: [[u8; 22]; 31] = [[0; 22]; 31];
    for i in 0..31 {
        let off = SMP_HDR_OFFSET + i * SMP_HDR_SIZE;
        r.set_pos(off);
        smp_names[i] = r.read_bytes(22)?.try_into().unwrap();
        smp_len[i] = u16::from_be_bytes([r.read_u8()?, r.read_u8()?]) as u32 * 2;
        smp_finetune[i] = r.read_u8()?;
        smp_volume[i] = r.read_u8()?;
        smp_loop_start[i] = u16::from_be_bytes([r.read_u8()?, r.read_u8()?]) as u32 * 2;
        smp_loop_length[i] = u16::from_be_bytes([r.read_u8()?, r.read_u8()?]) as u32 * 2;
    }

    r.set_pos(NUMORDERS_OFFSET);
    let mut num_orders = r.read_u8()?;
    let song_loop_start = r.read_u8()? as u16;
    r.set_pos(ORDERS_OFFSET);
    let orders: Vec<u8> = r.read_bytes(128)?.to_vec();
    r.set_pos(ID_OFFSET);
    let id: Vec<u8> = r.read_bytes(4)?.to_vec();

    let (mod_format, num_channels) = get_mod_type(&id);
    if mod_format == ModFormat::Unknown {
        return Err(LoadError::Corrupt);
    }

    // fix for a specific copy of beatwave.mod
    if mod_format == ModFormat::Mk && num_orders == 129 {
        num_orders = 127;
    }

    if num_channels == 0 || num_orders < 1 || num_orders > 128 {
        return Err(LoadError::Corrupt);
    }

    let too_many_channels = num_channels > MAX_CHANNELS as u8;
    let song_num_channels = if too_many_channels {
        MAX_CHANNELS
    } else {
        num_channels as usize
    };

    let mut module = Module::new_empty();
    // MOD uses Amiga period tables
    module.linear_periods = false;

    module.song.name.copy_from_slice(&name);
    module.song.num_channels = song_num_channels;
    module.song.song_length = num_orders as u16;
    module.song.song_loop_start = song_loop_start;
    module.song.bpm = 125;
    module.song.speed = 6;
    module.song.initial_speed = 6;
    module.song.curr_num_rows = 64;

    // order table (FLT8 packs two patterns per entry)
    let mut orders128 = orders;
    if mod_format == ModFormat::Flt8 {
        for o in orders128.iter_mut() {
            *o >>= 1;
        }
    }
    module.song.orders[..128].copy_from_slice(&orders128);

    let mut num_patterns = 0u16;
    for i in 0..128 {
        if (orders128[i] as u16) > num_patterns {
            num_patterns = orders128[i] as u16;
        }
    }
    num_patterns += 1;
    let num_patterns = num_patterns as usize;
    if num_patterns > MAX_PATTERNS {
        return Err(LoadError::TooManyPatterns);
    }

    // ---- patterns ----
    let mut patterns = Vec::new();
    if mod_format != ModFormat::Flt8 {
        // normal pattern loading
        let row_bytes = num_channels as usize * 4; // unclamped, as in C
        for _ in 0..num_patterns {
            let mut buf = vec![0u8; 64 * row_bytes];
            read_zero_filled(&mut r, &mut buf)?;
            let mut patt = Pattern::new(64, song_num_channels);
            let mut patt_ptr = 0usize;
            for row in 0..64 {
                for ch in 0..song_num_channels {
                    let p = parse_cell(&buf[patt_ptr..patt_ptr + 4], mod_format);
                    patt.notes[row * MAX_CHANNELS + ch] = p;
                    patt_ptr += 4;
                }
                if too_many_channels {
                    patt_ptr += (num_channels as usize - MAX_CHANNELS) * 4;
                }
            }
            patterns.push(Some(patt));
        }
    } else {
        // FLT8: two interleaved 4-channel blocks per pattern
        let mut patts: Vec<Pattern> = (0..num_patterns)
            .map(|_| Pattern::new(64, song_num_channels))
            .collect();
        for i in 0..num_patterns * 2 {
            let patt_num = i >> 1;
            let chn_offset = (i & 1) * 4;
            let mut buf = vec![0u8; 64 * 4 * 4];
            read_zero_filled(&mut r, &mut buf)?;
            let mut patt_ptr = 0usize;
            for row in 0..64 {
                for ch in 0..4 {
                    let p = parse_cell(&buf[patt_ptr..patt_ptr + 4], mod_format);
                    patts[patt_num].notes[row * MAX_CHANNELS + ch + chn_offset] = p;
                    patt_ptr += 4;
                }
            }
        }
        patterns.extend(patts.into_iter().map(Some));
    }

    // drop all-default patterns like the XM loader does
    for i in 0..num_patterns {
        if patterns[i].as_ref().is_some_and(|p| p.notes.iter().all(|n| *n == PatternNote::default()))
        {
            patterns[i] = None;
            module.pattern_num_rows[i] = 64;
        } else {
            module.pattern_num_rows[i] = 64;
        }
    }
    module.patterns.clear();
    module.patterns.resize(MAX_PATTERNS, None);
    for (i, p) in patterns.into_iter().enumerate() {
        if i < MAX_PATTERNS {
            module.patterns[i] = p;
        }
    }

    // ---- samples ----
    for i in 0..31 {
        if smp_len[i] == 0 {
            continue;
        }
        let ins_idx = i + 1;
        if ins_idx > MAX_INST {
            continue; // cannot happen (31 samples), kept for safety
        }

        let mut finetune = smp_finetune[i];
        if mod_format == ModFormat::Hmnt {
            // one more bit of precision, + inverted
            finetune = ((-(finetune as i32) & 0x1F) >> 1) as u8;
        }

        let length = smp_len[i];
        let mut loop_start = smp_loop_start[i];
        let mut loop_length = smp_loop_length[i];

        // fix for poorly converted STK (< v2.5) -> PT/NT modules
        if loop_length > 2 && loop_start + loop_length > length {
            if (loop_start >> 1) + loop_length <= length {
                loop_start >>= 1;
            }
        }
        // fix overflown loop
        if loop_start + loop_length > length {
            if loop_start >= length {
                loop_start = 0;
                loop_length = 0;
            } else {
                loop_length = length - loop_start;
            }
        }

        let mut flags = 0u8;
        if loop_start + loop_length > 2 {
            flags |= LOOP_FORWARD; // enable loop
        }

        let mut raw = vec![0u8; length as usize];
        read_zero_filled(&mut r, &mut raw)?;

        let values: Vec<i8> = raw.iter().map(|&b| b as i8).collect();
        let decoded = delta_decode_i8(&values);
        let mut pcm = SamplePcm::from_i8(&decoded);

        if flags & LOOP_FORWARD == 0 {
            // clear loop fields on non-looping samples
            loop_start = 0;
            loop_length = 0;
        }

        let left_edge_taps =
            fix_sample_edges(&mut pcm, length as i32, loop_start as i32, loop_length as i32, flags);

        let mut ins = Instrument::new_empty();
        if mod_format != ModFormat::Hmnt {
            // skip junk sample names on HMNT
            ins.name.copy_from_slice(&smp_names[i]);
        }
        let s = &mut ins.samples[0];
        s.name.copy_from_slice(&smp_names[i]);
        s.length = decoded.len() as i32;
        s.finetune = ((finetune & 0x0F) << 4) as i8; // FINETUNE_MOD2XM
        s.volume = smp_volume[i];
        s.loop_start = loop_start as i32;
        s.loop_length = loop_length as i32;
        s.flags = flags;
        s.left_edge_taps = left_edge_taps;
        s.pcm = Some(Arc::new(pcm));

        module.instruments[ins_idx] = Some(ins);
    }

    Ok(module)
}