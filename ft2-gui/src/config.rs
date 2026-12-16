//! Config screen pixel port of ft2-clone's ft2_config.c showConfigScreen
//! (left panel + Audio page this increment; Layout page chrome; the device
//! lists, amp/master-vol arrows and every scrollbar bar C's table carries).

use crate::framework::{draw_framework, draw_push_button, PushButton};
use crate::gfxdata::{CHECKBOX_GFX_H, CHECKBOX_GFX_PIXELS, CHECKBOX_GFX_W, RADIOBUTTON_GFX_H, RADIOBUTTON_GFX_PIXELS, RADIOBUTTON_GFX_W};
use crate::video::{Font, Video, PAL_DESKTOP, PAL_FORGRND};

pub const SCREEN_AUDIO: u8 = 0;
pub const SCREEN_LAYOUT: u8 = 1;
pub const SCREEN_MISC: u8 = 2;
pub const SCREEN_MIDI: u8 = 3;

/// C ft2_config.h PAL_* enum: UI preset order maps to these palTable indices
/// Click widths of C's 12 palette preset radios (ft2_radiobuttons.c table,
/// same order as PRESET_PAL); h is 11 at every preset.
pub const PRESET_RECT_W: [u16; 12] = [50, 81, 105, 45, 47, 77, 40, 56, 87, 87, 54, 90];

pub const PRESET_PAL: [usize; 12] = [
    0,  // Arctic
    6,  // LiTHe dark
    1,  // Aurora Borealis
    7,  // Rose
    2,  // Blues
    8,  // Dark mode (default)
    3,  // Gold
    9,  // Violent
    4,  // Heavy Metal
    10, // Why colors?
    5,  // Jungle
    11, // User defined
];

pub struct ConfigState {
    pub screen: u8,
    /// C config.boostLevel 1..=31
    pub amp: u8,
    /// C config.masterVol 0..=256
    pub master_vol: u16,
    /// C config.volMacro[10] / comMacro[10]: session-scoped in the port
    /// (C persists them inside FT2.CFG; the port keeps them out of the
    /// serialized layout to stay byte-compatible with C's file)
    pub vol_macro: [u16; 10],
    pub com_macro: [u16; 10],
    /// C config.cfgAudioInterp: 0 none, 1 linear, 2 quadratic, 3 cubic, 4 sinc8, 5 sinc16
    pub interp: u8,
    /// C config.cfgAudioBitDepth: 16 / 32(float)
    pub bit_depth32: bool,
    /// C config.cfgAudioOutputFreq index: 0 44100, 1 48000, 2 96000
    pub out_rate: u8,
    /// C config.cfgAudioInputFreq index
    pub input_rate: u8,
    /// C config.cfgFreqSlides: 0 amiga, 1 linear
    pub freq_slides: u8,
    /// C config.cfgAudioBufferSize index: 0 small, 1 medium, 2 big latency
    pub latency: u8,
    pub precise_bpm: bool,
    pub vol_ramp: bool,
    pub autosave: bool,
    // --- Layout page (C config pattern-layout fields) ---
    pub patt_stretch: bool,
    pub hex_lines: bool,
    pub show_zeroes: bool,
    pub framework: bool,
    pub line_colors: bool,
    pub chan_nums: bool,
    pub show_vol_col: bool,
    pub alt_pattern: bool,
    /// C config.ptnMaxChannels: the radio index 0..3 (4/6/8/12 radio);
    /// the visible count is 2 + ((idx + 1) * 2) per C's formula
    pub max_chans: u8,
    /// C config.ptnFont: 0 capitals, 1 lower, 2 future, 3 bold
    pub font: u8,
    /// C config.scopeStyle: 0 FT2, 1 lined
    pub scope: u8,
    pub mouse: u8,
    pub mouse_busy: u8,
    /// CB_CONF_SOFTWARE_MOUSE (default checked: no HARDWARE_MOUSE flag)
    pub software_mouse: bool,
    /// CB_CONF_ENABLE_CUSTOM_POINTER (default checked: no USE_OS_MOUSE_POINTER)
    pub custom_pointer: bool,
    pub pal_entries: u8,
    /// C palTable[PAL_USER_DEFINED] as edited by the palette editor
    pub user_pal: [[u8; 3]; 16],
    /// C cfg_ColorNum: which entry the RGB scrollers edit (FTC_EditOrder)
    pub pal_edit_sel: u8,
    /// C palContrast[12][2]: desktop/button contrast per palette layout
    pub pal_contrast_table: [[u8; 2]; 12],
    /// C's SB_PAL_CONTRAST bar position: the scrollbar keeps its own pos,
    /// which updatePaletteEditor resets to the selected entry's contrast
    /// (or 0 for non-contrast entries) - dragging moves it even while the
    /// entry cannot store a contrast
    pub pal_contrast_bar_pos: u8,
    /// C config.cfg_StdPalNum: the active GUI palette (preset index 0..11)
    pub active_pal: usize,
    // --- Misc page ---
    pub dir_sort: u8,
    /// C dontShowAgainFlags bit 32: not-yet-applied warning suppressed
    pub dont_show_applied: bool,
    pub samp_cut: bool,
    pub patt_cut: bool,
    pub kill_voices: bool,
    pub file_warn: bool,
    pub window_size: u8,
    pub vsync: bool,
    pub fullscreen: bool,
    pub stretched: bool,
    pub pixel_filter: bool,
    pub multi_rec: bool,
    pub multi_jazz: bool,
    pub multi_edit: bool,
    /// config.recQuant: record quantization on/off (C checkbox)
    pub rec_quant: bool,
    /// config.ptnCutToBuffer: cut operations store the cut data into the
    /// copy buffer (C config checkbox, FT2 default on)
    pub ptn_cut_to_buffer: bool,
    pub rec_keyoff: bool,
    /// config.recQuantRes: 1/2/4/8 tick grid, 16 = row quantization
    pub quantize: u8,
    pub rec_true_insert: bool,
    pub midi_enable: bool,
    pub midi_all_chn: bool,
    pub midi_chn: u8,
    pub midi_transp: i8,
    pub midi_transp_on: bool,
    pub midi_vel_on: bool,
    pub midi_at_on: bool,
    pub midi_sens: u16,
    pub def_mods: String,
    pub def_instrs: String,
    pub def_samps: String,
    pub def_patts: String,
    pub def_tracks: String,
    pub accidental: bool,
    // --- audio device lists (C audio.outputDeviceNames etc.) ---
    pub dev_out: Vec<String>,
    pub dev_out_sel: i32,
    pub dev_out_scroll: i32,
    pub dev_in: Vec<String>,
    pub dev_in_sel: i32,
    pub dev_in_scroll: i32,
    pub midi_devs: Vec<String>,
    pub midi_scroll: i32,
    /// rect of the held button (C pushbutton pressed state)
    pub held: Option<[u16; 4]>,
    /// C scrollBar->state mirror: the config bar id currently pressed so
    /// its fixed thumb draws C's pressed bevel
    pub sb_pressed: Option<u8>,
}

/// C's DEFAULT_AUDIO_DEV_STR (ft2_audioselector.h:5): the list's first
/// entry selects the system default device
pub const DEFAULT_AUDIO_DEV: &str = "(Default Audio Device)";

