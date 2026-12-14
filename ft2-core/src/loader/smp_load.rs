//! C sample loaders (smploaders/ft2_load_wav.c, ft2_load_raw.c,
//! ft2_load_iff.c): the uncompressed sample formats the disk-op sample item
//! accepts. Compressed containers (FLAC/OGG/MP3/BRR) have no Rust decoder
//! yet and are reported as unsupported by the GUI.

use crate::data::{Sample, SamplePcm};
use crate::loader::set_sample_c4_hz;

const MAX_SAMPLE_LEN: i32 = 0x3FFFFFFF;

pub const STEREO_LEFT: u8 = 1;
pub const STEREO_RIGHT: u8 = 2;
pub const STEREO_MIX: u8 = 3;

pub struct SmpOut {
    pub sample: Sample,
    /// true when a file chunk set the name (blocks the filename fallback)
    pub name_set: bool,
    pub stereo: bool,
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn u16be(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}
fn u32be(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// C detectSample: the uncompressed formats plus the compressed markers the
/// GUI must refuse
pub fn detect_sample(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"fLaC") {
        return "flac";
    }
    if bytes.starts_with(b"OggS") {
        return "ogg";
    }
    if bytes.starts_with(b"ID3") || (bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0) {
        return "mp3";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"FORM" && (&bytes[8..12] == b"8SVX" || &bytes[8..12] == b"16SV") {
        return "iff";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return "wav";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"FORM" && (&bytes[8..12] == b"AIFF" || &bytes[8..12] == b"AIFC") {
        return "aiff";
    }
    "raw"
}

/// C loadRAW: header-less 8-bit samples, volume 64, pan 128
pub fn load_raw(bytes: &[u8]) -> Result<Sample, &'static str> {
    let mut s = Sample::new_empty();
    s.length = bytes.len() as i32;
    s.volume = 64;
    s.panning = 128;
    s.pcm = Some(std::sync::Arc::new(SamplePcm::I8(bytes.iter().map(|&v| v as i8).collect())));
    Ok(s)
}

/// C loadIFF (8SVX/16SV): VHDR loop fields, BODY data, optional NAME chunk
pub fn load_iff(bytes: &[u8]) -> Result<SmpOut, &'static str> {
    if bytes.len() < 12 {
        return Err("Error loading sample: The sample is not supported or is invalid!");
    }
    let sample16 = &bytes[8..12] == b"16SV";
    let (vhdr, vhdr_len, name, name_len, body, mut body_len) = iff_scan_blocks(bytes);
    if vhdr == 0 || vhdr_len < 20 || body == 0 {
        return Err("Error loading sample: The sample is not supported or is invalid!");
    }
    if body_len == 0 {
        body_len = bytes.len() - body;
    }
    if body + body_len > bytes.len() {
        body_len = bytes.len() - body;
    }

    let (loop_start, loop_length, sample_rate) = iff_vhdr_fields(bytes, vhdr)?;

    let mut length = body_len as i32;
    let mut ls = loop_start;
    let mut ll = loop_length;
    if sample16 {
        length >>= 1;
        ls >>= 1;
        ll >>= 1;
    }
    if length > MAX_SAMPLE_LEN {
        length = MAX_SAMPLE_LEN;
    }

    let mut s = iff_sample_body(bytes, body, length, ls, ll, sample16, sample_rate)?;
    let name_set = name != 0 && name_len > 0;
    if name_set {
        let nl = name_len.min(22);
        s.name[..nl].copy_from_slice(&bytes[name..name + nl]);
    }
    Ok(SmpOut {
        sample: s,
        name_set,
        stereo: false,
    })
}

/// Field setup, 8/16-bit PCM unpack and C4 period for one IFF body.
fn iff_sample_body(bytes: &[u8], body: usize, length: i32, ls: i32, ll: i32, sample16: bool, sample_rate: i32) -> Result<Sample, &'static str> {
    let mut s = Sample::new_empty();
    s.length = length;
    s.loop_start = ls;
    s.loop_length = ll;
    if ll > 0 {
        s.flags |= crate::consts::LOOP_FORWARD;
    }
    if sample16 {
        s.flags |= crate::consts::SAMPLE_16BIT;
    }
    s.volume = 64;
    s.panning = 128;
    let nbytes = (length << sample16 as i32).max(0) as usize;
    if body + nbytes > bytes.len() {
        return Err("General I/O error during loading! Is the file in use?");
    }
    s.pcm = Some(std::sync::Arc::new(iff_pcm(bytes, body, length, sample16)));
    set_sample_c4_hz(&mut s, sample_rate);
    Ok(s)
}

