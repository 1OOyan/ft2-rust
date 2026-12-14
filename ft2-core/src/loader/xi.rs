//! C loadInstrThread's .xi branch (ft2_inst_ed.c:3108): the Extended
//! Instrument file - 298-byte header (278 for the unverifiable v1.01),
//! 40-byte sample headers and delta-encoded sample data with C's stereo
//! mixing and sanitize tail.

use crate::data::{Instrument, Sample, SamplePcm};
use crate::loader::sanitize::{sanitize_instrument, sanitize_sample};

const MAX_SMP_PER_INST: usize = 16;
const MAX_SAMPLE_LEN: i32 = 0x3FFFFFFF;

pub struct XiOut {
    pub ins: Instrument,
    /// numSamples as stored in the file (may exceed 16; C discards the rest)
    pub num_samples_file: usize,
    pub stereo_warning: bool,
}

/// C fixString (ft2_replayer.c:54): trailing spaces and 0x1A become NUL
pub fn fix_string(name: &mut [u8; 22], last_chr_pos: usize) {
    for i in (0..=last_chr_pos).rev() {
        if name[i] == b' ' || name[i] == 0x1A {
            name[i] = 0;
        } else if name[i] != 0 {
            break;
        }
    }
}

fn r16(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}
fn r32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// C delta2Samp (ft2_replayer.c:2515) over a raw byte slice: stereo buffers
/// hold a left delta block followed by a right one and mix to (L+R)>>1
fn delta_decode(data: &[u8], length: usize, sample16: bool, stereo: bool) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::with_capacity(length);
    if stereo {
        let half = length / 2;
        let mut prev_l: i32 = 0;
        let mut prev_r: i32 = 0;
        for i in 0..half {
            let lo = if sample16 { i * 2 } else { i };
            let ro = if sample16 { half * 2 + i * 2 } else { half + i };
            let l = if sample16 { r16(data, lo) as i32 } else { data[lo] as i8 as i32 };
            let r = if sample16 { r16(data, ro) as i32 } else { data[ro] as i8 as i32 };
            prev_l += l;
            prev_r += r;
            out.push((prev_l + prev_r) >> 1);
        }
    } else if sample16 {
        let mut prev: i32 = 0;
        for i in 0..length {
            prev += r16(data, i * 2) as i32;
            out.push(prev);
        }
    } else {
        let mut prev: i32 = 0;
        for &byte in data.iter().take(length) {
            prev += byte as i8 as i32;
            out.push(prev);
        }
    }
    out
}

pub fn load_xi(bytes: &[u8]) -> Result<XiOut, &'static str> {
    if bytes.len() < 21 || &bytes[0..21] != b"Extended Instrument: " {
        return Err("Not an instrument file!");
    }
    if bytes.len() < 298 {
        return Err("General I/O error during loading! Is the file in use?");
    }
    let version = r16(bytes, 64) as u16;
    if version != 0x0101 && version != 0x0102 {
        return Err("Incompatible format version!");
    }
    // v1.01 files carry a 278-byte header: numSamples lives where v1.02 keeps
    // midiProgram and the sample headers start right after it
    let (num_samples_file, smp_off) = if version == 0x0101 {
        (r16(bytes, 276) as usize, 278usize)
    } else {
        (r16(bytes, 296) as usize, 298usize)
    };

    let mut name = [0u8; 22];
    name.copy_from_slice(&bytes[21..43]);
    fix_string(&mut name, 21);

    let mut ins = Instrument::new_empty();
    if num_samples_file > 0 {
        ins.name = name;
        xi_instrument_fields(bytes, version, &mut ins);

        // sample headers
        let mut pos = smp_off;
        let mut stereo_warning = false;
        let mut samples: Vec<Sample> = Vec::new();
        let headers = num_samples_file.min(MAX_SMP_PER_INST);
        for _i in 0..headers {
            let (s, next, warn) = xi_load_sample(bytes, pos)?;
            pos = next;
            stereo_warning = stereo_warning || warn;
            samples.push(s);
        }
        ins.samples = samples;

        // C loadDone tail: clamp, sanitize, fix edges
        xi_sanitize_tail(&mut ins, num_samples_file);
        return Ok(XiOut {
            ins,
            num_samples_file,
            stereo_warning,
        });
    }
    Ok(XiOut {
        ins,
        num_samples_file: 0,
        stereo_warning: false,
    })
}