/// C enumAudioDevices via cpal (the engine plays through the cpal default).
/// C's list leads with the default-device entry (ft2_audioselector.c:64) and
/// shows human-readable device names, so the first row is C's default string
/// followed by each cpal device description name.
pub fn enumerate_devices() -> (Vec<String>, Vec<String>, Vec<String>) {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let mut out = vec![DEFAULT_AUDIO_DEV.to_string()];
    if let Ok(devs) = host.output_devices() {
        for d in devs {
            if let Ok(desc) = d.description() {
                out.push(desc.name().to_string());
            }
        }
    }
    let mut inp = vec![DEFAULT_AUDIO_DEV.to_string()];
    if let Ok(devs) = host.input_devices() {
        for d in devs {
            if let Ok(desc) = d.description() {
                let n = desc.name().to_string();
                // C's SDL audio list never shows the PulseAudio monitor
                // sources; they are loopback taps, not recording inputs
                if n.starts_with("Monitor of ") {
                    continue;
                }
                inp.push(n);
            }
        }
    }
    (out, inp, midi_input_ports())
}

/// C rtmidi enumerates the ALSA sequencer input ports; midir walks the same
/// port list, so the Config MIDI page shows what aconnect shows (at least
/// the kernel's Midi Through client).
pub fn midi_input_ports() -> Vec<String> {
    let Ok(mi) = midir::MidiInput::new("FT2 clone") else {
        return Vec::new();
    };
    mi.ports().iter().filter_map(|p| mi.port_name(p).ok()).collect()
}

impl Default for ConfigState {
    fn default() -> Self {
        Self {
            screen: SCREEN_AUDIO,
            amp: 1, // C template boostLevel byte 0 clamps to 1
            master_vol: 256,
            vol_macro: [0; 10],
            com_macro: [0; 10],
            interp: 1,
            bit_depth32: true,
            out_rate: 1, // C DEFAULT_AUDIO_FREQ 48000
            input_rate: 1,
            freq_slides: 1,
            latency: 1,
            precise_bpm: false,
            vol_ramp: true,
            autosave: true,
            patt_stretch: false,
            hex_lines: true,
            show_zeroes: false,
            framework: true,
            line_colors: true,
            chan_nums: true,
            show_vol_col: true,
            alt_pattern: true,
            max_chans: 2,
            font: 0,
            scope: 1, // C template byte 222 has LINED_SCOPES
            mouse: 0,
            mouse_busy: 0,
            software_mouse: false, // C template specialFlags2 has HARDWARE_MOUSE
            custom_pointer: true,
            pal_entries: 0,
            user_pal: crate::gfxdata::PAL_TABLE11,
            pal_edit_sel: 0,
            pal_contrast_table: PAL_CONTRAST_DEFAULT,
            pal_contrast_bar_pos: 0,
            active_pal: crate::gfxdata::DEFAULT_PAL_NUM,
            dir_sort: 0,
            dont_show_applied: false,
            samp_cut: true,
            patt_cut: true,
            kill_voices: true,
            file_warn: true,
            window_size: 0,
            vsync: false,
            fullscreen: false,
            stretched: false,
            pixel_filter: false,
            multi_rec: false,
            multi_jazz: true,
            multi_edit: false,
            rec_quant: true,
            ptn_cut_to_buffer: true,
            rec_keyoff: true,
            quantize: 16,
            rec_true_insert: false,
            midi_enable: true,
            midi_all_chn: false,
            midi_chn: 1,
            midi_transp: 0,
            midi_transp_on: true,
            midi_vel_on: true,
            midi_at_on: false,
            midi_sens: 100,
            def_mods: String::new(),
            def_instrs: String::new(),
            def_samps: String::new(),
            def_patts: String::new(),
            def_tracks: String::new(),
            accidental: false,
            dev_out: Vec::new(),
            dev_out_sel: -1,
            dev_out_scroll: 0,
            dev_in: Vec::new(),
            dev_in_sel: -1,
            dev_in_scroll: 0,
            midi_devs: Vec::new(),
            midi_scroll: 0,
            held: None,
            sb_pressed: None,
        }
    }
}

const B_RESET: PushButton = PushButton {
    x: 3,
    y: 104,
    w: 104,
    h: 16,
    cap1: "Reset config",
    cap2: None,
};
const B_LOAD: PushButton = PushButton {
    x: 3,
    y: 121,
    w: 104,
    h: 16,
    cap1: "Load config",
    cap2: None,
};
const B_SAVE: PushButton = PushButton {
    x: 3,
    y: 138,
    w: 104,
    h: 16,
    cap1: "Save config",
    cap2: None,
};
const B_EXIT: PushButton = PushButton {
    x: 3,
    y: 155,
    w: 104,
    h: 16,
    cap1: "Exit",
    cap2: None,
};

/// C drawConfigScreen: left panel + the selected page.
pub fn draw_config(v: &mut Video, st: &ConfigState, dir_edit: Option<(usize, usize)>, dir_mark: Option<(usize, usize)>, cc: &mut Option<usize>) {
    draw_framework(v, 0, 0, 110, 173, true);

    v.text_out_shadow(Font::Font1, 4, 4, PAL_FORGRND, PAL_DESKTOP, "Configuration:");
    let screens = ["Audio", "Layout", "Miscellaneous", "MIDI input"];
    let sy = [18, 34, 50, 66];
    let sw = [48, 57, 97, 72];
    for (i, label) in screens.iter().enumerate() {
        blit_radio(
            v,
            5,
            sy[i],
            st.screen as usize == i,
            crate::framework::rect_held(st.held, [5, sy[i] as u16, sw[i] as u16, 11]),
        );
        v.text_out_shadow(Font::Font1, 21, sy[i] + 1, PAL_FORGRND, PAL_DESKTOP, label);
    }

    blit_checkbox(v, 3, 91, st.autosave, crate::framework::rect_held(st.held, [3, 91, 77, 12]));
    v.text_out_shadow(Font::Font1, 20, 93, PAL_FORGRND, PAL_DESKTOP, "Auto save");

    let held = st.held;
    let hb = |r: Option<[u16; 4]>, b: &PushButton| -> bool {
        match r {
            Some([x, y, w, h]) => x == b.x && y == b.y && w == b.w && h == b.h,
            None => false,
        }
    };
    for b in [&B_RESET, &B_LOAD, &B_SAVE, &B_EXIT] {
        draw_push_button(v, b, hb(held, b));
    }

    match st.screen {
        SCREEN_LAYOUT => draw_layout_page(v, st),
        SCREEN_MISC => draw_misc_page(v, st, dir_edit, dir_mark, cc),
        SCREEN_MIDI => draw_midi_page(v, st),
        _ => draw_audio_page(v, st),
    }
}