/// Walk the IFF chunk list: return the VHDR/NAME/BODY positions and sizes.
fn iff_scan_blocks(bytes: &[u8]) -> (usize, usize, usize, usize, usize, usize) {
    let mut vhdr = 0usize;
    let mut vhdr_len = 0usize;
    let mut body = 0usize;
    let mut body_len = 0usize;
    let mut name = 0usize;
    let mut name_len = 0usize;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() && (pos as i32) < bytes.len() as i32 - 12 {
        let block = u32be(bytes, pos);
        let size = u32be(bytes, pos + 4) as usize;
        pos += 8;
        match block {
            0x56484452 => {
                vhdr = pos;
                vhdr_len = size;
            }
            0x4E414D45 => {
                name = pos;
                name_len = size;
            }
            0x424F4459 => {
                body = pos;
                body_len = size;
            }
            _ => {}
        }
        pos += size + (size & 1);
    }
    (vhdr, vhdr_len, name, name_len, body, body_len)
}

fn iff_vhdr_fields(bytes: &[u8], vhdr: usize) -> Result<(i32, i32, i32), &'static str> {
    let loop_start = u32be(bytes, vhdr) as i32;
    let loop_length = u32be(bytes, vhdr + 4) as i32;
    let sample_rate = u16be(bytes, vhdr + 16) as i32;
    if bytes.get(vhdr + 18).copied().unwrap_or(0) != 0 {
        return Err("Error loading sample: The sample is not supported!");
    }
    Ok((loop_start, loop_length, sample_rate))
}

fn iff_pcm(bytes: &[u8], body: usize, length: i32, sample16: bool) -> SamplePcm {
    if sample16 {
        let mut v = Vec::with_capacity(length as usize);
        for i in 0..length as usize {
            v.push(u16le(bytes, body + i * 2) as i16);
        }
        SamplePcm::I16(v)
    } else {
        SamplePcm::I8(bytes[body..body + length.max(0) as usize].iter().map(|&v| v as i8).collect())
    }
}

/// C's compressed loaders (miniflac/minimp3/minivorbis) all end in signed
/// 16-bit with the same stereo request; symphonia replaces the decoders and
/// copies the decoded PCM into i16 for us
fn probe_audio(bytes: &[u8], ext: &str) -> Option<(usize, u32)> {
    let cursor = std::io::Cursor::new(bytes.to_vec());
    let mss = symphonia::core::io::MediaSourceStream::new(Box::new(cursor), Default::default());
    let mut hint = symphonia::core::formats::probe::Hint::new();
    hint.with_extension(ext);
    let fmt_opts: symphonia::core::formats::FormatOptions = Default::default();
    let meta_opts: symphonia::core::meta::MetadataOptions = Default::default();
    let format = symphonia::default::get_probe().probe(&hint, mss, fmt_opts, meta_opts).ok()?;
    let tracks = format.tracks();
    // first track that actually carries audio parameters; a track without
    // them is skipped rather than aborting the probe
    for t in tracks.iter() {
        let Some(cp) = t.codec_params.as_ref() else {
            continue;
        };
        let Some(audio) = cp.audio() else {
            continue;
        };
        let Some(chs) = audio.channels.as_ref() else {
            continue;
        };
        let nch = chs.count();
        let Some(rate) = audio.sample_rate else {
            continue;
        };
        return Some((nch, rate));
    }
    None
}

