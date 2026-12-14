//! XM module saver mirroring C's saveXM (ft2_module_saver.c:31): the
//! extended-module layout FT2 writes, including its space-padded song and
//! instrument names, packed pattern data and delta-encoded sample data.

use crate::consts::MAX_PATTERNS;
use crate::data::{Instrument, Module, SamplePcm};

/// C patternEmpty (ft2_replayer.c:2786): every note cell zero
fn pattern_empty(m: &Module, idx: usize) -> bool {
    match m.patterns.get(idx).and_then(|o| o.as_ref()) {
        None => true,
        Some(p) => p.notes.iter().all(|n| n.note == 0 && n.instr == 0 && n.vol == 0 && n.efx == 0 && n.efx_data == 0),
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
    // a name shorter than max with no NUL terminates at its own end
    let len = name.iter().take(max).position(|&c| c == 0).unwrap_or(name.len().min(max));
    dst.extend_from_slice(&name[..len]);
    dst.extend(std::iter::repeat_n(pad, max - len));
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

    // C trims trailing empty patterns from MAX_PATTERNS and trailing
    // instruments with no samples and no name
    let (num_patterns, num_instr) = xm_trim_counts(m);

    f.extend_from_slice(&(num_patterns as u16).to_le_bytes());
    f.extend_from_slice(&(num_instr as u16).to_le_bytes());
    f.extend_from_slice(&u16::from(m.linear_periods).to_le_bytes());
    f.extend_from_slice(&m.song.speed.to_le_bytes());
    f.extend_from_slice(&m.song.bpm.to_le_bytes());
    f.extend_from_slice(&m.song.orders);

    // ---- patterns ----
    xm_write_patterns(m, &mut f, num_patterns);

    // ---- instruments ----
    xm_write_instruments(m, &mut f, num_instr);

    f
}

/// C's trailing trims: empty patterns from MAX_PATTERNS, instruments with no
/// used samples and no name from 128.
fn xm_trim_counts(m: &Module) -> (usize, usize) {
    let mut num_patterns = MAX_PATTERNS;
    while num_patterns > 0 && pattern_empty(m, num_patterns - 1) {
        num_patterns -= 1;
    }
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
    (num_patterns, num_instr)
}

fn xm_write_patterns(m: &Module, f: &mut Vec<u8>, num_patterns: usize) {
    for i in 0..num_patterns {
        let rows = if pattern_empty(m, i) { 64usize } else { m.pattern_num_rows[i].max(0) as usize };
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
}

fn xm_write_instruments(m: &Module, f: &mut Vec<u8>, num_instr: usize) {
    for i in 1..=num_instr {
        let ins = m.instruments.get(i).and_then(|o| o.as_ref());
        let a = used_samples(ins);
        if a > 0 {
            let Some(ins) = ins else { continue };
            let mut ih = xm_instr_header(ins, a);
            ih.extend_from_slice(&xm_sample_headers(ins, a));
            f.extend_from_slice(&ih);
            for k in 0..a {
                if let Some(s) = ins.samples.get(k) {
                    if let Some(p) = s.pcm.as_ref() {
                        f.extend_from_slice(&delta_encode(p, s.length));
                    }
                }
            }
        } else {
            // C: a == 0 writes the 33-byte prefix only
            let mut ih: Vec<u8> = Vec::new();
            ih.extend_from_slice(&33u32.to_le_bytes());
            padded_name(&mut ih, ins.map(|i| &i.name[..]).unwrap_or(&[0u8; 22]), 22, 0);
            ih.push(0); // type
            ih.extend_from_slice(&0i16.to_le_bytes());
            ih.extend_from_slice(&40i32.to_le_bytes());
            f.extend_from_slice(&ih);
        }
    }
}

/// The 263-byte instrument header body (env points, auto-vib, MIDI, junk).
fn xm_instr_header(ins: &Instrument, a: usize) -> Vec<u8> {
    let mut ih: Vec<u8> = Vec::new();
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
    ih.extend(std::iter::repeat_n(0u8, 15)); // junk
    ih
}

/// The 40-byte sample headers, lengths doubled for 16-bit slots.
fn xm_sample_headers(ins: &Instrument, a: usize) -> Vec<u8> {
    let mut ih: Vec<u8> = Vec::new();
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
                sh.extend(std::iter::repeat_n(b' ', 22));
            }
        }
        ih.extend_from_slice(&sh);
    }
    ih
}

