//! C config file IO (ft2_config.c): FT2.CFG is the packed config struct
//! serialized as CONFIG_FILE_SIZE bytes and XOR-obfuscated with (i * 7);
//! the default template is C's defConfigData (cfg_default.rs).

include!("cfg_default.rs");

/// C CONFIG_FILE_SIZE
pub const CONFIG_FILE_SIZE: usize = 1736;

// packed field offsets inside config_t (ft2_config.h:106-160)
pub const OFF_AUDIO_FREQ: usize = 37;
pub const OFF_MASTER_VOL: usize = 43;
pub const OFF_SPECIAL_FLAGS: usize = 222;
pub const OFF_WINDOW_FLAGS: usize = 223;
pub const OFF_INTERPOLATION: usize = 49;
pub const OFF_SPECIAL_FLAGS2: usize = 52;
pub const OFF_PTN_STRETCH: usize = 67;
pub const OFF_PTN_HEX: usize = 68;
pub const OFF_PTN_INSTR_ZERO: usize = 69;
pub const OFF_PTN_FRMWRK: usize = 70;
pub const OFF_PTN_LINE_LIGHT: usize = 71;
pub const OFF_PTN_SHOW_VOL_COL: usize = 72;
pub const OFF_PTN_CHN_NUMBERS: usize = 73;
pub const OFF_PTN_FONT: usize = 76;
pub const OFF_USER_PAL: usize = 80;
// record settings (ft2_config.h packed offsets, gcc-verified)
pub const OFF_REC_QUANT: usize = 204;
pub const OFF_REC_QUANT_RES: usize = 205;
pub const OFF_REC_TRUE_INSERT: usize = 207;
// MIDI record settings (ft2_config.h:123-127, pal16 = 3 bytes each)
pub const OFF_REC_MIDI_CHN: usize = 208;
pub const OFF_REC_MIDI_ALL_CHN: usize = 210;
pub const OFF_REC_MIDI_TRANS: usize = 211;
pub const OFF_REC_MIDI_TRANS_VAL: usize = 212;
pub const OFF_REC_MIDI_VELOCITY: usize = 214;
pub const OFF_REC_MIDI_AFTER: usize = 215;
pub const OFF_REC_MIDI_VOL_SENS: usize = 216;
// default directories (ft2_config.h: modulesPathLen..tracksPath, each len
// byte plus 80 path bytes, immediately after windowFlags)
pub const OFF_MODS_PATH_LEN: usize = 224;
pub const OFF_INSTR_PATH_LEN: usize = 305;
pub const OFF_SAMP_PATH_LEN: usize = 386;
pub const OFF_PAT_PATH_LEN: usize = 467;
pub const OFF_TRK_PATH_LEN: usize = 548;

pub const OFF_ID_FAST_LOGO: usize = 629;
pub const OFF_ID_TRITON_PROD: usize = 630;
pub const OFF_CFG_STD_PAL_NUM: usize = 631;
pub const OFF_CFG_AUTOSAVE: usize = 633;
pub const OFF_NI_HIGHSCORE: usize = 636;
pub const OFF_NI_NUM_PLAYERS: usize = 916;
pub const OFF_NI_SPEED: usize = 918;
pub const OFF_NI_SURROUND: usize = 920;
pub const OFF_NI_GRID: usize = 921;
pub const OFF_NI_WRAP: usize = 922;
pub const OFF_NI_CHECKSUM: usize = 923;
pub const OFF_MOUSE_TYPE: usize = 927;
pub const OFF_MOUSE_ANIM_TYPE: usize = 929;
pub const OFF_BOOST_LEVEL: usize = 935;
pub const OFF_PTN_MAX_CHANNELS: usize = 1695;
pub const OFF_CFG_OVERWRITE_WARNING: usize = 1729;
pub const OFF_AUDIO_INPUT_FREQ: usize = 1735;
pub const OFF_MULTIREC: usize = 168;
pub const OFF_MULTIJAZZ: usize = 169;
pub const OFF_PTNCUT: usize = 220;
pub const OFF_SORTPRI: usize = 1730;
/// gcc-verified offsetof(config_t, dontShowAgainFlags)
pub const OFF_DONT_SHOW_AGAIN: usize = 53;
pub const DONT_SHOW_NOT_YET_APPLIED: u8 = 32;