pub fn compressed_is_stereo(bytes: &[u8], ext: &str) -> bool {
    probe_audio(bytes, ext).map(|(nch, _)| nch == 2).unwrap_or(false)
}

pub fn load_compressed(bytes: &[u8], action: u8, ext: &str) -> Result<SmpOut, &'static str> {
    let unsupported = match ext {
        "flac" => "Error loading sample: Only mono/stereo FLACs are supported!",
        "ogg" => "Error loading sample: Only mono/stereo OGGs are supported!",
        _ => "Error loading sample: The sample is not supported!",
    };
    let (mut data, nch, sample_rate) = smp_decode(bytes, ext, unsupported)?;
    if !(1..=2).contains(&nch) {
        return Err(unsupported);
    }
    if std::env::var_os("FT2_SMPDBG").is_some() {
        eprintln!("[smp] ext={ext} nch={nch} rate={sample_rate}");
    }

    let length = smp_downmix(&mut data, action, nch);
    let length = length.min(MAX_SAMPLE_LEN);

    let mut s = Sample::new_empty();
    s.flags |= crate::consts::SAMPLE_16BIT;
    s.length = length;
    s.volume = 64;
    s.panning = 128;
    s.pcm = Some(std::sync::Arc::new(SamplePcm::I16(data)));
    set_sample_c4_hz(&mut s, sample_rate as i32);
    Ok(SmpOut {
        sample: s,
        name_set: false,
        stereo: nch == 2,
    })
}

/// Probe + decode the whole stream to interleaved i16; returns channel count
/// and sample rate alongside.
fn smp_decode(bytes: &[u8], ext: &str, unsupported: &'static str) -> Result<(Vec<i16>, usize, u32), &'static str> {
    let cursor = std::io::Cursor::new(bytes.to_vec());
    let mss = symphonia::core::io::MediaSourceStream::new(Box::new(cursor), Default::default());
    let mut hint = symphonia::core::formats::probe::Hint::new();
    hint.with_extension(ext);
    let fmt_opts: symphonia::core::formats::FormatOptions = Default::default();
    let meta_opts: symphonia::core::meta::MetadataOptions = Default::default();
    let mut format = symphonia::default::get_probe().probe(&hint, mss, fmt_opts, meta_opts).map_err(|_| unsupported)?;
    let tracks = format.tracks();
    let track = tracks.iter().find(|t| t.codec_params.as_ref().and_then(|c| c.audio()).is_some()).ok_or(unsupported)?;
    let track_id = track.id;
    let audio = track.codec_params.as_ref().and_then(|c| c.audio()).ok_or(unsupported)?;
    let nch = audio.channels.as_ref().ok_or(unsupported)?.count();
    let sample_rate = audio.sample_rate.ok_or(unsupported)?;
    let dec_opts: symphonia::core::codecs::audio::AudioDecoderOptions = Default::default();
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(audio, &dec_opts).map_err(|_| unsupported)?;
    let mut data: Vec<i16> = Vec::new();
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != track_id {
            continue;
        }
        if let Ok(audio_buf) = decoder.decode(&packet) {
            let mut tmp: Vec<i16> = vec![0; audio_buf.samples_interleaved()];
            audio_buf.copy_to_slice_interleaved(&mut tmp);
            data.extend_from_slice(&tmp);
        }
    }
    Ok((data, nch, sample_rate))
}