/// C showConfigScreen CONFIG_SCREEN_AUDIO branch.
fn draw_audio_page(v: &mut Video, st: &ConfigState) {
    draw_framework(v, 110, 0, 276, 87, true);
    draw_framework(v, 110, 87, 276, 86, true);
    draw_framework(v, 386, 0, 133, 44, true);
    draw_framework(v, 386, 44, 133, 29, true);
    draw_framework(v, 386, 73, 133, 100, true);
    draw_framework(v, 519, 0, 113, 58, true);
    draw_framework(v, 519, 102, 113, 71, true);
    draw_framework(v, 519, 58, 113, 44, true);
    // AUDIO_SELECTORS_BOX_WIDTH 247 (ft2_audioselector.h)
    draw_framework(v, 112, 16, 251, 69, false);
    draw_framework(v, 112, 103, 251, 47, false);

    v.text_out_shadow(Font::Font1, 114, 4, PAL_FORGRND, PAL_DESKTOP, "Audio output devices:");
    v.text_out_shadow(Font::Font1, 114, 91, PAL_FORGRND, PAL_DESKTOP, "Audio input devices (sampling):");
    v.text_out_shadow(Font::Font1, 114, 157, PAL_FORGRND, PAL_DESKTOP, "Input rate:");
    v.text_out_shadow(Font::Font1, 194, 157, PAL_FORGRND, PAL_DESKTOP, "44.1kHz");
    v.text_out_shadow(Font::Font1, 265, 157, PAL_FORGRND, PAL_DESKTOP, "48.0kHz");
    v.text_out_shadow(Font::Font1, 336, 157, PAL_FORGRND, PAL_DESKTOP, "96.0kHz");

    // latency radios
    let lat = ["Smaller latency", "Medium latency", "Bigger latency"];
    let lat_y = [2, 16, 30];
    let lw = [104, 104, 99];
    for (i, l) in lat.iter().enumerate() {
        blit_radio(
            v,
            390,
            lat_y[i],
            st.latency as usize == i,
            crate::framework::rect_held(st.held, [390, lat_y[i] as u16, lw[i] as u16, 12]),
        );
        v.text_out_shadow(Font::Font1, 405, lat_y[i] + 1, PAL_FORGRND, PAL_DESKTOP, l);
    }

    // bit depth radios, under C's group label at (390,47)
    v.text_out_shadow(Font::Font1, 390, 47, PAL_FORGRND, PAL_DESKTOP, "Audio bit depth:");
    blit_radio(v, 390, 59, !st.bit_depth32, crate::framework::rect_held(st.held, [390, 59, 51, 12]));
    v.text_out_shadow(Font::Font1, 405, 60, PAL_FORGRND, PAL_DESKTOP, "16-bit");
    blit_radio(v, 453, 59, st.bit_depth32, crate::framework::rect_held(st.held, [453, 59, 51, 12]));
    v.text_out_shadow(Font::Font1, 468, 60, PAL_FORGRND, PAL_DESKTOP, "32-bit");

    // interpolation radios
    let itp = [
        "No interpolation",
        "Linear (FT2)",
        "Quadratic spline",
        "Cubic spline",
        "Sinc (8 point)",
        "Sinc (16 point)",
    ];
    for (i, l) in itp.iter().enumerate() {
        blit_radio(
            v,
            390,
            75 + i * 14,
            st.interp as usize == i,
            crate::framework::rect_held(st.held, [390, (75 + i * 14) as u16, 100, 12]),
        );
        v.text_out_shadow(Font::Font1, 406, 76 + i * 14, PAL_FORGRND, PAL_DESKTOP, l);
    }
    blit_checkbox(v, 389, 158, st.precise_bpm, crate::framework::rect_held(st.held, [389, 158, 121, 12]));
    v.text_out_shadow(Font::Font1, 389 + 16, 160, PAL_FORGRND, PAL_DESKTOP, "More precise BPM");

    // output rate radios, under C's group label at (523,3)
    v.text_out_shadow(Font::Font1, 523, 3, PAL_FORGRND, PAL_DESKTOP, "Audio output rate:");
    let rates = ["44100Hz", "48000Hz", "96000Hz"];
    for (i, l) in rates.iter().enumerate() {
        blit_radio(
            v,
            523,
            16 + i * 14,
            st.out_rate as usize == i,
            crate::framework::rect_held(st.held, [523, (16 + i * 14) as u16, 65, 12]),
        );
        v.text_out_shadow(Font::Font1, 538, 17 + i * 14, PAL_FORGRND, PAL_DESKTOP, l);
    }

    // frequency slides radios, under C's group label at (523,61)
    v.text_out_shadow(Font::Font1, 523, 61, PAL_FORGRND, PAL_DESKTOP, "Frequency slides:");
    blit_radio(v, 523, 74, st.freq_slides == 0, crate::framework::rect_held(st.held, [523, 74, 49, 12]));
    v.text_out_shadow(Font::Font1, 538, 75, PAL_FORGRND, PAL_DESKTOP, "Amiga");
    blit_radio(v, 523, 88, st.freq_slides == 1, crate::framework::rect_held(st.held, [523, 88, 107, 12]));
    v.text_out_shadow(Font::Font1, 538, 89, PAL_FORGRND, PAL_DESKTOP, "Linear (default)");

    // amplification + master volume readouts (C configDrawAmp/configDrawMasterVol)
    v.text_out_shadow(Font::Font1, 523, 105, PAL_FORGRND, PAL_DESKTOP, "Amplification:");
    v.char_out_shadow(Font::Font1, 621, 105, PAL_FORGRND, PAL_DESKTOP, b'x');
    v.text_out_fixed(Font::Font1, 607, 105, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", st.amp));
    v.text_out_shadow(Font::Font1, 523, 133, PAL_FORGRND, PAL_DESKTOP, "Master vol.:");
    v.fill_rect(607, 133, 20, 8, PAL_DESKTOP);
    v.text_out_fixed(Font::Font1, 607, 133, PAL_FORGRND, PAL_DESKTOP, &format!("{:3}", st.master_vol));

    blit_checkbox(v, 522, 158, st.vol_ramp, crate::framework::rect_held(st.held, [522, 158, 106, 12]));
    v.text_out_shadow(Font::Font1, 538, 160, PAL_FORGRND, PAL_DESKTOP, "Volume ramping");

    // C: Re-scan button + device list arrows + dynamic scrollbars
    let hb = |r: [u16; 4]| -> bool {
        match st.held {
            Some([x, y, w, h]) => x == r[0] && y == r[1] && w == r[2] && h == r[3],
            None => false,
        }
    };
    draw_push_button(
        v,
        &PushButton {
            x: 326,
            y: 2,
            w: 57,
            h: 13,
            cap1: "Re-scan",
            cap2: None,
        },
        hb([326, 2, 57, 13]),
    );
    for (x, y, cap) in [(365, 16, "\x01"), (365, 72, "\x02"), (365, 103, "\x01"), (365, 137, "\x02")] {
        draw_push_button(
            v,
            &PushButton {
                x,
                y,
                w: 18,
                h: 13,
                cap1: cap,
                cap2: None,
            },
            hb([x, y, 18, 13]),
        );
    }
    // device lists (C drawAudioOutputList/drawAudioInputList): 6 + 4 rows of
    // 11px, selection = PAL_BOXSLCT band, names clipped to the box
    v.fill_rect(114, 18, 247, 66, 0);
    if st.dev_out.is_empty() {
        v.text_out(Font::Font1, 114, 18, PAL_FORGRND, "No audio output devices found!");
    } else {
        for i in 0..6usize {
            let e = st.dev_out_scroll as usize + i;
            if e >= st.dev_out.len() {
                break;
            }
            let y = 18 + i * 11;
            if st.dev_out_sel as usize == e {
                v.fill_rect(114, y, 247, 10, crate::video::PAL_BOXSLCT);
            }
            let name = st.dev_out[e].chars().take(38).collect::<String>();
            v.text_out(Font::Font1, 114, y, PAL_FORGRND, &name);
        }
    }
    v.fill_rect(114, 105, 247, 44, 0);
    if st.dev_in.is_empty() {
        v.text_out(Font::Font1, 114, 105, PAL_FORGRND, "No audio input devices found!");
    } else {
        for i in 0..4usize {
            let e = st.dev_in_scroll as usize + i;
            if e >= st.dev_in.len() {
                break;
            }
            let y = 105 + i * 11;
            if st.dev_in_sel as usize == e {
                v.fill_rect(114, y, 247, 10, crate::video::PAL_BOXSLCT);
            }
            let name = st.dev_in[e].chars().take(38).collect::<String>();
            v.text_out(Font::Font1, 114, y, PAL_FORGRND, &name);
        }
    }
    crate::framework::draw_scrollbar_v(v, 365, 29, 18, 43, 6, st.dev_out.len().max(1) as u32, st.dev_out_scroll.max(0) as u32);
    crate::framework::draw_scrollbar_v(v, 365, 116, 18, 21, 4, st.dev_in.len().max(1) as u32, st.dev_in_scroll.max(0) as u32);
    // input rate radios (C RB_GROUP_CONFIG_AUDIO_INPUT_FREQ)
    for i in 0..3usize {
        blit_radio(
            v,
            [180, 251, 322][i],
            156,
            st.input_rate as usize == i,
            crate::framework::rect_held(st.held, [[180u16, 251, 322][i], 156, 60, 12]),
        );
    }
    // amp + master volume horizontal scrollbars (fixed thumb)
    draw_hscroll(v, 543, 117, 65, 13, st.amp as i32 - 1, 31, 31, st.sb_pressed == Some(2));
    draw_hscroll(v, 543, 143, 65, 13, st.master_vol as i32, 256, 256, st.sb_pressed == Some(3));
    // amp/master-vol arrows
    for (x, y, cap) in [(522, 117, "\x03"), (608, 117, "\x04"), (522, 143, "\x03"), (608, 143, "\x04")] {
        draw_push_button(
            v,
            &PushButton {
                x,
                y,
                w: 21,
                h: 13,
                cap1: cap,
                cap2: None,
            },
            hb([x, y, 21, 13]),
        );
    }
}

/// C setScrollBarThumbCoords fixed-thumb horizontal placement for the
/// amp/master-vol dials: FIXED_THUMB_SIZE wide, x = (w - thumb) * pos / end
/// rounded, clamped and shrunk inside the bar like C's drawScrollBar.
#[allow(clippy::too_many_arguments)]
fn draw_hscroll(v: &mut Video, x: usize, y: usize, w: usize, h: usize, pos: i32, end: i32, max: i32, pressed: bool) {
    let _ = max;
    crate::framework::draw_scrollbar_fixed_h(v, x, y, w, h, pos, end, pressed);
}

/// C showConfigScreen CONFIG_SCREEN_LAYOUT branch (chrome + labels; the
/// layout widgets are not wired yet).
fn draw_layout_page(v: &mut Video, st: &ConfigState) {
    draw_framework(v, 110, 0, 142, 106, true);
    draw_framework(v, 252, 0, 142, 98, true);
    draw_framework(v, 394, 0, 238, 86, true);
    draw_framework(v, 110, 106, 142, 67, true);
    draw_framework(v, 252, 98, 142, 45, true);
    draw_framework(v, 394, 86, 238, 87, true);
    draw_framework(v, 252, 143, 142, 30, true);

    v.text_out_shadow(Font::Font1, 114, 109, PAL_FORGRND, PAL_DESKTOP, "Mouse shape:");
    v.text_out_shadow(Font::Font1, 130, 121, PAL_FORGRND, PAL_DESKTOP, "Nice");
    v.text_out_shadow(Font::Font1, 194, 121, PAL_FORGRND, PAL_DESKTOP, "Ugly");
    v.text_out_shadow(Font::Font1, 130, 135, PAL_FORGRND, PAL_DESKTOP, "Awful");
    v.text_out_shadow(Font::Font1, 194, 135, PAL_FORGRND, PAL_DESKTOP, "Usable");
    v.text_out_shadow(Font::Font1, 114, 148, PAL_FORGRND, PAL_DESKTOP, "Mouse busy shape:");
    v.text_out_shadow(Font::Font1, 130, 160, PAL_FORGRND, PAL_DESKTOP, "Vogue");
    v.text_out_shadow(Font::Font1, 194, 160, PAL_FORGRND, PAL_DESKTOP, "Mr. H");
    v.text_out_shadow(Font::Font1, 114, 3, PAL_FORGRND, PAL_DESKTOP, "Pattern layout:");
    v.text_out_shadow(Font::Font1, 130, 16, PAL_FORGRND, PAL_DESKTOP, "Pattern stretch");
    v.text_out_shadow(Font::Font1, 130, 29, PAL_FORGRND, PAL_DESKTOP, "Hex line numbers");
    v.text_out_shadow(Font::Font1, 130, 42, PAL_FORGRND, PAL_DESKTOP, "Accidential");
    v.text_out_shadow(Font::Font1, 130, 55, PAL_FORGRND, PAL_DESKTOP, "Show zeroes");
    v.text_out_shadow(Font::Font1, 130, 68, PAL_FORGRND, PAL_DESKTOP, "Framework");
    v.text_out_shadow(Font::Font1, 130, 81, PAL_FORGRND, PAL_DESKTOP, "Line number colors");
    v.text_out_shadow(Font::Font1, 130, 94, PAL_FORGRND, PAL_DESKTOP, "Channel numbering");
    v.text_out_shadow(Font::Font1, 256, 3, PAL_FORGRND, PAL_DESKTOP, "Pattern modes:");
    v.text_out_shadow(Font::Font1, 271, 16, PAL_FORGRND, PAL_DESKTOP, "Show volume column");
    v.text_out_shadow(Font::Font1, 256, 30, PAL_FORGRND, PAL_DESKTOP, "Maximum visible chn.:");
    v.text_out_shadow(Font::Font1, 272, 43, PAL_FORGRND, PAL_DESKTOP, "4 channels");
    v.text_out_shadow(Font::Font1, 272, 57, PAL_FORGRND, PAL_DESKTOP, "6 channels");
    v.text_out_shadow(Font::Font1, 272, 71, PAL_FORGRND, PAL_DESKTOP, "8 channels");
    v.text_out_shadow(Font::Font1, 272, 85, PAL_FORGRND, PAL_DESKTOP, "12 channels");
    v.text_out_shadow(Font::Font1, 257, 101, PAL_FORGRND, PAL_DESKTOP, "Pattern font:");
    v.text_out_shadow(Font::Font1, 272, 115, PAL_FORGRND, PAL_DESKTOP, "Capitals");
    v.text_out_shadow(Font::Font1, 338, 114, PAL_FORGRND, PAL_DESKTOP, "Lower-c.");
    v.text_out_shadow(Font::Font1, 272, 130, PAL_FORGRND, PAL_DESKTOP, "Future");
    v.text_out_shadow(Font::Font1, 338, 129, PAL_FORGRND, PAL_DESKTOP, "Bold");
    v.text_out_shadow(Font::Font1, 256, 146, PAL_FORGRND, PAL_DESKTOP, "Scopes:");
    v.text_out_shadow(Font::Font1, 319, 146, PAL_FORGRND, PAL_DESKTOP, "FT2");
    v.text_out_shadow(Font::Font1, 360, 146, PAL_FORGRND, PAL_DESKTOP, "Lined");

    layout_widgets(v, st);
}

/// C showConfigScreen CONFIG_SCREEN_LAYOUT widgets (checkboxes/radios from
/// the ft2_checkboxes.c / ft2_radiobuttons.c tables).
fn layout_widgets(v: &mut Video, st: &ConfigState) {
    let checks = [
        (113, 14, 108, 12, st.patt_stretch),
        (113, 27, 117, 12, st.hex_lines),
        (113, 40, 81, 12, st.accidental),
        (113, 53, 92, 12, st.show_zeroes),
        (113, 66, 81, 12, st.framework),
        (113, 79, 128, 12, st.line_colors),
        (113, 92, 126, 12, st.chan_nums),
        (255, 14, 136, 12, st.show_vol_col),
        (237, 108, 13, 12, st.custom_pointer),
        (255, 158, 111, 12, st.software_mouse),
    ];
    for (x, y, w, h, on) in checks {
        blit_checkbox(v, x, y, on, crate::framework::rect_held(st.held, [x as u16, y as u16, w as u16, h as u16]));
    }
    let radios = [
        (115, 120, 41, 11, st.mouse == 0),
        (178, 120, 41, 11, st.mouse == 1),
        (115, 134, 47, 11, st.mouse == 2),
        (178, 134, 55, 11, st.mouse == 3),
        (115, 159, 51, 11, st.mouse_busy == 2),
        (178, 159, 45, 11, st.mouse_busy == 0),
        (305, 145, 38, 11, st.scope == 0),
        (346, 145, 46, 11, st.scope == 1),
        (257, 42, 78, 11, st.max_chans == 0),
        (257, 56, 78, 11, st.max_chans == 1),
        (257, 70, 78, 11, st.max_chans == 2),
        (257, 84, 85, 11, st.max_chans == 3),
        (257, 114, 62, 11, st.font == 0),
        (323, 114, 68, 11, st.font == 1),
        (257, 129, 54, 11, st.font == 2),
        (323, 129, 40, 11, st.font == 3),
    ];
    for (x, y, w, h, on) in radios {
        blit_radio(v, x, y, on, crate::framework::rect_held(st.held, [x as u16, y as u16, w as u16, h as u16]));
    }
    // palette entry colors + presets (C RB_GROUP_CONFIG_PAL_ENTRIES/PRESET)
    let pal_labels = ["Pattern text", "Block mark", "Text on block", "Mouse", "Desktop", "Buttons"];
    for (i, l) in pal_labels.iter().enumerate() {
        blit_radio(
            v,
            399,
            2 + i * 14,
            st.pal_entries as usize == i,
            crate::framework::rect_held(st.held, [399, (2 + i * 14) as u16, 90, 11]),
        );
        v.text_out_shadow(Font::Font1, 414, 3 + i * 14, PAL_FORGRND, PAL_DESKTOP, l);
    }
    // C's 12 built-in theme presets (showPaletteEditor presets)
    let presets = [
        "Arctic",
        "LiTHe dark",
        "Aurora Borealis",
        "Rose",
        "Blues",
        "Dark mode",
        "Gold",
        "Violent",
        "Heavy Metal",
        "Why colors?",
        "Jungle",
        "User defined",
    ];
    for i in 0..12usize {
        let x = if i % 2 == 0 { 399 } else { 512 };
        let y = 89 + (i / 2) * 14;
        blit_radio(
            v,
            x,
            y,
            PRESET_PAL[i] == st.active_pal,
            crate::framework::rect_held(st.held, [x as u16, y as u16, PRESET_RECT_W[i], 11]),
        );
        let lx = if i % 2 == 0 { 414 } else { 528 };
        v.text_out_shadow(Font::Font1, lx, 90 + (i / 2) * 14, PAL_FORGRND, PAL_DESKTOP, presets[i]);
    }
    v.text_out_shadow(Font::Font1, 272, 160, PAL_FORGRND, PAL_DESKTOP, "Software mouse");

    // C showPaletteEditor runs unconditionally on the layout page (ft2_config.c:1283);
    // the edits stay guarded by paletteDragMoved's okBox paths
    draw_palette_editor(v, st);
}

/// C showPaletteEditor: R/G/B scrollers + arrows over the live palette
/// entry; updatePaletteEditor reads palTable[cfg_StdPalNum], so the bars
/// mirror the selected theme even when it is not the user palette
/// C's palette-editor arrows (ft2_pushbuttons.c:352-359)
pub const CFG_PALETTE_ARROWS: [PushButton; 8] = [
    PushButton {
        x: 513,
        y: 15,
        w: 23,
        h: 13,
        cap1: "\x03",
        cap2: None,
    },
    PushButton {
        x: 606,
        y: 15,
        w: 23,
        h: 13,
        cap1: "\x04",
        cap2: None,
    },
    PushButton {
        x: 513,
        y: 29,
        w: 23,
        h: 13,
        cap1: "\x03",
        cap2: None,
    },
    PushButton {
        x: 606,
        y: 29,
        w: 23,
        h: 13,
        cap1: "\x04",
        cap2: None,
    },
    PushButton {
        x: 513,
        y: 43,
        w: 23,
        h: 13,
        cap1: "\x03",
        cap2: None,
    },
    PushButton {
        x: 606,
        y: 43,
        w: 23,
        h: 13,
        cap1: "\x04",
        cap2: None,
    },
    PushButton {
        x: 513,
        y: 71,
        w: 23,
        h: 13,
        cap1: "\x03",
        cap2: None,
    },
    PushButton {
        x: 606,
        y: 71,
        w: 23,
        h: 13,
        cap1: "\x04",
        cap2: None,
    },
];

/// C's midi-page nudge arrows (ft2_pushbuttons.c:363-370)
pub const CFG_NUDGE_ARROWS: [PushButton; 8] = [
    PushButton {
        x: 370,
        y: 120,
        w: 18,
        h: 13,
        cap1: "\x01",
        cap2: None,
    },
    PushButton {
        x: 387,
        y: 120,
        w: 18,
        h: 13,
        cap1: "\x02",
        cap2: None,
    },
    PushButton {
        x: 594,
        y: 106,
        w: 18,
        h: 13,
        cap1: "\x01",
        cap2: None,
    },
    PushButton {
        x: 611,
        y: 106,
        w: 18,
        h: 13,
        cap1: "\x02",
        cap2: None,
    },
    PushButton {
        x: 594,
        y: 120,
        w: 18,
        h: 13,
        cap1: "\x01",
        cap2: None,
    },
    PushButton {
        x: 611,
        y: 120,
        w: 18,
        h: 13,
        cap1: "\x02",
        cap2: None,
    },
    PushButton {
        x: 556,
        y: 158,
        w: 22,
        h: 13,
        cap1: "\x03",
        cap2: None,
    },
    PushButton {
        x: 607,
        y: 158,
        w: 22,
        h: 13,
        cap1: "\x04",
        cap2: None,
    },
];

fn draw_palette_editor(v: &mut Video, st: &ConfigState) {
    let sel = st.pal_edit_sel as usize;
    let cur = if st.active_pal == 11 {
        st.user_pal[FTC_EDIT_ORDER[sel]]
    } else {
        crate::video::pal_table(st.active_pal)[FTC_EDIT_ORDER[sel]]
    };
    // C drawCurrentPaletteColor: label + hex readout + entry swatch
    v.text_out_shadow(Font::Font1, 516, 3, PAL_FORGRND, PAL_DESKTOP, "Palette:");
    let r8 = crate::video::color6_to_8(cur[0]);
    let g8 = crate::video::color6_to_8(cur[1]);
    let b8 = crate::video::color6_to_8(cur[2]);
    v.hex_out_bg(573, 3, PAL_FORGRND, PAL_DESKTOP, ((r8 as u32) << 16) | ((g8 as u32) << 8) | b8 as u32, 6);
    v.fill_rect(616, 2, 12, 10, 0);
    v.fill_rect(617, 3, 10, 8, FTC_EDIT_ORDER[sel] as u8);
    v.char_out_shadow(Font::Font1, 503, 17, PAL_FORGRND, PAL_DESKTOP, b'R');
    v.char_out_shadow(Font::Font1, 503, 31, PAL_FORGRND, PAL_DESKTOP, b'G');
    v.char_out_shadow(Font::Font1, 503, 45, PAL_FORGRND, PAL_DESKTOP, b'B');
    draw_hscroll_fixed(v, 536, 15, 70, 13, cur[0] as i32, 0, 63, st.sb_pressed == Some(4));
    draw_hscroll_fixed(v, 536, 29, 70, 13, cur[1] as i32, 0, 63, st.sb_pressed == Some(5));
    draw_hscroll_fixed(v, 536, 43, 70, 13, cur[2] as i32, 0, 63, st.sb_pressed == Some(6));
    for b in CFG_PALETTE_ARROWS {
        draw_push_button(v, &b, crate::framework::btn_is_held(st.held, &b));
    }
    // C showPaletteEditor: the contrast row
    v.text_out_shadow(Font::Font1, 516, 59, PAL_FORGRND, PAL_DESKTOP, "Contrast:");
    draw_hscroll_fixed(v, 536, 71, 70, 13, st.pal_contrast_bar_pos as i32, 0, 100, st.sb_pressed == Some(7));
}

/// C palContrast (ft2_palette.c:18)
pub const PAL_CONTRAST_DEFAULT: [[u8; 2]; 12] = [
    [59, 55],
    [59, 53],
    [56, 59],
    [68, 55],
    [57, 59],
    [48, 55],
    [66, 62],
    [68, 57],
    [58, 42],
    [57, 55],
    [62, 57],
    [52, 57],
];

/// C scaleOrder (ft2_palette.c:16): the three shades a contrast value derives
pub const PAL_SCALE_ORDER: [usize; 3] = [8, 4, 9];

/// C FTC_EditOrder: the framebuffer palette index each entry radio edits
pub const FTC_EDIT_ORDER: [usize; 6] = [1, 2, 3, 12, 4, 6];

/// C showColorErrorMsg / showMouseColorErrorMsg guards
pub fn pal_edit_guard(st: &ConfigState) -> Option<&'static str> {
    if st.active_pal != 11 {
        return Some("Default colors cannot be modified.");
    }
    if st.pal_edit_sel == 3 && !st.software_mouse {
        return Some("Mouse color can only be changed when \"Software mouse\" is enabled.");
    }
    None
}

