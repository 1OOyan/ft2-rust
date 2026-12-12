//! C trim screen logic (ft2_trim.c): size estimation and the wipe pipeline
//! that removes unused patterns, instruments, samples, channels, sample data
//! after the loop end and converts samples to 8-bit.

use ft2_core::consts::{MAX_CHANNELS, MAX_INST, MAX_PATTERNS};
use ft2_core::data::{Instrument, Module, PatternNote, Sample};

/// Packed header sizes (ft2_replayer.h, #pragma pack(1))
const XM_HDR_SIZE: i64 = 336;
const XM_PAT_HDR_SIZE: i64 = 9;
const XM_SMP_HDR_SIZE: i64 = 40;
const INSTR_HEADER_SIZE: i64 = 263;

/// C formatBytes (ft2_trim.c:978)
pub fn format_bytes(bytes: u64, round_up: bool) -> String {
    if bytes == 0 {
        return "0".to_string();
    }
    let bytes = bytes % (1000 * 1024 * 1024 * 999);
    if bytes >= 1024 * 1024 * 1024 * 9 {
        let d = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        if d < 100.0 {
            format!("{:.1}GB", d)
        } else if round_up {
            format!("{}GB", (d.ceil() as i32))
        } else {
            format!("{}GB", d as i32)
        }
    } else if bytes >= 1024 * 1024 * 9 {
        let d = bytes as f64 / (1024.0 * 1024.0);
        if d < 100.0 {
            format!("{:.1}MB", d)
        } else if round_up {
            format!("{}MB", (d.ceil() as i32))
        } else {
            format!("{}MB", d as i32)
        }
    } else if bytes >= 1024 * 9 {
        let d = bytes as f64 / 1024.0;
        if d < 100.0 {
            format!("{:.1}kB", d)
        } else if round_up {
            format!("{}kB", (d.ceil() as i32))
        } else {
            format!("{}kB", d as i32)
        }
    } else {
        format!("{}", bytes as i32)
    }
}

fn used_at(m: &Module, i: usize) -> i16 {
    get_used_samples(m.instruments.get(i).and_then(|o| o.as_ref()))
}

/// C getUsedSamples (ft2_replayer.c:204)
pub fn get_used_samples(ins: Option<&Instrument>) -> i16 {
    let Some(ins) = ins else { return 0 };
    let mut i: i16 = 15;
    while i >= 0 {
        let s = &ins.samples[i as usize];
        let empty = s.pcm.is_none() && s.name.iter().all(|&b| b == 0);
        if !empty {
            break;
        }
        i -= 1;
    }
    for j in 0..96 {
        if ins.note2sample_lut[j] as i16 > i {
            i = ins.note2sample_lut[j] as i16;
        }
    }
    i + 1
}

/// C patternEmpty (ft2_replayer.c:2786): scans the full TRACK_WIDTH
fn pattern_empty(m: &Module, i: usize) -> bool {
    match m.patterns.get(i) {
        None | Some(None) => true,
        Some(Some(p)) => {
            let rows = m.pattern_num_rows[i].max(0) as usize;
            for row in 0..rows {
                for cell in &p.notes[row * MAX_CHANNELS..row * MAX_CHANNELS + MAX_CHANNELS] {
                    if cell.note != 0 || cell.instr != 0 || cell.vol != 0 || cell.efx != 0 || cell.efx_data != 0 {
                        return false;
                    }
                }
            }
            true
        }
    }
}

/// C tmpPatternEmpty: scans only numChannels cells per row
fn pattern_empty_ch(m: &Module, i: usize, num_channels: usize) -> bool {
    match m.patterns.get(i) {
        None | Some(None) => true,
        Some(Some(p)) => {
            let rows = m.pattern_num_rows[i].max(0) as usize;
            for row in 0..rows {
                for cell in &p.notes[row * MAX_CHANNELS..row * MAX_CHANNELS + num_channels] {
                    if cell.note != 0 || cell.instr != 0 || cell.vol != 0 || cell.efx != 0 || cell.efx_data != 0 {
                        return false;
                    }
                }
            }
            true
        }
    }
}