/// C's stereo actions: LEFT/RIGHT/MIX collapse interleaved stereo to mono and
/// return the new length; mono streams keep their sample count.
fn smp_downmix(data: &mut Vec<i16>, action: u8, nch: usize) -> i32 {
    if nch == 2 {
        let half = data.len() / 2;
        match action {
            STEREO_LEFT => {
                for i in 1..half {
                    data[i] = data[i * 2];
                }
            }
            STEREO_RIGHT => {
                for i in 0..half {
                    data[i] = data[i * 2 + 1];
                }
                if half < data.len() {
                    data[half] = 0;
                }
            }
            _ => {
                for i in 0..half {
                    data[i] = ((data[i * 2] as i32 + data[i * 2 + 1] as i32) >> 1) as i16;
                }
                if half < data.len() {
                    data[half] = 0;
                }
            }
        }
        data.truncate(half);
        half as i32
    } else {
        (data.len() / nch) as i32
    }
}

/// C detectBRR (ft2_load_brr.c:24): extension-gated block structure test
pub fn detect_brr(bytes: &[u8], filename: &str) -> bool {
    if filename.len() < 4 || !filename[filename.len() - 4..].eq_ignore_ascii_case(".brr") {
        return false;
    }
    let filesize = bytes.len();
    if !(11..=65536).contains(&filesize) {
        return false;
    }
    let m9 = filesize % 9;
    if m9 != 0 && m9 != 2 {
        return false;
    }
    let mut pos = if m9 == 2 { 2 } else { 0 };
    let block_bytes = filesize - pos;
    let num_blocks = block_bytes / 9;
    let mut header = bytes[pos];
    if header & 1 != 0 {
        return false;
    }
    let blocks_to_test = 8.min(num_blocks);
    for _ in 0..blocks_to_test {
        if header >> 4 > 13 {
            return false;
        }
        pos += 8;
        if pos >= bytes.len() {
            return false;
        }
        header = bytes[pos];
    }
    true
}

/// C decodeSample (ft2_load_brr.c:82): 4-bit ADPCM with the three filters and
/// the 15-bit clip/shuffle
fn brr_decode_sample(nybble: i32, shift: i32, filter: i32, s1: &mut i32, s2: &mut i32) -> i32 {
    let mut smp = (nybble << shift) >> 1;
    if shift >= 13 {
        smp &= !2047;
    }
    match filter {
        1 => smp += (*s1 * 15) >> 4,
        2 => {
            smp += (*s1 * 61) >> 5;
            smp -= (*s2 * 15) >> 4;
        }
        3 => {
            smp += (*s1 * 115) >> 6;
            smp -= (*s2 * 13) >> 4;
        }
        _ => {}
    }
    smp = smp.clamp(-32768, 32767);
    if smp & 16384 != 0 {
        smp |= !16383;
    } else {
        smp &= 16383;
    }
    *s2 = *s1;
    *s1 = smp;
    smp << 1
}

/// C loadBRR (ft2_load_brr.c:134): 9-byte blocks, 8 payload bytes each
pub fn load_brr(bytes: &[u8]) -> Result<Sample, &'static str> {
    let (pos, loop_start, block_bytes) = brr_header(bytes)?;

    let (data, sample_length, loop_flag) = brr_decode_blocks(bytes, pos, block_bytes);

    let mut s = Sample::new_empty();
    s.volume = 64;
    s.panning = 128;
    s.flags |= crate::consts::SAMPLE_16BIT;
    s.length = sample_length;
    if loop_flag {
        s.flags |= crate::consts::LOOP_FORWARD;
        s.loop_start = loop_start;
        s.loop_length = sample_length - loop_start;
    }
    s.pcm = Some(std::sync::Arc::new(SamplePcm::I16(data)));
    Ok(s)
}

/// C BRR header: a 2-byte loop block prefix when filesize % 9 == 2.
fn brr_header(bytes: &[u8]) -> Result<(usize, i32, usize), &'static str> {
    let filesize = bytes.len();
    let m9 = filesize % 9;
    let mut pos = 0usize;
    let mut loop_start: i32 = 0;
    let mut block_bytes = filesize;
    if m9 == 2 {
        if filesize < 2 {
            return Err("General I/O error during loading! Is the file in use?");
        }
        let loop_block = u16::from_le_bytes([bytes[0], bytes[1]]) as i32;
        loop_start = (loop_block * 16) / 9;
        pos = 2;
        block_bytes -= 2;
    }
    Ok((pos, loop_start, block_bytes))
}