/// C modIDs (ft2_module_saver.c:21)
const MOD_IDS: [&str; 32] = [
    "1CHN", "2CHN", "3CHN", "4CHN", "5CHN", "6CHN", "7CHN", "8CHN", "9CHN", "10CH", "11CH", "12CH", "13CH", "14CH", "15CH", "16CH", "17CH", "18CH", "19CH", "20CH",
    "21CH", "22CH", "23CH", "24CH", "25CH", "26CH", "27CH", "28CH", "29CH", "30CH", "31CH", "32CH",
];

/// C getRealUsedSamples (ft2_replayer.c:227): up to the last sample with data
fn real_used_samples(ins: Option<&crate::data::Instrument>) -> usize {
    let Some(ins) = ins else { return 0 };
    let mut i = ins.samples.len().min(16);
    while i > 0 {
        if ins.samples[i - 1].pcm.is_some() {
            break;
        }
        i -= 1;
    }
    i
}

/// C saveMOD (ft2_module_saver.c:285): returns the file bytes, C's deferred
/// warning boxes and a fatal error message (None when the save proceeds)
pub fn save_mod(m: &Module) -> (Vec<u8>, Vec<&'static str>, Option<&'static str>) {
    let (song_length, num_patterns, mut warnings) = mod_song_limits(m);
    warnings.extend(mod_sample_len_warnings(m));
    warnings.extend(mod_xm_feature_warnings(m));
    let (pwarn, perr) = mod_pattern_warnings(m, num_patterns);
    warnings.extend(pwarn);
    if perr.is_some() {
        return (Vec::new(), warnings, perr);
    }

    let mut f: Vec<u8> = Vec::new();
    mod_header(m, &mut f, song_length, num_patterns);
    mod_pattern_data(m, &mut f, num_patterns);
    mod_sample_data(m, &mut f);
    (f, warnings, None)
}

/// C's song-level limits: song length cap, referenced-pattern count cap and
/// the instrument-count warning.
fn mod_song_limits(m: &Module) -> (u16, usize, Vec<&'static str>) {
    let mut warnings: Vec<&'static str> = Vec::new();

    let mut song_length = m.song.song_length;
    if song_length > 128 {
        song_length = 128;
        warnings.push("Warning: Song length is above 128!");
    }

    // C: number of patterns referenced by the first 128 orders
    let mut num_patterns = 0usize;
    for &o in m.song.orders.iter().take(song_length as usize) {
        if o as usize > num_patterns {
            num_patterns = o as usize;
        }
    }
    num_patterns += 1;
    if num_patterns > 100 {
        num_patterns = 100;
        warnings.push("Warning: Song has more than 100 patterns!");
    }

    for i in 32..=128 {
        if real_used_samples(m.instrument(i)) > 0 {
            warnings.push("Warning: Song has more than 31 instruments!");
            break;
        }
    }

    (song_length, num_patterns, warnings)
}

/// C's MOD sample-length warnings (>131070 too long, >65534 unsupported).
fn mod_sample_len_warnings(m: &Module) -> Vec<&'static str> {
    let mut warnings: Vec<&'static str> = Vec::new();
    let mut test = false;
    let mut test2 = false;
    for i in 1..=31 {
        if let Some(ins) = m.instrument(i) {
            if let Some(s) = ins.samples.first() {
                if s.length > 131070 {
                    test = true;
                } else if s.length > 65534 {
                    test2 = true;
                }
            }
        }
    }
    if test {
        warnings.push("Warning: Song has sample lengths that are too long for the MOD format!");
    } else if test2 {
        warnings.push("Warning: Song has sample lengths above 65534! Not all MOD players support this.");
    }
    warnings
}