/// C getPackedPattSize (ft2_trim.c:562)
fn get_packed_patt_size(m: &Module, i: usize, ant_chn: usize) -> u16 {
    let Some(Some(p)) = m.patterns.get(i) else { return 0 };
    let rows = m.pattern_num_rows[i].max(0) as usize;
    let mut total: u32 = 0;
    for row in 0..rows {
        for chn in 0..ant_chn {
            let c = &p.notes[row * MAX_CHANNELS + chn];
            let bytes = [c.note, c.instr, c.vol, c.efx, c.efx_data];
            let mut written = 1u32; // flag byte
            let mut pack = 0u8;
            for k in 0..4 {
                if bytes[k] > 0 {
                    pack |= 1 << k;
                    written += 1;
                }
            }
            if pack == 15 {
                total += 5;
                continue;
            }
            if bytes[4] > 0 {
                written += 1;
            }
            total += written;
        }
    }
    total as u16
}

fn used_instrument_count(m: &Module) -> i16 {
    // C: while (ai > 0 && getUsedSamples(ai) == 0 && song.instrName[ai][0] == 0) ai--
    let mut ai: i16 = MAX_INST as i16;
    while ai > 0 {
        let used = used_at(m, ai as usize);
        let name_empty = m
            .instruments
            .get(ai as usize)
            .and_then(|o| o.as_ref())
            .map(|i| i.name.iter().all(|&b| b == 0))
            .unwrap_or(true);
        if used == 0 && name_empty {
            ai -= 1;
        } else {
            break;
        }
    }
    ai
}

/// C getTempInsAndSmpSize
fn ins_and_smp_size(m: &Module) -> i64 {
    let ai = used_instrument_count(m);
    let mut size: i64 = 0;
    for i in 1..=(ai as usize) {
        let a = used_at(m, i);
        if a > 0 {
            size += INSTR_HEADER_SIZE + (a as i64 * XM_SMP_HDR_SIZE);
        } else {
            size += 22 + 11;
        }
        if let Some(Some(ins)) = m.instruments.get(i) {
            for k in 0..a as usize {
                if let Some(s) = ins.samples.get(k) {
                    if s.pcm.is_some() && s.length > 0 {
                        size += if s.flags & 0x10 != 0 {
                            (s.length as i64) << 1
                        } else {
                            s.length as i64
                        };
                    }
                }
            }
        }
    }
    size
}

/// C calculateXMSize
pub fn calculate_xm_size(m: &Module) -> i64 {
    let mut size: i64 = XM_HDR_SIZE;
    let mut ap: i16 = MAX_PATTERNS as i16;
    while ap > 0 {
        if pattern_empty(m, (ap - 1) as usize) {
            ap -= 1;
        } else {
            break;
        }
    }
    let ai = used_instrument_count(m);
    for i in 0..ap as usize {
        size += XM_PAT_HDR_SIZE;
        if !pattern_empty(m, i) {
            size += get_packed_patt_size(m, i, m.song.num_channels) as i64;
        }
    }
    for i in 1..=(ai as usize) {
        let a = used_at(m, i);
        if a > 0 {
            size += INSTR_HEADER_SIZE + (a as i64 * XM_SMP_HDR_SIZE);
        } else {
            size += 22 + 11;
        }
        if let Some(Some(ins)) = m.instruments.get(i) {
            for k in 0..a as usize {
                if let Some(s) = ins.samples.get(k) {
                    if s.pcm.is_some() && s.length > 0 {
                        size += if s.flags & 0x10 != 0 {
                            (s.length as i64) << 1
                        } else {
                            s.length as i64
                        };
                    }
                }
            }
        }
    }
    size
}

/// C wipeSamplesUnused (test flag only differs in freeing data, which the
/// Rust ownership model handles by not needing free at all)
fn wipe_samples_unused(m: &mut Module, ai: i16) {
    for i in 1..=(ai as usize) {
        let l = used_at(m, i);
        if l <= 0 {
            continue;
        }
        let Some(Some(ins)) = m.instruments.get_mut(i) else {
            continue;
        };
        let mut used = [false; 16];
        for j in 0..l as usize {
            for k in 0..96 {
                if ins.note2sample_lut[k] as usize == j {
                    used[j] = true;
                    break;
                }
            }
        }
        // re-order list
        let mut order = [0u8; 16];
        let mut new_samp = 0u8;
        for j in 0..l as usize {
            if used[j] {
                order[j] = new_samp;
                new_samp += 1;
            }
        }
        let temp: Vec<Sample> = ins.samples[..l as usize].to_vec();
        for j in 0..l as usize {
            ins.samples[j] = Sample::new_empty();
        }
        for j in 0..l as usize {
            if used[j] {
                ins.samples[order[j] as usize] = temp[j].clone();
            }
        }
        for j in 0..96 {
            let old = ins.note2sample_lut[j] as usize;
            ins.note2sample_lut[j] = if old < 16 && used[old] { order[old] } else { 0 };
        }
    }
}

