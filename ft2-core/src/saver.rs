//! XM module saver mirroring C's saveXM (ft2_module_saver.c:31): the
//! extended-module layout FT2 writes, including its space-padded song and
//! instrument names, packed pattern data and delta-encoded sample data.

use crate::data::{Module, SamplePcm};
use crate::consts::MAX_PATTERNS;

/// C patternEmpty (ft2_replayer.c:2786): every note cell zero
fn pattern_empty(m: &Module, idx: usize) -> bool {
    match m.patterns.get(idx).and_then(|o| o.as_ref()) {
        None => true,
        Some(p) => p.notes.iter().all(|n| {
            n.note == 0 && n.instr == 0 && n.vol == 0 && n.efx == 0 && n.efx_data == 0
        }),
    }
}

/// C getUsedSamples (ft2_replayer.c:204): samples up to the last one with
/// data or a name, capped at 16
fn used_samples(ins: Option<&crate::data::Instrument>) -> usize {
    let Some(ins) = ins else { return 0 };
    let mut i = ins.samples.len().min(16);
    while i > 0 {
        let s = &ins.samples[i - 1];
        if s.pcm.is_some() || s.name[0] != 0 {
            break;
        }
        i -= 1;
    }
    i
}

/// C packPatt (ft2_module_saver.c:682): per row/channel the five note bytes
/// with the standard XM pack flags; a fully-packed row is written raw
fn pack_patt(m: &Module, patt: usize) -> Vec<u8> {
    let Some(p) = m.patterns.get(patt).and_then(|o| o.as_ref()) else {
        return Vec::new();
    };
    let rows = m.pattern_num_rows[patt].max(0) as usize;
    let chans = m.song.num_channels;
    let mut out: Vec<u8> = Vec::new();
    for row in 0..rows {
        for ch in 0..chans {
            let pn = p.get(row, ch);
            let bytes = [pn.note, pn.instr, pn.vol, pn.efx, pn.efx_data];
            let first = out.len();
            out.push(0); // pack bits placeholder
            let mut bits = 0u8;
            for (i, b) in bytes.iter().enumerate().take(4) {
                if *b > 0 {
                    bits |= 1 << i;
                    out.push(*b);
                }
            }
            if bits == 15 {
                // no packing: rewrite the row raw
                out.truncate(first);
                out.extend_from_slice(&bytes);
                continue;
            }
            if bytes[4] > 0 {
                bits |= 16;
                out.push(bytes[4]);
            }
            out[first] = bits | 128;
        }
    }
    out
}

fn padded_name(dst: &mut Vec<u8>, name: &[u8], max: usize, pad: u8) {
    let len = name.iter().take(max).position(|&c| c == 0).unwrap_or(max);
    dst.extend_from_slice(&name[..len]);
    dst.extend(std::iter::repeat(pad).take(max - len));
}

/// C samp2Delta (ft2_replayer.c:2596): in-place diff of consecutive samples
pub fn delta_encode(pcm: &SamplePcm, length: i32) -> Vec<u8> {
    // logical sample i lives at buf[SMP_LEFT_PAD + i]
    let mut out: Vec<u8> = Vec::new();
    match pcm {
        SamplePcm::I8(b) => {
            let src = &b[crate::consts::SMP_LEFT_PAD..];
            let mut prev: i32 = 0;
            for i in 0..length as usize {
                let cur = src.get(i).map(|v| *v as i32).unwrap_or(0);
                let d = (cur - prev) as i8;
                prev = cur;
                out.push(d as u8);
            }
        }
        SamplePcm::I16(b) => {
            let src = &b[crate::consts::SMP_LEFT_PAD..];
            let mut prev: i32 = 0;
            for i in 0..length as usize {
                let cur = src.get(i).map(|v| *v as i32).unwrap_or(0);
                let d = (cur - prev) as i16;
                prev = cur;
                out.extend_from_slice(&d.to_le_bytes());
            }
        }
    }
    out
}