/// LUT, envelopes, auto-vib, fadeout and MIDI fields (v1.01 zeroes the
/// midi-program/bend/mute slots per C).
fn xi_instrument_fields(bytes: &[u8], version: u16, ins: &mut Instrument) {
    ins.note2sample_lut.copy_from_slice(&bytes[66..162]);
    for (env, base) in [(&mut ins.vol_env, 162usize), (&mut ins.pan_env, 210)] {
        for (i, pt) in env.points.iter_mut().take(12).enumerate() {
            *pt = (r16(bytes, base + i * 4), r16(bytes, base + i * 4 + 2));
        }
    }
    ins.vol_env.length = bytes[258];
    ins.pan_env.length = bytes[259];
    ins.vol_env.sustain = bytes[260];
    ins.vol_env.loop_start = bytes[261];
    ins.vol_env.loop_end = bytes[262];
    ins.pan_env.sustain = bytes[263];
    ins.pan_env.loop_start = bytes[264];
    ins.pan_env.loop_end = bytes[265];
    ins.vol_env.flags = bytes[266];
    ins.pan_env.flags = bytes[267];
    ins.auto_vib.typ = bytes[268];
    ins.auto_vib.sweep = bytes[269];
    ins.auto_vib.depth = bytes[270];
    ins.auto_vib.rate = bytes[271];
    ins.fadeout = r16(bytes, 272) as u16;
    ins.midi_on = bytes[274] == 1;
    ins.midi_channel = bytes[275];
    ins.midi_program = r16(bytes, 276);
    ins.midi_bend = r16(bytes, 278);
    // C: mute = (xi_h.mute == 1), "correct logic! Don't mess with this"
    ins.mute = bytes[280] == 1;
    if version == 0x0101 {
        ins.midi_program = 0;
        ins.midi_bend = 0;
        ins.mute = false;
    }
}

/// One XI sample: header, delta-decoded body, stereo-mono fixup. Returns the
/// sample, the next file offset and whether stereo was mixed down.
fn xi_load_sample(bytes: &[u8], pos: usize) -> Result<(Sample, usize, bool), &'static str> {
    let mut pos = pos;
    if pos + 40 > bytes.len() {
        return Err("General I/O error during loading! Is the file in use?");
    }
    let (mut s, length) = xi_sample_header(bytes, pos);
    pos += 40;

    if length <= 0 {
        s.length = 0;
        s.loop_start = 0;
        s.loop_length = 0;
        s.flags = 0;
        return Ok((s, pos, false));
    }

    let (pos, warn) = xi_sample_body(bytes, pos, &mut s, length)?;
    Ok((s, pos, warn))
}

/// The 40-byte XI sample header (C `xi_smp_t`).
fn xi_sample_header(bytes: &[u8], pos: usize) -> (Sample, i32) {
    let mut s = Sample::new_empty();
    let length = r32(bytes, pos);
    s.loop_start = r32(bytes, pos + 4);
    s.loop_length = r32(bytes, pos + 8);
    s.volume = bytes[pos + 12];
    s.finetune = bytes[pos + 13] as i8;
    s.flags = bytes[pos + 14];
    s.panning = bytes[pos + 15];
    s.relative_note = bytes[pos + 16] as i8;
    let nl = bytes[pos + 17].min(22) as usize;
    s.name[..nl].copy_from_slice(&bytes[pos + 18..pos + 18 + nl]);
    fix_string(&mut s.name, 21);
    (s, length)
}

/// Delta-decoded body: unit conversion, bounds gate, surplus skip, decode,
/// PCM build and C's stereo-mono halving. Returns the new offset and whether
/// stereo was mixed down.
fn xi_sample_body(bytes: &[u8], pos: usize, s: &mut Sample, length: i32) -> Result<(usize, bool), &'static str> {
    let sample16 = s.flags & crate::consts::SAMPLE_16BIT != 0;
    let stereo = s.flags & crate::consts::SAMPLE_STEREO != 0;
    let length_in_file = length;
    let mut length = length;
    if sample16 {
        length >>= 1;
        s.loop_start >>= 1;
        s.loop_length >>= 1;
    }
    if length > MAX_SAMPLE_LEN {
        length = MAX_SAMPLE_LEN;
    }
    let bytes_in_file = if sample16 { length * 2 } else { length };
    if pos + bytes_in_file as usize > bytes.len() {
        return Err("General I/O error during loading! Is the file in use?");
    }
    let data = &bytes[pos..pos + bytes_in_file as usize];
    let mut pos = pos + bytes_in_file as usize;
    if bytes_in_file < length_in_file {
        pos += (length_in_file - bytes_in_file) as usize;
    }
    let decoded = delta_decode(data, length as usize, sample16, stereo);
    let pcm = if sample16 {
        SamplePcm::from_i16(&decoded.iter().map(|&v| v as i16).collect::<Vec<i16>>())
    } else {
        SamplePcm::from_i8(&decoded.iter().map(|&v| v as i8).collect::<Vec<i8>>())
    };
    s.pcm = Some(std::sync::Arc::new(pcm));
    s.length = length;
    let mut warn = false;
    if stereo {
        // C: the mixed mono halves the stored loop coordinates again
        s.flags &= !crate::consts::SAMPLE_STEREO;
        s.length >>= 1;
        s.loop_start >>= 1;
        s.loop_length >>= 1;
        warn = true;
    }
    Ok((pos, warn))
}

/// C loadDone tail: clamp, sanitize, fix edges.
fn xi_sanitize_tail(ins: &mut Instrument, num_samples_file: usize) {
    sanitize_instrument(ins);
    let ns = num_samples_file.clamp(1, MAX_SMP_PER_INST);
    for s in ins.samples.iter_mut().take(ns) {
        sanitize_sample(s);
        if let Some(pcm) = s.pcm.as_mut() {
            let pcm = std::sync::Arc::make_mut(pcm);
            crate::data::fix_sample_edges(pcm, s.length, s.loop_start, s.loop_length, s.flags);
        }
    }
}