// C flag bits
pub const NO_VOLRAMP_FLAG: u8 = 1;
pub const BITDEPTH_32: u8 = 4;
pub const BITDEPTH_16: u8 = 2;
pub const BUFFSIZE_512: u8 = 8;
pub const BUFFSIZE_1024: u8 = 16;
pub const BUFFSIZE_2048: u8 = 32;
pub const LINED_SCOPES: u8 = 128;
pub const HARDWARE_MOUSE: u8 = 2;
pub const STRETCH_IMAGE: u8 = 4;
pub const USE_OS_MOUSE_POINTER: u8 = 8;
pub const PRECISE_BPM: u8 = 16;
pub const FORCE_VSYNC_OFF: u8 = 64;
pub const START_IN_FULLSCR: u8 = 128;
/// C ft2_config.h:84 windowFlags bit: smooth upscale instead of nearest
pub const PIXEL_FILTER: u8 = 32;

/// C xorConfigBuffer: ptr[i] ^= i * 7
pub fn xor_cfg(buf: &mut [u8]) {
    for (i, b) in buf.iter_mut().enumerate() {
        *b ^= (i * 7) as u8;
    }
}

/// C calcChecksum (ft2_config.c:50) over the Nibbles highscore data
pub fn calc_checksum(p: &[u8]) -> i32 {
    if p.is_empty() {
        return 0;
    }
    let mut data: u16 = 0;
    let mut checksum: u32 = 0;
    for (idx, b) in p.iter().enumerate().rev() {
        let i = idx as u16 + 1;
        data = ((data | *b as u16) + i) ^ i;
        checksum += data as u32;
        data <<= 8;
    }
    checksum as i32
}

/// Everything the saver needs from the GUI side
pub struct SavedCfg<'a> {
    pub cfg: &'a crate::config::ConfigState,
    pub high: &'a [crate::nibbles::HighScore],
    pub logo: u8,
    pub badge: u8,
    pub ni_players: i16,
    pub ni_speed: i16,
    pub ni_surround: bool,
    pub ni_grid: bool,
    pub ni_wrap: bool,
    pub window_flags: u8,
}

/// C loadConfig reads the len byte then treats the 80 bytes as a C string:
/// truncate at the first NUL and clamp to the 79-char ceiling
fn read_path(buf: &[u8], off_len: usize) -> String {
    let len = (buf[off_len] as usize).min(79);
    let raw = &buf[off_len + 1..off_len + 1 + len];
    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    // C-written images can carry the field padded with trailing spaces
    // (the char array keeps old bytes past a shorter string); a path never
    // means to end in blanks, so the boxes load them trimmed
    String::from_utf8_lossy(&raw[..end]).trim_end().to_owned()
}