/// The 9-byte BRR block walk: header byte then eight nibble pairs.
fn brr_decode_blocks(bytes: &[u8], pos: usize, block_bytes: usize) -> (Vec<i16>, i32, bool) {
    let mut sample_length = ((block_bytes as i32) * 16) / 9;
    let mut shift: i32 = 0;
    let mut filter: i32 = 0;
    let mut loop_flag = false;
    let mut end_flag = false;
    let mut s1: i32 = 0;
    let mut s2: i32 = 0;
    let mut data: Vec<i16> = Vec::with_capacity(sample_length as usize);
    for i in 0..block_bytes {
        let block_offset = i % 9;
        let byte = *bytes.get(pos + i).unwrap_or(&0);
        if block_offset == 0 {
            shift = (byte >> 4) as i32;
            filter = ((byte & 0x0C) >> 2) as i32;
            loop_flag = byte & 0x02 != 0;
            end_flag = byte & 0x01 != 0;
            continue;
        }
        let hi = (byte as i8 >> 4) as i32;
        let lo = ((byte << 4) as i8 >> 4) as i32;
        data.push(brr_decode_sample(hi, shift, filter, &mut s1, &mut s2) as i16);
        data.push(brr_decode_sample(lo, shift, filter, &mut s1, &mut s2) as i16);
        if end_flag && block_offset == 8 {
            sample_length = ((i as i32 + 1) * 16) / 9;
            break;
        }
    }
    (data, sample_length, loop_flag)
}

/// C wavIsStereo: the fmt chunk's channel count
pub fn wav_is_stereo(bytes: &[u8]) -> bool {
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = u32le(bytes, pos);
        let size = u32le(bytes, pos + 4) as usize;
        pos += 8;
        if id == 0x20746D66 && pos + 2 <= bytes.len() {
            return u16le(bytes, pos + 2) == 2;
        }
        pos += size + (size & 1);
    }
    false
}

/// C loadWAV: chunk walk for fmt/data/smpl/xtra/INAM, then the bit-depth and
/// stereo conversions; integer 24/32-bit and float widths peak-normalize to
/// signed 16-bit, 8-bit stays 8-bit signed
/// WAV chunk positions found by the RIFF scan (load_wav).
struct WavPos {
    fmt: usize,
    fmt_len: usize,
    data: usize,
    data_len: usize,
    smpl: usize,
    smpl_len: usize,
    xtra: usize,
    xtra_len: usize,
    inam: usize,
    inam_len: usize,
}

/// INAM lookup inside a LIST chunk (C load_wav's LIST branch).
fn wav_find_inam(bytes: &[u8], pos: usize, size: usize) -> Option<(usize, usize)> {
    let mut q = pos;
    let end = (pos + size).min(bytes.len());
    while q + 8 <= end {
        if u32le(bytes, q) == 0x4D414E49 {
            return Some((q + 8, u32le(bytes, q + 4) as usize));
        }
        let sz = u32le(bytes, q + 4) as usize;
        q += 8 + sz + (sz & 1);
    }
    None
}