/// C's XM-features-in-MOD warning scan over the first 31 instruments.
fn mod_xm_feature_warnings(m: &Module) -> Vec<&'static str> {
    let mut test = false;
    for i in 1..=31 {
        if let Some(ins) = m.instrument(i) {
            let j = real_used_samples(Some(ins));
            if j > 1 {
                test = true;
                break;
            }
            if j == 1 {
                if let Some(s) = ins.samples.first() {
                    let loop_type = crate::consts::get_loop_type(s.flags);
                    if ins.fadeout != 0
                        || ins.vol_env.flags != 0
                        || ins.pan_env.flags != 0
                        || ins.auto_vib.rate > 0
                        || loop_type == crate::consts::LOOP_PINGPONG
                        || s.relative_note != 0
                        || ins.midi_on
                    {
                        test = true;
                        break;
                    }
                }
            }
        }
    }
    if test {
        vec!["Warning: Song is using XM instrument features!"]
    } else {
        Vec::new()
    }
}

/// C's pattern scan: the sub-64-row hard error plus the four pattern
/// warnings.
fn mod_pattern_warnings(m: &Module, num_patterns: usize) -> (Vec<&'static str>, Option<&'static str>) {
    let mut warnings: Vec<&'static str> = Vec::new();
    let mut too_long = false;
    let mut too_many_instr = false;
    let mut incompat_efx = false;
    let mut note_underflow = false;
    for i in 0..num_patterns {
        let Some(p) = m.pattern(i) else { continue };
        let rows = m.pattern_num_rows[i].max(0) as usize;
        if rows < 64 {
            return (warnings, Some("Error: Pattern lengths can't be below 64! Module wasn't saved."));
        }
        if rows > 64 {
            too_long = true;
        }
        let (a, b, c) = mod_pattern_cell_flags(p, m.song.num_channels);
        too_many_instr |= a;
        incompat_efx |= b;
        note_underflow |= c;
    }
    if too_long {
        warnings.push("Warning: Song has pattern lengths above 64!");
    }
    if too_many_instr {
        warnings.push("Warning: Patterns have instrument numbers above 31!");
    }
    if incompat_efx {
        warnings.push("Warning: Patterns have incompatible effects!");
    }
    if note_underflow {
        warnings.push("Warning: Patterns have notes below A-0!");
    }
    (warnings, None)
}

/// The per-cell MOD warnings: instrument above 31, incompatible effect or
/// nonzero volume column, note below A-0.
fn mod_pattern_cell_flags(p: &crate::data::Pattern, chans: usize) -> (bool, bool, bool) {
    let mut too_many_instr = false;
    let mut incompat_efx = false;
    let mut note_underflow = false;
    for row in 0..64 {
        for ch in 0..chans {
            let pn = p.get(row, ch);
            if pn.instr > 31 {
                too_many_instr = true;
            }
            if pn.efx > 0xF || pn.vol != 0 {
                incompat_efx = true;
            }
            if pn.note > 0 && pn.note < 10 {
                note_underflow = true;
            }
        }
    }
    (too_many_instr, incompat_efx, note_underflow)
}