/// C saveConfig: start from the default template, patch the modeled fields
/// and obfuscate
pub fn save_config(s: SavedCfg<'_>) -> Vec<u8> {
    let mut buf = DEFAULT_CFG.to_vec();
    let c = s.cfg;
    buf[OFF_MASTER_VOL..OFF_MASTER_VOL + 2].copy_from_slice(&(c.master_vol as i16).to_le_bytes());
    buf[OFF_INTERPOLATION] = c.interp;
    let mut sf2 = 0u8;
    if !c.software_mouse {
        sf2 |= HARDWARE_MOUSE;
    }
    if !c.custom_pointer {
        sf2 |= USE_OS_MOUSE_POINTER;
    }
    if c.precise_bpm {
        sf2 |= PRECISE_BPM;
    }
    if c.stretched {
        sf2 |= STRETCH_IMAGE;
    }
    buf[OFF_SPECIAL_FLAGS2] = sf2;
    let mut sf = 0u8;
    if !c.vol_ramp {
        sf |= NO_VOLRAMP_FLAG;
    }
    // C keeps exactly one depth bit set (ft2_config.c:176-181)
    if c.bit_depth32 {
        sf |= BITDEPTH_32;
    } else {
        sf |= BITDEPTH_16;
    }
    // latency radios write one buffer-size bit (C rbConfigAudio*Latency)
    sf |= match c.latency {
        0 => BUFFSIZE_512,
        2 => BUFFSIZE_2048,
        _ => BUFFSIZE_1024,
    };
    if c.scope == 1 {
        sf |= LINED_SCOPES;
    }
    buf[OFF_SPECIAL_FLAGS] = sf;
    buf[OFF_PTN_STRETCH] = c.patt_stretch as u8;
    buf[OFF_PTN_HEX] = c.hex_lines as u8;
    buf[OFF_PTN_INSTR_ZERO] = c.show_zeroes as u8;
    buf[OFF_PTN_FRMWRK] = c.framework as u8;
    buf[OFF_PTN_LINE_LIGHT] = c.line_colors as u8;
    buf[OFF_PTN_SHOW_VOL_COL] = c.show_vol_col as u8;
    buf[OFF_PTN_CHN_NUMBERS] = c.chan_nums as u8;
    buf[OFF_PTN_FONT..OFF_PTN_FONT + 2].copy_from_slice(&(c.font as i16).to_le_bytes());
    buf[OFF_REC_QUANT] = c.rec_quant as u8;
    buf[OFF_REC_QUANT_RES..OFF_REC_QUANT_RES + 2].copy_from_slice(&(c.quantize as i16).to_le_bytes());
    buf[OFF_REC_TRUE_INSERT] = c.rec_true_insert as u8;
    buf[OFF_MULTIREC] = c.multi_rec as u8;
    buf[OFF_MULTIJAZZ] = c.multi_jazz as u8;
    buf[OFF_PTNCUT] = c.ptn_cut_to_buffer as u8;
    buf[OFF_SORTPRI] = c.dir_sort;
    buf[OFF_DONT_SHOW_AGAIN] = (buf[OFF_DONT_SHOW_AGAIN] & !DONT_SHOW_NOT_YET_APPLIED)
        | if c.dont_show_applied { DONT_SHOW_NOT_YET_APPLIED } else { 0 };
    buf[OFF_REC_MIDI_CHN..OFF_REC_MIDI_CHN + 2].copy_from_slice(&(c.midi_chn as i16).to_le_bytes());
    buf[OFF_REC_MIDI_ALL_CHN] = c.midi_all_chn as u8;
    buf[OFF_REC_MIDI_TRANS] = c.midi_transp_on as u8;
    buf[OFF_REC_MIDI_TRANS_VAL..OFF_REC_MIDI_TRANS_VAL + 2].copy_from_slice(&(c.midi_transp as i16).to_le_bytes());
    buf[OFF_REC_MIDI_VELOCITY] = c.midi_vel_on as u8;
    buf[OFF_REC_MIDI_AFTER] = c.midi_at_on as u8;
    buf[OFF_REC_MIDI_VOL_SENS..OFF_REC_MIDI_VOL_SENS + 2].copy_from_slice(&(c.midi_sens as i16).to_le_bytes());
    for (i, pal) in c.user_pal.iter().take(16).enumerate() {
        let o = OFF_USER_PAL + i * 3;
        buf[o] = pal[0];
        buf[o + 1] = pal[1];
        buf[o + 2] = pal[2];
    }
    buf[OFF_ID_FAST_LOGO] = s.logo;
    buf[OFF_ID_TRITON_PROD] = s.badge;
    buf[OFF_CFG_STD_PAL_NUM..OFF_CFG_STD_PAL_NUM + 2].copy_from_slice(&(c.active_pal as i16).to_le_bytes());
    buf[OFF_CFG_AUTOSAVE] = c.autosave as u8;
    // C highScoreType = nameLen u8 + name[22] + score i32 + level u8
    let mut hs: Vec<u8> = Vec::new();
    for h in s.high.iter().take(10) {
        let name = h.name.as_bytes();
        let nl = name.len().min(21);
        hs.push(nl as u8);
        hs.extend_from_slice(&name[..nl]);
        hs.extend(std::iter::repeat_n(0u8, 22 - nl));
        hs.extend_from_slice(&h.score.to_le_bytes());
        hs.push(h.level);
    }
    buf[OFF_NI_HIGHSCORE..OFF_NI_HIGHSCORE + hs.len()].copy_from_slice(&hs);
    let checksum = calc_checksum(&hs);
    buf[OFF_NI_CHECKSUM..OFF_NI_CHECKSUM + 4].copy_from_slice(&checksum.to_le_bytes());
    buf[OFF_NI_NUM_PLAYERS..OFF_NI_NUM_PLAYERS + 2].copy_from_slice(&s.ni_players.to_le_bytes());
    buf[OFF_NI_SPEED..OFF_NI_SPEED + 2].copy_from_slice(&s.ni_speed.to_le_bytes());
    buf[OFF_NI_SURROUND] = s.ni_surround as u8;
    buf[OFF_NI_GRID] = s.ni_grid as u8;
    buf[OFF_NI_WRAP] = s.ni_wrap as u8;
    buf[OFF_MOUSE_TYPE..OFF_MOUSE_TYPE + 2].copy_from_slice(&(c.mouse as i16).to_le_bytes());
    buf[OFF_MOUSE_ANIM_TYPE..OFF_MOUSE_ANIM_TYPE + 2].copy_from_slice(&(c.mouse_busy as i16).to_le_bytes());
    buf[OFF_BOOST_LEVEL..OFF_BOOST_LEVEL + 2].copy_from_slice(&(c.amp as i16).to_le_bytes());
    buf[OFF_PTN_MAX_CHANNELS..OFF_PTN_MAX_CHANNELS + 2].copy_from_slice(&(c.max_chans as i16).to_le_bytes());
    buf[OFF_CFG_OVERWRITE_WARNING] = c.file_warn as u8;
    let rates = [44100u32, 48000, 96000];
    buf[OFF_AUDIO_FREQ..OFF_AUDIO_FREQ + 4].copy_from_slice(&rates[(c.out_rate as usize).min(2)].to_le_bytes());
    buf[OFF_AUDIO_INPUT_FREQ] = c.input_rate;
    buf[OFF_WINDOW_FLAGS] = s.window_flags;
    // C saveConfig copies config.modulesPath and its siblings verbatim into
    // the packed image; sanitize to C's 79-char ceiling on the way out
    for (off, val) in [
        (OFF_MODS_PATH_LEN, &c.def_mods),
        (OFF_INSTR_PATH_LEN, &c.def_instrs),
        (OFF_SAMP_PATH_LEN, &c.def_samps),
        (OFF_PAT_PATH_LEN, &c.def_patts),
        (OFF_TRK_PATH_LEN, &c.def_tracks),
    ] {
        let bytes = &val.as_bytes()[..val.len().min(79)];
        buf[off] = bytes.len() as u8;
        buf[off + 1..off + 81].fill(0);
        buf[off + 1..off + 1 + bytes.len()].copy_from_slice(bytes);
    }
    xor_cfg(&mut buf);
    buf
}