/// C wipeSmpDataAfterLoop
fn wipe_smp_data_after_loop(m: &mut Module, ai: i16) {
    for i in 1..=(ai as usize) {
        let l = used_at(m, i);
        let Some(Some(ins)) = m.instruments.get_mut(i) else {
            continue;
        };
        for j in 0..l as usize {
            if let Some(s) = ins.samples.get_mut(j) {
                let loop_type = s.flags & 3;
                if s.pcm.is_some()
                    && loop_type != 0
                    && s.length > 0
                    && s.length > s.loop_start + s.loop_length
                {
                    s.length = s.loop_start + s.loop_length;
                    if s.length <= 0 {
                        s.length = 0;
                        s.pcm = None;
                    }
                }
            }
        }
    }
}

/// C convertSamplesTo8bit: dst8[a] = src16[a] >> 8
fn convert_samples_to_8bit(m: &mut Module, ai: i16) {
    for i in 1..=(ai as usize) {
        let l = used_at(m, i);
        let Some(Some(ins)) = m.instruments.get_mut(i) else {
            continue;
        };
        for j in 0..l as usize {
            if let Some(s) = ins.samples.get_mut(j) {
                if s.pcm.is_some() && s.length > 0 && s.flags & 0x10 != 0 {
                    let old = s.pcm.take().unwrap();
                    let src = old.as_i16().to_vec();
                    let len = s.length as usize;
                    let mut dst = vec![0i8; len];
                    for a in 0..len {
                        dst[a] = (src[ft2_core::consts::SMP_LEFT_PAD + a] >> 8) as i8;
                    }
                    let mut pcm = ft2_core::data::SamplePcm::from_i8(&dst);
                    s.left_edge_taps = ft2_core::data::fix_sample_edges(
                        &mut pcm,
                        s.length,
                        s.loop_start,
                        s.loop_length,
                        s.flags & !0x10,
                    );
                    s.pcm = Some(std::sync::Arc::new(pcm));
                    s.flags &= !0x10;
                }
            }
        }
    }
}

/// C remapInstrInSong
fn remap_instr_in_song(m: &mut Module, src: u8, dst: u8, ap: i16) {
    for i in 0..ap as usize {
        if let Some(Some(p)) = m.patterns.get_mut(i) {
            for cell in p.notes.iter_mut() {
                if cell.instr == src {
                    cell.instr = dst;
                }
            }
        }
    }
}

/// C wipeInstrUnused
fn wipe_instr_unused(m: &mut Module, ai: &mut i16, ap: i16, ant_chn: usize) {
    let num_insts = *ai as usize;
    let mut used = vec![false; num_insts];
    for i in 0..ap as usize {
        if let Some(Some(p)) = m.patterns.get(i) {
            let rows = m.pattern_num_rows[i].max(0) as usize;
            for row in 0..rows {
                for k in 0..ant_chn {
                    let ins = p.notes[row * MAX_CHANNELS + k].instr;
                    if ins > 0 && (ins as usize) <= MAX_INST {
                        used[ins as usize - 1] = true;
                    }
                }
            }
        }
    }
    let mut inst_to_del = 0;
    let mut new_inst = 0u8;
    let mut new_num = 0i16;
    let mut order = vec![0u8; num_insts];
    for i in 0..num_insts {
        if used[i] {
            new_num += 1;
            order[i] = new_inst;
            new_inst += 1;
        } else {
            inst_to_del += 1;
        }
    }
    if inst_to_del == 0 {
        return;
    }
    // relocate: keep used instruments in order
    let mut temp: Vec<Option<Instrument>> = Vec::new();
    for i in 0..num_insts {
        temp.push(m.instruments.get(1 + i).cloned().flatten());
    }
    for i in 0..num_insts {
        if m.instruments.len() > 1 + i {
            m.instruments[1 + i] = None;
        }
    }
    for i in 0..num_insts {
        if used[i] {
            let ni = order[i] as usize;
            remap_instr_in_song(m, (1 + i) as u8, (1 + ni) as u8, ap);
            if m.instruments.len() > 1 + ni {
                m.instruments[1 + ni] = temp[i].clone();
            }
        }
    }
    *ai = new_num;
}