/// The 1084-byte MOD header: name, 31 instrument slots, song fields, orders
/// and the 4-byte ID.
fn mod_header(m: &Module, f: &mut Vec<u8>, song_length: u16, num_patterns: usize) {
    let name = m.song.name.iter().take(20).position(|&c| c == 0).unwrap_or(20);
    f.extend_from_slice(&m.song.name[..name]);
    f.extend(std::iter::repeat_n(0u8, 20 - name));
    for i in 1..=31 {
        let ins = m.instrument(i);
        let n = ins.map(|i| &i.name[..]);
        // C pads absent names with 22 zero bytes
        let nl = n.map(|n| n.iter().take(22).position(|&c| c == 0).unwrap_or(22)).unwrap_or(0);
        if let Some(n) = n {
            f.extend_from_slice(&n[..nl]);
        }
        f.extend(std::iter::repeat_n(0u8, 22 - nl));
        let (length, finetune, volume, loop_start, loop_length) = mod_instr_fields(ins);
        f.extend_from_slice(&length.to_be_bytes());
        f.push(finetune);
        f.push(volume);
        f.extend_from_slice(&loop_start.to_be_bytes());
        f.extend_from_slice(&loop_length.to_be_bytes());
    }
    f.push(song_length as u8);
    let mut loop_start = m.song.song_loop_start as u8;
    if loop_start >= song_length as u8 {
        loop_start = 0;
    }
    f.push(loop_start);
    f.extend_from_slice(&m.song.orders[..128]);
    let id = if m.song.num_channels == 4 {
        if num_patterns > 64 {
            "M!K!"
        } else {
            "M.K."
        }
    } else {
        MOD_IDS[(m.song.num_channels - 1).min(31)]
    };
    f.extend_from_slice(id.as_bytes());
}

/// One instrument slot's MOD fields: 16-bit halved length, C's
/// FINETUNE_XM2MOD high nibble, loop fixup for disabled loops.
fn mod_instr_fields(ins: Option<&crate::data::Instrument>) -> (u16, u8, u8, u16, u16) {
    if let (Some(ins), Some(s)) = (ins, ins.and_then(|i| i.samples.first())) {
        let _ = ins;
        let len = (s.length >> 1).min(u16::MAX as i32) as u16;
        let loop_type = crate::consts::get_loop_type(s.flags);
        let ls0 = s.loop_start >> 1;
        let ll0 = s.loop_length >> 1;
        let (ls, ll) = if loop_type == crate::consts::LOOP_DISABLED {
            (0i32, 1)
        } else {
            let ll1 = if ll0 == 0 { 1 } else { ll0 };
            if ls0 + ll1 > len as i32 {
                (0, 1)
            } else {
                (ls0, ll1)
            }
        };
        (
            len,
            (s.finetune as u8) >> 4, // C FINETUNE_XM2MOD
            s.volume,
            ls as u16,
            ll as u16,
        )
    } else {
        (0, 0, 0, 0, 0)
    }
}

/// The 4-byte-per-cell pattern body: NOTE_OFF becomes no note, sub-A-0
/// notes clamp, high instruments lose the sample nibble.
fn mod_pattern_data(m: &Module, f: &mut Vec<u8>, num_patterns: usize) {
    let chans = m.song.num_channels;
    for i in 0..num_patterns {
        for row in 0..64 {
            for ch in 0..chans {
                let (inst, note, efx, vol, efx_data) = match m.pattern(i) {
                    Some(p) => {
                        let pn = p.get(row, ch);
                        (pn.instr, pn.note, pn.efx, pn.vol, pn.efx_data)
                    }
                    None => (0, 0, 0, 0, 0),
                };
                let inst = if inst > 31 { 0 } else { inst };
                let mut note = note;
                if note == 97 {
                    note = 0; // C: NOTE_OFF becomes no note
                }
                if note > 0 && note < 10 {
                    note = 10; // clamp below A-0
                }
                if note == 0 {
                    f.push(inst & 0xF0);
                    f.push(0);
                } else {
                    let p = crate::tables::MOD_PERIODS[(note - 1) as usize];
                    f.push((inst & 0xF0) | ((p >> 8) & 0x0F) as u8);
                    f.push((p & 0xFF) as u8);
                }
                if efx > 0x0F {
                    f.push((inst & 0x0F) << 4);
                    f.push(0);
                } else {
                    f.push(((inst & 0x0F) << 4) | (efx & 0x0F));
                    f.push(efx_data);
                }
                let _ = vol;
            }
        }
    }
}