/// C loadConfig: decrypt and parse the modeled fields
pub struct LoadedCfg {
    pub def_mods: String,
    pub def_instrs: String,
    pub def_samps: String,
    pub def_patts: String,
    pub def_tracks: String,
    pub master_vol: i16,
    pub interp: u8,
    pub special_flags: u8,
    pub special_flags2: u8,
    pub latency: u8,
    pub scope: u8,
    pub multi_rec: u8,
    pub multi_jazz: u8,
    pub ptn_cut: u8,
    pub dir_sort: u8,
    pub dont_show_applied: u8,
    pub ptn_stretch: u8,
    pub ptn_hex: u8,
    pub ptn_instr_zero: u8,
    pub ptn_frmwrk: u8,
    pub ptn_line_light: u8,
    pub ptn_show_vol_col: u8,
    pub ptn_chn_numbers: u8,
    pub ptn_font: i16,
    pub user_pal: [[u8; 3]; 16],
    pub logo: u8,
    pub badge: u8,
    pub std_pal: i16,
    pub autosave: u8,
    pub high: Vec<crate::nibbles::HighScore>,
    pub ni_players: i16,
    pub ni_speed: i16,
    pub ni_surround: u8,
    pub ni_grid: u8,
    pub ni_wrap: u8,
    pub checksum_ok: bool,
    pub mouse_type: i16,
    pub mouse_anim_type: i16,
    pub boost_level: i16,
    pub max_chans: i16,
    pub overwrite_warning: u8,
    pub audio_freq: u32,
    pub audio_input_freq: u8,
    pub window_flags: u8,
    pub midi_chn: i16,
    pub midi_all_chn: u8,
    pub midi_transp: u8,
    pub midi_transp_val: i16,
    pub midi_velocity: u8,
    pub midi_after: u8,
    pub midi_vol_sens: i16,
    pub rec_quant: bool,
    pub quantize: u8,
    pub rec_true_insert: bool,
}