/// C paletteDragMoved's contrast branch: derive the three desktop/button
/// shades from the edited color with C's fPalPow curve
pub fn pal_apply_shades(st: &mut ConfigState) {
    if st.active_pal != 11 {
        return;
    }
    let sel = st.pal_edit_sel as usize;
    if !(4..=5).contains(&sel) {
        return;
    }
    let contrast = st.pal_contrast_table[st.active_pal][sel - 4];
    let y = (contrast as f32) * (1.0f32 / 40.0f32);
    // C paletteDragMoved shades from the entry color itself, i.e.
    // palTable[layout][FTC_EditOrder[cfg_ColorNum]], not the radio slot
    let [fr, fg, fb] = st.user_pal[FTC_EDIT_ORDER[sel]];
    for (i, &pal_ix) in PAL_SCALE_ORDER.iter().take(3).enumerate() {
        let x = ((i + 1) as f32) * 0.5f32;
        let mul = if y == 1.0 {
            x
        } else {
            let mut yy = y * (x.abs().ln());
            yy = yy.clamp(-86.0, 86.0);
            yy.exp()
        };
        let r6 = ((fr as f32 * mul) + 0.5f32) as i32;
        let g6 = ((fg as f32 * mul) + 0.5f32) as i32;
        let b6 = ((fb as f32 * mul) + 0.5f32) as i32;
        let pal = pal_ix + (sel - 4) * 2;
        st.user_pal[pal] = [r6.clamp(0, 63) as u8, g6.clamp(0, 63) as u8, b6.clamp(0, 63) as u8];
    }
}