/// RIFF chunk walk: fmt/data/smpl/xtra plus INAM inside a LIST chunk.
fn wav_scan(bytes: &[u8]) -> WavPos {
    let mut wp = WavPos {
        fmt: 0,
        fmt_len: 0,
        data: 0,
        data_len: 0,
        smpl: 0,
        smpl_len: 0,
        xtra: 0,
        xtra_len: 0,
        inam: 0,
        inam_len: 0,
    };
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = u32le(bytes, pos);
        let size = u32le(bytes, pos + 4) as usize;
        pos += 8;
        match id {
            0x20746D66 => {
                wp.fmt = pos;
                wp.fmt_len = size;
            }
            0x61746164 => {
                wp.data = pos;
                wp.data_len = size;
            }
            0x6C706D73 => {
                wp.smpl = pos;
                wp.smpl_len = size;
            }
            0x61727478 => {
                wp.xtra = pos;
                wp.xtra_len = size;
            }
            0x4154534C => {
                // LIST: look for INAM inside
                if let Some((o, l)) = wav_find_inam(bytes, pos, size) {
                    wp.inam = o;
                    wp.inam_len = l;
                }
            }
            _ => {}
        }
        pos += size + (size & 1);
    }
    wp
}

/// fmt-chunk validation and field extraction (load_wav's C check order).
fn wav_fields(bytes: &[u8], wp: &WavPos) -> Result<(u16, u16, u32, bool), &'static str> {
    let mut audio_format = u16le(bytes, wp.fmt);
    let num_channels = u16le(bytes, wp.fmt + 2);
    let sample_rate = u32le(bytes, wp.fmt + 4);
    let bits = u16le(bytes, wp.fmt + 14);
    if audio_format == 0xFFFE {
        // EXTENSIBLE: the real format sits in the sub-format GUID at +24
        audio_format = u16le(bytes, wp.fmt + 24);
    }
    if sample_rate == 0 || wp.data_len == 0 || wp.data_len >= bytes.len() {
        return Err("Error loading sample: The sample is not supported or is invalid!");
    }
    if audio_format != 1 && audio_format != 3 {
        return Err("Error loading sample: The sample is not supported!");
    }
    if num_channels == 0 || num_channels > 2 {
        return Err("Error loading sample: Unsupported number of channels!");
    }
    if audio_format == 3 && bits != 32 && bits != 64 {
        return Err("Error loading sample: Unsupported bitdepth!");
    }
    if bits != 8 && bits != 16 && bits != 24 && bits != 32 && bits != 64 {
        return Err("Error loading sample: Unsupported bitdepth!");
    }
    Ok((audio_format, bits, sample_rate, num_channels == 2))
}

/// 8-bit PCM arm: raw bytes, stereo decimation, unsigned-to-signed shift.
fn wav_decode_i8(bytes: &[u8], data: usize, sample_length: usize, stereo: bool, stereo_action: u8) -> (SamplePcm, i32) {
    let mut buf: Vec<i8> = bytes[data..data + sample_length].iter().map(|&v| v as i8).collect();
    let length = if stereo {
        let half = sample_length / 2;
        match stereo_action {
            STEREO_LEFT => {
                for i in 1..half {
                    buf[i] = buf[i * 2];
                }
            }
            STEREO_RIGHT => {
                for i in 0..half {
                    buf[i] = buf[i * 2 + 1];
                }
                if half < buf.len() {
                    buf[half] = 128u8 as i8;
                }
            }
            _ => {
                for i in 0..half {
                    buf[i] = ((buf[i * 2] as i32 + buf[i * 2 + 1] as i32) >> 1) as i8;
                }
                if half < buf.len() {
                    buf[half] = 128u8 as i8;
                }
            }
        }
        buf.truncate(half);
        half as i32
    } else {
        sample_length as i32
    };
    for v in buf.iter_mut() {
        *v ^= 0x80u8 as i8;
    }
    (SamplePcm::I8(buf), length)
}