/// C wipePattsUnused
fn wipe_patts_unused(m: &mut Module, ap: &mut i16) {
    let used_patts = *ap as usize;
    let mut used = vec![false; used_patts];
    let mut new_used = 0i16;
    for i in 0..m.song.song_length as usize {
        let np = m.song.orders[i];
        if (np as usize) < used_patts && !used[np as usize] {
            used[np as usize] = true;
            new_used += 1;
        }
    }
    if new_used == 0 || new_used == used_patts as i16 {
        return;
    }
    let mut order = vec![0u8; used_patts];
    let mut np = 0u8;
    for i in 0..used_patts {
        if used[i] {
            order[i] = np;
            np += 1;
        }
    }
    let old: Vec<Option<ft2_core::data::Pattern>> = m.patterns[..used_patts].to_vec();
    let old_lens: Vec<i16> = m.pattern_num_rows[..used_patts].to_vec();
    for i in 0..used_patts {
        m.patterns[i] = None;
    }
    for i in 0..used_patts {
        if used[i] {
            let ni = order[i] as usize;
            if ni < m.patterns.len() {
                m.patterns[ni] = old[i].clone();
                m.pattern_num_rows[ni] = old_lens[i];
            }
        }
    }
    // C resets the row count of every emptied pattern slot
    for i in 0..MAX_PATTERNS {
        if m.patterns[i].is_none() {
            m.pattern_num_rows[i] = 64;
        }
    }
    for i in 0..256 {
        m.song.orders[i] = if i < m.song.song_length as usize {
            order[m.song.orders[i] as usize]
        } else {
            0
        };
    }
    *ap = new_used;
}

/// C removeChans: highest used channel, made even, clamped 2..numChannels
fn remove_channels(m: &mut Module) {
    let mut highest: i16 = -1;
    let ap = {
        let mut ap: i16 = MAX_PATTERNS as i16;
        while ap > 0 {
            if pattern_empty(m, (ap - 1) as usize) {
                ap -= 1;
            } else {
                break;
            }
        }
        ap
    };
    for i in 0..ap as usize {
        if let Some(Some(p)) = m.patterns.get(i) {
            let rows = m.pattern_num_rows[i].max(0) as usize;
            for row in 0..rows {
                for k in 0..m.song.num_channels {
                    let c = &p.notes[row * MAX_CHANNELS + k];
                    if c.note > 0 || c.vol > 0 || c.instr > 0 || c.efx > 0 || c.efx_data > 0 {
                        if k as i16 > highest {
                            highest = k as i16;
                        }
                    }
                }
            }
        }
    }
    if highest >= 0 {
        let mut hc = highest + 1;
        if hc & 1 != 0 {
            hc += 1;
        }
        m.song.num_channels = hc.clamp(2, m.song.num_channels as i16) as usize;
    }
    if m.song.num_channels < MAX_CHANNELS {
        for i in 0..MAX_PATTERNS {
            if let Some(Some(p)) = m.patterns.get_mut(i) {
                let rows = m.pattern_num_rows[i].max(0) as usize;
                for row in 0..rows {
                    for cell in p.notes[row * MAX_CHANNELS + m.song.num_channels..(row + 1) * MAX_CHANNELS].iter_mut() {
                        *cell = PatternNote::default();
                    }
                }
            }
        }
    }
}

/// C trim flags
#[derive(Clone, Copy)]
pub struct TrimFlags {
    pub remove_patt: bool,
    pub remove_inst: bool,
    pub remove_samp: bool,
    pub remove_chans: bool,
    pub remove_smp_data: bool,
    pub conv_8bit: bool,
}

impl Default for TrimFlags {
    fn default() -> Self {
        // C setInitialTrimFlags
        Self {
            remove_patt: true,
            remove_inst: true,
            remove_samp: true,
            remove_chans: true,
            remove_smp_data: true,
            conv_8bit: false,
        }
    }
}