impl ConfigState {
    /// C config.audioFreq's three legal values in radio order
    /// C's formula: ui.maxVisibleChannels = 2 + ((ptnMaxChannels + 1) * 2)
    pub fn max_chans_visible(&self) -> u8 {
        2 + ((self.max_chans + 1) * 2)
    }

    /// C getMaxVisibleChannels (ft2_pattern_ed.c:99): ptnShowVolColumn picks
    /// maxVisibleChans1 {4,6,8,8} over maxVisibleChans2 {4,6,8,12}; the
    /// channel-scrollbar gate and numChannelsShown both use this value
    pub fn max_chans_gate(&self) -> u8 {
        if self.show_vol_col {
            [4u8, 6, 8, 8][self.max_chans as usize & 3]
        } else {
            [4u8, 6, 8, 12][self.max_chans as usize & 3]
        }
    }

    pub fn out_rate_hz(&self) -> u32 {
        [44100u32, 48000, 96000][(self.out_rate as usize) % 3]
    }

    /// C's latency radio buffsize bits: smaller 512, medium 1024, bigger 2048
    pub fn buffer_samples(&self) -> u32 {
        [512u32, 1024, 2048][(self.latency as usize) % 3]
    }

    /// UI preset index whose palTable slot is active (C checkRadioButton by
    /// cfg_StdPalNum)
    /// C cfg_Contrast for the selected entry (0 unless desktop/buttons)
    /// C updatePaletteEditor: the contrast scrollbar's pos follows the
    /// selected entry - the stored contrast for entries 4/5, zero otherwise
    pub fn reset_contrast_bar(&mut self) {
        let sel = self.pal_edit_sel as usize;
        self.pal_contrast_bar_pos = if (4..=5).contains(&sel) {
            self.pal_contrast_table[self.active_pal][sel - 4]
        } else {
            0
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hscroll_fixed(v: &mut Video, x: usize, y: usize, w: usize, h: usize, pos: i32, min: i32, max: i32, pressed: bool) {
    let _ = min;
    crate::framework::draw_scrollbar_fixed_h(v, x, y, w, h, pos, max, pressed);
}

/// C showConfigScreen CONFIG_SCREEN_MISCELLANEOUS branch.
fn draw_misc_page(v: &mut Video, st: &ConfigState, dir_edit: Option<(usize, usize)>, dir_mark: Option<(usize, usize)>, cc: &mut Option<usize>) {
    draw_framework(v, 110, 0, 99, 43, true);
    draw_framework(v, 209, 0, 199, 55, true);
    draw_framework(v, 408, 0, 224, 91, true);
    draw_framework(v, 110, 43, 99, 57, true);
    draw_framework(v, 209, 55, 199, 102, true);
    draw_framework(v, 408, 91, 224, 82, true);
    draw_framework(v, 110, 100, 99, 73, true);
    draw_framework(v, 209, 157, 199, 16, true);
    for y in [15, 30, 45, 60, 75] {
        draw_framework(v, 485, y, 145, 14, false);
    }

    v.text_out_shadow(Font::Font1, 114, 3, PAL_FORGRND, PAL_DESKTOP, "Dir. sorting pri.:");
    v.text_out_shadow(Font::Font1, 130, 16, PAL_FORGRND, PAL_DESKTOP, "Extension");
    v.text_out_shadow(Font::Font1, 130, 30, PAL_FORGRND, PAL_DESKTOP, "Filename");
    v.text_out_shadow(Font::Font1, 228, 4, PAL_FORGRND, PAL_DESKTOP, "Sample \"cut to buffer\"");
    v.text_out_shadow(Font::Font1, 228, 17, PAL_FORGRND, PAL_DESKTOP, "Pattern \"cut to buffer\"");
    v.text_out_shadow(Font::Font1, 228, 30, PAL_FORGRND, PAL_DESKTOP, "Kill voices at music stop");
    v.text_out_shadow(Font::Font1, 228, 43, PAL_FORGRND, PAL_DESKTOP, "File-overwrite warning");
    v.text_out_shadow(Font::Font1, 464, 3, PAL_FORGRND, PAL_DESKTOP, "Default directories:");
    v.text_out_shadow(Font::Font1, 413, 17, PAL_FORGRND, PAL_DESKTOP, "Modules");
    v.text_out_shadow(Font::Font1, 413, 32, PAL_FORGRND, PAL_DESKTOP, "Instruments");
    v.text_out_shadow(Font::Font1, 413, 47, PAL_FORGRND, PAL_DESKTOP, "Samples");
    v.text_out_shadow(Font::Font1, 413, 62, PAL_FORGRND, PAL_DESKTOP, "Patterns");
    v.text_out_shadow(Font::Font1, 413, 77, PAL_FORGRND, PAL_DESKTOP, "Tracks");
    v.text_out_shadow(Font::Font1, 114, 46, PAL_FORGRND, PAL_DESKTOP, "Window size:");
    v.text_out_shadow(Font::Font1, 130, 59, PAL_FORGRND, PAL_DESKTOP, "Auto fit");
    v.text_out_shadow(Font::Font1, 130, 73, PAL_FORGRND, PAL_DESKTOP, "1x");
    v.text_out_shadow(Font::Font1, 172, 73, PAL_FORGRND, PAL_DESKTOP, "3x");
    v.text_out_shadow(Font::Font1, 130, 87, PAL_FORGRND, PAL_DESKTOP, "2x");
    v.text_out_shadow(Font::Font1, 172, 87, PAL_FORGRND, PAL_DESKTOP, "4x");
    v.text_out_shadow(Font::Font1, 114, 103, PAL_FORGRND, PAL_DESKTOP, "Video settings:");
    v.text_out_shadow(Font::Font1, 130, 117, PAL_FORGRND, PAL_DESKTOP, "VSync off");
    v.text_out_shadow(Font::Font1, 130, 130, PAL_FORGRND, PAL_DESKTOP, "Fullscreen");
    v.text_out_shadow(Font::Font1, 130, 143, PAL_FORGRND, PAL_DESKTOP, "Stretched");
    v.text_out_shadow(Font::Font1, 130, 156, PAL_FORGRND, PAL_DESKTOP, "Pixel filter");
    v.text_out_shadow(Font::Font1, 213, 57, PAL_FORGRND, PAL_DESKTOP, "Rec./Edit/Play:");
    v.text_out_shadow(Font::Font1, 228, 70, PAL_FORGRND, PAL_DESKTOP, "Multichannel record");
    v.text_out_shadow(Font::Font1, 228, 83, PAL_FORGRND, PAL_DESKTOP, "Multichannel \"key jazz\"");
    v.text_out_shadow(Font::Font1, 228, 96, PAL_FORGRND, PAL_DESKTOP, "Multichannel edit");
    v.text_out_shadow(Font::Font1, 228, 109, PAL_FORGRND, PAL_DESKTOP, "Record key-off notes");
    v.text_out_shadow(Font::Font1, 228, 122, PAL_FORGRND, PAL_DESKTOP, "Quantization");
    v.text_out_shadow(Font::Font1, 338, 122, PAL_FORGRND, PAL_DESKTOP, "1/");
    v.text_out_shadow(Font::Font1, 228, 135, PAL_FORGRND, PAL_DESKTOP, "Change pattern length when");
    v.text_out_shadow(Font::Font1, 228, 146, PAL_FORGRND, PAL_DESKTOP, "inserting/deleting line.");
    v.text_out_shadow(Font::Font1, 228, 161, PAL_FORGRND, PAL_DESKTOP, "Original FT2 pattern layout");
    v.text_out_shadow(Font::Font1, 428, 95, PAL_FORGRND, PAL_DESKTOP, "Enable MIDI");
    v.text_out_shadow(Font::Font1, 412, 108, PAL_FORGRND, PAL_DESKTOP, "Record MIDI chn.");
    v.char_out_shadow(Font::Font1, 523, 108, PAL_FORGRND, PAL_DESKTOP, b'(');
    v.text_out_shadow(Font::Font1, 546, 108, PAL_FORGRND, PAL_DESKTOP, "all )");
    v.text_out_shadow(Font::Font1, 428, 121, PAL_FORGRND, PAL_DESKTOP, "Record transpose");
    v.text_out_shadow(Font::Font1, 428, 134, PAL_FORGRND, PAL_DESKTOP, "Record velocity");
    v.text_out_shadow(Font::Font1, 428, 147, PAL_FORGRND, PAL_DESKTOP, "Record aftertouch");
    v.text_out_shadow(Font::Font1, 412, 160, PAL_FORGRND, PAL_DESKTOP, "Vel./A.t. senstvty.");
    v.char_out_shadow(Font::Font1, 547, 160, PAL_FORGRND, PAL_DESKTOP, b'%');

    // radios + checkboxes (sprite rects per the C tables)
    blit_radio(v, 114, 15, st.dir_sort == 0, crate::framework::rect_held(st.held, [114, 15, 75, 12]));
    blit_radio(v, 114, 29, st.dir_sort == 1, crate::framework::rect_held(st.held, [114, 29, 67, 12]));
    for (x, y, w, h, on) in [
        (212, 2, 150, 12, st.samp_cut),
        (212, 15, 153, 12, st.patt_cut),
        (212, 28, 159, 12, st.kill_voices),
        (212, 41, 149, 12, st.file_warn),
        (212, 68, 130, 12, st.multi_rec),
        (212, 81, 157, 12, st.multi_jazz),
        (212, 94, 114, 12, st.multi_edit),
        (212, 107, 143, 12, st.rec_keyoff),
        (212, 120, 89, 12, st.rec_quant),
        (212, 133, 180, 24, st.rec_true_insert),
        (212, 159, 174, 12, st.alt_pattern),
        (411, 93, 83, 12, st.midi_enable),
        (530, 106, 29, 12, st.midi_all_chn),
        (411, 119, 121, 12, st.midi_transp_on),
        (411, 132, 109, 12, st.midi_vel_on),
        (411, 145, 124, 12, st.midi_at_on),
        (113, 115, 75, 12, !st.vsync),
        (113, 128, 78, 12, st.fullscreen),
        (113, 141, 75, 12, st.stretched),
        (113, 154, 78, 12, st.pixel_filter),
    ] {
        blit_checkbox(v, x, y, on, crate::framework::rect_held(st.held, [x as u16, y as u16, w as u16, h as u16]));
    }
    for (x, y, w, h, on) in [
        (114, 58, 60, 12, st.window_size == 0),
        (114, 72, 31, 12, st.window_size == 1),
        (156, 72, 31, 12, st.window_size == 3),
        (114, 86, 31, 12, st.window_size == 2),
        (156, 86, 31, 12, st.window_size == 4),
    ] {
        blit_radio(v, x, y, on, crate::framework::rect_held(st.held, [x as u16, y as u16, w as u16, h as u16]));
    }
    // value readouts (C drawQuantValue/drawMIDIChanValue/drawMIDITransp/drawMIDISens)
    v.text_out_fixed(Font::Font1, 354, 122, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", st.quantize));
    v.text_out_fixed(Font::Font1, 578, 109, PAL_FORGRND, PAL_DESKTOP, &format!("{:02}", st.midi_chn));
    v.fill_rect(571, 123, 20, 8, PAL_DESKTOP);
    v.text_out_fixed(Font::Font1, 571, 123, PAL_FORGRND, PAL_DESKTOP, &format!("{:+03}", st.midi_transp));
    v.text_out_fixed(Font::Font1, 525, 160, PAL_FORGRND, PAL_DESKTOP, &format!("{}", st.midi_sens));
    draw_hscroll_fixed(v, 578, 158, 29, 13, st.midi_sens as i32, 0, 200, st.sb_pressed == Some(9));
    // default directory textboxes
    let dirs = [&st.def_mods, &st.def_instrs, &st.def_samps, &st.def_patts, &st.def_tracks];
    for (i, d) in dirs.iter().enumerate() {
        // C draws a recessed FRAMEWORK_TYPE2 box at (485,15+i*15,145,14)
        // around each default-directory textbox
        crate::framework::draw_framework(v, 485, (15 + i * 15) as u16, 145, 14, false);
        let o = dir_edit.filter(|(di, _)| *di == i).map(|(_, o)| o).unwrap_or(0);
        let m = dir_edit.map(|(di, _)| di == i).unwrap_or(false).then_some(dir_mark).flatten();
        let l = crate::box_text_scrolled(v, 488, 17 + i * 15, d, o, 139, PAL_FORGRND, 12, m);
        if dir_edit.map(|(di, _)| di == i).unwrap_or(false) {
            *cc = Some(l);
        }
    }
    // nudge arrows
    for b in CFG_NUDGE_ARROWS {
        draw_push_button(v, &b, crate::framework::btn_is_held(st.held, &b));
    }
}

/// C showConfigScreen CONFIG_SCREEN_MIDI_INPUT branch (HAS_MIDI build).
fn draw_midi_page(v: &mut Video, st: &ConfigState) {
    draw_framework(v, 110, 0, 394, 173, true);
    draw_framework(v, 112, 2, 369, 169, false);
    draw_framework(v, 504, 0, 128, 173, true);
    v.text_out_shadow(Font::Font1, 528, 112, PAL_FORGRND, PAL_DESKTOP, "Input Devices");
    // C blitFast(517, 51, bmp.midiLogo, 103, 55)
    for py in 0..crate::gfxdata::MIDI_LOGO_H {
        for px in 0..crate::gfxdata::MIDI_LOGO_W {
            let idx = crate::gfxdata::MIDI_LOGO_PIXELS[py * crate::gfxdata::MIDI_LOGO_W + px];
            if idx != 127 {
                v.px(517 + px, 51 + py, idx);
            }
        }
    }
    crate::framework::draw_scrollbar_v(v, 483, 15, 18, 143, 15, st.midi_devs.len().max(1) as u32, st.midi_scroll.max(0) as u32);
    for (x, y, cap) in [(483, 2, "\x01"), (483, 158, "\x02")] {
        let held = match st.held {
            Some([hx, hy, hw, hh]) => hx == x && hy == y && hw == 18 && hh == 13,
            None => false,
        };
        draw_push_button(
            v,
            &PushButton {
                x,
                y,
                w: 18,
                h: 13,
                cap1: cap,
                cap2: None,
            },
            held,
        );
    }
    v.fill_rect(114, 4, 365, 165, 0);
    if st.midi_devs.is_empty() {
        v.text_out(Font::Font1, 114, 4, PAL_FORGRND, "No MIDI input devices found!");
        v.text_out(Font::Font1, 114, 15, PAL_FORGRND, "Either wait a few seconds for MIDI to initialize, or restart the");
        v.text_out(Font::Font1, 114, 26, PAL_FORGRND, "tracker if you recently plugged in a MIDI device.");
    } else {
        for i in 0..15usize {
            let e = st.midi_scroll as usize + i;
            if e >= st.midi_devs.len() {
                break;
            }
            v.text_out(Font::Font1, 114, 4 + i * 11, PAL_FORGRND, &st.midi_devs[e]);
        }
    }
}

fn blit_radio(v: &mut Video, x: usize, y: usize, checked: bool, pressed: bool) {
    let fh = RADIOBUTTON_GFX_H / 3;
    // C drawRadioButton blits the state enum UNCHECKED/CHECKED/PRESSED (0/1/2)
    let frame = if pressed {
        2
    } else if checked {
        1
    } else {
        0
    };
    for py in 0..fh {
        for px in 0..RADIOBUTTON_GFX_W {
            let idx = RADIOBUTTON_GFX_PIXELS[frame * RADIOBUTTON_GFX_W * fh + py * RADIOBUTTON_GFX_W + px];
            if idx != 127 {
                v.px(x + px, y + py, idx);
            }
        }
    }
}

pub(crate) fn blit_checkbox(v: &mut Video, x: usize, y: usize, checked: bool, pressed: bool) {
    // C drawCheckBox: checked adds two sprite rows (ft2_checkboxes.c:149-150),
    // the CHECKBOX_PRESSED state adds one more (:152-153)
    let frame = if checked { 2 } else { 0 } + if pressed { 1 } else { 0 };
    let fh = CHECKBOX_GFX_H / 8;
    for py in 0..fh {
        for px in 0..CHECKBOX_GFX_W {
            let idx = CHECKBOX_GFX_PIXELS[frame * CHECKBOX_GFX_W * fh + py * CHECKBOX_GFX_W + px];
            if idx != 127 {
                v.px(x + px, y + py, idx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C drawCheckBox adds one sprite row while CHECKBOX_PRESSED and
    /// drawRadioButton blits the PRESSED state frame (ft2_checkboxes.c:152,
    /// ft2_radiobuttons.h:205-207); the config blits must switch on it
    #[test]
    fn config_widget_blits_switch_pressed_frames() {
        let mut v0 = crate::video::Video::new();
        blit_checkbox(&mut v0, 0, 0, false, false);
        let mut v1 = crate::video::Video::new();
        blit_checkbox(&mut v1, 0, 0, false, true);
        assert!(v0.fb != v1.fb, "checkbox pressed frame differs");
        let mut v2 = crate::video::Video::new();
        blit_checkbox(&mut v2, 0, 0, true, false);
        assert!(v0.fb != v2.fb, "checked differs from unchecked");
        let mut v3 = crate::video::Video::new();
        blit_checkbox(&mut v3, 0, 0, true, true);
        assert!(v2.fb != v3.fb, "checked+pressed differs");
        let mut r0 = crate::video::Video::new();
        blit_radio(&mut r0, 0, 0, false, false);
        let mut r1 = crate::video::Video::new();
        blit_radio(&mut r1, 0, 0, false, true);
        assert!(r0.fb != r1.fb, "radio pressed frame differs");
        let mut r2 = crate::video::Video::new();
        blit_radio(&mut r2, 0, 0, true, false);
        assert!(r0.fb != r2.fb, "radio checked differs from unchecked");
    }

    /// C showPaletteEditor runs on every layout page (ft2_config.c:1283):
    /// the R/G/B bars, the contrast row and the Palette: indicator are
    /// drawn even when the selected theme is not the user palette
    #[test]
    fn palette_editor_draws_over_default_theme() {
        let st = ConfigState::default();
        let mut v = Video::new();
        draw_layout_page(&mut v, &st);
        let w = crate::video::SCREEN_W;
        // C drawCurrentPaletteColor swatch: fillRect(617,3,10,8, palIndex)
        // with palIndex = FTC_EditOrder[0] = 1 for the default entry radio
        assert_eq!(v.fb[3 * w + 620], FTC_EDIT_ORDER[0] as u8);
        // the R glyph of the R/G/B column paints foreground pixels
        let mut fg = 0;
        for y in 17..27 {
            for x in 503..511 {
                if v.fb[y * w + x] == PAL_FORGRND {
                    fg += 1;
                }
            }
        }
        assert!(fg > 4, "R glyph missing over the default theme: {fg}");
        // the contrast row paints its label
        let mut cb = 0;
        for y in 59..69 {
            for x in 516..570 {
                if v.fb[y * w + x] == PAL_FORGRND {
                    cb += 1;
                }
            }
        }
        assert!(cb > 10, "contrast label missing: {cb}");
    }
}

#[cfg(test)]
mod shades_tests {
    use super::*;

    /// C paletteDragMoved shades the Buttons entry from the entry color at
    /// FTC_EditOrder[5] = 6 (not the radio slot) into scaleOrder[i] + 2
    #[test]
    fn pal_apply_shades_buttons_from_entry_color() {
        let mut st = ConfigState {
            active_pal: 11,
            pal_edit_sel: 5,
            ..Default::default()
        };
        st.user_pal[6] = [30, 30, 30];
        st.pal_contrast_table[11][1] = 40;
        pal_apply_shades(&mut st);
        // contrast 40 -> fContrast 1.0 -> fPalPow returns x: mul 0.5/1/1.5
        assert_eq!(st.user_pal[6], [30, 30, 30]);
        assert_eq!(st.user_pal[10], [15, 15, 15]);
        assert_eq!(st.user_pal[11], [45, 45, 45]);
        // the desktop shade slots stay untouched while Buttons is edited
        assert_eq!(st.user_pal[8], ConfigState::default().user_pal[8]);
    }
}