/// 16-bit PCM arm: little-endian u16, stereo decimation.
fn wav_decode_i16(bytes: &[u8], data: usize, sample_length: usize, stereo: bool, stereo_action: u8) -> (SamplePcm, i32) {
    let mut buf: Vec<i16> = Vec::with_capacity(sample_length / 2);
    for i in 0..sample_length / 2 {
        buf.push(u16le(bytes, data + i * 2) as i16);
    }
    let length = if stereo {
        let half = sample_length / 4;
        match stereo_action {
            STEREO_LEFT => {
                for i in 1..half {
                    buf[i] = buf[i * 2];
                }
            }
            STEREO_RIGHT => {
                for i in 0..half {
                    buf[i] = buf[i * 2 + 1];
                }
                if half < buf.len() {
                    buf[half] = 0;
                }
            }
            _ => {
                for i in 0..half {
                    let smp = buf[i * 2] as i32 + buf[i * 2 + 1] as i32;
                    buf[i] = (smp >> 1) as i16;
                }
                if half < buf.len() {
                    buf[half] = 0;
                }
            }
        }
        buf.truncate(half);
        half as i32
    } else {
        (sample_length / 2) as i32
    };
    (SamplePcm::I16(buf), length)
}

/// Raw wide-format decode: 24/32-bit integer and 32/64-bit float to f64.
fn wav_decode_wide_raw(bytes: &[u8], data: usize, sample_length: usize, audio_format: u16, bits: u16) -> Result<Vec<f64>, &'static str> {
    let wide = match (audio_format, bits) {
        (1, 24) => (0..sample_length / 3)
            .map(|i| {
                let o = data + i * 3;
                (((bytes[o + 2] as i32) << 24) | ((bytes[o + 1] as i32) << 16) | ((bytes[o] as i32) << 8)) as f64
            })
            .collect(),
        (1, 32) => (0..sample_length / 4)
            .map(|i| i32::from_le_bytes([bytes[data + i * 4], bytes[data + i * 4 + 1], bytes[data + i * 4 + 2], bytes[data + i * 4 + 3]]) as f64)
            .collect(),
        (3, 32) => (0..sample_length / 4)
            .map(|i| f32::from_le_bytes([bytes[data + i * 4], bytes[data + i * 4 + 1], bytes[data + i * 4 + 2], bytes[data + i * 4 + 3]]) as f64)
            .collect(),
        (3, 64) => (0..sample_length / 8)
            .map(|i| {
                f64::from_le_bytes([
                    bytes[data + i * 8],
                    bytes[data + i * 8 + 1],
                    bytes[data + i * 8 + 2],
                    bytes[data + i * 8 + 3],
                    bytes[data + i * 8 + 4],
                    bytes[data + i * 8 + 5],
                    bytes[data + i * 8 + 6],
                    bytes[data + i * 8 + 7],
                ])
            })
            .collect(),
        _ => return Err("Error loading sample: The sample is not supported!"),
    };
    Ok(wide)
}

/// 24/32-bit integer and 32/64-bit float arm: decode wide, stereo decimate,
/// peak-normalize, truncate to signed 16-bit (C normalizeSigned32Bit and the
/// float normalizers).
fn wav_decode_wide(
    bytes: &[u8],
    data: usize,
    sample_length: usize,
    stereo: bool,
    stereo_action: u8,
    audio_format: u16,
    bits: u16,
) -> Result<(SamplePcm, i32), &'static str> {
    let wide = wav_decode_wide_raw(bytes, data, sample_length, audio_format, bits)?;
    let mut wide = wide;
    if stereo {
        let half = wide.len() / 2;
        match stereo_action {
            STEREO_LEFT => {
                for i in 1..half {
                    wide[i] = wide[i * 2];
                }
            }
            STEREO_RIGHT => {
                for i in 0..half {
                    wide[i] = wide[i * 2 + 1];
                }
                wide[half] = 0.0;
            }
            _ => {
                for i in 0..half {
                    wide[i] = (wide[i * 2] + wide[i * 2 + 1]) * 0.5;
                }
                wide[half] = 0.0;
            }
        }
        wide.truncate(half);
    }
    let peak = wide.iter().fold(0.0f64, |m, &v| m.max(v.abs()));
    if peak > 0.0 {
        let gain = if audio_format == 1 { (i32::MAX as f64) / peak } else { (i16::MAX as f64) / peak };
        for v in wide.iter_mut() {
            *v *= gain;
        }
    }
    Ok((SamplePcm::I16(wide.iter().map(|&v| v as i16).collect()), wide.len() as i32))
}