pub fn load_config(bytes: &[u8]) -> Option<LoadedCfg> {
    if bytes.len() < CONFIG_FILE_SIZE {
        return None;
    }
    let mut buf = bytes[..CONFIG_FILE_SIZE].to_vec();
    xor_cfg(&mut buf);
    parse_from(&buf)
}

/// The plaintext template path (C resetConfig uses the raw defConfigData)
pub fn load_config_plain(bytes: &[u8]) -> Option<LoadedCfg> {
    if bytes.len() < CONFIG_FILE_SIZE {
        return None;
    }
    parse_from(&bytes[..CONFIG_FILE_SIZE])
}

fn parse_from(buf: &[u8]) -> Option<LoadedCfg> {
    let r16 = |o: usize| i16::from_le_bytes([buf[o], buf[o + 1]]);
    let r32 = |o: usize| u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
    let mut high: Vec<crate::nibbles::HighScore> = Vec::new();
    for k in 0..10 {
        let o = OFF_NI_HIGHSCORE + k * 28;
        let nl = buf[o] as usize;
        let name = String::from_utf8_lossy(&buf[o + 1..o + 1 + nl.min(21)]).to_string();
        let score = i32::from_le_bytes([buf[o + 23], buf[o + 24], buf[o + 25], buf[o + 26]]);
        let level = buf[o + 27];
        high.push(crate::nibbles::HighScore { name, score, level });
    }
    let hs: Vec<u8> = buf[OFF_NI_HIGHSCORE..OFF_NI_HIGHSCORE + 280].to_vec();
    let mut pal = [[0u8; 3]; 16];
    for i in 0..16 {
        pal[i] = [buf[OFF_USER_PAL + i * 3], buf[OFF_USER_PAL + i * 3 + 1], buf[OFF_USER_PAL + i * 3 + 2]];
    }
    Some(LoadedCfg {
        master_vol: r16(OFF_MASTER_VOL),
        interp: buf[OFF_INTERPOLATION],
        special_flags: buf[OFF_SPECIAL_FLAGS],
        special_flags2: buf[OFF_SPECIAL_FLAGS2],
        latency: match buf[OFF_SPECIAL_FLAGS] & (BUFFSIZE_512 | BUFFSIZE_1024 | BUFFSIZE_2048) {
            b if b & BUFFSIZE_512 != 0 => 0,
            b if b & BUFFSIZE_2048 != 0 => 2,
            _ => 1,
        },
        scope: if buf[OFF_SPECIAL_FLAGS] & LINED_SCOPES != 0 { 1 } else { 0 },
        multi_rec: buf[OFF_MULTIREC],
        multi_jazz: buf[OFF_MULTIJAZZ],
        ptn_cut: buf[OFF_PTNCUT],
        dir_sort: buf[OFF_SORTPRI],
        dont_show_applied: buf[OFF_DONT_SHOW_AGAIN],
        ptn_stretch: buf[OFF_PTN_STRETCH],
        ptn_hex: buf[OFF_PTN_HEX],
        ptn_instr_zero: buf[OFF_PTN_INSTR_ZERO],
        ptn_frmwrk: buf[OFF_PTN_FRMWRK],
        ptn_line_light: buf[OFF_PTN_LINE_LIGHT],
        ptn_show_vol_col: buf[OFF_PTN_SHOW_VOL_COL],
        ptn_chn_numbers: buf[OFF_PTN_CHN_NUMBERS],
        ptn_font: r16(OFF_PTN_FONT),
        user_pal: pal,
        logo: buf[OFF_ID_FAST_LOGO],
        badge: buf[OFF_ID_TRITON_PROD],
        std_pal: r16(OFF_CFG_STD_PAL_NUM),
        autosave: buf[OFF_CFG_AUTOSAVE],
        high,
        ni_players: r16(OFF_NI_NUM_PLAYERS),
        ni_speed: r16(OFF_NI_SPEED),
        ni_surround: buf[OFF_NI_SURROUND],
        ni_grid: buf[OFF_NI_GRID],
        ni_wrap: buf[OFF_NI_WRAP],
        checksum_ok: calc_checksum(&hs) as u32 == r32(OFF_NI_CHECKSUM),
        mouse_type: r16(OFF_MOUSE_TYPE),
        mouse_anim_type: r16(OFF_MOUSE_ANIM_TYPE),
        boost_level: r16(OFF_BOOST_LEVEL),
        max_chans: r16(OFF_PTN_MAX_CHANNELS),
        overwrite_warning: buf[OFF_CFG_OVERWRITE_WARNING],
        audio_freq: r32(OFF_AUDIO_FREQ),
        audio_input_freq: buf[OFF_AUDIO_INPUT_FREQ],
        window_flags: buf[OFF_WINDOW_FLAGS],
        def_mods: read_path(buf, OFF_MODS_PATH_LEN),
        def_instrs: read_path(buf, OFF_INSTR_PATH_LEN),
        def_samps: read_path(buf, OFF_SAMP_PATH_LEN),
        def_patts: read_path(buf, OFF_PAT_PATH_LEN),
        def_tracks: read_path(buf, OFF_TRK_PATH_LEN),
        midi_chn: r16(OFF_REC_MIDI_CHN),
        midi_all_chn: buf[OFF_REC_MIDI_ALL_CHN],
        midi_transp: buf[OFF_REC_MIDI_TRANS],
        midi_transp_val: r16(OFF_REC_MIDI_TRANS_VAL),
        midi_velocity: buf[OFF_REC_MIDI_VELOCITY],
        midi_after: buf[OFF_REC_MIDI_AFTER],
        midi_vol_sens: r16(OFF_REC_MIDI_VOL_SENS),
        rec_quant: buf[OFF_REC_QUANT] != 0,
        // C ft2_config.c:151-154: quantize resolution must be one of
        // {1,2,4,8,16}, anything else falls back to 16
        quantize: match r16(OFF_REC_QUANT_RES) {
            1 | 2 | 4 | 8 | 16 => r16(OFF_REC_QUANT_RES) as u8,
            _ => 16,
        },
        rec_true_insert: buf[OFF_REC_TRUE_INSERT] != 0,
    })
}