/// Sample data: first sample of each of the 31 instruments, big-endian
/// high bytes of the 16-bit form (8-bit samples pushed raw).
fn mod_sample_data(m: &Module, f: &mut Vec<u8>) {
    for i in 1..=31 {
        let Some(ins) = m.instrument(i) else { continue };
        if real_used_samples(Some(ins)) == 0 {
            continue;
        }
        let Some(s) = ins.samples.first() else { continue };
        if s.pcm.is_none() || s.length <= 0 {
            continue;
        }
        let len = (s.length >> 1).min(u16::MAX as i32) as u16;
        let sample_bytes = len as usize * 2;
        let Some(pcm) = s.pcm.as_ref() else { continue };
        if pcm.is_16bit() {
            let src = pcm.as_i16();
            let start = crate::consts::SMP_LEFT_PAD;
            for j in 0..sample_bytes {
                let v = src.get(start + j).copied().unwrap_or(0);
                f.push((v >> 8) as u8);
            }
        } else {
            let src = pcm.as_i8();
            let start = crate::consts::SMP_LEFT_PAD;
            for j in 0..sample_bytes {
                f.push(src.get(start + j).copied().unwrap_or(0) as u8);
            }
        }
    }
}

/// Convenience for the GUI: save through a file, C's error path included
/// C getUsedSamples (ft2_replayer.c:204): last non-empty sample index,
/// raised by every LUT entry
fn used_samples_c(ins: &crate::data::Instrument) -> usize {
    let mut i: i32 = 15;
    while i >= 0 {
        let s = ins.samples.get(i as usize);
        match s {
            Some(s) if s.pcm.is_some() || s.name[0] != 0 => break,
            _ => i -= 1,
        }
    }
    for &l in ins.note2sample_lut.iter().take(96) {
        if l as i32 > i {
            i = l as i32;
        }
    }
    (i + 1).clamp(0, 16) as usize
}

/// C saveInstr (ft2_inst_ed.c:2918): the .xi instrument file - 298-byte
/// packed header, one 40-byte sample header per used sample, then each
/// sample's delta-encoded data
pub fn save_instr(ins: &crate::data::Instrument) -> Result<Vec<u8>, &'static str> {
    let ns = used_samples_c(ins);
    if ns == 0 {
        return Err("Instrument is empty!");
    }
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"Extended Instrument: ");
    xi_names(&mut out, ins);
    xi_env_block(&mut out, ins);
    out.extend_from_slice(&(ns as i16).to_le_bytes());

    // sample headers (40 bytes each, XM layout, 16-bit lengths doubled)
    xi_sample_headers(&mut out, ins, ns);

    // sample data: delta-encoded like C's samp2Delta
    for i in 0..ns {
        if let Some(s) = ins.samples.get(i) {
            if let Some(pcm) = &s.pcm {
                if s.length > 0 {
                    out.extend_from_slice(&delta_encode(pcm, s.length));
                }
            }
        }
    }
    Ok(out)
}

/// XI names block: space-padded 22-char instrument name with 0x1A
/// terminator, space-padded 20-char program name, version 0x0102.
fn xi_names(out: &mut Vec<u8>, ins: &crate::data::Instrument) {
    // song name: space-padded, 22 chars, 0x1A terminator
    let mut nm = [b' '; 22];
    let nl = ins.name.iter().position(|&c| c == 0).unwrap_or(22).min(22);
    nm[..nl].copy_from_slice(&ins.name[..nl]);
    out.extend_from_slice(&nm);
    out.push(0x1A);
    // program name: space-padded 20
    let prog = b"Fasttracker II clone";
    let pl = prog.len().min(20);
    out.extend_from_slice(&prog[..pl]);
    out.extend(std::iter::repeat_n(b' ', 20 - pl));
    out.extend_from_slice(&0x0102u16.to_le_bytes());
    out.extend_from_slice(&ins.note2sample_lut);
}