/// xtra (pan/volume overrides) and smpl (loop pair) chunks; returns name_set.
fn wav_apply_chunks(s: &mut Sample, bytes: &[u8], wp: &WavPos) -> bool {
    // xtra chunk: optional panning/volume overrides
    if wp.xtra != 0 && wp.xtra_len >= 8 {
        let flags = u32le(bytes, wp.xtra);
        let mut o = wp.xtra + 4;
        if flags & 0x20 != 0 {
            let pan = u16le(bytes, o).min(255) as u8;
            s.panning = pan;
        }
        o += 2;
        if o + 2 <= bytes.len() {
            let vol = u16le(bytes, o).min(256);
            s.volume = ((vol + 2) / 4) as u8;
        }
    }
    // smpl chunk: a single loop point pair
    let mut name_set = false;
    if wp.smpl != 0 && wp.smpl_len > 52 {
        let base = wp.smpl + 28;
        if base + 24 <= bytes.len() && u32le(bytes, base) == 1 {
            let ro = base + 8; // skip samplerData + identifier
            let loop_type = u32le(bytes, ro);
            let loop_start = u32le(bytes, ro + 4) as i32;
            let mut loop_end = u32le(bytes, ro + 8) as i32;
            loop_end += 1;
            if loop_end <= s.length {
                s.loop_start = loop_start;
                s.loop_length = loop_end - loop_start;
                s.flags |= if loop_type == 0 {
                    crate::consts::LOOP_FORWARD
                } else {
                    crate::consts::LOOP_PINGPONG
                };
            }
        }
    }
    if wp.inam != 0 && wp.inam_len > 0 {
        let nl = wp.inam_len.min(22);
        s.name[..nl].copy_from_slice(&bytes[wp.inam..wp.inam + nl]);
        name_set = true;
    }
    name_set
}

pub fn load_wav(bytes: &[u8], stereo_action: u8) -> Result<SmpOut, &'static str> {
    if bytes.len() < 12 {
        return Err("Error loading sample: The sample is not supported or is invalid!");
    }
    let wp = wav_scan(bytes);
    if wp.fmt == 0 || wp.fmt_len < 16 || wp.data == 0 || wp.data_len == 0 {
        return Err("Error loading sample: The sample is not supported or is invalid!");
    }
    let (audio_format, bits, sample_rate, stereo) = wav_fields(bytes, &wp)?;
    let sample_length = wp.data_len;
    if wp.data + sample_length > bytes.len() {
        return Err("Error loading sample: The sample is not supported or is invalid!");
    }

    let mut s = Sample::new_empty();
    if bits == 8 {
        let (pcm, length) = wav_decode_i8(bytes, wp.data, sample_length, stereo, stereo_action);
        s.pcm = Some(std::sync::Arc::new(pcm));
        s.length = length;
    } else if bits == 16 {
        let (pcm, length) = wav_decode_i16(bytes, wp.data, sample_length, stereo, stereo_action);
        s.flags |= crate::consts::SAMPLE_16BIT;
        s.pcm = Some(std::sync::Arc::new(pcm));
        s.length = length;
    } else {
        let (pcm, length) = wav_decode_wide(bytes, wp.data, sample_length, stereo, stereo_action, audio_format, bits)?;
        s.flags |= crate::consts::SAMPLE_16BIT;
        s.pcm = Some(std::sync::Arc::new(pcm));
        s.length = length;
    }
    if s.length > MAX_SAMPLE_LEN {
        s.length = MAX_SAMPLE_LEN;
    }
    set_sample_c4_hz(&mut s, sample_rate as i32);
    s.volume = 64;
    s.panning = 128;
    let name_set = wav_apply_chunks(&mut s, bytes, &wp);
    Ok(SmpOut { sample: s, name_set, stereo })
}