/// C Linux config path: FT2.CFG in the cwd, else $XDG_CONFIG_HOME or
/// $HOME/.config under "FT2 clone"
/// C audiodev.ini (next to FT2.CFG): line 1 output device name, line 2
/// input device name, a single space meaning "none" (ft2_audioselector.c:126)
pub fn audiodev_path() -> Option<std::path::PathBuf> {
    Some(config_path()?.with_file_name("audiodev.ini"))
}

pub fn save_audiodev(out: Option<&str>, inp: Option<&str>) {
    if let Some(p) = audiodev_path() {
        let s = format!("{}\n{}", out.unwrap_or(" "), inp.unwrap_or(" "));
        let _ = std::fs::write(p, s);
    }
}

pub fn load_audiodev() -> (Option<String>, Option<String>) {
    let empty = (None, None);
    let Some(p) = audiodev_path() else { return empty };
    let Ok(data) = std::fs::read(p) else { return empty };
    let s = String::from_utf8_lossy(&data).replace('\r', "");
    let mut lines = s.splitn(2, '\n');
    let f = |x: Option<&str>| match x.unwrap_or("") {
        "" | " " => None,
        n => Some(n.to_string()),
    };
    (f(lines.next()), f(lines.next()))
}

pub fn config_path() -> Option<std::path::PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    let p = cwd.join("FT2.CFG");
    if p.exists() {
        return Some(p);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("FT2 clone").join("FT2.CFG"))
}