/// Envelope points, env/vib scalars, fadeout, MIDI and mute, 15 junk bytes.
fn xi_env_block(out: &mut Vec<u8>, ins: &crate::data::Instrument) {
    for env in [&ins.vol_env, &ins.pan_env] {
        for (x, y) in env.points {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
        }
    }
    out.push(ins.vol_env.length);
    out.push(ins.pan_env.length);
    out.push(ins.vol_env.sustain);
    out.push(ins.vol_env.loop_start);
    out.push(ins.vol_env.loop_end);
    out.push(ins.pan_env.sustain);
    out.push(ins.pan_env.loop_start);
    out.push(ins.pan_env.loop_end);
    out.push(ins.vol_env.flags);
    out.push(ins.pan_env.flags);
    out.push(ins.auto_vib.typ);
    out.push(ins.auto_vib.sweep);
    out.push(ins.auto_vib.depth);
    out.push(ins.auto_vib.rate);
    out.extend_from_slice(&ins.fadeout.to_le_bytes());
    out.push(ins.midi_on as u8);
    out.push(ins.midi_channel);
    out.extend_from_slice(&ins.midi_program.to_le_bytes());
    out.extend_from_slice(&ins.midi_bend.to_le_bytes());
    out.push(ins.mute as u8);
    out.extend(std::iter::repeat_n(0u8, 15));
}

/// 40-byte sample headers, XM layout, 16-bit lengths doubled.
fn xi_sample_headers(out: &mut Vec<u8>, ins: &crate::data::Instrument, ns: usize) {
    for i in 0..ns {
        let s = &ins.samples[i.min(ins.samples.len() - 1)];
        let has = s.pcm.is_some();
        let scale = if s.flags & crate::consts::SAMPLE_16BIT != 0 { 2 } else { 1 };
        let length = if has { s.length * scale } else { 0 };
        let ls = if has { s.loop_start * scale } else { 0 };
        let ll = if has { s.loop_length * scale } else { 0 };
        out.extend_from_slice(&(length as u32).to_le_bytes());
        out.extend_from_slice(&(ls as u32).to_le_bytes());
        out.extend_from_slice(&(ll as u32).to_le_bytes());
        out.push(s.volume);
        out.push(s.finetune as u8);
        out.push(s.flags);
        out.push(s.panning);
        out.push(s.relative_note as u8);
        let snl = s.name.iter().position(|&c| c == 0).unwrap_or(22).min(22);
        out.push(snl as u8);
        out.extend_from_slice(&s.name[..snl]);
        out.extend(std::iter::repeat_n(0u8, 22 - snl));
    }
}

/// C savePattern (ft2_pattern_ed.c:1391): xpHdr (version 1, numRows) then
/// the raw 5-byte notes of every row
pub fn save_pattern(pat: &crate::data::Pattern, num_rows: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(num_rows as u16).to_le_bytes());
    for r in 0..num_rows {
        for c in 0..32 {
            let idx = r * 32 + c;
            let n = pat.notes.get(idx).copied().unwrap_or_default();
            out.push(n.note);
            out.push(n.instr);
            out.push(n.vol);
            out.push(n.efx);
            out.push(n.efx_data);
        }
    }
    out
}

/// C saveTrack (ft2_pattern_ed.c:1258): xtHdr (version 1, numRows) then the
/// 5-byte notes of the cursor channel column
pub fn save_track(pat: &crate::data::Pattern, num_rows: usize, ch: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(num_rows as u16).to_le_bytes());
    for r in 0..num_rows {
        let idx = r * 32 + ch;
        let n = pat.notes.get(idx).copied().unwrap_or_default();
        out.push(n.note);
        out.push(n.instr);
        out.push(n.vol);
        out.push(n.efx);
        out.push(n.efx_data);
    }
    out
}

pub fn save_xm_file(m: &Module, prog_name: &str, path: &std::path::Path) -> std::io::Result<()> {
    std::fs::write(path, save_xm(m, prog_name))
}