/// C saveXM (ft2_module_saver.c:31): the full extended-module file
pub fn save_xm(m: &Module, prog_name: &str) -> Vec<u8> {
    let mut f: Vec<u8> = Vec::new();

    // ---- header ----
    f.extend_from_slice(b"Extended Module: ");
    padded_name(&mut f, &m.song.name, 20, b' ');
    f.push(0x1A);
    padded_name(&mut f, prog_name.as_bytes(), 20, b' ');
    f.extend_from_slice(&0x0104u16.to_le_bytes());
    f.extend_from_slice(&(20i32 + 256).to_le_bytes()); // headerSize
    f.extend_from_slice(&m.song.song_length.to_le_bytes());
    f.extend_from_slice(&m.song.song_loop_start.to_le_bytes());
    f.extend_from_slice(&(m.song.num_channels as u16).to_le_bytes());
    // C trims trailing empty patterns from MAX_PATTERNS
    let mut num_patterns = MAX_PATTERNS;
    while num_patterns > 0 && pattern_empty(m, num_patterns - 1) {
        num_patterns -= 1;
    }
    f.extend_from_slice(&(num_patterns as u16).to_le_bytes());
    // C trims trailing instruments with no samples and no name
    let mut num_instr = 128usize;
    while num_instr > 0 {
        let empty = m
            .instruments
            .get(num_instr)
            .and_then(|o| o.as_ref())
            .map(|i| used_samples(Some(i)) == 0 && i.name[0] == 0)
            .unwrap_or(true);
        if !empty {
            break;
        }
        num_instr -= 1;
    }
    f.extend_from_slice(&(num_instr as u16).to_le_bytes());
    f.extend_from_slice(&u16::from(m.linear_periods).to_le_bytes());
    f.extend_from_slice(&m.song.speed.to_le_bytes());
    f.extend_from_slice(&m.song.bpm.to_le_bytes());
    f.extend_from_slice(&m.song.orders);

    // ---- patterns ----
    for i in 0..num_patterns {
        let rows = if pattern_empty(m, i) {
            64usize
        } else {
            m.pattern_num_rows[i].max(0) as usize
        };
        let data = if m.patterns.get(i).and_then(|o| o.as_ref()).is_some() {
            pack_patt(m, i)
        } else {
            Vec::new()
        };
        f.extend_from_slice(&9i32.to_le_bytes()); // headerSize
        f.push(0); // type
        f.extend_from_slice(&(rows as i16).to_le_bytes());
        f.extend_from_slice(&(data.len() as u16).to_le_bytes());
        f.extend_from_slice(&data);
    }

    // ---- instruments ----
    for i in 1..=num_instr {
        let ins = m.instruments.get(i).and_then(|o| o.as_ref());
        let a = used_samples(ins);
        let mut ih: Vec<u8> = Vec::new();
        if a > 0 {
            let ins = ins.unwrap();
            ih.extend_from_slice(&263u32.to_le_bytes()); // INSTR_HEADER_SIZE
            padded_name(&mut ih, &ins.name, 22, 0);
            ih.push(0); // type
            ih.extend_from_slice(&(a as i16).to_le_bytes());
            ih.extend_from_slice(&40i32.to_le_bytes()); // sampleSize
            ih.extend_from_slice(&ins.note2sample_lut);
            for pt in ins.vol_env.points.iter() {
                ih.extend_from_slice(&(pt.0).to_le_bytes());
                ih.extend_from_slice(&(pt.1).to_le_bytes());
            }
            for pt in ins.pan_env.points.iter() {
                ih.extend_from_slice(&(pt.0).to_le_bytes());
                ih.extend_from_slice(&(pt.1).to_le_bytes());
            }
            ih.push(ins.vol_env.length);
            ih.push(ins.pan_env.length);
            ih.push(ins.vol_env.sustain);
            ih.push(ins.vol_env.loop_start);
            ih.push(ins.vol_env.loop_end);
            ih.push(ins.pan_env.sustain);
            ih.push(ins.pan_env.loop_start);
            ih.push(ins.pan_env.loop_end);
            ih.push(ins.vol_env.flags);
            ih.push(ins.pan_env.flags);
            ih.push(ins.auto_vib.typ);
            ih.push(ins.auto_vib.sweep);
            ih.push(ins.auto_vib.depth);
            ih.push(ins.auto_vib.rate);
            ih.extend_from_slice(&ins.fadeout.to_le_bytes());
            ih.push(u8::from(ins.midi_on));
            ih.push(ins.midi_channel);
            ih.extend_from_slice(&ins.midi_program.to_le_bytes());
            ih.extend_from_slice(&ins.midi_bend.to_le_bytes());
            ih.push(ins.mute as i8 as u8);
            ih.extend(std::iter::repeat(0u8).take(15)); // junk
            for k in 0..a {
                let s = ins.samples.get(k);
                let mut sh: Vec<u8> = Vec::new();
                let (len, ls, ll) = match s {
                    Some(s) => {
                        let dbl = s.flags & 0x10 != 0; // SAMPLE_16BIT
                        let scale = if dbl { 2 } else { 1 };
                        (s.length * scale, s.loop_start * scale, s.loop_length * scale)
                    }
                    None => (0, 0, 0),
                };
                sh.extend_from_slice(&(len as u32).to_le_bytes());
                sh.extend_from_slice(&(ls as u32).to_le_bytes());
                sh.extend_from_slice(&(ll as u32).to_le_bytes());
                match s {
                    Some(s) => {
                        sh.push(s.volume);
                        sh.push(s.finetune as u8);
                        sh.push(s.flags);
                        sh.push(s.panning);
                        sh.push(s.relative_note as u8);
                        let nl = s.name.iter().take(22).position(|&c| c == 0).unwrap_or(22);
                        sh.push(nl as u8);
                        padded_name(&mut sh, &s.name, 22, b' ');
                    }
                    None => {
                        sh.extend_from_slice(&[0u8; 1 + 1 + 1 + 1 + 1 + 1]);
                        sh.extend(std::iter::repeat(b' ').take(22));
                    }
                }
                ih.extend_from_slice(&sh);
            }
        } else {
            // C: a == 0 writes the 33-byte prefix only
            ih.extend_from_slice(&33u32.to_le_bytes());
            padded_name(&mut ih, ins.map(|i| &i.name[..]).unwrap_or(&[0u8; 22]), 22, 0);
            ih.push(0); // type
            ih.extend_from_slice(&0i16.to_le_bytes());
            ih.extend_from_slice(&40i32.to_le_bytes());
        }
        f.extend_from_slice(&ih);
        if a > 0 {
            let ins = ins.unwrap();
            for k in 0..a {
                if let Some(s) = ins.samples.get(k) {
                    if s.pcm.is_some() {
                        f.extend_from_slice(&delta_encode(s.pcm.as_ref().unwrap(), s.length));
                    }
                }
            }
        }
    }

    f
}

/// Convenience for the GUI: save through a file, C's error path included
pub fn save_xm_file(m: &Module, prog_name: &str, path: &std::path::Path) -> std::io::Result<()> {
    std::fs::write(path, save_xm(m, prog_name))
}