/// C calculateTrimSize: dry run on a copy, returns bytes saved
pub fn calculate_trim_size(m: &Module, f: &TrimFlags) -> i64 {
    let tmp = m.clone();
    let mut tmp = tmp;
    let num_channels = m.song.num_channels;
    let mut bytes: i64 = 0;
    let old_instr = if f.remove_inst || f.remove_samp || f.remove_smp_data || f.conv_8bit {
        ins_and_smp_size(&tmp)
    } else {
        0
    };
    let mut ap: i16 = MAX_PATTERNS as i16;
    while ap > 0 {
        if pattern_empty_ch(&tmp, (ap - 1) as usize, num_channels) {
            ap -= 1;
        } else {
            break;
        }
    }
    let mut ai: i16 = used_instrument_count(&tmp);
    if f.remove_samp {
        wipe_samples_unused(&mut tmp, ai);
    }
    if f.remove_smp_data {
        wipe_smp_data_after_loop(&mut tmp, ai);
    }
    if f.conv_8bit {
        convert_samples_to_8bit(&mut tmp, ai);
    }
    let mut patt_data_len: i64 = 0;
    if f.remove_chans || f.remove_patt {
        for i in 0..ap as usize {
            patt_data_len += XM_PAT_HDR_SIZE;
            if !pattern_empty_ch(&tmp, i, num_channels) {
                patt_data_len += get_packed_patt_size(&tmp, i, num_channels) as i64;
            }
        }
    }
    let mut num_channels = num_channels;
    if f.remove_chans {
        let mut highest: i16 = -1;
        for i in 0..ap as usize {
            if let Some(Some(p)) = tmp.patterns.get(i) {
                let rows = tmp.pattern_num_rows[i].max(0) as usize;
                for row in 0..rows {
                    for k in 0..num_channels {
                        let c = &p.notes[row * MAX_CHANNELS + k];
                        if c.note > 0 || c.instr > 0 || c.vol > 0 || c.efx > 0 || c.efx_data > 0 {
                            if k as i16 > highest {
                                highest = k as i16;
                            }
                        }
                    }
                }
            }
        }
        if highest >= 0 {
            let mut hc = highest + 1;
            if hc & 1 != 0 {
                hc += 1;
            }
            num_channels = hc.clamp(2, num_channels as i16) as usize;
        }
    }
    if f.remove_patt {
        wipe_patts_unused(&mut tmp, &mut ap);
    }
    let mut new_patt_len: i64 = 0;
    if f.remove_chans || f.remove_patt {
        for i in 0..ap as usize {
            new_patt_len += XM_PAT_HDR_SIZE;
            if !pattern_empty_ch(&tmp, i, num_channels) {
                new_patt_len += get_packed_patt_size(&tmp, i, num_channels) as i64;
            }
        }
        if patt_data_len > new_patt_len {
            bytes += patt_data_len - new_patt_len;
        }
    }
    if f.remove_inst {
        wipe_instr_unused(&mut tmp, &mut ai, ap, num_channels);
    }
    if f.remove_inst || f.remove_samp || f.remove_smp_data || f.conv_8bit {
        let new_instr = ins_and_smp_size(&tmp);
        if old_instr > new_instr {
            bytes += old_instr - new_instr;
        }
    }
    bytes
}

/// C trimThreadFunc: the live wipe pipeline
pub fn trim_run(m: &mut Module, f: &TrimFlags) {
    let mut ap: i16 = MAX_PATTERNS as i16;
    while ap > 0 {
        if pattern_empty(m, (ap - 1) as usize) {
            ap -= 1;
        } else {
            break;
        }
    }
    let mut ai: i16 = used_instrument_count(m);
    if f.remove_samp {
        wipe_samples_unused(m, ai);
    }
    if f.remove_smp_data {
        wipe_smp_data_after_loop(m, ai);
    }
    if f.conv_8bit {
        convert_samples_to_8bit(m, ai);
    }
    if f.remove_chans {
        remove_channels(m);
    }
    if f.remove_patt {
        wipe_patts_unused(m, &mut ap);
    }
    if f.remove_inst {
        wipe_instr_unused(m, &mut ai, ap, m.song.num_channels);
    }
}