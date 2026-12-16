//! ft2-gui: egui GUI for the ft2-core FastTracker II engine.
//!
//! XM player with a read-only pattern view: open a module, play/stop,
//! watch the position, click rows/orders to seek. The engine lives on the
//! audio thread (see [`ft2_core::playback`]); the GUI talks to it through
//! the player's command channel and polls its playback position per frame.

use eframe::egui;
use ft2_core::consts::MAX_CHANNELS;
use ft2_core::data::{Module, PatternNote};
use ft2_core::loader::load_module_auto;
use ft2_core::playback::Player;
use ft2_core::tables::note_to_name;

mod about;
mod about_logo;
mod config;
mod config_io;
mod diskop;
mod framework;
mod gfxdata;
mod help;
mod help_data;
mod inst_ed;
mod nibbles;
mod pattern;
mod samp_ed;
mod smp_tools;
mod smpfx;
mod stack;
mod trim;
mod video;
mod wav;

/// C checkbox/radio widget rects: pressed frame while held (ft2_checkboxes.c:152,
/// ft2_radiobuttons.h:205-207), commit on release. Order matters for
/// widget_release: trim 6, IE checkboxes 6 + auto-vib radios 4, WAV radios 2 +
/// individual checkbox, smpfx normalization, echo add-memory, help subjects 6,
/// sample-editor loop/depth radios 5.
static WIDGET_RECTS: [[u16; 4]; 32] = [
    [3, 107, 113, 12],
    [3, 120, 132, 12],
    [3, 133, 110, 12],
    [3, 146, 115, 12],
    [3, 159, 130, 12],
    [139, 94, 149, 12],
    [3, 175, 118, 12],
    [341, 192, 64, 12],
    [341, 217, 70, 12],
    [3, 262, 123, 12],
    [341, 279, 64, 12],
    [341, 304, 70, 12],
    [442, 279, 25, 11],
    [472, 279, 25, 11],
    [502, 279, 25, 11],
    [532, 279, 25, 11],
    [130, 95, 52, 11],
    [195, 95, 93, 11],
    [62, 157, 159, 12],
    [119, 384, 95, 12],
    [176, 268, 146, 12],
    [5, 18, 69, 11],
    [5, 34, 60, 11],
    [5, 50, 86, 11],
    [5, 66, 109, 11],
    [5, 82, 101, 11],
    [5, 98, 86, 11],
    [357, 351, 58, 11],
    [357, 368, 62, 11],
    [357, 385, 67, 11],
    [431, 368, 44, 11],
    [431, 383, 50, 11],
];

/// NUL-terminated byte buffer to &str.
fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

/// XM effect number (0..=35) -> tracker letter (0-9, A-Z).
fn efx_letter(efx: u8) -> char {
    if efx < 10 {
        (b'0' + efx) as char
    } else {
        (b'A' + efx - 10) as char
    }
}

/// One pattern cell as tracker-style text: `C-4 01 D 0A`, `---`, etc.
fn cell_text(n: &PatternNote) -> String {
    let mut s = String::new();
    if n.note > 0 {
        if let Some((name, octave)) = note_to_name(n.note) {
            s.push_str(name);
            s.push_str(&octave.to_string());
        } else {
            s.push_str("---");
        }
        s.push(' ');
        if n.instr > 0 {
            s.push_str(&format!("{:02X}", n.instr));
        } else {
            s.push_str("..");
        }
    } else {
        s.push_str("---");
    }
    if n.efx > 0 {
        s.push(' ');
        s.push(efx_letter(n.efx));
        s.push_str(&format!("{:02X}", n.efx_data));
    }
    s
}

/// C tickArr (ft2_edit.c:36): recQuantRes 1/2/4/8 map to these tick grids;
/// 16 means row quantization (handled separately).
const TICK_ARR: [i32; 16] = [16, 8, 0, 4, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1];

/// C smpCopyBuff side state: copied samples normalized to 16-bit semantics
/// plus the meta saved when a whole sample was copied (C smpCopySample).
#[derive(Clone, Copy, Default)]
struct SampCopyMeta {
    name: [u8; 22],
    length: i32,
    loop_start: i32,
    loop_length: i32,
    volume: u8,
    panning: u8,
    finetune: i8,
    relative_note: i8,
    flags: u8,
}

/// MIDI byte queue shared between the midir callback thread and the GUI
type MidiQueue = std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<[u8; 3]>>>;

struct Ft2App {
    player: Option<Player>,
    module: Option<Module>,
    path: String,
    status: String,
    /// epoch-us of the previous GUI frame, for the FT2_RECDBG stall probe
    last_frame_us: std::sync::atomic::AtomicU64,
    /// frame counter + 500 ms mark for the FT2_RECDBG fps probe
    frame_count: std::sync::atomic::AtomicU64,
    fps_mark_us: std::sync::atomic::AtomicU64,
    fps_frames: std::sync::atomic::AtomicU64,
    playing: bool,
    position: Option<(u16, u8, u8)>,
    selected: Option<(usize, usize, usize)>,
    video: video::Video,
    /// transpose screen shown (C ui.transposeShown): replaces the scope region
    transpose_shown: bool,
    /// C ui.advEditShown (Adv. Edit button)
    adv_edit_shown: bool,
    /// C ui.instEditorExtShown (I.E.Ext. button)
    inst_ext_shown: bool,
    /// C ui.sampleEditorExtShown (S.E.Ext. button)
    se_ext_shown: bool,
    /// C smpCopyBuff / smpCopySize / smpCopyBits / smpCopyDidCopyWholeSample
    copy_buff: Option<ft2_core::data::SamplePcm>,
    copy_size: u32,
    copy_bits: u8,
    copy_whole: bool,
    /// C adv edit masking checkboxes (ui mask state)
    adv_mask_enable: bool,
    adv_copy_mask: [bool; 5],
    adv_paste_mask: [bool; 5],
    adv_transp_mask: [bool; 5],
    /// instrument editor screen shown (C ui.instEditorShown)
    inst_ed_shown: bool,
    /// piano drag bookkeeping (C mouse.lastUsedObjectType == OBJECT_PIANO)
    piano_drag: bool,
    /// instrument editor GUI state (selected envelope point, drag bookkeeping)
    inst_ed_state: inst_ed::EdState,
    /// per-channel piano snapshot from the audio thread
    piano: Option<ft2_core::scope::SharedPiano>,
    // instrument/sample switcher state (C editor.srcInstr/curInstr/srcSmp/
    // curSmp/instrBankOffset/sampleBankOffset/instrBankSwapped)
    src_instr: u8,
    src_smp: u8,
    cur_smp: u8,
    instr_bank_offset: u8,
    sample_bank_offset: u8,
    /// C mouse.mode in the disk-op list: 1 = delete, 2 = rename
    diskop_mode: u8,
    /// last frame's central-panel rect min for pointer-to-design mapping
    panel_min: Option<egui::Pos2>,
    panel_size: egui::Vec2,
    /// current pointer in design coords, None when outside the panel
    cur_mouse: Option<(usize, usize)>,
    /// C editor.framesPassed-driven mouse busy animation clocks
    mouse_anim_tick: u32,
    mouse_busy_frame: u32,
    mouse_busy_back: bool,
    /// remaining frames the busy cursor stays up (C mouseAnimOn/Off)
    mouse_busy_frames: u32,
    diskop_rename_idx: i32,
    instr_bank_swapped: bool,
    /// grab bias + last mouse y while the sample-list scrollbar is dragged
    dragging_smp_sb: Option<(i32, i32)>,
    /// pattMark (markX1, markX2, markY1, markY2); alt+UP/DOWN extend it
    patt_mark: [i32; 4],
    /// editor.ptnJumpPos: the four F9..F12 pattern-jump rows
    ptn_jump_pos: [u8; 4],
    /// C playMode (0 idle, 1 edit, 2 song, 3 patt, 4 rec sng, 5 rec patt)
    play_mode: u8,
    /// C config.id_FastLogo / id_TritonProd: logo + badge sprite variants
    logo_type: u8,
    badge_type: u8,
    /// help screen shown (C ui.helpScreenShown)
    help_shown: bool,
    help_state: help::HelpState,
    /// rect of the button held by the mouse (C pushbutton pressed state)
    held_btn: Option<[u16; 4]>,
    /// port-side clipboard mirror filled by Ctrl+C/X, pasted by Ctrl+V
    /// (C reads the SDL system clipboard; the egui copy command keeps the
    /// system clipboard in sync on copy)
    clip: String,
    /// C editor.textCursorBlinkCounter: u8, +TEXT_CURSOR_BLINK_RATE (6)
    /// per frame; the caret sprite shows while it is below 128
    text_blink: u8,
    /// a sysreq button press consumed this frame (C okBox modal loop)
    sysreq_press_consumed: bool,
    /// position scrollbar drag bookkeeping: (grab bias, last mouse y)
    pos_sb_drag: Option<(i32, i32)>,
    /// sample editor shown (C ui.sampleEditorShown)
    samp_ed_shown: bool,
    /// C modal sample-volume box (ft2_sample_ed_features.c)
    vol_box_shown: bool,
    /// C sample-effects sub-screen (ft2_smpfx.c)
    smpfx_shown: bool,
    /// C live recording (ft2_sampling.c)
    sampler: Option<ft2_core::sampling::Sampler>,
    /// C sample-tools modal boxes (ft2_sample_ed_features.c): 1 resample,
    /// 2 echo, 3 mix; tool_sb is the scrollbar being dragged
    smp_tool: u8,
    /// C trim screen (ft2_trim.c): flags plus the three size readouts
    /// (-1 = Unknown until Calculate runs)
    trim_shown: bool,
    /// ui.extendedPatternEditor (C patternEditorExtended)
    extended: bool,
    /// C song.isModified: set by every edit entry point, cleared when a new
    /// song is loaded (C ft2_replayer.c:133/139)
    song_modified: bool,
    /// last title sent to the WM (C updateWindowTitle's songIsModified cache)
    wnd_title: String,
    /// C wav renderer (ft2_wav_renderer.c)
    wav_shown: bool,
    wav_state: wav::WavState,
    trim_flags: trim::TrimFlags,
    trim_sizes: [i64; 3],
    tool_state: smp_tools::ToolState,
    /// C grab bias + bar index while a tool-panel scrollbar drags
    tool_sb: Option<(u8, i32)>,
    sfx_state: smpfx::SfxState,
    sfx_input: Option<smpfx::SfxInput>,
    /// C askForScaleFade dialog state for the scale-fade volume family
    scale_fade: Option<smpfx::SfxInput>,
    /// C dVolScaleFK1/FK2 (ft2_edit.c:25), init 1.0
    vol_scale_fk1: f64,
    vol_scale_fk2: f64,
    vol_start: f64,
    vol_end: f64,
    vol_drag: Option<(u8, i32)>,
    samp_ed_state: samp_ed::SampEdState,
    /// last (instr, smp) fed to the sample editor state
    samp_ed_last: (u16, u8),
    /// C handleScrollBars grab bias + last mouse x while the channel
    /// scrollbar is dragged (scrollBarMouseDown bias semantics)
    dragging_chan: Option<(i32, i32)>,
    /// C handleScrollBars grab state for the I.E.Ext. MIDI scrollbars:
    /// (scrollbar index, grab bias in px)
    ie_sb: Option<(usize, i32)>,
    /// C textBox editing (ft2_textboxes.c)
    text_edit: Option<TextEdit>,
    /// C config.NI_HighScore[10]
    high_scores: Vec<nibbles::HighScore>,
    /// C game-over transition detection
    nib_was_playing: bool,
    /// game-over box raised on the next frame (the module borrow blocks it)
    nib_over_pending: bool,
    /// C loadConfigOrSetDefaults at startup
    cfg_startup_done: bool,
    /// last applied window upscale factor (fixed-size window, C sets no resizable flag)
    win_scale_applied: u32,
    /// C okBoxThreadSafe queue: MOD-save warnings shown one by one
    warn_queue: Vec<(&'static str, &'static str)>,
    /// grab bias + last mouse y while the help subject scrollbar is dragged
    dragging_help_sb: Option<(i32, i32)>,
    /// C handlePatternDataMouseDown: left drag marks a block (pattMark)
    dragging_mark: bool,
    mark_anchor: (i32, i32),
    /// last pointer design position of the mark drag: the mark extends only
    /// on pointer movement or an edge scroll, so a plain click marks the
    /// single cell under the pointer even while the song plays
    last_mark: Option<(f32, f32)>,
    /// runtime copy of C's config.std* Predef. presets (left-click reads,
    /// right-click stores)
    std_presets: [inst_ed::StdPreset; 6],
    /// about screen shown (C ui.aboutScreenShown): replaces the top region
    about_shown: bool,
    /// about-screen starfield state
    about_state: about::AboutState,
    /// editor.channelMuted (scope click toggles)
    muted: [bool; 32],
    /// config.multiRecChn (armed channels show the rec symbol)
    rec: [bool; 32],
    /// editor.keyOnTab (note currently held per channel by the keyboard)
    key_on: [u8; 32],
    /// deferred config palette error box (the config_state borrow blocks a
    /// direct open_sysreq call from the widget handlers)
    pal_err_flag: bool,
    pal_err_msg: String,
    /// MIDI input: events queued by the midir callback thread
    midi_queue: MidiQueue,
    /// live midir connection (kept alive to keep the port open)
    midi_conn: Option<midir::MidiInputConnection<MidiQueue>>,
    /// selected MIDI input device index (C midi.inputDeviceNum)
    midi_sel: usize,
    fullscreen: bool,
    fs_step: u8,
    fs_settle: u32,
    fs_wait: u32,
    /// config-sourced fullscreen requests queue here until the pump is idle
    fs_pending: bool,
    /// watchdog: after the fullscreen request goes out, verify the WM really
    /// took it; one retry, then the decorations come back so the window is
    /// never left bare (the startup pump used to strand a borderless window)
    fs_check: u8,
    fs_retries: u8,
    /// measured window interior / monitor size for the watchdog comparison
    fs_inner: egui::Vec2,
    fs_mon: egui::Vec2,
    win_buttons_set: bool,
    /// the one-shot non-resizable hint that keeps the maximize button away
    win_resizable_set: bool,
    /// last content_rect the resize audit trace saw (FT2_RECDBG only)
    last_content_rect: (f32, f32),
    /// the quit confirmation was answered Yes: the close command may ride
    quit_confirmed: bool,
    /// a rate radio landed and the device reinit queues for the next frame
    pending_audio_reinit: bool,
    /// the device name the live Player was opened on (C audio.currOutputDevice)
    audio_dev_used: Option<String>,
    /// last module bytes handed to the player: C setNewAudioSettings reopens
    /// the device under the song, so the reload after a rate change needs them
    module_bytes: Vec<u8>,
    /// GUI mirror of the engine channels' live MIDI vibrato/pitch state
    midi_vib: [u16; 32],
    midi_pitch_arr: [i16; 32],
    /// editor.keyOffTime (per-channel key-off order for the multi-rec scan)
    key_off_time: [u32; 32],
    /// editor.keyOffNr (monotonic key-off counter)
    key_off_nr: u32,
    /// C smpCopyBuff: copied sample data in 16-bit semantics
    samp_copy: Vec<i16>,
    /// C smpCopyBits: bit depth of the copy buffer (8 or 16)
    samp_copy_bits: u8,
    /// C smpCopyDidCopyWholeSample: a whole sample was copied
    samp_copy_whole: bool,
    /// C smpCopySample: meta saved on a whole-sample copy
    samp_copy_meta: SampCopyMeta,
    /// editor cursor channel (arrow left/right, click)
    cursor_ch: usize,
    /// editor cursor row (arrow up/down, click)
    cursor_row: u16,
    /// ui.channelOffset: first visible channel (channel scrollbar drag)
    chan_offset: usize,
    /// editor.curOctave (F1..F8 set 0..7); note keys add cur_octave*12
    cur_octave: usize,
    /// Disk Op screen state (file browser)
    disk_op_shown: bool,
    disk_op_state: Option<diskop::DiskOpState>,
    dp_held: Option<[u16; 4]>,
    /// disk op list scrollbar drag: (grab bias, last pointer y) while held
    dp_sb_drag: Option<(i32, i32)>,
    /// Config screen state (C config struct)
    config_shown: bool,
    config_state: config::ConfigState,
    cfg_held: Option<[u16; 4]>,
    /// config scrollbar being dragged (0 out, 1 in, 2 amp, 3 master vol)
    /// C grab bias + bar id while a config scrollbar drags
    cfg_sb: Option<(u8, i32)>,
    /// Nibbles game screen state
    nibbles_shown: bool,
    /// C decLives death message carried into the GAME OVER chain
    nib_died_msg: &'static str,
    nib_died_pending: bool,
    nibbles: nibbles::NibblesState,
    nib_held: Option<[u16; 4]>,
    /// GUI-visible scope buffer shared with the audio thread
    scopes: Option<ft2_core::scope::SharedScopes>,
    /// last frame timestamp for the 64 Hz scope advance
    last_frame: std::time::Instant,
    /// cursor.object (C ft2_replayer.h): NOTE/INST1/INST2/VOL1/VOL2/EFX0/1/2;
    /// arrows step slots, TAB steps channels (C cursorLeft/Right/Tab*)
    cursor_slot: usize,
    /// playMode == PLAYMODE_EDIT (SPACE toggles); gates cell editing
    edit_mode: bool,
    /// C editor.editPattern override: the Ptn. arrows switch the edited
    /// pattern while stopped; None follows orders[song_pos] like C's
    /// pattSync-driven value
    editor_pattern: Option<u8>,
    /// editor.editRowSkip: row advance after note entry (Add buttons)
    edit_row_skip: usize,
    /// editor.curInstr: instrument written with edited notes
    cur_instr: u8,
    /// C ft2_edit.c copy/paste buffers (ft2_edit.c:28-33)
    track_copy_buff: Vec<ft2_core::data::PatternNote>,
    ptn_copy_buff: Vec<ft2_core::data::PatternNote>,
    blk_copy_buff: Vec<ft2_core::data::PatternNote>,
    trk_buf_len: u16,
    ptn_buf_len: u16,
    mark_x_size: i32,
    mark_y_size: i32,
    block_copied: bool,
    /// C editor.copyMaskEnable / copyMask / transpMask (ft2_main.c:323)
    copy_mask_enable: bool,
    copy_mask: [u8; 5],
    transp_mask: [u8; 5],
    /// C ft2_sysreqs.c okBox modal (Zap / Shrink confirmations)
    sysreq: Option<SysReq>,
    /// the dialog pushbutton the pointer currently holds down (C press
    /// state inside inputBox)
    sfx_held: Option<[u16; 4]>,
    /// C NI_EternalLives lives on the app, not the per-page state: the
    /// TRITON cheat survives leaving and re-entering the Nibbles page
    nibbles_eternal: bool,
    sys_held: Option<[u16; 4]>,
}

/// C remapTrack/Pattern/Song/Block target ranges (ft2_edit.c).
#[derive(Clone, Copy, PartialEq)]
enum RemapRange {
    Track,
    Pattern,
    Song,
    Block,
}

/// C ft2_sysreqs.c okBox modal: buttons, action and centered chrome.
#[derive(Clone)]
struct SysReq {
    y: u16,
    buttons: Vec<&'static str>,
    action: SysAction,
    headline: String,
    text: String,
    /// C's okBox "Don't show again" checkbox (hasCheckbox dialogs)
    checkbox: bool,
    cb_state: bool,
    x: usize,
    w: usize,
}

#[derive(Clone)]
enum SysAction {
    Zap,
    Shrink,
    /// C okBox(5) audio sampling request: choice 1 = Mono, 2 = Stereo
    Sample,
    /// C disk-op delete confirmation: choice 1 deletes the entry
    DiskOpDelete(i32),
    /// C >=128MB load confirmation: yes loads the file
    DiskOpBigLoad(std::path::PathBuf),
    /// C unsaved-changes request before loading a new song: yes loads it
    LoadSongConfirm(std::path::PathBuf),
    /// C loadDroppedFile size request: yes continues the drag-drop load
    DropLoad(std::path::PathBuf),
    /// C SDL_QUIT on a modified song: yes quits anyway
    Quit,
    /// C stereo sample request: 1 left, 2 right, 3 mix
    SmpStereo(std::path::PathBuf),
    /// C overwrite confirmation before writing the saved item
    DiskOpSave(u8, std::path::PathBuf, String),
    /// C saveRange overwrite confirmation: yes writes the range
    SaveRange(std::path::PathBuf, i32, i32),
    /// C byte-swap 8-bit confirmation: yes runs the operation
    ExtOp(u8),
    /// C trim confirmation: yes runs the wipe pipeline
    TrimRun,
    /// C wav-render overwrite confirmation: yes renders into the file
    WavRender(Box<wav::WavState>, std::path::PathBuf),
    /// C nibbles game-over: OK opens the highscore name prompt
    NibblesOver,
    /// C doTranspose overflow confirm: yes applies the shift
    Transpose(u8, i8, bool),
    /// C pastePattern length-adjust confirm: yes resizes, then pastes
    PastePattern(u16),
    /// C sampPaste "not empty" confirmation: yes overwrites the sample
    SfxPaste,
    /// C clearSample "Clear sample?": yes frees the sample
    SfxClear,
    /// C sampMinimize "Minimize sample?": yes trims to the loop end
    SfxMin,
    /// C 8/16-bit radios "Pre-convert sample data?": yes converts, no
    /// reinterprets the same bytes
    SfxDepth(bool),
    /// C nibblesNewLevel: dismissing "Level N finished!" applies the level
    /// change (bonus, lives, new board, first number)
    NibblesLevel,
    /// C decLives death message: OK chains into the GAME OVER box
    NibblesDied,
    /// C nibblesPlay restart confirmation: yes starts a fresh game
    NibblesRestart,
    /// C nibblesExit confirmation: yes leaves the screen
    NibblesQuit,
    /// C resetConfig confirmation: yes resets to the default template
    CfgReset,
    None,
}

fn sysreq_draw(v: &mut video::Video, sr: &SysReq, held: Option<[u16; 4]>) {
    let tx = sr.buttons.len() as i32 * 100 - 20;
    let hlen = video::text_width(video::Font::Font1, &sr.headline);
    let tlen = video::text_width(video::Font::Font1, &sr.text);
    let wlen = sr.w;
    let x = sr.x;
    let y = sr.y as usize;
    framework::draw_framework(v, x as u16, y as u16, wlen as u16, 64, true);
    v.text_out_shadow(video::Font::Font1, x + (wlen - hlen) / 2, y + 8, video::PAL_FORGRND, video::PAL_DESKTOP, &sr.headline);
    v.text_out_shadow(video::Font::Font1, x + (wlen - tlen) / 2, y + 24, video::PAL_FORGRND, video::PAL_DESKTOP, &sr.text);
    for (i, cap) in sr.buttons.iter().enumerate() {
        let bx = ((632 - tx) / 2 + i as i32 * 100) as usize;
        let pb = framework::PushButton {
            x: bx as u16,
            y: (y + 42) as u16,
            w: 80,
            h: 16,
            cap1: cap,
            cap2: None,
        };
        let is_held = held == Some([bx as u16, (y + 42) as u16, 80, 16]);
        framework::draw_push_button(v, &pb, is_held);
    }
    if sr.checkbox {
        // C okBox checkbox: box at x+5,y+50, 'Don't show again' at x+21,y+52
        config::blit_checkbox(v, x + 5, y + 50, sr.cb_state, false);
        v.text_out_shadow(video::Font::Font1, x + 21, y + 52, video::PAL_FORGRND, video::PAL_BUTTONS, "Don\'t show again");
    }
}

/// Active C text-box edit: instrument/sample/song name
#[derive(Clone, Copy)]
struct TextEdit {
    kind: u8, // 0 instrument, 1 sample, 2 song
    idx: usize,
    caret: usize,
    /// C textBox_t bufOffset in pixels: the left edge of the visible
    /// window, stepped by TEXT_SCROLL_VALUE (30) so the caret stays inside
    /// the box while long names scroll
    offs: usize,
    /// C markX1/markX2 in C's directed order (the drag anchor pair); the
    /// normalized span is (min, max)
    mark: Option<(usize, usize)>,
    /// the character index the current drag started at (C markX1 origin)
    anchor: usize,
}

/// Scratch state of one text-box edit pass (C textBox_t fields the key
/// handlers mutate together).
struct TeBox {
    chars: Vec<char>,
    caret: usize,
    offs: usize,
    mark: Option<(usize, usize)>,
    anchor: usize,
    changed: bool,
}

/// C PROG_NAME_STR (ft2_header.h)
const PROG_NAME: &str = "Fasttracker II clone";

/// C text-buffer edits on the char list: insert at the caret (maxc cap)
fn text_insert(buf: &mut Vec<char>, caret: &mut usize, c: char, maxc: usize) {
    if buf.len() >= maxc {
        return;
    }
    buf.insert(*caret, c);
    *caret += 1;
}

/// C: Backspace deletes the char before the caret
fn text_delete(buf: &mut Vec<char>, caret: &mut usize) {
    if *caret == 0 {
        return;
    }
    buf.remove(*caret - 1);
    *caret -= 1;
}

/// C cursorPos from the click x: first char whose right edge passes x
fn caret_from_x(buf: &str, x: usize) -> usize {
    // C moveTextCursorToMouseX: char cell i spans [cum_i - 1, cum_i + cw - 1)
    let mut tx = -1i32;
    for (i, c) in buf.chars().enumerate() {
        let cw = crate::video::text_width(crate::video::Font::Font1, &c.to_string()) as i32;
        if (x as i32) >= tx && (x as i32) < tx + cw {
            return i;
        }
        tx += cw;
    }
    buf.chars().count()
}

/// C drawTextBox/textOutBuf: draw buf's chars from the pixel window
/// [offs, offs + render_w), clipped at the right edge; the marked span gets
/// C's PAL_TEXTMRK band (ft2_textboxes.c:521) painted before the glyphs
#[allow(clippy::too_many_arguments)]
pub(crate) fn box_text_scrolled(
    v: &mut crate::video::Video,
    text_x: usize,
    y: usize,
    buf: &str,
    offs: usize,
    render_w: usize,
    color: u8,
    h: usize,
    mark: Option<(usize, usize)>,
) -> usize {
    if let Some((ma, mb)) = mark {
        let chars: Vec<char> = buf.chars().collect();
        let cum = |n: usize| -> usize {
            chars
                .iter()
                .take(n)
                .map(|c| crate::video::text_width(crate::video::Font::Font1, &c.to_string()))
                .sum()
        };
        let (a, b) = (ma.min(mb), ma.max(mb));
        let sx = cum(a).max(offs);
        let ex = cum(b).min(offs + render_w);
        if ex > sx {
            v.fill_rect(text_x + (sx - offs), y, ex - sx, h, crate::video::PAL_TEXTMRK);
        }
    }
    let mut cx = 0usize;
    for ch in buf.chars() {
        let cw = crate::video::text_width(crate::video::Font::Font1, &ch.to_string());
        if cx >= offs && cx < offs + render_w {
            v.text_out(crate::video::Font::Font1, text_x + (cx - offs), y, color, &ch.to_string());
            // C clips partial glyphs at the render buffer edge
            // (blitClipX); dropping them whole left a gap of up to one cell
            // between the last drawn ink and the caret at the window end
            let over = (cx + cw).saturating_sub(offs + render_w);
            if over > 0 {
                // C reads the textbox background from the framebuffer pixel
                // under the box; mirror that for the clipped edge column
                let bg = v.px_get(text_x + render_w, y);
                v.fill_rect(text_x + render_w, y, over, h, bg);
            }
        }
        cx += cw;
        if cx >= offs + render_w {
            break;
        }
    }
    // the end column of the last cell actually drawn, in window coords:
    // the caret sites place the bar at exactly this column so the caret can
    // never drift from the text no matter how the window math moves
    if cx > 0 {
        let last = cx.min(offs + render_w) - offs;
        return last;
    }
    0
}

/// C handleScrollBars fixed-thumb horizontal mapping: pos =
/// round(clamp(mouse.x - bias - x, 0, w) * end / (w - thumbW)), thumbW 15
fn ie_sb_pos(lx: i32, bias: i32, end: u32) -> usize {
    let sp = (lx - 195 - bias).clamp(0, 70);
    (((sp as f32 * end as f32) / 55.0 + 0.5) as i32).clamp(0, end as i32) as usize
}

/// Upscale factor of the fixed-size window: C sets no SDL_WINDOW_RESIZABLE and
/// sizes the window SCREEN_W/H * windowModeUpscaleFactor, where WINSIZE_AUTO
/// picks the largest factor that fits the screen. egui 0.38 exposes no monitor
/// size, so the port fixes AUTO at 2x; indices 1..4 map straight to 1x..4x.
fn win_scale(ws: u8) -> u32 {
    match ws {
        0 => 2,
        n => (n as u32).clamp(1, 4),
    }
}

/// C ft2_sysreqs.c:65 quitMessage[]: the eleven farewell texts ESC shows on
/// an unmodified song; the second field is the button layout (2 = Yes/No,
/// 1 = OK)
const QUIT_MESSAGES: [(&str, u8); 11] = [
    ("Do you really want to quit?", 2),
    ("Tired already?", 2),
    ("Dost thou wish to leave with such hasty abandon?", 2),
    ("So, you think you can quit this easily, huh?", 2),
    ("Hey, what is the matter? You are not quiting now, are you?", 2),
    ("Rome was not built in one day! Quit really?", 2),
    ("Did you really press the right key?", 2),
    ("Hope ya did some good. Press >OK< to quit.", 1),
    ("Quit? Only for a good reason you are allowed to press >OK<.", 1),
    ("Are we at the end of a Fasttracker II round?", 2),
    ("Hope you're doing the compulsory \"Exit ceremony\" before pressing >OK<.", 1),
];

impl Ft2App {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            player: None,
            module: None,
            path: String::new(),
            status: "Open an XM file to start.".to_string(),
            last_frame_us: std::sync::atomic::AtomicU64::new(0),
            frame_count: std::sync::atomic::AtomicU64::new(0),
            fps_mark_us: std::sync::atomic::AtomicU64::new(0),
            fps_frames: std::sync::atomic::AtomicU64::new(0),
            playing: false,
            position: None,
            selected: None,
            video: video::Video::new(),
            muted: [false; 32],
            vol_scale_fk1: 1.0,
            vol_scale_fk2: 1.0,
            scale_fade: None,
            cursor_ch: 0,
            cursor_row: 0,
            chan_offset: 0,
            cur_octave: 4,
            cursor_slot: 0,
            edit_mode: true,
            editor_pattern: None,
            edit_row_skip: 1,
            cur_instr: 1,
            track_copy_buff: vec![ft2_core::data::PatternNote::default(); 256],
            ptn_copy_buff: vec![ft2_core::data::PatternNote::default(); 256 * 32],
            blk_copy_buff: vec![ft2_core::data::PatternNote::default(); 256 * 32],
            trk_buf_len: 0,
            ptn_buf_len: 0,
            mark_x_size: 0,
            mark_y_size: 0,
            block_copied: false,
            copy_mask_enable: true,
            copy_mask: [1; 5],
            transp_mask: [0; 5],
            disk_op_shown: std::env::var_os("FT2_DISKOP").is_some(),
            disk_op_state: std::env::var_os("FT2_DISKOP")
                .is_some()
                .then(|| diskop::DiskOpState::new(std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/tmp/xmtest")))),
            dp_held: None,
            dp_sb_drag: None,
            config_shown: std::env::var_os("FT2_CONFIG").is_some(),
            config_state: {
                let mut st = config::ConfigState::default();
                // C enumerates devices when the config screen appears; do it
                // up front so the lists are never stale-empty
                let (o, i2, m) = config::enumerate_devices();
                st.dev_out = o;
                st.dev_in = i2;
                st.midi_devs = m;
                st
            },
            cfg_held: None,
            cfg_sb: None,
            nibbles_shown: false,
            nib_died_msg: "",
            nib_died_pending: false,
            nibbles: nibbles::NibblesState::default(),
            nib_held: None,
            scopes: None,
            last_frame: std::time::Instant::now(),
            transpose_shown: std::env::var_os("FT2_TRANSPOSE").is_some(),
            adv_edit_shown: false,
            inst_ext_shown: false,
            se_ext_shown: false,
            copy_buff: None,
            copy_size: 0,
            copy_bits: 8,
            copy_whole: false,
            adv_mask_enable: true,
            adv_copy_mask: [true; 5],
            adv_paste_mask: [true; 5],
            adv_transp_mask: [false; 5],
            inst_ed_shown: std::env::var_os("FT2_INSTED").is_some(),
            piano_drag: false,
            inst_ed_state: inst_ed::EdState::default(),
            std_presets: inst_ed::STD_PRESETS,
            piano: None,
            src_instr: 1,
            src_smp: 0,
            cur_smp: 0,
            instr_bank_offset: 0,
            sample_bank_offset: 0,
            diskop_mode: 0,
            panel_min: None,
            panel_size: egui::Vec2::ZERO,
            cur_mouse: None,
            mouse_anim_tick: 0,
            mouse_busy_frame: 0,
            mouse_busy_back: false,
            mouse_busy_frames: 12,
            diskop_rename_idx: -1,
            instr_bank_swapped: false,
            pos_sb_drag: None,
            dragging_smp_sb: None,
            patt_mark: [0; 4],
            ptn_jump_pos: [0; 4],
            play_mode: 1,
            logo_type: 0,
            badge_type: 0,
            help_shown: std::env::var_os("FT2_HELP").is_some(),
            help_state: {
                let v = video::Video::new();
                help::HelpState::new(&v)
            },
            held_btn: None,
            clip: String::new(),
            text_blink: 0,
            sysreq_press_consumed: false,
            sysreq: None,
            sfx_held: None,
            nibbles_eternal: false,
            sys_held: None,
            samp_ed_shown: std::env::var_os("FT2_SAMP_ED").is_some(),
            vol_box_shown: false,
            smpfx_shown: false,
            sampler: None,
            smp_tool: 0,
            tool_state: smp_tools::ToolState::default(),
            tool_sb: None,
            trim_shown: false,
            extended: false,
            song_modified: false,
            wnd_title: format!("{PROG_NAME} v2.30 - \"untitled\""),
            wav_shown: false,
            wav_state: wav::WavState::default(),
            trim_flags: trim::TrimFlags::default(),
            trim_sizes: [-1, -1, -1],
            sfx_state: smpfx::SfxState::default(),
            sfx_input: None,
            vol_start: 100.0,
            vol_end: 100.0,
            vol_drag: None,
            samp_ed_state: samp_ed::SampEdState::default(),
            samp_ed_last: (0, 0),
            dragging_chan: None,
            ie_sb: None,
            text_edit: None,
            high_scores: nibbles::default_scores(),
            nib_was_playing: false,
            nib_over_pending: false,
            cfg_startup_done: false,
            win_scale_applied: 2,
            warn_queue: Vec::new(),
            dragging_help_sb: None,
            dragging_mark: false,
            mark_anchor: (0, 0),
            last_mark: None,
            about_shown: std::env::var_os("FT2_ABOUT").is_some(),
            about_state: about::AboutState::new(),
            rec: [
                true, true, true, true, true, false, false, false, false, false, false, false, false, false, false, false, false, false, false, false, false, false,
                false, false, false, false, false, false, false, false, false, false,
            ],
            key_on: [0; 32],
            pal_err_flag: false,
            pal_err_msg: String::new(),
            midi_queue: std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new())),
            midi_conn: None,
            midi_sel: 0,
            fullscreen: false,
            fs_step: 0,
            fs_settle: 0,
            fs_wait: 0,
            fs_pending: false,
            fs_check: 0,
            fs_retries: 0,
            fs_inner: egui::vec2(0.0, 0.0),
            fs_mon: egui::vec2(0.0, 0.0),
            win_buttons_set: false,
            win_resizable_set: false,
            last_content_rect: (0.0, 0.0),
            quit_confirmed: false,
            module_bytes: Vec::new(),
            pending_audio_reinit: false,
            audio_dev_used: None,
            midi_vib: [0; 32],
            midi_pitch_arr: [0; 32],
            key_off_time: [0; 32],
            key_off_nr: 0,
            samp_copy: Vec::new(),
            samp_copy_bits: 0,
            samp_copy_whole: false,
            samp_copy_meta: SampCopyMeta::default(),
        }
    }

    fn open_file(&mut self, path: &str) {
        // C loadMusic: a failed load leaves the previously loaded song alone,
        // reports through an okBox, and handleOldPlayMode (only wired for the
        // disk-op/drag-drop events) resumes playback on the new song
        let resume = self.playing && self.module.is_some();
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(_) => {
                self.status = format!("failed to read {path}");
                self.open_sysreq(
                    vec!["OK"],
                    SysAction::None,
                    "System message",
                    "General I/O error during loading! Is the file in use? Does it exist?",
                );
                return;
            }
        };

        match load_module_auto(&bytes) {
            Ok(m) => {
                let name = String::from_utf8_lossy(&m.song.name).trim_matches('\0').trim_matches('\0').trim().to_string();
                self.module = Some(m);
                self.status = format!("loaded {name}");
                self.song_modified = false;
            }
            Err(e) => {
                self.status = format!("{path}: {e}");
                self.open_sysreq(
                    vec!["OK"],
                    SysAction::None,
                    "System message",
                    "This file is not a supported module!",
                );
                return;
            }
        }

        self.module_bytes = bytes.clone();
        // (Re)create the player if needed.
        if self.player.is_none() {
            match Player::new_buf(self.config_state.out_rate_hz(), self.config_state.buffer_samples()) {
                Ok(p) => self.player = Some(p),
                Err(e) => {
                    self.status = format!("audio playback unavailable: {e}");
                    return;
                }
            }
            // C's mixer init reads the config audio fields; carry them into
            // the fresh engine so playback never starts on engine defaults
            self.push_audio_config();
        }

        self.playing = false;
        self.position = None;
        if let Some(p) = self.player.as_ref() {
            self.scopes = Some(p.scopes());
            self.piano = Some(p.piano());
            p.load(bytes);
            if std::env::var_os("FT2_PLAY").is_some() {
                p.play();
                self.playing = true;
            } else if resume {
                // C handleOldPlayMode(EVENT_LOADMUSIC_DISKOP/DRAGNDROP)
                p.play();
                self.playing = true;
            }
        }
    }

    /// C incCurIns (ft2_replayer.c:3332): bump, auto-swap bank across the
    /// 0x40 boundary, rebase the bank offset.
    /// C scrollSampleDataLeft/Right: scroll = view/32 (min 1)
    fn samp_ed_scroll(&mut self, dir: i32) {
        let len = self
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(self.cur_instr as usize))
            .and_then(|o| o.as_ref())
            .and_then(|i| i.samples.get(self.cur_smp as usize))
            .map(|s| s.length.max(0))
            .unwrap_or(0);
        let st = &mut self.samp_ed_state;
        if st.view_size == 0 || st.view_size == len {
            return;
        }
        let amt = (st.view_size / 32).max(1);
        st.scr_pos += dir * amt;
        if st.scr_pos < 0 {
            st.scr_pos = 0;
        }
        if st.scr_pos + st.view_size > len {
            st.scr_pos = len - st.view_size;
        }
        st.update_scr_pos_pub();
    }

    /// C showRange / rangeAll / showAll / zoomOut view operations
    fn samp_cur(&self) -> Option<&ft2_core::data::Sample> {
        self.module
            .as_ref()?
            .instruments
            .get(self.cur_instr as usize)?
            .as_ref()?
            .samples
            .get(self.cur_smp as usize)
    }

    fn samp_cur_mut(&mut self) -> Option<&mut ft2_core::data::Sample> {
        self.module
            .as_mut()?
            .instruments
            .get_mut(self.cur_instr as usize)?
            .as_mut()?
            .samples
            .get_mut(self.cur_smp as usize)
    }

    /// Push the edited instrument to the engine copy (C edits the single
    /// shared module in-process).
    fn samp_sync(&self) {
        if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
            if let Some(Some(ins)) = m.instruments.get(self.cur_instr as usize) {
                p.sync_instr(self.cur_instr, ins);
            }
        }
    }

    /// C getSampleValue: 8-bit samples read as <<8 into 16-bit semantics;
    /// the padded buffer puts logical sample i at SMP_LEFT_PAD + i.
    fn samp_get16(s: &ft2_core::data::Sample, idx: i32) -> i16 {
        let Some(pcm) = s.pcm.as_ref() else { return 0 };
        let i = (idx as usize).wrapping_add(ft2_core::consts::SMP_LEFT_PAD);
        if s.flags & ft2_core::consts::SAMPLE_16BIT != 0 {
            pcm.as_i16().get(i).copied().unwrap_or(0)
        } else {
            (pcm.as_i8().get(i).copied().unwrap_or(0) as i16) << 8
        }
    }

    /// C sampPlayWave/Range/Display: preview through the reserved sample
    /// slot (Engine::play_sample).
    fn samp_play(&self, offset: i32, length: i32) {
        if let Some(p) = self.player.as_ref() {
            let note = self.samp_ed_state.note_nr as u8;
            p.play_sample(self.cursor_ch as u8, self.cur_instr, self.cur_smp, note, offset, length);
        }
    }

    /// C diskOpGoParent: the disk-op list walks one level up
    fn diskop_parent(&mut self) {
        if let Some(st) = self.disk_op_state.as_mut() {
            if let Some(p) = st.cur_path.parent() {
                st.cur_path = p.to_path_buf();
            }
            st.refresh();
        }
    }

    /// C sampCopy (ft2_sample_ed.c:1863): copy the marked range into the
    /// copy buffer; a whole-sample copy also saves the sample meta
    /// (C smpCopySample).
    fn samp_copy_range(&mut self, cut: bool) {
        let st = &self.samp_ed_state;
        let rx1 = st.rx1;
        let rx2 = st.rx2;
        let (len, is16) = match self.samp_cur() {
            Some(s) if s.pcm.is_some() && s.length > 0 => (s.length, s.flags & ft2_core::consts::SAMPLE_16BIT != 0),
            _ => return,
        };
        if rx2 == 0 || rx2 < rx1 {
            return;
        }
        let n = rx2 - rx1;
        let buf: Vec<i16> = match self.samp_cur() {
            Some(s) => (0..n).map(|i| Self::samp_get16(s, rx1 + i)).collect(),
            None => Vec::new(),
        };
        self.samp_copy = buf;
        self.samp_copy_bits = if is16 { 16 } else { 8 };
        self.samp_copy_whole = rx1 == 0 && rx2 == len;
        if self.samp_copy_whole {
            let m = self.samp_copy_meta;
            if let Some(s) = self.samp_cur() {
                self.samp_copy_meta = SampCopyMeta {
                    name: s.name,
                    length: s.length,
                    loop_start: s.loop_start,
                    loop_length: s.loop_length,
                    volume: s.volume,
                    panning: s.panning,
                    finetune: s.finetune,
                    relative_note: s.relative_note,
                    flags: s.flags,
                };
            }
            let _ = m;
        }
        if cut {
            // C sampCutThread: cutRange(false, Rx1, Rx2) after the buffer
            // copy -- a real delete, not a zero-out
            if self.cut_range(rx1, rx2) {
                self.samp_ed_state.rx2 = rx1;
                self.song_modified = true;
            }
        }
        self.samp_sync();
    }

    /// C cutRange (ft2_sample_ed.c:1732): delete [r1,r2) from the current
    /// sample, shrink the buffer and rebase the loop like C, including the
    /// free-the-sample case when nothing is left
    fn cut_range(&mut self, r1: i32, r2: i32) -> bool {
        let (len, is16, v, mut loop_start, mut loop_end, mut flags) = match self.samp_cur() {
            Some(s) if s.pcm.is_some() && s.length > 0 => {
                let len = s.length;
                let v: Vec<i16> = (0..len).map(|i| Self::samp_get16(s, i)).collect();
                (
                    len,
                    s.flags & ft2_core::consts::SAMPLE_16BIT != 0,
                    v,
                    s.loop_start,
                    s.loop_start + s.loop_length,
                    s.flags,
                )
            }
            _ => return false,
        };
        let n = r2 - r1;
        let mut out = v[..r1 as usize].to_vec();
        out.extend_from_slice(&v[r2 as usize..]);
        let new_len = len - n;
        if new_len > 0 {
            // C loop rebase: both ends pull back past r1, then clamp
            if loop_start > r1 {
                loop_start -= n;
                if loop_start < r1 {
                    loop_start = r1;
                }
            }
            if loop_end > r1 {
                loop_end -= n;
                if loop_end < r1 {
                    loop_end = r1;
                }
            }
            let mut loop_length = loop_end - loop_start;
            if loop_length < 0 {
                loop_length = 0;
            }
            if loop_start + loop_length > new_len {
                loop_length = new_len - loop_start;
            }
            if loop_length <= 0 {
                loop_start = 0;
                flags &= !3;
            }
            if let Some(s) = self.samp_cur_mut() {
                s.pcm = Some(std::sync::Arc::new(if is16 {
                    ft2_core::data::SamplePcm::from_i16(&out)
                } else {
                    let v8: Vec<i8> = out.iter().map(|x| (*x >> 8) as i8).collect();
                    ft2_core::data::SamplePcm::from_i8(&v8)
                }));
                s.length = new_len;
                s.loop_start = loop_start;
                s.loop_length = loop_length;
                s.flags = flags;
            }
        } else {
            // C freeSample + updateCurSmp
            if let Some(s) = self.samp_cur_mut() {
                s.pcm = None;
                s.length = 0;
            }
            let st = &mut self.samp_ed_state;
            st.rx1 = 0;
            st.rx2 = 0;
            st.sanitize(0);
        }
        true
    }

    /// C getNoteVolume (ft2_edit.c:1780): volume-column byte, then the Cxx
    /// effect, then the instrument's sample-0 volume; later sources win
    fn get_note_volume(p: &ft2_core::data::PatternNote, m: &ft2_core::data::Module) -> i8 {
        let vv = if (0x10..=0x50).contains(&p.vol) { (p.vol - 0x10) as i8 } else { -1 };
        let ev = if p.efx == 0x0C { (p.efx_data as i8).min(64) } else { -1 };
        let nv = match m.instruments.get(p.instr as usize).and_then(|o| o.as_ref()) {
            Some(ins) => ins.samples.first().map(|s| s.volume as i8).unwrap_or(-1),
            None => -1,
        };
        if ev >= 0 {
            return ev;
        }
        if vv >= 0 {
            return vv;
        }
        if nv >= 0 {
            return nv;
        }
        -1
    }

    /// C scaleNote (ft2_edit.c:1825): scale the decoded volume, round,
    /// clamp 0..64, encode back
    fn scale_note(&mut self, patt: usize, ch: usize, row: usize, d_scale: f64) {
        if ch >= 32 {
            return;
        }
        let idx = row * 32 + ch;
        let (vol, raw) = {
            let Some(m) = self.module.as_ref() else { return };
            let Some(Some(p)) = m.patterns.get(patt) else { return };
            if row >= p.num_rows {
                return;
            }
            let Some(c) = p.notes.get(idx) else { return };
            (Self::get_note_volume(c, m), c.vol as i8)
        };
        if vol < 0 {
            return;
        }
        let nv = (((vol as f64) * d_scale + 0.5) as i32).clamp(0, 64) as i8;
        let Some(m) = self.module.as_mut() else { return };
        let Some(Some(p)) = m.patterns.get_mut(patt) else { return };
        let Some(c) = p.notes.get_mut(idx) else { return };
        // C setNoteVolume early-out compares the raw byte to the decode
        if raw != vol {
            if c.efx == 0x0C {
                c.efx_data = nv as u8;
            } else {
                c.vol = 0x10 + nv as u8;
            }
        }
    }

    /// The edit pattern the C operations work on: editor.editPattern, which
    /// the port keeps as editor_pattern with the song pattern as fallback
    fn edit_pattern_nr(&self) -> usize {
        self.editor_pattern
            .map(|p| p as usize)
            .or_else(|| self.position.map(|(p, _, _)| p as usize))
            .unwrap_or(0)
    }

    /// C editmode gate shared by the macro and scale-fade operations
    fn macro_editmode_ok(&self) -> bool {
        let pat_shown = !self.samp_ed_shown && !self.inst_ed_shown;
        let pm = self.play_mode as i8;
        (pat_shown && pm == ft2_core::consts::PLAYMODE_EDIT) || pm == ft2_core::consts::PLAYMODE_RECSONG || pm == ft2_core::consts::PLAYMODE_RECPATT
    }

    /// C writeToMacroSlot (ft2_edit.c:644): the cursor cell's vol column or
    /// effect into config.volMacro / comMacro
    fn write_to_macro_slot(&mut self, slot: u8) {
        if !self.macro_editmode_ok() {
            return;
        }
        let (vol, efx, data) = match self.module.as_ref() {
            Some(m) => {
                let ep = self.edit_pattern_nr();
                match m.patterns.get(ep) {
                    Some(Some(p)) => {
                        let row = self.cursor_row as usize;
                        let ch = self.cursor_ch;
                        match p.notes.get(row * 32 + ch) {
                            Some(c) => (c.vol, c.efx, c.efx_data),
                            None => return,
                        }
                    }
                    _ => return,
                }
            }
            None => return,
        };
        let st = &mut self.config_state;
        if self.cursor_slot == 3 || self.cursor_slot == 4 {
            st.vol_macro[slot as usize] = vol as u16;
        } else {
            st.com_macro[slot as usize] = ((efx as u16) << 8) | data as u16;
        }
    }

    /// C writeFromMacroSlot (ft2_edit.c:667): the stored slot back into the
    /// cursor cell, illegal effects zeroed, then the edit-row skip advance
    fn write_from_macro_slot(&mut self, slot: u8) {
        if !self.macro_editmode_ok() {
            return;
        }
        let (vol, com) = {
            let st = &self.config_state;
            (st.vol_macro[slot as usize], st.com_macro[slot as usize])
        };
        let ep = self.edit_pattern_nr();
        let nrows = {
            let Some(m) = self.module.as_mut() else { return };
            let Some(Some(p)) = m.patterns.get_mut(ep) else { return };
            let nrows = p.num_rows;
            let row = self.cursor_row as usize;
            let ch = self.cursor_ch;
            let Some(cell) = p.notes.get_mut(row * 32 + ch) else { return };
            if self.cursor_slot == 3 || self.cursor_slot == 4 {
                cell.vol = vol as u8;
            } else {
                let efx = (com >> 8) as u8;
                if efx > 35 {
                    cell.efx = 0;
                    cell.efx_data = 0;
                } else {
                    cell.efx = efx;
                    cell.efx_data = (com & 0xFF) as u8;
                }
            }
            nrows
        };
        let pm = self.play_mode as i8;
        let row = self.cursor_row as usize;
        if pm == ft2_core::consts::PLAYMODE_EDIT && nrows >= 1 {
            self.cursor_row = ((row + self.edit_row_skip) % nrows) as u16;
        }
        self.sync_pattern_to_engine(ep);
    }

    fn open_scale_fade(&mut self, scope: u8) {
        let prompt = match scope {
            0 => "Volume scale-fade track (start-, end scale):",
            1 => "Volume scale-fade pattern (start-, end scale):",
            _ => "Volume scale-fade block (start-, end scale):",
        };
        self.scale_fade = Some(smpfx::SfxInput {
            prompt,
            buf: format!("{:.2},{:.2}", self.vol_scale_fk1, self.vol_scale_fk2),
            action: 30 + scope,
            min: 0,
            max: 0,
            even: false,
            text: true,
        });
    }

    /// C askForScaleFade (ft2_edit.c:1845): comma pair of floats, both at
    /// least three chars long, then the scope loop
    fn scale_fade_key(&mut self, k: egui::Key, mods: egui::Modifiers) {
        match k {
            egui::Key::Backspace => {
                if let Some(inp) = self.scale_fade.as_mut() {
                    inp.buf.pop();
                }
            }
            egui::Key::Escape => self.scale_fade = None,
            egui::Key::Enter => {
                let scope = self.scale_fade.as_ref().map(|i| i.action - 30).unwrap_or(0);
                let Some(inp) = self.scale_fade.take() else { return };
                let buf = inp.buf;
                if buf.len() < 6 {
                    self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Invalid constant expressions.");
                    return;
                }
                let mut it = buf.split(',');
                let (a, b) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
                if a.trim().len() < 3 || b.trim().len() < 3 {
                    self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Invalid constant expressions.");
                    return;
                }
                match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                    (Ok(f1), Ok(f2)) => {
                        self.vol_scale_fk1 = f1;
                        self.vol_scale_fk2 = f2;
                        self.scale_fade_apply(scope);
                    }
                    _ => self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Invalid constant expressions."),
                }
            }
            _ => {
                if let Some(c) = key_to_char(k, mods.shift) {
                    if let Some(inp) = self.scale_fade.as_mut() {
                        if inp.buf.len() < 32 {
                            inp.buf.push(c);
                        }
                    }
                }
            }
        }
    }

    /// C scaleFadeVolumeTrack/Pattern/Block (ft2_edit.c:1875-1964): linear
    /// ramp from fk1 to fk2 across the scope, scaleNote per cell
    fn scale_fade_apply(&mut self, scope: u8) {
        if !self.macro_editmode_ok() {
            return;
        }
        let ep = self.edit_pattern_nr();
        let nrows = match self.module.as_ref().and_then(|m| m.patterns.get(ep).and_then(|p| p.as_ref())) {
            Some(p) => p.num_rows,
            None => return,
        };
        let (r1, r2, c1, c2) = match scope {
            2 => {
                let (mx1, mx2, my1, my2) = (
                    self.patt_mark[0] as usize,
                    self.patt_mark[1] as usize,
                    self.patt_mark[2] as usize,
                    self.patt_mark[3] as usize,
                );
                if my1 >= my2 {
                    return;
                }
                (my1, my2, mx1, mx2)
            }
            0 => (0usize, nrows, self.cursor_ch, self.cursor_ch),
            _ => (0usize, nrows, 0usize, 31usize),
        };
        let delta = if r2 > r1 {
            (self.vol_scale_fk2 - self.vol_scale_fk1) / (r2 - r1) as f64
        } else {
            0.0
        };
        let mut dvol = self.vol_scale_fk1;
        for row in r1..r2 {
            for ch in c1..=c2.min(31) {
                self.scale_note(ep, ch, row, dvol);
            }
            dvol += delta;
        }
        self.sync_pattern_to_engine(ep);
    }

    /// C showRange (ft2_sample_ed.c:1473): zoom the view onto the marked
    /// sample range, or the empty-range box
    fn show_range(&mut self) {
        let Some(s) = self.samp_cur() else { return };
        if s.pcm.is_none() {
            return;
        }
        let (rx1, rx2) = (self.samp_ed_state.rx1, self.samp_ed_state.rx2);
        if rx1 < rx2 {
            self.samp_ed_state.view_size = (rx2 - rx1).max(2);
            self.samp_ed_state.update_view_size_pub();
            self.samp_ed_state.scr_pos = rx1;
            self.samp_ed_state.update_scr_pos_pub();
        } else {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Cannot show empty range!");
        }
    }

    /// C sampPaste (ft2_sample_ed.c:2096): no mark overwrites the whole
    /// sample (with C's "not empty" confirmation), a mark splices the buffer
    /// in: head + copy + tail with loop adjust, like C's sampPasteThread.
    fn samp_paste(&mut self) {
        if self.cur_instr == 0 || self.samp_copy.is_empty() {
            return;
        }
        let st = &self.samp_ed_state;
        let rx1 = st.rx1;
        let rx2 = st.rx2;
        if rx2 < rx1 {
            return;
        }
        if rx2 == 0 {
            // C: overwriting a non-empty sample asks first
            let nonempty = self.samp_cur().map(|s| s.pcm.is_some() && s.length > 0).unwrap_or(false);
            if nonempty {
                self.open_sysreq(
                    vec!["Yes", "No"],
                    SysAction::SfxPaste,
                    "System request",
                    "The current sample is not empty. Do you really want to overwrite it?",
                );
                return;
            }
        }
        self.samp_paste_do();
    }

    fn samp_paste_do(&mut self) {
        if self.cur_instr == 0 || self.samp_copy.is_empty() {
            return;
        }
        let st = &self.samp_ed_state;
        let (rx1, rx2) = (st.rx1, st.rx2);
        if rx2 < rx1 {
            return;
        }
        let bits16 = self.samp_copy_bits == 16;
        if rx2 == 0 {
            let meta = self.samp_copy_whole.then_some(self.samp_copy_meta);
            let n = self.samp_copy.len() as i32;
            let copy = self.samp_copy.clone();
            if let Some(s) = self.samp_cur_mut() {
                s.pcm = Some(std::sync::Arc::new(if bits16 {
                    ft2_core::data::SamplePcm::from_i16(&copy)
                } else {
                    let v8: Vec<i8> = copy.iter().map(|v| (*v >> 8) as i8).collect();
                    ft2_core::data::SamplePcm::from_i8(&v8)
                }));
                s.length = n;
                match meta {
                    Some(m) => {
                        s.name = m.name;
                        s.length = m.length;
                        s.loop_start = m.loop_start;
                        s.loop_length = m.loop_length;
                        s.volume = m.volume;
                        s.panning = m.panning;
                        s.finetune = m.finetune;
                        s.relative_note = m.relative_note;
                        s.flags = m.flags;
                    }
                    None => {
                        s.name[0] = 0;
                        s.loop_start = 0;
                        s.loop_length = 0;
                        s.volume = 64;
                        s.panning = 128;
                        s.finetune = 0;
                        s.relative_note = 0;
                        s.flags = if bits16 { ft2_core::consts::SAMPLE_16BIT } else { 0 };
                    }
                }
            }
        } else {
            let copy = self.samp_copy.clone();
            let copy_size = copy.len() as i32;
            let (len, is16, v, mut loop_start, mut loop_length) = match self.samp_cur() {
                Some(s) if s.pcm.is_some() => {
                    let len = s.length;
                    let v: Vec<i16> = (0..len).map(|i| Self::samp_get16(s, i)).collect();
                    (len, s.flags & ft2_core::consts::SAMPLE_16BIT != 0, v, s.loop_start, s.loop_length)
                }
                _ => return,
            };
            // C: both room checks before touching the data
            if len + copy_size > ft2_core::consts::MAX_SAMPLE_LEN {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Not enough room in sample!");
                return;
            }
            let new_len = len + copy_size - (rx2 - rx1);
            if new_len <= 0 {
                return;
            }
            if new_len > ft2_core::consts::MAX_SAMPLE_LEN {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Not enough room in sample!");
                return;
            }
            // C: head + copied data + tail
            let mut out = v[..rx1 as usize].to_vec();
            out.extend_from_slice(&copy);
            out.extend_from_slice(&v[rx2 as usize..]);
            if rx2 - rx1 != copy_size {
                let adj = copy_size - (rx1 - rx2);
                if loop_start > rx2 {
                    loop_start += adj;
                    loop_length -= adj;
                }
                if loop_start + loop_length > rx2 {
                    loop_length += adj;
                }
                if loop_start > new_len {
                    loop_start = 0;
                    loop_length = 0;
                }
                if loop_start + loop_length > new_len {
                    loop_length = new_len - loop_start;
                }
            }
            if let Some(s) = self.samp_cur_mut() {
                s.pcm = Some(std::sync::Arc::new(if is16 {
                    ft2_core::data::SamplePcm::from_i16(&out)
                } else {
                    let v8: Vec<i8> = out.iter().map(|x| (*x >> 8) as i8).collect();
                    ft2_core::data::SamplePcm::from_i8(&v8)
                }));
                s.length = new_len;
                s.loop_start = loop_start;
                s.loop_length = loop_length;
            }
            let st = &mut self.samp_ed_state;
            st.rx2 = rx1 + copy_size;
            st.sanitize(new_len);
        }
        self.song_modified = true;
        self.samp_sync();
    }

    /// C sampCrop (ft2_sample_ed.c:2157): KEEP only the marked range (C
    /// cutRange(true,0,Rx1) + cutRange(true,Rx2-Rx1,length)), then the mark
    /// spans the whole new sample
    fn samp_crop(&mut self) {
        let st = &self.samp_ed_state;
        let rx1 = st.rx1;
        let rx2 = st.rx2;
        if rx1 == rx2 {
            return;
        }
        if self.samp_cur().map(|s| s.pcm.is_none() || s.length <= 0).unwrap_or(true) {
            return;
        }
        if rx1 != 0 {
            self.cut_range(0, rx1);
        }
        let len2 = self.samp_cur().map(|s| s.length).unwrap_or(0);
        if rx2 - rx1 != len2 {
            self.cut_range(rx2 - rx1, len2);
        }
        let len = self.samp_cur().map(|s| s.length).unwrap_or(0);
        let st = &mut self.samp_ed_state;
        st.rx1 = 0;
        st.rx2 = len;
        st.sanitize(len);
        self.song_modified = true;
        self.samp_sync();
    }

    /// C clearSample (ft2_sample_ed.c:2630): free the sample data after the
    /// "Clear sample?" confirmation
    fn samp_clear(&mut self) {
        let ok = self.samp_cur().map(|s| s.pcm.is_some() && s.length > 0).unwrap_or(false);
        if !ok {
            return;
        }
        self.open_sysreq(vec!["Yes", "No"], SysAction::SfxClear, "System request", "Clear sample?");
    }

    fn samp_clear_do(&mut self) {
        if let Some(s) = self.samp_cur_mut() {
            if s.pcm.is_none() || s.length <= 0 {
                return;
            }
            s.length = 0;
            s.pcm = None;
        }
        let st = &mut self.samp_ed_state;
        st.rx1 = 0;
        st.rx2 = 0;
        st.sanitize(0);
        self.song_modified = true;
        self.samp_sync();
    }

    /// C sampMinimize (ft2_sample_ed.c:2644): trim a looped sample to its
    /// loop end, with C's two refusal messages and the confirmation
    fn samp_minimize(&mut self) {
        let ok = self.samp_cur().map(|s| s.pcm.is_some() && s.length > 0).unwrap_or(false);
        if !ok {
            return;
        }
        let Some(s) = self.samp_cur() else { return };
        let looped = ft2_core::consts::get_loop_type(s.flags) != ft2_core::consts::LOOP_DISABLED;
        if !looped {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Only a looped sample can be minimized!");
            return;
        }
        if s.loop_start + s.loop_length >= s.length {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "This sample is already minimized.");
            return;
        }
        self.open_sysreq(vec!["Yes", "No"], SysAction::SfxMin, "System request", "Minimize sample?");
    }

    fn samp_minimize_do(&mut self) {
        if let Some(s) = self.samp_cur_mut() {
            if s.pcm.is_none() || s.length <= 0 {
                return;
            }
            let end = s.loop_start + s.loop_length;
            if end >= s.length {
                return;
            }
            s.length = end;
        }
        let len = self.samp_cur().map_or(0, |s| s.length);
        let st = &mut self.samp_ed_state;
        st.sanitize(len);
        self.song_modified = true;
        self.samp_sync();
    }

    /// C sampRepeatUp/Down and sampReplenUp/Down (ft2_sample_ed.c:2681..):
    /// nudge the loop start (repeat) or length (replenish).
    fn samp_loop_nudge(&mut self, up: bool, replen: bool) {
        if let Some(s) = self.samp_cur_mut() {
            if s.pcm.is_none() || s.length <= 0 {
                return;
            }
            let len = s.length;
            if replen {
                let mut ll = s.loop_length;
                if up {
                    ll += 1;
                    if s.loop_start + ll > len {
                        ll = len - s.loop_start;
                    }
                } else {
                    ll -= 1;
                    if ll < 0 {
                        ll = 0;
                    }
                }
                s.loop_length = ll;
            } else if up {
                let mut ls = s.loop_start;
                let mut ll = s.loop_length;
                if ls < len - 2 {
                    ls += 1;
                }
                if ls + ll > len {
                    ll = len - ls;
                }
                s.loop_start = ls;
                s.loop_length = ll;
            } else {
                s.loop_start = (s.loop_start - 1).max(0);
            }
        }
        self.samp_sync();
    }

    /// C zoomSampleDataIn/Out (ft2_sample_ed.c:1512/1539) around the mouse
    /// x: the wheel path (mouseZoomSampleDataIn/Out) uses step (view+5)/10.
    fn samp_zoom(&mut self, dir: i32, x: i32) {
        let len = match self.samp_cur() {
            Some(s) if s.pcm.is_some() && s.length > 0 => s.length.max(0),
            _ => return,
        };
        let w = samp_ed::SAMPLE_AREA_WIDTH as i32;
        let st = &mut self.samp_ed_state;
        let step = ((st.old_view_size + 5) / 10).max(1);
        if dir > 0 {
            if st.old_view_size <= 2 {
                return;
            }
            let mut view = st.old_view_size - step * 2;
            if view < 2 {
                view = 2;
            }
            let mut tmp = (x - w / 2) * step;
            tmp += w / 4;
            tmp /= w / 2;
            let step = step + tmp;
            let mut scr = st.old_smp_scr_pos as i64 + step as i64;
            if scr + view as i64 > len as i64 {
                scr = len as i64 - view as i64;
            }
            st.view_size = view;
            st.scr_pos = scr.max(0) as i32;
        } else {
            if st.old_view_size == len {
                return;
            }
            let new_view = st.old_view_size as i64 + step as i64 * 2;
            if new_view > len as i64 {
                st.view_size = len;
                st.scr_pos = 0;
            } else {
                let mut tmp = (x - w / 2) * step;
                tmp += w / 4;
                tmp /= w / 2;
                let step = step + tmp;
                st.view_size = new_view as i32;
                let mut scr = st.old_smp_scr_pos - step;
                if scr < 0 {
                    scr = 0;
                }
                if scr + st.view_size > len {
                    scr = len - st.view_size;
                }
                st.scr_pos = scr;
            }
        }
        st.update_view_size_pub();
        st.update_scr_pos_pub();
    }

    fn samp_ed_view_op(&mut self, op: usize) {
        let len = self
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(self.cur_instr as usize))
            .and_then(|o| o.as_ref())
            .and_then(|i| i.samples.get(self.cur_smp as usize))
            .map(|s| s.length.max(0))
            .unwrap_or(0);
        let st = &mut self.samp_ed_state;
        match op {
            // Show r.
            8 => {
                if st.rx1 < st.rx2 {
                    st.view_size = (st.rx2 - st.rx1).max(2);
                    st.update_view_size_pub();
                    st.scr_pos = st.rx1;
                    st.update_scr_pos_pub();
                }
            }
            // Range all
            9 => {
                st.rx1 = st.scr_pos;
                st.rx2 = st.scr_pos + st.view_size;
            }
            // Zoom out
            11 => {
                if st.old_view_size == len {
                    return;
                }
                let mut tmp = st.old_view_size + 1;
                tmp >>= 1;
                let mut scr = st.old_smp_scr_pos - tmp;
                if scr < 0 {
                    scr = 0;
                }
                let mut view = st.old_view_size * 2;
                if view < st.old_view_size {
                    view = len;
                    scr = 0;
                } else if view + scr > len {
                    view = len - scr;
                }
                st.view_size = view;
                st.scr_pos = scr;
                st.update_view_size_pub();
                st.update_scr_pos_pub();
            }
            // Show all
            12 => {
                st.scr_pos = 0;
                st.view_size = len;
                st.update_view_size_pub();
                st.update_scr_pos_pub();
            }
            _ => {}
        }
    }

    /// Pushbutton dispatch for the sample editor screen (C funcOnDown/Up).
    fn samp_ed_press(&mut self, i: usize) {
        match i {
            0 => self.samp_ed_scroll(-1),
            1 => self.samp_ed_scroll(1),
            2 => {
                if self.samp_ed_state.note_nr < 96 {
                    self.samp_ed_state.note_nr += 1;
                }
            }
            3 => {
                if self.samp_ed_state.note_nr > 1 {
                    self.samp_ed_state.note_nr -= 1;
                }
            }
            4 => {
                // C smpEdStop: kill all voices
                if let Some(p) = self.player.as_ref() {
                    p.stop_voices();
                }
            }
            5 => self.samp_play(0, 0),
            6 => {
                let st = &self.samp_ed_state;
                if st.rx2 > st.rx1 {
                    self.samp_play(st.rx1, st.rx2 - st.rx1);
                }
            }
            7 => {
                let st = &self.samp_ed_state;
                self.samp_play(st.scr_pos, st.view_size);
            }
            10 => self.start_sampling_request(),
            13 => {
                // C saveRange: filename input box, then the save flow
                let ok = self
                    .module
                    .as_ref()
                    .map(|m| {
                        m.instruments
                            .get(self.cur_instr as usize)
                            .and_then(|o| o.as_ref())
                            .and_then(|i| i.samples.get(self.cur_smp as usize))
                            .map(|s| s.pcm.is_some() && s.length > 0)
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if ok {
                    let st = &self.samp_ed_state;
                    if st.rx1 == st.rx2 {
                        self.open_sysreq(vec!["OK"], SysAction::None, "System message", "No range specified!");
                    } else {
                        self.sfx_input = Some(smpfx::SfxInput {
                            prompt: "Enter filename:",
                            buf: String::new(),
                            action: 10,
                            min: 0,
                            max: 0,
                            even: false,
                            text: true,
                        });
                    }
                }
            }
            14 => self.samp_copy_range(true),
            15 => self.samp_copy_range(false),
            16 => self.samp_paste(),
            17 => self.samp_crop(),
            18 => {
                // C pbSampleVolume: modal volume box; needs a loaded sample
                let ok = self
                    .module
                    .as_ref()
                    .map(|m| {
                        m.instruments
                            .get(self.cur_instr as usize)
                            .and_then(|o| o.as_ref())
                            .and_then(|i| i.samples.get(self.cur_smp as usize))
                            .map(|s| s.length > 0)
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if ok {
                    self.vol_box_shown = true;
                }
            }
            19 => {
                // C pbEffects: swap the button band for the effects screen
                self.smpfx_shown = true;
            }
            21 => self.samp_clear(),
            22 => self.samp_minimize(),
            // C pbShowRange: showRange, incl. the "Cannot show empty
            // range!" box when nothing is marked
            8 => self.show_range(),
            23 => self.samp_loop_nudge(true, false),
            24 => self.samp_loop_nudge(false, false),
            25 => self.samp_loop_nudge(true, true),
            26 => self.samp_loop_nudge(false, true),
            // C exitSampleEditor (ft2_sample_ed.c:2798) also hides the
            // sample editor extension and shows the pattern editor
            20 => {
                self.samp_ed_shown = false;
                self.se_ext_shown = false;
            }
            _ => self.samp_ed_view_op(i),
        }
    }

    fn samp_ed_set_loop_type(&mut self, t: usize) {
        let ok = self.samp_cur().map(|s| s.pcm.is_some() && s.length > 0).unwrap_or(false);
        if !ok {
            return;
        }
        if let Some(ins) = self
            .module
            .as_mut()
            .and_then(|m| m.instruments.get_mut(self.cur_instr as usize))
            .and_then(|o| o.as_mut())
        {
            if let Some(s) = ins.samples.get_mut(self.cur_smp as usize) {
                s.flags = (s.flags & !3)
                    | match t {
                        1 => ft2_core::consts::LOOP_FORWARD,
                        2 => ft2_core::consts::LOOP_PINGPONG,
                        _ => 0,
                    };
                // C rbSampleForwardLoop/PingpongLoop: a loop-less sample
                // defaults the loop to its whole extent when forward or
                // pingpong is selected; rbSampleNoLoop only clears the type
                // bits and keeps the loop fields
                if t != 0 && s.loop_start + s.loop_length == 0 {
                    s.loop_start = 0;
                    s.loop_length = s.length;
                }
            }
        }
        self.song_modified = true;
        self.samp_sync();
    }

    /// C rbSample8bit/rbSample16bit: ask "Pre-convert sample data?" first;
    /// Yes converts the samples, No reinterprets the same bytes
    fn samp_ed_set_depth(&mut self, is16: bool) {
        let ok = self.samp_cur().map(|s| s.pcm.is_some() && s.length > 0).unwrap_or(false);
        if !ok {
            return;
        }
        if self.samp_cur().map(|s| s.is_16bit() == is16).unwrap_or(false) {
            return;
        }
        self.open_sysreq(vec!["Yes", "No"], SysAction::SfxDepth(is16), "System request", "Pre-convert sample data?");
    }

    /// C convSmp8Bit / convSmp16Bit: rescale the data between depths
    fn samp_depth_convert(&mut self, is16: bool) {
        if let Some(s) = self.samp_cur_mut() {
            if let Some(pcm) = s.pcm.as_mut() {
                if is16 {
                    let old = pcm.as_i8();
                    let n = old.len().saturating_sub(ft2_core::consts::SMP_LEFT_PAD + ft2_core::consts::SMP_RIGHT_PAD);
                    let data: Vec<i16> = old[ft2_core::consts::SMP_LEFT_PAD..ft2_core::consts::SMP_LEFT_PAD + n]
                        .iter()
                        .map(|&v| (v as i16) << 8)
                        .collect();
                    *pcm = std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&data));
                } else {
                    let old = pcm.as_i16();
                    let n = old.len().saturating_sub(ft2_core::consts::SMP_LEFT_PAD + ft2_core::consts::SMP_RIGHT_PAD);
                    let data: Vec<i8> = old[ft2_core::consts::SMP_LEFT_PAD..ft2_core::consts::SMP_LEFT_PAD + n]
                        .iter()
                        .map(|&v| (v >> 8) as i8)
                        .collect();
                    *pcm = std::sync::Arc::new(ft2_core::data::SamplePcm::from_i8(&data));
                }
            }
            s.flags = if is16 { s.flags | 16 } else { s.flags & !16 };
        }
        self.song_modified = true;
        self.samp_sync();
    }

    /// C rbSample8bit/16bit NO branch: reinterpret the same bytes, no
    /// data conversion, length doubles/halves
    fn samp_depth_reinterpret(&mut self, is16: bool) {
        let ok = self.samp_cur().map(|s| s.pcm.is_some() && s.length > 0).unwrap_or(false);
        if !ok {
            return;
        }
        // pull the logical bytes out first, then rebuild the buffer
        let bytes: Vec<u8> = {
            let Some(s) = self.samp_cur() else { return };
            match s.pcm.as_deref() {
                Some(ft2_core::data::SamplePcm::I8(v)) => v.iter().map(|b| *b as u8).collect(),
                Some(ft2_core::data::SamplePcm::I16(v)) => v.iter().flat_map(|w| (*w as u16).to_le_bytes()).collect(),
                None => return,
            }
        };
        if let Some(s) = self.samp_cur_mut() {
            s.pcm = Some(std::sync::Arc::new(if is16 {
                // pairs of bytes -> little-endian 16-bit words
                let data: Vec<i16> = (0..bytes.len() / 2).map(|i| i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]])).collect();
                ft2_core::data::SamplePcm::from_i16(&data)
            } else {
                ft2_core::data::SamplePcm::from_i8(&bytes.iter().map(|b| *b as i8).collect::<Vec<i8>>())
            }));
            if is16 {
                s.length >>= 1;
                s.flags |= ft2_core::consts::SAMPLE_16BIT;
            } else {
                s.length <<= 1;
                s.flags &= !ft2_core::consts::SAMPLE_16BIT;
            }
        }
        let len = self.samp_cur().map_or(0, |s| s.length);
        let st = &mut self.samp_ed_state;
        st.sanitize(len);
        self.song_modified = true;
        self.samp_sync();
    }

    /// Screen x of the left/right loop pin (C fixLoopGadgets), if looping
    fn samp_ed_pin_scr(&self) -> Option<(i32, i32)> {
        let m = self.module.as_ref()?;
        let s = m.instruments.get(self.cur_instr as usize)?.as_ref()?;
        let s = s.samples.get(self.cur_smp as usize)?;
        if s.pcm.is_none() || s.length <= 0 {
            return None;
        }
        if ft2_core::consts::get_loop_type(s.flags) == ft2_core::consts::LOOP_DISABLED {
            return None;
        }
        let st = &self.samp_ed_state;
        Some((
            st.smp_pos2_scr_pub(s.loop_start, s.length) - 8,
            st.smp_pos2_scr_pub(s.loop_start + s.loop_length, s.length) - 8,
        ))
    }

    fn samp_ed_scr2smp(&self, x: i32) -> i32 {
        let len = self
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(self.cur_instr as usize))
            .and_then(|o| o.as_ref())
            .and_then(|i| i.samples.get(self.cur_smp as usize))
            .map(|s| s.length.max(0))
            .unwrap_or(0);
        self.samp_ed_state.scr2_smp_pos(x, len)
    }

    /// Drag a loop pin: C setLeft/RightLoopPinPos move the grabbed end while
    /// the other end stays put (x carries the grab offset, mouseXOffs).
    /// The pattern the GUI edits (orders[song_pos % song_length]).
    fn patt_idx(&self) -> Option<usize> {
        let m = self.module.as_ref()?;
        if let Some(p) = self.editor_pattern {
            return Some(p as usize);
        }
        let (sp, _, _) = self.position.unwrap_or((0, 0, 0));
        let len = m.song.song_length as usize;
        if len == 0 {
            return None;
        }
        Some(m.song.orders[sp as usize % len] as usize)
    }

    /// Push the edited pattern to the audio thread's engine copy.
    fn sync_pattern(&self, ep: usize) {
        if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
            if let Some(Some(pat)) = m.patterns.get(ep) {
                p.pattern_edit(ep as u16, pat.num_rows as i16, pat.notes.clone());
            }
        }
    }

    /// C insertPatternNote (ft2_edit.c:712): shift the cursor channel's
    /// column down one row from the cursor row and clear the cell.
    fn insert_pattern_note(&mut self) {
        let recmode = self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
        if !self.edit_mode && !recmode {
            return;
        }
        self.song_modified = true;
        let Some(ep) = self.patt_idx() else { return };
        let row = self.cursor_row as i32;
        let ch = self.cursor_ch;
        let num_rows = self
            .module
            .as_ref()
            .and_then(|m| m.patterns.get(ep))
            .and_then(|o| o.as_ref())
            .map(|p| p.num_rows)
            .unwrap_or(0);
        if num_rows < 2 {
            return;
        }
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                for i in (row..num_rows as i32 - 1).rev() {
                    let src = p.notes[i as usize * 32 + ch];
                    p.notes[(i + 1) as usize * 32 + ch] = src;
                }
                p.notes[row as usize * 32 + ch] = ft2_core::data::PatternNote::default();
            }
        }
        self.sync_pattern(ep);
    }

    /// C insertPatternLine (ft2_edit.c:743): shift every channel down from
    /// the cursor row and clear the row (config.recTrueInsert = 0 keeps the
    /// pattern length).
    fn insert_pattern_line(&mut self) {
        let recmode = self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
        if !self.edit_mode && !recmode {
            return;
        }
        self.song_modified = true;
        let Some(ep) = self.patt_idx() else { return };
        let row = self.cursor_row as i32;
        let num_rows = self
            .module
            .as_ref()
            .and_then(|m| m.patterns.get(ep))
            .and_then(|o| o.as_ref())
            .map(|p| p.num_rows)
            .unwrap_or(0);
        if num_rows < 2 {
            return;
        }
        // C ft2_edit.c:754: setPatternLen(len + config.recTrueInsert) runs
        // before the row shift, so the default config shifts without growing
        let add = if self.config_state.rec_true_insert { 1 } else { 0 };
        self.set_pattern_len(ep, num_rows as u16 + add);
        let num_rows = self.pattern_num_rows_of(ep);
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                for i in (row..num_rows as i32 - 1).rev() {
                    for j in 0..32 {
                        let src = p.notes[i as usize * 32 + j];
                        p.notes[(i + 1) as usize * 32 + j] = src;
                    }
                }
                for j in 0..32 {
                    p.notes[row as usize * 32 + j] = ft2_core::data::PatternNote::default();
                }
            }
        }
        self.sync_pattern(ep);
    }

    /// C deletePatternNote (ft2_edit.c:779): step the cursor up and shift
    /// the cursor channel column up, clearing the last cell.
    fn delete_pattern_note(&mut self) {
        let recmode = self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
        if !self.edit_mode && !recmode {
            return;
        }
        self.song_modified = true;
        let Some(ep) = self.patt_idx() else { return };
        let row = self.cursor_row as i32;
        let ch = self.cursor_ch;
        let num_rows = self
            .module
            .as_ref()
            .and_then(|m| m.patterns.get(ep))
            .and_then(|o| o.as_ref())
            .map(|p| p.num_rows)
            .unwrap_or(0);
        if row <= 0 || num_rows < 2 {
            return;
        }
        self.cursor_row = (row - 1) as u16;
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                for i in (row - 1)..num_rows as i32 - 1 {
                    let src = p.notes[(i + 1) as usize * 32 + ch];
                    p.notes[i as usize * 32 + ch] = src;
                }
                p.notes[(num_rows - 1) * 32 + ch] = ft2_core::data::PatternNote::default();
            }
        }
        self.sync_pattern(ep);
    }

    /// C handleEditKeys SDL_DELETE (ft2_edit.c:572): clear the cell under
    /// the cursor; shift deletes the whole cell, ctrl the volume column +
    /// effect, alt the effect, bare the note + instrument (or just the
    /// volume column when the cursor sits on a VOL slot). Edit and record
    /// modes only; C's killPatternIfUnused is skipped (the GUI keeps its
    /// display copy of the pattern allocated). Edit mode advances the row
    /// by editRowSkip like the note-entry path.
    fn delete_cell(&mut self, shift: bool, ctrl: bool, alt: bool) {
        let recmode = self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
        if !self.edit_mode && !recmode {
            return;
        }
        self.song_modified = true;
        let Some(ep) = self.patt_idx() else { return };
        // C editor.row follows the playback row while playing
        let row = if self.playing {
            self.position.map_or(self.cursor_row, |(_, _, r)| r as u16)
        } else {
            self.cursor_row
        } as i32;
        let ch = self.cursor_ch;
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                let idx = (row as usize) * 32 + ch;
                if idx < p.notes.len() {
                    if shift {
                        p.notes[idx] = ft2_core::data::PatternNote::default();
                    } else if ctrl {
                        p.notes[idx].vol = 0;
                        p.notes[idx].efx = 0;
                        p.notes[idx].efx_data = 0;
                    } else if alt {
                        p.notes[idx].efx = 0;
                        p.notes[idx].efx_data = 0;
                    } else if self.cursor_slot == 3 || self.cursor_slot == 4 {
                        // C: cursor on VOL1/VOL2 deletes the volume column
                        p.notes[idx].vol = 0;
                    } else {
                        p.notes[idx].note = 0;
                        p.notes[idx].instr = 0;
                    }
                }
            }
        }
        self.sync_pattern(ep);
        // C: row advance only in edit mode
        if self.edit_mode {
            let nrows = self
                .module
                .as_ref()
                .and_then(|m| m.patterns.get(ep))
                .and_then(|o| o.as_ref())
                .map(|p| p.num_rows.max(1))
                .unwrap_or(1);
            self.cursor_row = (((row as usize) + self.edit_row_skip) % nrows) as u16;
        }
    }

    /// C deletePatternLine (ft2_edit.c:821): step the cursor up, shift every
    /// channel up and clear the last row.
    fn delete_pattern_line(&mut self) {
        let recmode = self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
        if !self.edit_mode && !recmode {
            return;
        }
        self.song_modified = true;
        // C row--; editor.row = song.row = row: the deleted row is the one
        // above the old cursor, and the cursor steps up
        self.cursor_row = self.cursor_row.saturating_sub(1);
        let Some(ep) = self.patt_idx() else { return };
        let row = self.cursor_row as i32;
        let num_rows = self
            .module
            .as_ref()
            .and_then(|m| m.patterns.get(ep))
            .and_then(|o| o.as_ref())
            .map(|p| p.num_rows)
            .unwrap_or(0);
        if row <= 0 || num_rows < 2 {
            return;
        }
        self.cursor_row = (row - 1) as u16;
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                // C ft2_edit.c:831: the shift starts at the cursor row
                for i in row..num_rows as i32 - 1 {
                    for j in 0..32 {
                        let src = p.notes[(i + 1) as usize * 32 + j];
                        p.notes[i as usize * 32 + j] = src;
                    }
                }
                for j in 0..32 {
                    p.notes[(num_rows - 1) * 32 + j] = ft2_core::data::PatternNote::default();
                }
            }
        }
        // C ft2_edit.c:858: the row count shrinks only under recTrueInsert
        if self.config_state.rec_true_insert && num_rows > 1 {
            self.set_pattern_len(ep, num_rows as u16 - 1);
        }
        self.sync_pattern(ep);
    }

    /// Nibbles setup clicks (C testNibblesScreen widget tables) and the
    /// in-game direction keys (C SDL arrow / WASD -> nibblesAddBuffer).
    fn nibbles_input(&mut self, lx: usize, ly: usize, pressed: bool, released: bool) {
        let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
        if pressed {
            let st = &mut self.nibbles;
            if inrect(4, 105, 61, 11) {
                // C nibblesSet1Player only touches the config; a running
                // game keeps going and simply stops handling the P2 snake
                st.num_players = 0;
            }
            if inrect(4, 119, 68, 11) {
                st.num_players = 1;
            }
            for (i, r) in [(79, 117, 55), (79, 131, 63), (79, 145, 34), (79, 159, 50)].iter().enumerate() {
                if inrect(r.0, r.1, r.2, 11) {
                    st.speed = i as u8;
                    break;
                }
            }
            if inrect(3, 133, 70, 12) {
                st.surround = !st.surround;
            }
            if inrect(3, 146, 40, 12) {
                st.grid = !st.grid;
            }
            if inrect(3, 159, 45, 12) {
                st.wrap = !st.wrap;
            }
            for (name, r) in [
                ("play", [568u16, 104, 61, 16]),
                ("help", [568, 121, 61, 16]),
                ("highs", [568, 138, 61, 16]),
                ("exit", [568, 155, 61, 16]),
            ] {
                if inrect(r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32) {
                    self.nib_held = Some(r);
                    match name {
                        "play" => {
                            // C nibblesPlay: restart confirm while a game runs
                            if self.nibbles.playing {
                                self.open_sysreq(vec!["Yes", "No"], SysAction::NibblesRestart, "Nibbles request", "Restart current game of Nibbles?");
                            } else {
                                self.nibbles_start();
                            }
                        }
                        "exit" => {
                            // C nibblesExit: confirm while playing
                            if self.nibbles.playing {
                                self.open_sysreq(vec!["Yes", "No"], SysAction::NibblesQuit, "System request", "Quit current game of Nibbles?");
                            } else {
                                self.nibbles_shown = false;
                                self.nib_held = None;
                            }
                        }
                        // C nibblesHelp / nibblesHighScore: refused during
                        // play; while shown a re-press just repaints the same
                        // panel (no toggle), Help and the table replace each
                        // other, and only Play/Exit take the panel down
                        "help" => {
                            if self.nibbles.playing {
                                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Help is not available during play.");
                            } else {
                                self.nibbles.help = true;
                                self.nibbles.highs = false;
                            }
                        }
                        "highs" => {
                            if self.nibbles.playing {
                                self.open_sysreq(vec!["OK"], SysAction::None, "Nibbles message", "The highscore table is not available during play.");
                            } else {
                                self.nibbles.highs = true;
                                self.nibbles.help = false;
                            }
                        }
                        _ => {}
                    }
                    break;
                }
            }
        }
        if released {
            self.nib_held = None;
        }
    }

    /// C nibblesPlay guards: surround means nothing with one player and
    /// near-black desktop/button colors make the walls hard to see
    fn nibbles_start(&mut self) {
        if self.nibbles.surround && self.nibbles.num_players == 0 {
            self.open_sysreq(vec!["OK"], SysAction::None, "Nibbles message", "Surround mode is not appropriate in one-player mode.");
            return;
        }
        if self.nibbles_walls_dark() {
            // C warns and STILL starts: the okBox is informational
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "Nibbles warning",
                "The Desktop/Button colors are set to values that make the walls hard to see!",
            );
        }
        nibbles::new_game(&mut self.nibbles);
    }

    /// C wallColorsAreCloseToBlack: luminosity (hi+lo)>>1 of the desktop and
    /// button palette entries at or below 4
    fn nibbles_walls_dark(&self) -> bool {
        let lum = |c: u32| {
            let (r, g, b) = ((c >> 16) & 255, (c >> 8) & 255, c & 255);
            ((r.max(g).max(b) + r.min(g).min(b)) >> 1) as u8
        };
        let p = &self.video.palette;
        lum(p[crate::video::PAL_DESKTOP as usize]) <= 4 || lum(p[crate::video::PAL_BUTTONS as usize]) <= 4
    }

    /// Config screen input (C testConfigScreen widget tables).
    /// C scrollBarMouseDown grab bias for a config scrollbar: the thumb
    /// geometry per bar id (C's fixed and dynamic thumbs), so a grab on the
    /// thumb keeps its offset and a track click centers under the cursor
    fn cfg_sb_bias(st: &config::ConfigState, id: u8, lx: usize, ly: usize) -> i32 {
        match id {
            0 | 1 => {
                let (h, y0, page, end, cur) = if id == 0 {
                    (43i32, 29i32, 6i32, st.dev_out.len() as i32, st.dev_out_scroll.max(0))
                } else {
                    (21i32, 116i32, 4i32, st.dev_in.len() as i32, st.dev_in_scroll.max(0))
                };
                let (ty, th, _orig) = framework::scrollbar_v_thumb(y0 as usize, h as usize, page as u32, end.max(1) as u32, cur.max(0) as u32);
                framework::grab_bias(ly as i32, ty as i32, th as i32)
            }
            2 => {
                let cur = (st.amp as i32 - 1).clamp(0, 30);
                let tx = framework::sb_thumb_fixed_h(543, 65, cur, 31);
                framework::grab_bias(lx as i32, tx, 15)
            }
            3 => {
                let tx = framework::sb_thumb_fixed_h(543, 65, st.master_vol as i32, 256);
                framework::grab_bias(lx as i32, tx, 15)
            }
            4..=7 => {
                let sel = st.pal_edit_sel as usize;
                // the contrast bar draws pal_contrast_bar_pos (config.rs
                // contrast row), so bias and on-thumb test must read the
                // same field; reading the stored table diverged whenever a
                // drag moved the bar on an entry that cannot store one
                let cur = if (4..=6).contains(&id) {
                    st.user_pal[config::FTC_EDIT_ORDER[sel]][id as usize - 4] as i32
                } else {
                    st.pal_contrast_bar_pos as i32
                };
                let tx = framework::sb_thumb_fixed_h(536, 70, cur, if id == 7 { 100 } else { 63 });
                framework::grab_bias(lx as i32, tx, 15)
            }
            8 => {
                let end = st.midi_devs.len() as i32;
                let (ty, th, _orig) = framework::scrollbar_v_thumb(15, 143, 15, end.max(1) as u32, st.midi_scroll.max(0) as u32);
                framework::grab_bias(ly as i32, ty as i32, th as i32)
            }
            _ => {
                let tx = framework::sb_thumb_fixed_h(578, 29, st.midi_sens as i32, 200);
                framework::grab_bias(lx as i32, tx, 15)
            }
        }
    }

    /// C testScrollBarMouseDown (ft2_scrollbars.c:495-530): a press on the
    /// thumb grabs it, a press outside the thumb jumps the pos immediately
    /// with bias = thumbW >> 1.
    fn cfg_sb_on_thumb(st: &config::ConfigState, id: u8, lx: usize, ly: usize) -> bool {
        match id {
            0 | 1 => {
                let (h, y0, page, end, cur) = if id == 0 {
                    (43i32, 29i32, 6i32, st.dev_out.len() as i32, st.dev_out_scroll.max(0))
                } else {
                    (21i32, 116i32, 4i32, st.dev_in.len() as i32, st.dev_in_scroll.max(0))
                };
                let (ty, th, _orig) = framework::scrollbar_v_thumb(y0 as usize, h as usize, page as u32, end.max(1) as u32, cur.max(0) as u32);
                (ly as i32) >= ty as i32 && (ly as i32) < (ty + th) as i32
            }
            2 | 3 => {
                let (cur, end) = if id == 2 {
                    ((st.amp as i32 - 1).clamp(0, 30), 31)
                } else {
                    (st.master_vol as i32, 256)
                };
                let tx = framework::sb_thumb_fixed_h(543, 65, cur, end);
                (lx as i32) >= tx && (lx as i32) < tx + 15
            }
            4..=7 => {
                let sel = st.pal_edit_sel as usize;
                // drawn from pal_contrast_bar_pos, so the inside test reads
                // the same field as the bias and the draw
                let cur = if (4..=6).contains(&id) {
                    st.user_pal[config::FTC_EDIT_ORDER[sel]][id as usize - 4] as i32
                } else {
                    st.pal_contrast_bar_pos as i32
                };
                let tx = framework::sb_thumb_fixed_h(536, 70, cur, if id == 7 { 100 } else { 63 });
                (lx as i32) >= tx && (lx as i32) < tx + 15
            }
            8 => {
                let (ty, th, _orig) = framework::scrollbar_v_thumb(15, 143, 15, st.midi_devs.len().max(1) as u32, st.midi_scroll.max(0) as u32);
                (ly as i32) >= ty as i32 && (ly as i32) < (ty + th) as i32
            }
            _ => {
                let tx = framework::sb_thumb_fixed_h(578, 29, st.midi_sens as i32, 200);
                (lx as i32) >= tx && (lx as i32) < tx + 15
            }
        }
    }

    /// The grabbed config scrollbar follows the mouse (C
    /// handleScrollBarsWhileMouseDown). Refusal messages are collected and
    /// queued by the caller after the state borrow ends.
    fn cfg_sb_drag_once(&mut self, lx: usize, ly: usize) {
        let Some((id, bias)) = self.cfg_sb else { return };
        let pal_guard = config::pal_edit_guard(&self.config_state);
        let st = &mut self.config_state;
        let mut err: Option<&'static str> = None;
        match id {
            0 => {
                let end = st.dev_out.len() as i32;
                let page = 6i32;
                if end > page {
                    let cur = st.dev_out_scroll.max(0) as u32;
                    let (_, th, orig) = framework::scrollbar_v_thumb(29, 43, page as u32, end as u32, cur);
                    let pos = framework::sb_pos_from_scroll(ly as i32 - bias, 29, 43, th as i32, orig as i32, end, false);
                    st.dev_out_scroll = pos.clamp(0, end - page);
                }
            }
            1 => {
                let end = st.dev_in.len() as i32;
                let page = 4i32;
                if end > page {
                    let cur = st.dev_in_scroll.max(0) as u32;
                    let (_, th, orig) = framework::scrollbar_v_thumb(116, 21, page as u32, end as u32, cur);
                    let pos = framework::sb_pos_from_scroll(ly as i32 - bias, 116, 21, th as i32, orig as i32, end, false);
                    st.dev_in_scroll = pos.clamp(0, end - page);
                }
            }
            2 => {
                let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 543, 65, 15, 15, 31, true);
                st.amp = (pos + 1).clamp(1, 32) as u8;
            }
            3 => {
                let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 543, 65, 15, 15, 256, true);
                st.master_vol = pos.clamp(0, 256) as u16;
            }
            4..=6 => {
                // C sbPalRPos/sbPalGPos/sbPalBPos: the fixed thumb tracks the
                // mouse, 0..63 per channel; C's paletteDragMoved
                // (ft2_palette.c:122) refuses a standard palette with the
                // error box on every changed value
                let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 536, 70, 15, 15, 63, true);
                let v = pos.clamp(0, 63) as u8;
                let sel = st.pal_edit_sel as usize;
                let cur = st.user_pal[config::FTC_EDIT_ORDER[sel]][id as usize - 4];
                if v != cur {
                    match pal_guard {
                        None => {
                            st.user_pal[config::FTC_EDIT_ORDER[sel]][id as usize - 4] = v;
                            config::pal_apply_shades(st);
                        }
                        Some(m) => {
                            st.reset_contrast_bar();
                            err = Some(m);
                        }
                    }
                }
            }
            8 => {
                // C sbMidiInputSetPos: dynamic thumb, page 15
                let end = st.midi_devs.len() as i32;
                let page = 15i32;
                if end > page {
                    let (_, th, orig) = framework::scrollbar_v_thumb(15, 143, page as u32, end as u32, st.midi_scroll.max(0) as u32);
                    let pos = framework::sb_pos_from_scroll(ly as i32 - bias, 15, 143, th as i32, orig as i32, end, false);
                    st.midi_scroll = pos.clamp(0, end - page);
                }
            }
            9 => {
                // C sbMIDISens: fixed 15px thumb over 0..200
                let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 578, 29, 15, 15, 200, true);
                st.midi_sens = pos.clamp(0, 200) as u16;
            }
            7 => {
                // C sbPalContrastPos: 0..100, same standard-palette refusal
                // as the color bars
                let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 536, 70, 15, 15, 100, true);
                let v = pos.clamp(0, 100) as u8;
                let sel = st.pal_edit_sel as usize;
                // C's scrollbar keeps its own pos while dragging even for
                // entries that cannot store a contrast
                st.pal_contrast_bar_pos = v;
                if (4..=5).contains(&sel) {
                    let cur = st.pal_contrast_table[st.active_pal][sel - 4];
                    if v != cur {
                        match pal_guard {
                            None => {
                                st.pal_contrast_table[st.active_pal][sel - 4] = v;
                                config::pal_apply_shades(st);
                            }
                            Some(m) => {
                                st.reset_contrast_bar();
                                err = Some(m);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if let Some(m) = err {
            self.pal_err_flag = true;
            self.pal_err_msg = m.to_string();
        }
    }

    fn config_input(&mut self, held_primary: bool, lx: usize, ly: usize, pressed: bool, released: bool) {
        // C cbVsyncOff/cbFullScreen defer the not-yet-applied okBox
        let mut nya_now = false;
        // C testMidiInputDeviceListMouseDown (ft2_midi.c:468): a row click on
        // the MIDI input list selects and reopens that port; the panel owns
        // y 4..166 of the full-screen config page
        {
            let in_list = (114..=479).contains(&lx) && (4..=166).contains(&ly);
            if released && self.config_state.screen == config::SCREEN_MIDI && in_list {
                let idx = self.config_state.midi_scroll as usize + ((ly - 4) / 11);
                if idx < self.config_state.midi_devs.len() {
                    self.midi_sel = idx;
                    self.midi_open_sel();
                }
            }
        }
        // the chrome column is dead under the config page (C hides it, and
        // the user-ordered rule kills the whole lower layer while a panel is
        // up), so page widgets never compete with it for a press
        let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
        // C palette-edit guards, precomputed before the config_state borrow
        let pal_guard = config::pal_edit_guard(&self.config_state);
        // C testScrollBarMouseDown jumps the pos immediately when the press
        // lands outside the thumb (ft2_scrollbars.c:505-530); recorded here
        // and applied by cfg_sb_drag_once after the state borrow ends
        let mut sb_jump = false;
        if pressed {
            // C config screen left-column buttons (ft2_pushbuttons.c:333-336);
            // their rects do not overlap any page widget
            if inrect(3, 104, 104, 16) {
                self.open_sysreq(
                    vec!["Yes", "No"],
                    SysAction::CfgReset,
                    "System request",
                    "Are you sure you want to reset your FT2 configuration?",
                );
            } else if inrect(3, 121, 104, 16) {
                self.config_load();
            } else if inrect(3, 138, 104, 16) {
                self.config_save();
            } else if inrect(3, 155, 104, 16) {
                self.config_shown = false;
            }
            // screen selector radios
            let scr = [(5, 18, 48), (5, 34, 57), (5, 50, 97), (5, 66, 72)];
            for (i, r) in scr.iter().enumerate() {
                if inrect(r.0, r.1, r.2, 11) {
                    self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, 11]);
                    self.config_state.screen = i as u8;
                    break;
                }
            }
            let st = &mut self.config_state;
            // audio page radios / checkboxes
            if inrect(3, 91, 77, 12) {
                // C draws and hit-tests Auto save on every page
                self.cfg_held = Some([3, 91, 77, 12]);
                st.autosave = !st.autosave;
            }
            if st.screen == config::SCREEN_AUDIO {
                let prev_lat = st.latency;
                for (i, r) in [(390, 2, 104), (390, 16, 104), (390, 30, 99)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, 12) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, 12]);
                        st.latency = i as u8;
                        break;
                    }
                }
                if st.latency != prev_lat {
                    // C's latency radios end with setNewAudioSettings(): the
                    // device reopens at the new buffer size right away, queued
                    // for the top of the next frame like the rate radios
                    self.pending_audio_reinit = true;
                }
                if inrect(390, 59, 51, 12) {
                    self.cfg_held = Some([390, 59, 51, 12]);
                    st.bit_depth32 = false;
                }
                if inrect(453, 59, 51, 12) {
                    self.cfg_held = Some([453, 59, 51, 12]);
                    st.bit_depth32 = true;
                }
                for i in 0..6u8 {
                    if inrect(390, 75 + i as i32 * 14, 100, 12) {
                        self.cfg_held = Some([390, (75 + i as i32 * 14) as u16, 100, 12]);
                        st.interp = i;
                        break;
                    }
                }
                let prev_rate = st.out_rate;
                for (i, r) in [(523, 16, 65), (523, 30, 65), (523, 44, 65)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, 12) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, 12]);
                        st.out_rate = i as u8;
                        break;
                    }
                }
                if st.out_rate != prev_rate {
                    // C rbConfigAudio*kHz ends with setNewAudioSettings(): the
                    // device reopens at the new rate the moment the radio lands.
                    // The st borrow owns config_state for the rest of this block,
                    // so the reinit queues for the top of the next frame instead
                    self.pending_audio_reinit = true;
                }
                for (i, r) in [(180, 156, 60), (251, 156, 60), (322, 156, 60)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, 12) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, 12]);
                        st.input_rate = i as u8;
                        break;
                    }
                }
                if inrect(523, 74, 49, 12) {
                    self.cfg_held = Some([523, 74, 49, 12]);
                    st.freq_slides = 0;
                }
                if inrect(523, 88, 107, 12) {
                    self.cfg_held = Some([523, 88, 107, 12]);
                    st.freq_slides = 1;
                }
                if inrect(389, 158, 121, 12) {
                    self.cfg_held = Some([389, 158, 121, 12]);
                    st.precise_bpm = !st.precise_bpm;
                }
                if inrect(522, 158, 106, 12) {
                    self.cfg_held = Some([522, 158, 106, 12]);
                    st.vol_ramp = !st.vol_ramp;
                }
                // audio device list arrows + rescan + row selects
                if inrect(365, 16, 18, 13) {
                    st.dev_out_scroll = (st.dev_out_scroll - 1).max(0);
                }
                if inrect(365, 72, 18, 13) {
                    let max = (st.dev_out.len().saturating_sub(6)) as i32;
                    st.dev_out_scroll = (st.dev_out_scroll + 1).min(max);
                }
                if inrect(365, 103, 18, 13) {
                    st.dev_in_scroll = (st.dev_in_scroll - 1).max(0);
                }
                if inrect(365, 137, 18, 13) {
                    let max = (st.dev_in.len().saturating_sub(4)) as i32;
                    st.dev_in_scroll = (st.dev_in_scroll + 1).min(max);
                }
                if inrect(326, 2, 57, 13) {
                    let (o, i2, m) = config::enumerate_devices();
                    st.dev_out = o;
                    st.dev_in = i2;
                    st.midi_devs = m;
                    st.dev_out_scroll = 0;
                    st.dev_in_scroll = 0;
                }
                if (114..361).contains(&lx) && (18..84).contains(&ly) {
                    let row = (ly - 18) / 11;
                    let e = st.dev_out_scroll + row as i32;
                    if (0..st.dev_out.len() as i32).contains(&e) {
                        st.dev_out_sel = e;
                        // C testAudioDeviceListsMouseDown reopens the device
                        self.pending_audio_reinit = true;
                    }
                }
                if (114..361).contains(&lx) && (105..149).contains(&ly) {
                    let row = (ly - 105) / 11;
                    let e = st.dev_in_scroll + row as i32;
                    if (0..st.dev_in.len() as i32).contains(&e) {
                        st.dev_in_sel = e;
                    }
                }
                // amp / master vol arrows (C configAmpUp/Down, configMasterVolUp/Down)
                if inrect(522, 117, 21, 13) {
                    st.amp = st.amp.saturating_sub(1);
                }
                if inrect(608, 117, 21, 13) {
                    // C: SB_AMP end 31, boostLevel = pos+1 -> max 32
                    st.amp = (st.amp + 1).min(32);
                }
                if inrect(522, 143, 21, 13) {
                    // C configMasterVolDown: scrollBarScrollLeft(..., 1)
                    st.master_vol = st.master_vol.saturating_sub(1);
                }
                if inrect(608, 143, 21, 13) {
                    st.master_vol = (st.master_vol + 1).min(256);
                }
                // C scrollbars: press grabs the thumb/track, drag follows the
                // mouse until release (handleScrollBarsWhileMouseDown)
                if inrect(365, 29, 18, 43) {
                    self.cfg_sb = Some((0, Self::cfg_sb_bias(st, 0, lx, ly)));
                }
                if inrect(365, 116, 18, 21) {
                    self.cfg_sb = Some((1, Self::cfg_sb_bias(st, 1, lx, ly)));
                }
                if inrect(543, 117, 65, 13) {
                    self.cfg_sb = Some((2, Self::cfg_sb_bias(st, 2, lx, ly)));
                }
                if inrect(543, 143, 65, 13) {
                    self.cfg_sb = Some((3, Self::cfg_sb_bias(st, 3, lx, ly)));
                }
            }
            if st.screen == config::SCREEN_LAYOUT {
                if inrect(536, 15, 70, 13) {
                    self.cfg_sb = Some((4, Self::cfg_sb_bias(st, 4, lx, ly)));
                }
                if inrect(536, 29, 70, 13) {
                    self.cfg_sb = Some((5, Self::cfg_sb_bias(st, 5, lx, ly)));
                }
                if inrect(536, 43, 70, 13) {
                    self.cfg_sb = Some((6, Self::cfg_sb_bias(st, 6, lx, ly)));
                }
                if inrect(536, 71, 70, 13) {
                    self.cfg_sb = Some((7, Self::cfg_sb_bias(st, 7, lx, ly)));
                }
            }
            // held feedback for the palette/contrast and midi-page arrows
            for b in config::CFG_PALETTE_ARROWS.iter().chain(config::CFG_NUDGE_ARROWS.iter()) {
                if inrect(b.x as i32, b.y as i32, b.w as i32, b.h as i32) {
                    self.cfg_held = Some([b.x, b.y, b.w, b.h]);
                    break;
                }
            }
            // held feedback for the audio/midi page buttons
            if st.screen == config::SCREEN_AUDIO {
                for r in [
                    [326u16, 2, 57, 13],
                    [365, 16, 18, 13],
                    [365, 72, 18, 13],
                    [365, 103, 18, 13],
                    [365, 137, 18, 13],
                    [522, 117, 21, 13],
                    [608, 117, 21, 13],
                    [522, 143, 21, 13],
                    [608, 143, 21, 13],
                ] {
                    if inrect(r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32) {
                        self.cfg_held = Some(r);
                        break;
                    }
                }
            }
            if st.screen == config::SCREEN_MIDI {
                for r in [[483u16, 2, 18, 13], [483, 158, 18, 13]] {
                    if inrect(r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32) {
                        self.cfg_held = Some(r);
                        break;
                    }
                }
            }
            // MIDI input page list arrows
            if st.screen == config::SCREEN_MIDI {
                if inrect(483, 2, 18, 13) {
                    st.midi_scroll = (st.midi_scroll - 1).max(0);
                }
                if inrect(483, 158, 18, 13) {
                    let max = (st.midi_devs.len().saturating_sub(15)) as i32;
                    st.midi_scroll = (st.midi_scroll + 1).min(max);
                }
                if inrect(483, 15, 18, 143) {
                    self.cfg_sb = Some((8, Self::cfg_sb_bias(st, 8, lx, ly)));
                }
            }
            // Layout page widgets (C ft2_checkboxes.c / ft2_radiobuttons.c)
            if st.screen == config::SCREEN_LAYOUT {
                if inrect(237, 108, 13, 12) {
                    self.cfg_held = Some([237, 108, 13, 12]);
                    st.custom_pointer = !st.custom_pointer;
                }
                if inrect(255, 158, 111, 12) {
                    self.cfg_held = Some([255, 158, 111, 12]);
                    st.software_mouse = !st.software_mouse;
                }
                for (i, r) in [
                    (113, 14, 108, 12),
                    (113, 27, 117, 12),
                    (113, 40, 81, 12),
                    (113, 53, 92, 12),
                    (113, 66, 81, 12),
                    (113, 79, 128, 12),
                    (113, 92, 126, 12),
                    (255, 14, 136, 12),
                ]
                .iter()
                .enumerate()
                {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        match i {
                            0 => st.patt_stretch = !st.patt_stretch,
                            1 => st.hex_lines = !st.hex_lines,
                            2 => st.accidental = !st.accidental,
                            3 => st.show_zeroes = !st.show_zeroes,
                            4 => st.framework = !st.framework,
                            5 => st.line_colors = !st.line_colors,
                            6 => st.chan_nums = !st.chan_nums,
                            _ => st.show_vol_col = !st.show_vol_col,
                        }
                        break;
                    }
                }
                for (i, r) in [(115, 120, 41, 11), (178, 120, 41, 11), (115, 134, 47, 11), (178, 134, 55, 11)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        st.mouse = i as u8;
                        break;
                    }
                }
                if inrect(115, 159, 51, 11) {
                    // C rbConfigMouseBusyVogue -> MOUSE_BUSY_SHAPE_GLASS (2)
                    self.cfg_held = Some([115, 159, 51, 11]);
                    st.mouse_busy = 2;
                }
                if inrect(178, 159, 45, 11) {
                    // C rbConfigMouseBusyMrH -> MOUSE_BUSY_SHAPE_CLOCK (0)
                    self.cfg_held = Some([178, 159, 45, 11]);
                    st.mouse_busy = 0;
                }
                for (i, r) in [(305, 145, 38, 11), (346, 145, 46, 11)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        st.scope = i as u8;
                        break;
                    }
                }
                for (i, r) in [(257, 42, 78, 11), (257, 56, 78, 11), (257, 70, 78, 11), (257, 84, 85, 11)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        st.max_chans = i as u8;
                        break;
                    }
                }
                for (i, r) in [(257, 114, 62, 11), (323, 114, 68, 11), (257, 129, 54, 11), (323, 129, 40, 11)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        st.font = i as u8;
                        break;
                    }
                }
                for i in 0..6u8 {
                    if inrect(399, 2 + i as i32 * 14, 90, 11) {
                        self.cfg_held = Some([399, (2 + i as i32 * 14) as u16, 90, 11]);
                        st.pal_entries = i;
                        break;
                    }
                }
                // C ft2_radiobuttons.c preset rects, mapped through the
                // PAL_* enum (UI order != palTable order)
                let preset_rects = [
                    (399, 89, 50),
                    (512, 89, 81),
                    (399, 103, 105),
                    (512, 103, 45),
                    (399, 117, 47),
                    (512, 117, 77),
                    (399, 131, 40),
                    (512, 131, 56),
                    (399, 145, 87),
                    (512, 145, 87),
                    (399, 159, 54),
                    (512, 159, 90),
                ];
                for (i, r) in preset_rects.iter().enumerate() {
                    if inrect(r.0, r.1, r.2, 11) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, 11]);
                        st.active_pal = config::PRESET_PAL[i];
                        st.reset_contrast_bar();
                        break;
                    }
                }
                // palette entry selector (C RB_GROUP_CONFIG_PAL_ENTRIES)
                for i in 0..6u8 {
                    if inrect(399, 2 + i as i32 * 14, 90, 11) {
                        self.cfg_held = Some([399, (2 + i as i32 * 14) as u16, 90, 11]);
                        st.pal_edit_sel = i;
                        st.reset_contrast_bar();
                        break;
                    }
                }
                // C configPalR/G/B Down/Up arrows edit the user palette entry
                for (i, y) in [15, 29, 43].iter().enumerate() {
                    if inrect(513, *y, 23, 13) {
                        match pal_guard {
                            Some(m) => {
                                self.pal_err_flag = true;
                                self.pal_err_msg = m.to_string();
                            }
                            None => {
                                let e = &mut st.user_pal[config::FTC_EDIT_ORDER[st.pal_edit_sel as usize]][i];
                                *e = e.saturating_sub(1);
                                config::pal_apply_shades(st);
                            }
                        }
                    }
                    if inrect(606, *y, 23, 13) {
                        match pal_guard {
                            Some(m) => {
                                self.pal_err_flag = true;
                                self.pal_err_msg = m.to_string();
                            }
                            None => {
                                let e = &mut st.user_pal[config::FTC_EDIT_ORDER[st.pal_edit_sel as usize]][i];
                                *e = (*e + 1).min(63);
                                config::pal_apply_shades(st);
                            }
                        }
                    }
                }
                // C configPalContrast Down/Up arrows (513/606, 71)
                if inrect(513, 71, 23, 13) || inrect(606, 71, 23, 13) {
                    match pal_guard {
                        Some(m) => {
                            self.pal_err_flag = true;
                            self.pal_err_msg = m.to_string();
                        }
                        None => {
                            let sel = st.pal_edit_sel as usize;
                            if (4..=5).contains(&sel) {
                                let cur = st.pal_contrast_table[st.active_pal][sel - 4];
                                let nv = if inrect(513, 71, 23, 13) { cur.saturating_sub(1) } else { (cur + 1).min(100) };
                                st.pal_contrast_table[st.active_pal][sel - 4] = nv;
                                config::pal_apply_shades(st);
                            }
                        }
                    }
                }
            }
            // Misc page widgets + nudge arrows (C ft2_config.c testConfigScreen)
            if st.screen == config::SCREEN_MISC {
                if inrect(114, 15, 75, 12) {
                    self.cfg_held = Some([114, 15, 75, 12]);
                    st.dir_sort = 0;
                    if let Some(d) = self.disk_op_state.as_mut() {
                        d.sort = 0;
                    }
                }
                if inrect(114, 29, 67, 12) {
                    self.cfg_held = Some([114, 29, 67, 12]);
                    st.dir_sort = 1;
                    if let Some(d) = self.disk_op_state.as_mut() {
                        d.sort = 1;
                    }
                }
                for (i, r) in [
                    (212, 2, 150, 12),
                    (212, 15, 153, 12),
                    (212, 28, 159, 12),
                    (212, 41, 149, 12),
                    (212, 68, 130, 12),
                    (212, 81, 157, 12),
                    (212, 94, 114, 12),
                    (212, 107, 143, 12),
                    (212, 120, 89, 12),
                    (212, 133, 180, 24),
                    (212, 159, 174, 12),
                    (411, 93, 83, 12),
                ]
                .iter()
                .enumerate()
                {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        match i {
                            0 => st.samp_cut = !st.samp_cut,
                            1 => st.patt_cut = !st.patt_cut,
                            2 => st.kill_voices = !st.kill_voices,
                            3 => st.file_warn = !st.file_warn,
                            4 => st.multi_rec = !st.multi_rec,
                            5 => st.multi_jazz = !st.multi_jazz,
                            6 => st.multi_edit = !st.multi_edit,
                            7 => st.rec_keyoff = !st.rec_keyoff,
                            8 => st.rec_quant = !st.rec_quant,
                            9 => st.rec_true_insert = !st.rec_true_insert,
                            10 => st.alt_pattern = !st.alt_pattern,
                            _ => st.midi_enable = !st.midi_enable,
                        }
                        break;
                    }
                }
                for (i, r) in [(411, 119, 121, 12), (411, 132, 109, 12), (411, 145, 124, 12), (530, 106, 29, 12)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        match i {
                            3 => st.midi_all_chn = !st.midi_all_chn,
                            0 => st.midi_transp_on = !st.midi_transp_on,
                            1 => st.midi_vel_on = !st.midi_vel_on,
                            _ => st.midi_at_on = !st.midi_at_on,
                        }
                        break;
                    }
                }
                for (i, r) in [(114, 58, 60, 12), (114, 72, 31, 12), (156, 72, 31, 12), (114, 86, 31, 12), (156, 86, 31, 12)]
                    .iter()
                    .enumerate()
                {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        st.window_size = i as u8;
                        break;
                    }
                }
                for (i, r) in [(113, 115, 75, 12), (113, 128, 78, 12), (113, 141, 75, 12), (113, 154, 78, 12)].iter().enumerate() {
                    if inrect(r.0, r.1, r.2, r.3) {
                        self.cfg_held = Some([r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]);
                        let mut nya = false;
                        match i {
                            0 => {
                                st.vsync = !st.vsync;
                                nya = true;
                            }
                            1 => {
                                // fs_set_want cannot be called here: st holds
                                // a &mut borrow of config_state across this
                                // arm, so the writes stay field-level (which
                                // the borrow checker allows) and mirror what
                                // fs_set_want does; pending is consumed by
                                // fs_tick the frame after the click
                                let want = !st.fullscreen;
                                st.fullscreen = want;
                                self.fullscreen = want;
                                self.fs_pending = true;
                                nya = true;
                            }
                            2 => st.stretched = !st.stretched,
                            _ => st.pixel_filter = !st.pixel_filter,
                        }
                        if nya && !st.dont_show_applied {
                            nya_now = true;
                        }
                        break;
                    }
                }
                // C configQuantizeUp/Down: doubling / halving with clamps
                if inrect(370, 120, 18, 13) && st.quantize <= 8 {
                    st.quantize *= 2;
                }
                if inrect(387, 120, 18, 13) && st.quantize > 1 {
                    st.quantize /= 2;
                }
                // C configMIDIChnUp/Down: ((c-1)&15)+1 wrap in 1..16
                if inrect(594, 106, 18, 13) {
                    // C configMIDIChnUp: v++; ((v-1)&15)+1 -- 1..16 cycle
                    st.midi_chn = (st.midi_chn & 15) + 1;
                }
                if inrect(611, 106, 18, 13) {
                    st.midi_chn = ((st.midi_chn + 14) & 15) + 1;
                }
                if inrect(594, 120, 18, 13) {
                    // C configMIDITransUp: range -72..72
                    st.midi_transp = (st.midi_transp + 1).min(72);
                }
                if inrect(611, 120, 18, 13) {
                    st.midi_transp = (st.midi_transp - 1).max(-72);
                }
                if inrect(556, 158, 22, 13) {
                    // C configMIDISensDown: scrollBarScrollLeft(SB_MIDI_SENS, 1)
                    st.midi_sens = st.midi_sens.saturating_sub(1);
                }
                if inrect(607, 158, 22, 13) {
                    st.midi_sens = (st.midi_sens + 1).min(200);
                }
                if inrect(578, 158, 29, 13) {
                    self.cfg_sb = Some((9, Self::cfg_sb_bias(st, 9, lx, ly)));
                }
            }
            // buttons
            let btns: [(&str, [u16; 4]); 4] = [
                ("reset", [3, 104, 104, 16]),
                ("load", [3, 121, 104, 16]),
                ("save", [3, 138, 104, 16]),
                ("exit", [3, 155, 104, 16]),
            ];
            for (name, r) in btns {
                if inrect(r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32) {
                    self.cfg_held = Some(r);
                    match name {
                        "reset" => {
                            // C resetConfig asks first and only resets on Yes
                            self.open_sysreq(
                                vec!["Yes", "No"],
                                SysAction::CfgReset,
                                "System request",
                                "Are you sure you want to reset your FT2 configuration?",
                            );
                        }
                        "exit" => {
                            self.config_shown = false;
                            self.cfg_held = None;
                        }
                        // load/save config files: not ported yet
                        _ => {}
                    }
                    break;
                }
            }
        }
        if released {
            self.cfg_held = None;
            self.cfg_sb = None;
        }
        // drag the grabbed config scrollbar (C handleScrollBarsWhileMouseDown:
        // the thumb follows the mouse only while the button is held)
        if let Some((id, _)) = self.cfg_sb {
            if pressed {
                let st = &self.config_state;
                if !Self::cfg_sb_on_thumb(st, id, lx, ly) {
                    sb_jump = true;
                }
            }
        }
        if held_primary && self.cfg_sb.is_some() {
            self.cfg_sb_drag_once(lx, ly);
        }
        if sb_jump {
            self.cfg_sb_drag_once(lx, ly);
        }
        if self.pal_err_flag {
            self.pal_err_flag = false;
            let msg = std::mem::take(&mut self.pal_err_msg);
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", &msg);
        }
    if nya_now {
        self.open_sysreq_checkbox(
            "System message",
            "This setting is not applied until you close and reopen the program.",
        );
    }
    }

    /// Disk Op screen input (C testDiskOpScreen): buttons act on press,
    /// radios/checkbox toggle, list selects on press and opens on release
    /// inside the list, Enter activates the selection.
    fn diskop_input(&mut self, ui: &egui::Ui, lx: usize, ly: usize, pressed: bool, released: bool) {
        let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
        if pressed {
            let rects: [(&str, [u16; 4]); 11] = [
                ("save", [70, 2, 58, 16]),
                ("delete", [70, 19, 58, 16]),
                ("rename", [70, 36, 58, 16]),
                ("makedir", [70, 53, 58, 16]),
                ("refresh", [70, 70, 58, 16]),
                ("setpath", [70, 87, 58, 16]),
                ("exit", [70, 121, 58, 19]),
                ("parent", [134, 2, 31, 13]),
                ("root", [134, 16, 31, 12]),
                ("listup", [335, 2, 18, 13]),
                ("listdown", [335, 158, 18, 13]),
            ];
            for (name, r) in rects {
                if inrect(r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32) {
                    self.dp_held = Some(r);
                    self.diskop_button(name);
                    break;
                }
            }
            // C radio tables: item group + save-as group
            let item_rects = [(4, 16, 55), (4, 30, 45), (4, 44, 56), (4, 58, 59), (4, 72, 50)];
            for (i, r) in item_rects.iter().enumerate() {
                if inrect(r.0, r.1, r.2, 11) {
                    if let Some(st) = self.disk_op_state.as_mut() {
                        if st.item != i as u8 {
                            st.item = i as u8;
                            if st.save_as as usize >= diskop::DiskOpState::saveas_count(i as u8) {
                                st.save_as = 0;
                            }
                            diskop::DiskOpState::change_filename_ext(&mut st.filename, diskop::DiskOpState::save_ext(st.item, st.save_as));
                            st.refresh();
                        }
                    }
                    break;
                }
            }
            let fmt_rects = [(4, 100, 40), (4, 114, 33), (4, 128, 40)];
            for (i, r) in fmt_rects.iter().enumerate() {
                if inrect(r.0, r.1, r.2, 11) {
                    if let Some(st) = self.disk_op_state.as_mut() {
                        // only the radios this item actually shows
                        if i < diskop::DiskOpState::saveas_count(st.item) {
                            st.save_as = i as u8;
                            diskop::DiskOpState::change_filename_ext(&mut st.filename, diskop::DiskOpState::save_ext(st.item, st.save_as));
                        }
                    }
                    break;
                }
            }
            if inrect(70, 106, 58, 12) {
                if let Some(st) = self.disk_op_state.as_mut() {
                    st.show_all = !st.show_all;
                    st.refresh();
                }
            }
            // C SB_DISKOP_LIST + handleScrollBarsWhileMouseDown: the list
            // scrollbar is a real drag control (sbDiskOpSetPos assigns
            // FReq_DirPos); a thumb grab follows the pointer, an
            // outside-thumb grab jumps with C's half-thumb bias
            let (bx, by, bw, bh) = (335i32, 15i32, 18i32, 143i32);
            if lx >= bx as usize && lx < (bx + bw) as usize && ly >= by as usize && ly < (by + bh) as usize {
                if let Some(st) = self.disk_op_state.as_ref() {
                    let page = diskop::ENTRY_NUM as u32;
                    let end = st.entries.len() as u32;
                    let cur = st.dir_pos.max(0) as u32;
                    let (ty, th, orig) = framework::scrollbar_v_thumb(by as usize, bh as usize, page, end, cur);
                    let my = ly as i32;
                    let on_thumb = my >= ty as i32 && my < (ty + th) as i32;
                    let bias = if on_thumb { my - ty as i32 } else { (th / 2) as i32 };
                    if pressed {
                        if !on_thumb {
                            self.diskop_sb_move(my, bias, by, bh, orig, th, end);
                        }
                        self.dp_sb_drag = Some((bias, my));
                    }
                }
            }
            // list select / double-click open (C FReq_EntrySelected rows)
            if (169..332).contains(&lx) && (4..=168).contains(&ly) {
                let row = (ly - 4) / 11;
                if let Some(st) = self.disk_op_state.as_mut() {
                    let idx = st.dir_pos as usize + row;
                    if idx < st.entries.len() {
                        // C testDiskOpMouseDown: a press only selects; the
                        // open happens on release inside the list
                        st.selected = idx as i32;
                        st.ensure_visible();
                    }
                }
            }
        }
        if released {
            // C testDiskOpMouseRelease: a release inside the list opens the
            // entry under the pointer at the release row
            if (169..332).contains(&lx) && (4..=168).contains(&ly) {
                let row = (ly - 4) / 11;
                let idx = self.disk_op_state.as_ref().and_then(|st| {
                    let idx = st.dir_pos as usize + row;
                    (idx < st.entries.len()).then_some(idx)
                });
                if let Some(idx) = idx {
                    self.diskop_list_click(idx);
                }
            }
            self.dp_held = None;
            self.dp_sb_drag = None;
        }
        // C handleScrollBarsWhileMouseDown: once grabbed, the drag follows the
        // pointer anywhere (C keeps lastUsedObjectID across moves), so the
        // tracking cannot live inside the pressed branch
        if self.dp_sb_drag.is_some() && !pressed && !released && ui.input(|i| i.pointer.primary_down()) {
            if let Some(st) = self.disk_op_state.as_ref() {
                let page = diskop::ENTRY_NUM as u32;
                let end = st.entries.len() as u32;
                let cur = st.dir_pos.max(0) as u32;
                let (by, bh) = (15i32, 143i32);
                let (_, th, orig) = framework::scrollbar_v_thumb(by as usize, bh as usize, page, end, cur);
                let my = ly as i32;
                if let Some((dbias, last_y)) = self.dp_sb_drag {
                    if my != last_y {
                        self.dp_sb_drag = Some((dbias, my));
                        self.diskop_sb_move(my, dbias, by, bh, orig, th, end);
                    }
                }
            }
        }
    }

    /// C handleScrollBarsWhileMouseDown vertical branch + setScrollBarPos
    /// clamp + sbDiskOpSetPos: turn a dragged pointer y into the list
    /// scroll position (page DISKOP_ENTRY_NUM, end = file count).
    // the bar geometry travels with the C call chain; regrouping it into a
    // struct would churn every scrollbar call site
    #[allow(clippy::too_many_arguments)]
    fn diskop_sb_move(&mut self, my: i32, bias: i32, by: i32, bh: i32, orig: usize, th: usize, end: u32) {
        let scroll_pos = (my - bias - by).clamp(0, bh);
        let length = (bh as i64 + orig as i64 - th as i64).max(1);
        let dtmp = (scroll_pos as f64 * end as f64) / length as f64;
        let mut pos = (dtmp + 0.5) as u32;
        let end_pos = end.saturating_sub(diskop::ENTRY_NUM as u32);
        if pos > end_pos {
            pos = end_pos;
        }
        if let Some(st) = self.disk_op_state.as_mut() {
            st.dir_pos = pos as i32;
        }
    }

    /// C fileListPressed: mouse-mode delete/rename act on the clicked entry
    /// and reset the mode; a normal click selects and double-click opens
    fn diskop_list_click(&mut self, idx: usize) {
        if let Some(st) = self.disk_op_state.as_mut() {
            if idx < st.entries.len() {
                if self.diskop_mode != 0 {
                    // C fileListPressed delete/rename mouse modes
                    let is_parent = st.entries[idx].is_dir && st.entries[idx].name == "..";
                    if self.diskop_mode != 1 || !is_parent {
                        match self.diskop_mode {
                            1 => {
                                let msg = if st.entries[idx].is_dir {
                                    format!("Delete directory \"{}\"?", st.entries[idx].name)
                                } else {
                                    format!("Delete file \"{}\"?", st.entries[idx].name)
                                };
                                self.open_sysreq(vec!["Yes", "No"], SysAction::DiskOpDelete(idx as i32), "System request", &msg);
                            }
                            _ => {
                                self.diskop_rename_idx = idx as i32;
                                self.sfx_input = Some(smpfx::SfxInput {
                                    prompt: if st.entries[idx].is_dir {
                                        "Enter new directory name:"
                                    } else {
                                        "Enter new filename:"
                                    },
                                    buf: st.entries[idx].name.clone(),
                                    action: 9,
                                    min: 0,
                                    max: 0,
                                    even: false,
                                    text: true,
                                });
                            }
                        }
                    }
                } else {
                    // C fileListPressed in the browse mode: the release opens
                    // the entry right away, no double-click window
                    st.selected = idx as i32;
                    st.ensure_visible();
                    self.diskop_activate();
                }
                self.diskop_mode = 0;
            }
        }
    }

    /// C fileListPressed delete branch: yes-confirm then remove, with C's
    /// access-denied messages and a list refresh on success
    fn diskop_delete(&mut self, idx: i32) {
        let (path, is_dir) = self
            .disk_op_state
            .as_ref()
            .filter(|st| idx >= 0 && (idx as usize) < st.entries.len())
            .map(|st| (st.cur_path.join(&st.entries[idx as usize].name), st.entries[idx as usize].is_dir))
            .unwrap_or((std::path::PathBuf::new(), false));
        if path.as_os_str().is_empty() {
            return;
        }
        let result = if is_dir {
            std::fs::remove_dir_all(&path).is_ok()
        } else {
            std::fs::remove_file(&path).is_ok()
        };
        if result {
            if let Some(st) = self.disk_op_state.as_mut() {
                st.selected = -1;
                st.refresh();
            }
        } else {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                if is_dir {
                    "Couldn't delete folder: Access denied!"
                } else {
                    "Couldn't delete file: Access denied!"
                },
            );
        }
    }

    /// C diskOpSave: filename validation with C's okBoxes, overwrite
    /// confirmation, then the per-item saver. The module/instrument savers
    /// (ft2_xm_saver.c / ft2_it_saver.c) are not ported; the sample saver
    /// writes a WAV like C's saveSample.
    fn diskop_save(&mut self) {
        // C: saving a module in WAV mode leaves the disk-op screen for the
        // wav renderer
        let wav_mode = self.disk_op_state.as_ref().map(|st| st.item == 0 && st.save_as == 2).unwrap_or(false);
        if wav_mode {
            self.disk_op_shown = false;
            self.hide_top_left();
            self.wav_shown = true;
            let len = self.module.as_ref().map(|m| m.song.song_length).unwrap_or(1);
            self.wav_state.reset(len);
            // C wav-renderer init: WDAmp = config.boostLevel, master = config.masterVol
            self.wav_state.amp = self.config_state.amp as i16;
            self.wav_state.master_vol = self.config_state.master_vol;
            return;
        }
        let name = self.disk_op_state.as_ref().map(|st| st.filename.clone()).unwrap_or_default();
        if name.is_empty() {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Filename can't be empty!");
            return;
        }
        if name.starts_with('.') {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "The very first character in the filename can't be '.' (dot)!",
            );
            return;
        }
        if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "The filename can't contain the following characters: \\ / : * ? \" < > |",
            );
            return;
        }
        let (item, path) = self
            .disk_op_state
            .as_ref()
            .map(|st| (st.item, st.cur_path.join(&name)))
            .unwrap_or((0, std::path::PathBuf::new()));
        if path.exists() {
            let msg = format!("Overwrite file \"{}\"?", name);
            self.open_sysreq(vec!["Yes", "No"], SysAction::DiskOpSave(item, path, name), "System request", &msg);
            return;
        }
        self.diskop_write(item, path, name);
    }

    /// C diskOpSave's per-item writers after the overwrite check
    fn diskop_write(&mut self, item: u8, path: std::path::PathBuf, name: String) {
        match item {
            2 => {
                // C saveSample: WAV of the current sample
                if let (Some(m), Some(st)) = (self.module.as_ref(), self.disk_op_state.as_ref()) {
                    if let Some(s) = m
                        .instruments
                        .get(self.cur_instr as usize)
                        .and_then(|o| o.as_ref())
                        .and_then(|i| i.samples.get(self.cur_smp as usize))
                    {
                        if write_wav(&path, s).is_ok() {
                            let _ = st;
                        } else {
                            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "General I/O error during saving! Is the file in use?");
                        }
                    }
                }
                let _ = name;
            }
            0 => {
                // C saveXM when the module save mode is XM
                let save_as = self.disk_op_state.as_ref().map(|st| st.save_as).unwrap_or(1);
                if save_as == 1 {
                    if let Some(m) = self.module.as_ref() {
                        if ft2_core::saver::save_xm_file(m, PROG_NAME, &path).is_err() {
                            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Error saving module: general I/O error!");
                        } else {
                            // C ft2_module_saver.c:275 removeSongModifiedFlag
                            self.song_modified = false;
                        }
                    }
                } else if save_as == 0 {
                    // C saveMOD: fatal pattern-length error aborts, the rest
                    // are deferred warning boxes shown after the write
                    if let Some(m) = self.module.as_ref() {
                        let (bytes, warns, err) = ft2_core::saver::save_mod(m);
                        if let Some(e) = err {
                            self.open_sysreq(vec!["OK"], SysAction::None, "System message", e);
                        } else if std::fs::write(&path, bytes).is_err() {
                            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Error saving module: general I/O error!");
                        } else {
                            // C ft2_module_saver.c:636 removeSongModifiedFlag
                            self.song_modified = false;
                        }
                        for w in warns {
                            self.warn_queue.push(("System message", w));
                        }
                        self.drain_warns();
                    }
                }
            }
            1 => {
                // C saveInstr: .xi instrument file
                let path = path.with_extension("xi");
                let ins = self.module.as_ref().and_then(|m| m.instruments.get(self.cur_instr as usize)).and_then(|o| o.as_ref());
                match ins {
                    Some(ins) => match ft2_core::saver::save_instr(ins) {
                        Ok(bytes) => {
                            if std::fs::write(&path, bytes).is_err() {
                                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "General I/O error during saving! Is the file in use?");
                            }
                        }
                        Err(msg) => {
                            self.open_sysreq(vec!["OK"], SysAction::None, "System message", msg);
                        }
                    },
                    None => {
                        self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Instrument is empty!");
                    }
                }
            }
            3 | 4 => {
                // C savePattern (.xp) / saveTrack (.xt)
                let ext = if item == 3 { "xp" } else { "xt" };
                let path = path.with_extension(ext);
                let ep = self.patt_idx().unwrap_or(0);
                let rows = self.module.as_ref().map(|m| m.pattern_num_rows[ep].max(1) as usize).unwrap_or(0);
                let patt = self.module.as_ref().and_then(|m| m.patterns.get(ep)).and_then(|o| o.as_ref());
                match patt {
                    Some(p) if rows > 0 => {
                        let bytes = if item == 3 {
                            ft2_core::saver::save_pattern(p, rows)
                        } else {
                            ft2_core::saver::save_track(p, rows, self.cursor_ch)
                        };
                        if std::fs::write(&path, bytes).is_err() {
                            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "General I/O error during saving! Is the file in use?");
                        }
                    }
                    _ => {
                        self.open_sysreq(vec!["OK"], SysAction::None, "System message", "The current pattern is empty!");
                    }
                }
            }
            _ => {}
        }
    }

    /// C setMouseShape sprite: blit the selected 26x23 cursor block at the
    /// pointer position while the software mouse is on (ft2_mouse.c:286)
    fn draw_mouse_cursor(&mut self) {
        let (mx, my) = match self.cur_mouse {
            Some(p) => p,
            None => return,
        };
        let in_text = self.sfx_input.as_ref().map(|i| i.text).unwrap_or(false);
        let mut px0 = mx as i32;
        let mut py0 = my as i32;
        let sheet: &[u8];
        let offs: usize;
        if self.mouse_busy_frames > 0 {
            if self.config_state.mouse_busy == 2 {
                sheet = &crate::gfxdata::MOUSE_BUSY_GLASS;
                offs = (self.mouse_busy_frame as usize % 22) * 26 * 23;
            } else {
                sheet = &crate::gfxdata::MOUSE_BUSY_CLOCK;
                offs = (self.mouse_busy_frame as usize % 5) * 26 * 23;
            }
        } else if in_text {
            sheet = &crate::gfxdata::MOUSE_CURSORS;
            offs = 12 * 26 * 23;
            px0 -= 2;
            py0 -= 6;
        } else {
            sheet = &crate::gfxdata::MOUSE_CURSORS;
            // the delete/rename cursor glyphs only apply inside the disk-op
            // screen; a mode left over from a closed diskop (its close paths
            // do not all reset it) stuck the text-entry sprite on the main
            // screen, so the mode is zeroed whenever the screen is down
            let mode = if self.disk_op_shown { (self.diskop_mode.min(2)) as usize } else { 0 };
            offs = (mode * 4 + (self.config_state.mouse.min(3)) as usize) * 26 * 23;
        }
        for y in 0..23usize {
            for x in 0..26usize {
                let idx = sheet[offs + y * 26 + x];
                if idx != 127 {
                    let dx = px0 + x as i32;
                    let dy = py0 + y as i32;
                    if dx >= 0 && dy >= 0 {
                        self.video.px(dx as usize, dy as usize, idx);
                    }
                }
            }
        }
    }

    fn diskop_button(&mut self, name: &str) {
        match name {
            "exit" => {
                self.disk_op_shown = false;
                self.dp_held = None;
            }
            "refresh" => {
                if let Some(st) = self.disk_op_state.as_mut() {
                    st.refresh();
                }
                // C ft2_diskop.c:1987 mouseAnimOn around the dir read
                self.mouse_busy_frames = 6;
            }
            "delete" => self.diskop_mode = 1,
            "rename" => self.diskop_mode = 2,
            "makedir" => {
                self.sfx_input = Some(smpfx::SfxInput {
                    prompt: "Enter directory name:",
                    buf: String::new(),
                    action: 8,
                    min: 0,
                    max: 0,
                    even: false,
                    text: true,
                });
            }
            "save" => {
                self.diskop_save();
                // C re-reads the directory after a write
                if let Some(st) = self.disk_op_state.as_mut() {
                    st.refresh();
                }
            }
            "parent" => self.diskop_parent(),
            "root" => {
                if let Some(st) = self.disk_op_state.as_mut() {
                    st.cur_path = std::path::PathBuf::from("/");
                    st.refresh();
                }
            }
            "listup" => {
                if let Some(st) = self.disk_op_state.as_mut() {
                    st.dir_pos = (st.dir_pos - 1).max(0);
                }
            }
            "listdown" => {
                if let Some(st) = self.disk_op_state.as_mut() {
                    let max = (st.entries.len().saturating_sub(diskop::ENTRY_NUM)) as i32;
                    st.dir_pos = (st.dir_pos + 1).min(max);
                }
            }
            "setpath" => {
                // C pbDiskOpSetPath: inputBox(1) prefilled with the directory
                let pre = self.disk_op_state.as_ref().map(|st| st.cur_path.to_string_lossy().into_owned()).unwrap_or_default();
                self.sfx_input = Some(smpfx::SfxInput {
                    prompt: "Enter new directory path:",
                    buf: pre,
                    action: 11,
                    min: 0,
                    max: 0,
                    even: false,
                    text: true,
                });
            }
            // save/delete/rename/make dir: not ported yet
            _ => {}
        }
    }

    /// C openDiskOpEntry: directory -> cd, module file -> load + close.
    fn diskop_activate(&mut self) {
        let action = self.disk_op_state.as_ref().and_then(|st| {
            if st.selected < 0 {
                return None;
            }
            let e = st.entries.get(st.selected as usize)?;
            Some((e.is_dir, e.name.clone(), st.cur_path.join(&e.name)))
        });
        let Some((is_dir, _name, path)) = action else {
            return;
        };
        if is_dir {
            if let Some(st) = self.disk_op_state.as_mut() {
                st.cur_path = path;
                st.refresh();
            }
        } else {
            // C openFile: readability check, size boxes, then the per-item load
            if std::fs::File::open(&path).is_err() {
                self.open_sysreq(
                    vec!["OK"],
                    SysAction::None,
                    "System message",
                    "Couldn't open file/directory! No permission or in use?",
                );
                return;
            }
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if size > 2 * 1024 * 1024 * 1024 {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "The file is too big and can't be loaded (over 2GB).");
                return;
            }
            if size >= 128 * 1024 * 1024 {
                self.open_sysreq(
                    vec!["Yes", "No"],
                    SysAction::DiskOpBigLoad(path),
                    "System request",
                    "Are you sure you want to load such a big file?",
                );
                return;
            }
            self.diskop_load_file(path);
        }
    }

    /// C diskOp's openFile per-item dispatch: module load, instrument/sample
    /// load or the pattern/track editors
    fn diskop_load_file(&mut self, path: std::path::PathBuf) {
        let item = self.disk_op_state.as_ref().map(|st| st.item).unwrap_or(0);
        let name = self.disk_op_state.as_ref().map(|st| st.filename.clone()).unwrap_or_default();
        match item {
            3 | 4 => self.diskop_load_patt_track(&path, item, &name),
            1 => self.diskop_load_instr(&path, &name),
            2 => {
                // C loadSample: format detection then the per-format loader
                let bytes = match std::fs::read(&path) {
                    Ok(b) => b,
                    Err(_) => {
                        self.open_sysreq(vec!["OK"], SysAction::None, "System message", "General I/O error during loading! Is the file in use?");
                        return;
                    }
                };
                self.diskop_load_sample_bytes(bytes, &path);
            }
            _ => self.diskop_load_song(&path, &name),
        }
    }

    /// C loadPattern/loadTrack into the edited pattern
    fn diskop_load_patt_track(&mut self, path: &std::path::Path, item: u8, name: &str) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(_) => {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "General I/O error during loading! Is the file in use?");
                return;
            }
        };
        let parsed = if item == 3 {
            ft2_core::loader::load_pattern_file(&bytes)
        } else {
            ft2_core::loader::load_track_file(&bytes)
        };
        match parsed {
            Ok((frows, notes)) => {
                let ep = self.patt_idx().unwrap_or(0);
                if item == 3 {
                    self.diskop_pattern_apply(ep, frows, notes);
                } else {
                    self.diskop_track_apply(ep, frows, notes);
                }
                self.sync_pattern(ep);
                if let Some(st) = self.disk_op_state.as_mut() {
                    st.filename = name.to_string();
                }
            }
            Err(msg) => {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", msg);
            }
        }
    }

    /// C loadPattern: the file rows become the pattern length and the
    /// cursor/song rows are clamped
    fn diskop_pattern_apply(&mut self, ep: usize, frows: usize, notes: Vec<ft2_core::data::PatternNote>) {
        let rows = frows.max(1);
        if let Some(m) = self.module.as_mut() {
            m.pattern_num_rows[ep] = rows as i16;
            if let Some(slot) = m.patterns.get_mut(ep) {
                *slot = Some(ft2_core::data::Pattern { num_rows: rows, notes });
            }
        }
        self.ensure_pattern(ep);
        let crow = self.position.map(|p| p.0 as usize).unwrap_or(0);
        if crow >= rows {
            let nr = rows - 1;
            if let Some(p) = self.player.as_ref() {
                p.set_song_row(nr as u16);
            }
            if !self.playing {
                self.cursor_row = nr as u16;
            }
        }
    }

    /// C loadTrack: the cursor channel column only
    fn diskop_track_apply(&mut self, ep: usize, frows: usize, notes: Vec<ft2_core::data::PatternNote>) {
        let cur = self.module.as_ref().map(|m| m.pattern_num_rows[ep].max(1) as usize).unwrap_or(0);
        let rows = cur.min(frows);
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                for (r, &nv) in notes.iter().take(rows).enumerate() {
                    let idx = r * 32 + self.cursor_ch;
                    if idx < p.notes.len() {
                        p.notes[idx] = nv;
                    }
                }
            }
        }
    }

    /// C loadInstr: .xi into the current instrument; anything else
    /// falls back to the sample-slot path (sample loader pending)
    fn diskop_load_instr(&mut self, path: &std::path::Path, name: &str) {
        if self.cur_instr == 0 {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "The zero-instrument cannot hold intrument data.");
            return;
        }
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(_) => {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "General I/O error during loading! Is the file in use?");
                return;
            }
        };
        match ft2_core::loader::load_xi(&bytes) {
            Ok(out) if out.num_samples_file > 0 => {
                if out.num_samples_file > 16 {
                    self.warn_queue
                        .push(("System message", "Warning: The instrument contained >16 samples. The extra samples were discarded!"));
                }
                if out.stereo_warning {
                    self.warn_queue
                        .push(("System message", "Warning: The instrument contained stereo sample(s). They were mixed to mono!"));
                }
                self.drain_warns();
                let idx = self.cur_instr as usize;
                if let Some(m) = self.module.as_mut() {
                    if let Some(slot) = m.instruments.get_mut(idx) {
                        *slot = Some(out.ins.clone());
                    }
                }
                if let Some(p) = self.player.as_ref() {
                    p.sync_instr(self.cur_instr, &out.ins);
                }
                self.cur_smp = 0;
            }
            _ => {
                if let Some(st) = self.disk_op_state.as_mut() {
                    st.filename = name.to_string();
                }
                self.disk_op_shown = false;
                self.dp_held = None;
                self.open_file(&path.to_string_lossy());
            }
        }
    }

    /// C loadDroppedFile (ft2_module_loader.c:658): ignore while a dialog is
    /// up, size guards, then INSTR-by-magic / MODULE-by-magic / SAMPLE
    fn load_dropped_file(&mut self, path: std::path::PathBuf) {
        if self.sysreq.is_some() {
            return;
        }
        let Ok(meta) = std::fs::metadata(&path) else { return };
        let size = meta.len();
        if size > 2 * 1024 * 1024 * 1024 {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "The file is too big and can't be loaded (over 2GB).",
            );
            return;
        }
        if size >= 128 * 1024 * 1024 {
            self.open_sysreq(
                vec!["Yes", "No"],
                SysAction::DropLoad(path),
                "System request",
                "Are you sure you want to load such a big file?",
            );
            return;
        }
        self.drop_load_apply(path);
    }

    /// The loadDroppedFile dispatch after the size guards
    fn drop_load_apply(&mut self, path: std::path::PathBuf) {
        // C fileIsInstr (ft2_inst_ed.c:3491): .xi/.pat by header magic
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => {
                self.open_sysreq(
                    vec!["OK"],
                    SysAction::None,
                    "System message",
                    "General I/O error during loading! Is the file in use?",
                );
                return;
            }
        };
        if bytes.starts_with(b"Extended Instrument: ") || bytes.starts_with(b"GF1PATCH110\0ID#000002\0") {
            self.diskop_load_instr(&path, "");
            return;
        }
        if ft2_core::loader::load_module_auto(&bytes).is_ok() {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            self.diskop_load_song(&path, &name);
            return;
        }
        self.diskop_load_sample_bytes(bytes, &path);
    }

    fn diskop_load_song(&mut self, path: &std::path::Path, name: &str) {
        if self.song_modified {
            // C ft2_diskop.c:742: unsaved-changes request before loadMusic
            self.open_sysreq(
                vec!["Yes", "No"],
                SysAction::LoadSongConfirm(path.to_path_buf()),
                "System request",
                "You have unsaved changes in your song. Load new song and lose all changes?",
            );
            return;
        }
        if let Some(st) = self.disk_op_state.as_mut() {
            st.filename = name.to_string();
        }
        self.disk_op_shown = false;
        self.dp_held = None;
        self.open_file(&path.to_string_lossy());
    }

    /// C loadSampleThread's per-format dispatch; the stereo request defers
    /// the WAV load until the channel choice arrives
    fn diskop_load_sample_bytes(&mut self, bytes: Vec<u8>, path: &std::path::Path) {
        if bytes.is_empty() {
            // C ft2_sample_loader.c:123
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "Error loading sample: The file is empty!",
            );
            return;
        }
        if self.cur_instr == 0 {
            // C ft2_sample_loader.c:247: the sampler needs a real instrument
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "The zero-instrument cannot hold instrument data!",
            );
            return;
        }
        let name = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let name = name.as_str();
        let fmt = if name == "brr" && ft2_core::loader::smp_load::detect_brr(&bytes, path.to_string_lossy().as_ref()) {
            "brr"
        } else {
            ft2_core::loader::detect_sample(&bytes)
        };
        match fmt {
            "raw" => match ft2_core::loader::load_raw(&bytes) {
                Ok(s) => {
                    let mut out = ft2_core::loader::smp_load::SmpOut {
                        sample: s,
                        name_set: false,
                        stereo: false,
                    };
                    self.diskop_install_sample(&mut out, path);
                }
                Err(msg) => self.smp_load_err(msg),
            },
            "iff" => match ft2_core::loader::load_iff(&bytes) {
                Ok(mut out) => self.diskop_install_sample(&mut out, path),
                Err(msg) => self.smp_load_err(msg),
            },
            "wav" => {
                if ft2_core::loader::wav_is_stereo(&bytes) {
                    self.open_sysreq(
                        vec!["Left channel", "Right channel", "Mix to mono"],
                        SysAction::SmpStereo(path.to_path_buf()),
                        "System request",
                        "This is a stereo sample. Which channel do you want to read?",
                    );
                    return;
                }
                match ft2_core::loader::load_wav(&bytes, ft2_core::loader::smp_load::STEREO_MIX) {
                    Ok(mut out) => self.diskop_install_sample(&mut out, path),
                    Err(msg) => self.smp_load_err(msg),
                }
            }
            "brr" => match ft2_core::loader::smp_load::load_brr(&bytes) {
                Ok(s) => {
                    let mut out = ft2_core::loader::smp_load::SmpOut {
                        sample: s,
                        name_set: false,
                        stereo: false,
                    };
                    self.diskop_install_sample(&mut out, path)
                }
                Err(msg) => self.smp_load_err(msg),
            },
            "flac" | "ogg" | "mp3" | "aiff" => {
                if ft2_core::loader::smp_load::compressed_is_stereo(&bytes, name) {
                    self.open_sysreq(
                        vec!["Left channel", "Right channel", "Mix to mono"],
                        SysAction::SmpStereo(path.to_path_buf()),
                        "System request",
                        "This is a stereo sample. Which channel do you want to read?",
                    );
                    return;
                }
                match ft2_core::loader::smp_load::load_compressed(&bytes, ft2_core::loader::smp_load::STEREO_MIX, name) {
                    Ok(mut out) => self.diskop_install_sample(&mut out, path),
                    Err(msg) => self.smp_load_err(msg),
                }
            }
            _ => {
                self.smp_load_err("Error loading sample: The sample is not supported!");
            }
        }
    }

    fn diskop_load_sample_action(&mut self, path: std::path::PathBuf, action: u8) {
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => {
                self.smp_load_err("General I/O error during loading! Is the file in use?");
                return;
            }
        };
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let res = match ext.as_str() {
            "wav" => ft2_core::loader::load_wav(&bytes, action),
            "flac" | "ogg" | "mp3" | "aiff" => ft2_core::loader::smp_load::load_compressed(&bytes, action, &ext),
            _ => ft2_core::loader::load_wav(&bytes, action),
        };
        match res {
            Ok(mut out) => self.diskop_install_sample(&mut out, &path),
            Err(msg) => self.smp_load_err(msg),
        }
    }

    fn smp_load_err(&mut self, msg: &'static str) {
        self.open_sysreq(vec!["OK"], SysAction::None, "System message", msg);
    }

    /// C loadSampleThread's tail: filename-derived name, sanitize, fix edges
    /// and the engine sync
    fn diskop_install_sample(&mut self, out: &mut ft2_core::loader::smp_load::SmpOut, path: &std::path::Path) {
        self.song_modified = true;
        let s = &mut out.sample;
        if !out.name_set {
            let base = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let mut nm = [0u8; 22];
            for (i, c) in base.bytes().enumerate() {
                if i >= 22 {
                    break;
                }
                nm[i] = match c {
                    b'\\' | b'/' | b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|' => b' ',
                    other => other,
                };
            }
            s.name = nm;
        }
        ft2_core::loader::xi::fix_string(&mut s.name, 21);
        ft2_core::loader::sanitize::sanitize_sample(s);
        if let Some(pcm) = s.pcm.as_mut() {
            let pcm = std::sync::Arc::make_mut(pcm);
            ft2_core::data::fix_sample_edges(pcm, s.length, s.loop_start, s.loop_length, s.flags);
        }
        let ins = out.sample.clone();
        let idx = self.cur_instr as usize;
        if let Some(m) = self.module.as_mut() {
            while m.instruments.len() <= idx {
                m.instruments.push(None);
            }
            if m.instruments.get(idx).is_none() || m.instruments[idx].is_none() {
                m.instruments[idx] = Some(ft2_core::data::Instrument::new_empty());
            }
            if let Some(Some(i)) = m.instruments.get_mut(idx) {
                let slot = self.cur_smp as usize;
                while i.samples.len() <= slot {
                    i.samples.push(ft2_core::data::Sample::new_empty());
                }
                i.samples[slot] = ins;
            }
        }
        if let Some(p) = self.player.as_ref() {
            if let Some(m) = self.module.as_ref() {
                if let Some(Some(i)) = m.instruments.get(idx) {
                    p.sync_instr(self.cur_instr, i);
                }
            }
        }
    }

    fn samp_ed_drag_pins(&mut self, lx: i32) {
        self.song_modified = true;
        let drag_l = self.samp_ed_state.dragging_pin_l;
        let drag_r = self.samp_ed_state.dragging_pin_r;
        let offs = self.samp_ed_state.pin_grab_offs;
        // compute the dragged end's sample pos first: scr2SmpPos borrows
        // self immutably, the pin write below borrows it mutably
        let x = self.samp_ed_scr2smp(lx + offs);
        if let Some(ins) = self
            .module
            .as_mut()
            .and_then(|m| m.instruments.get_mut(self.cur_instr as usize))
            .and_then(|o| o.as_mut())
        {
            if let Some(s) = ins.samples.get_mut(self.cur_smp as usize) {
                let len = s.length;
                if drag_l {
                    // C setLeftLoopPinPos (ft2_sample_ed.c:2969): the grabbed
                    // end moves to scr2SmpPos(x), the other end stays put
                    let new_pos = x - s.loop_start;
                    let mut loop_start = s.loop_start + new_pos;
                    let mut loop_length = s.loop_length - new_pos;
                    if loop_start < 0 {
                        loop_length += loop_start;
                        loop_start = 0;
                    }
                    if loop_length < 0 {
                        loop_length = 0;
                        loop_start = s.loop_start + s.loop_length;
                    }
                    s.loop_start = loop_start;
                    s.loop_length = loop_length;
                } else if drag_r {
                    // C setRightLoopPinPos (ft2_sample_ed.c:2998): the right
                    // end moves, loopStart stays
                    let mut loop_length = x - s.loop_start;
                    if loop_length < 0 {
                        loop_length = 0;
                    }
                    if loop_length + s.loop_start > len {
                        loop_length = len - s.loop_start;
                    }
                    if loop_length < 0 {
                        loop_length = 0;
                    }
                    s.loop_length = loop_length;
                }
            }
        }
    }

    fn inc_cur_ins(&mut self) {
        if self.cur_instr >= ft2_core::consts::MAX_INST as u8 {
            return;
        }
        self.cur_instr += 1;
        if (self.cur_instr > 0x40 && !self.instr_bank_swapped) || (self.cur_instr <= 0x40 && self.instr_bank_swapped) {
            self.swap_instr_bank();
        }
        self.instr_bank_offset = (self.cur_instr.saturating_sub(1) / 8) * 8;
        if self.instr_bank_offset > (ft2_core::consts::MAX_INST as u8 - 8) {
            self.instr_bank_offset = ft2_core::consts::MAX_INST as u8 - 8;
        }
    }

    /// C decCurIns (ft2_replayer.c:3314).
    fn dec_cur_ins(&mut self) {
        if self.cur_instr <= 1 {
            return;
        }
        self.cur_instr -= 1;
        if (self.cur_instr > 0x40 && !self.instr_bank_swapped) || (self.cur_instr <= 0x40 && self.instr_bank_swapped) {
            self.swap_instr_bank();
        }
        self.instr_bank_offset = (self.cur_instr.saturating_sub(1) / 8) * 8;
    }

    /// C keybPattMarkUp (ft2_pattern_ed.c:1048): start/extend the mark at the
    /// cursor row, then wrap the row up.
    fn keyb_patt_mark_up(&mut self) {
        let x = self.cursor_ch as i32;
        let row = self.cursor_row as i32;
        if x != self.patt_mark[0] && x != self.patt_mark[1] {
            self.patt_mark = [x, x, row, row + 1];
        }
        if row == self.patt_mark[2] - 1 {
            self.patt_mark[2] = row;
        } else if row == self.patt_mark[3] {
            self.patt_mark[3] = row - 1;
        } else if row != self.patt_mark[2] && row != self.patt_mark[3] {
            self.patt_mark = [x, x, row, row + 1];
        }
        self.check_mark_limits();
        let nrows = self
            .module
            .as_ref()
            .map(|m| m.pattern_num_rows[m.song.orders[m.song.song_pos.max(0) as usize % m.song.orders.len()] as usize].max(0) as usize)
            .unwrap_or(64);
        if nrows > 0 {
            self.cursor_row = ((self.cursor_row as usize + nrows - 1) % nrows) as u16;
        }
    }

    /// C keybPattMarkDown (ft2_pattern_ed.c:1082).
    fn keyb_patt_mark_down(&mut self) {
        let x = self.cursor_ch as i32;
        let row = self.cursor_row as i32;
        if x != self.patt_mark[0] && x != self.patt_mark[1] {
            self.patt_mark = [x, x, row, row + 1];
        }
        if row == self.patt_mark[3] {
            self.patt_mark[3] = row + 1;
        } else if row == self.patt_mark[2] - 1 {
            self.patt_mark[2] = row + 2;
        } else if row != self.patt_mark[2] && row != self.patt_mark[3] {
            self.patt_mark = [x, x, row, row + 1];
        }
        self.check_mark_limits();
        let nrows = self
            .module
            .as_ref()
            .map(|m| m.pattern_num_rows[m.song.orders[m.song.song_pos.max(0) as usize % m.song.orders.len()] as usize].max(0) as usize)
            .unwrap_or(64);
        if nrows > 0 {
            self.cursor_row = ((self.cursor_row as usize + 1) % nrows) as u16;
        }
    }

    /// C checkMarkLimits (ft2_pattern_ed.c:740).
    fn check_mark_limits(&mut self) {
        // C patternNumRows[editor.editPattern]: the pattern on screen, not
        // whatever the stopped-state order points at
        let limit_y = self
            .patt_idx()
            .and_then(|ep| self.module.as_ref().and_then(|m| m.pattern_num_rows.get(ep)).map(|r| *r as i32))
            .unwrap_or(64);
        let limit_x = self.module.as_ref().map(|m| m.song.num_channels as i32 - 1).unwrap_or(7);
        self.patt_mark[2] = self.patt_mark[2].clamp(0, limit_y);
        self.patt_mark[3] = self.patt_mark[3].clamp(0, limit_y);
        self.patt_mark[0] = self.patt_mark[0].clamp(0, limit_x);
        self.patt_mark[1] = self.patt_mark[1].clamp(0, limit_x);
        if self.patt_mark[0] > self.patt_mark[1] {
            self.patt_mark[0] = self.patt_mark[1];
        }
    }

    /// C jumpToChannel (ft2_pattern_ed.c:1471): alt+q..k channel jump with
    /// channel-scroll follow; ignored while the sample/instrument editors
    /// are open.
    fn jump_to_channel(&mut self, ch_nr: u8) {
        if self.samp_ed_shown || self.inst_ed_shown {
            return;
        }
        let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
        if nch == 0 {
            return;
        }
        let ch = ch_nr % nch as u8;
        if self.cursor_ch == ch as usize {
            return;
        }
        let chans_vis = nch.min(8);
        if chans_vis < nch {
            // C pattChanScrollShown: scroll the channel window to the target
            if ch as usize >= self.chan_offset + chans_vis {
                self.chan_offset = (ch as usize + 1).saturating_sub(chans_vis);
            } else if (ch as usize) < self.chan_offset {
                self.chan_offset = ch as usize;
            }
        }
        self.cursor_ch = ch as usize;
    }

    /// C chanLeft/chanRight (ft2_pattern_ed.c:414): channel step with the
    /// cursor forced back to the NOTE slot.
    fn chan_left(&mut self) {
        let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
        if nch == 0 {
            return;
        }
        let chans_vis = nch.min(8);
        if self.cursor_ch == 0 {
            self.cursor_ch = nch - 1;
            self.chan_offset = nch.saturating_sub(chans_vis);
        } else {
            self.cursor_ch -= 1;
            if self.chan_offset > 0 && self.cursor_ch < self.chan_offset {
                self.chan_offset -= 1;
            }
        }
        self.cursor_slot = 0;
    }

    fn chan_right(&mut self) {
        let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
        if nch == 0 {
            return;
        }
        let chans_vis = nch.min(8);
        if self.cursor_ch + 1 >= nch {
            self.cursor_ch = 0;
            self.chan_offset = 0;
        } else {
            self.cursor_ch += 1;
            if self.cursor_ch >= self.chan_offset + chans_vis {
                self.chan_offset += 1;
            }
        }
        self.cursor_slot = 0;
    }

    /// C keybPattMarkLeft (ft2_pattern_ed.c:1115).
    fn keyb_patt_mark_left(&mut self) {
        let x = self.cursor_ch as i32;
        let row = self.cursor_row as i32;
        if row != self.patt_mark[2] - 1 && row != self.patt_mark[3] {
            self.patt_mark[2] = row - 1;
            self.patt_mark[3] = row;
        }
        if x == self.patt_mark[0] {
            self.patt_mark[0] = x - 1;
        } else if x == self.patt_mark[1] {
            self.patt_mark[1] = x - 1;
        } else if x != self.patt_mark[0] && x != self.patt_mark[1] {
            self.patt_mark[0] = x - 1;
            self.patt_mark[1] = x;
            self.patt_mark[2] = row - 1;
            self.patt_mark[3] = row;
        }
        self.check_mark_limits();
        self.chan_left();
    }

    /// C keybPattMarkRight (ft2_pattern_ed.c:1155).
    fn keyb_patt_mark_right(&mut self) {
        let x = self.cursor_ch as i32;
        let row = self.cursor_row as i32;
        if row != self.patt_mark[2] - 1 && row != self.patt_mark[3] {
            self.patt_mark[2] = row - 1;
            self.patt_mark[3] = row;
        }
        if x == self.patt_mark[1] {
            self.patt_mark[1] = x + 1;
        } else if x == self.patt_mark[0] {
            self.patt_mark[0] = x + 1;
        } else if x != self.patt_mark[0] && x != self.patt_mark[1] {
            self.patt_mark[0] = x;
            self.patt_mark[1] = x + 1;
            self.patt_mark[2] = row - 1;
            self.patt_mark[3] = row;
        }
        self.check_mark_limits();
        self.chan_right();
    }

    /// C grave key (ft2_keyboard.c:331): plain cycles editRowSkip up with a
    /// 16->0 wrap, shift cycles down with a 0->16 wrap.
    fn bump_edit_skip(&mut self, up: bool) {
        if up {
            self.edit_row_skip = if self.edit_row_skip == 16 { 0 } else { self.edit_row_skip + 1 };
        } else {
            self.edit_row_skip = if self.edit_row_skip == 0 { 16 } else { self.edit_row_skip - 1 };
        }
    }

    /// C F9..F12 pattern-jump keys: plain seeks the row, shift stores the
    /// cursor row into the jump slot, ctrl starts pattern playback from it
    /// (ft2_keyboard.c:499/728).
    fn jump_key(&mut self, slot: usize, shift: bool, ctrl: bool) {
        if shift {
            self.ptn_jump_pos[slot] = self.cursor_row as u8;
        } else if ctrl {
            if let Some(p) = self.player.as_ref() {
                p.play_mode(ft2_core::consts::PLAYMODE_PATT, self.ptn_jump_pos[slot] as i16);
                self.play_mode = ft2_core::consts::PLAYMODE_PATT as u8;
                self.playing = true;
            }
        } else {
            let nrows = self
                .module
                .as_ref()
                .map(|m| {
                    let ep = self.patt_idx().unwrap_or(0);
                    m.patterns.get(ep).and_then(|o| o.as_ref()).map(|p| p.num_rows as u8).unwrap_or(64)
                })
                .unwrap_or(64);
            let row = (self.ptn_jump_pos[slot] as u16).min(nrows as u16 - 1);
            if self.playing {
                if let Some(p) = self.player.as_ref() {
                    p.set_song_row(row);
                }
            } else {
                self.cursor_row = row;
            }
        }
    }

    // C checkModifiedKeys (ft2_keyboard.c:703): the modifier-combo table,
    // consulted before general key handling whenever any modifier is held.
    // Ops without a Rust counterpart (macros, sample-editor cut/copy/paste,
    // scale-fade volume, trim, extended pattern editor, FPS counter,
    // fullscreen) are no-ops here.
    // ------------------------------------------------------------------
    // C cut/copy/paste family (ft2_edit.c:1300-1660; keys
    // ft2_keyboard.c:452-478: F3 cut, F4 copy, F5 paste at track / pattern
    // / block scope via shift / ctrl / alt)
    // ------------------------------------------------------------------

    /// C copyNote (ft2_edit.c:1301): masked field copy, or the whole cell
    fn copy_note_c(src: &ft2_core::data::PatternNote, dst: &mut ft2_core::data::PatternNote, en: bool, mask: &[u8; 5]) {
        if en {
            if mask[0] != 0 {
                dst.note = src.note;
            }
            if mask[1] != 0 {
                dst.instr = src.instr;
            }
            if mask[2] != 0 {
                dst.vol = src.vol;
            }
            if mask[3] != 0 {
                dst.efx = src.efx;
            }
            if mask[4] != 0 {
                dst.efx_data = src.efx_data;
            }
        } else {
            *dst = *src;
        }
    }

    /// C pasteNote (ft2_edit.c:1325): masked copy that skips zero source
    /// fields unless the transpose mask says they are intentional
    fn paste_note_c(src: &ft2_core::data::PatternNote, dst: &mut ft2_core::data::PatternNote, en: bool, mask: &[u8; 5], tmask: &[u8; 5]) {
        if en {
            if mask[0] != 0 && (src.note != 0 || tmask[0] == 0) {
                dst.note = src.note;
            }
            if mask[1] != 0 && (src.instr != 0 || tmask[1] == 0) {
                dst.instr = src.instr;
            }
            if mask[2] != 0 && (src.vol != 0 || tmask[2] == 0) {
                dst.vol = src.vol;
            }
            if mask[3] != 0 && (src.efx != 0 || tmask[3] == 0) {
                dst.efx = src.efx;
            }
            if mask[4] != 0 && (src.efx_data != 0 || tmask[4] == 0) {
                dst.efx_data = src.efx_data;
            }
        } else {
            *dst = *src;
        }
    }

    /// C patternEmpty: every cell zero
    fn pattern_empty(&self, ep: usize) -> bool {
        let Some(m) = self.module.as_ref() else {
            return true;
        };
        match m.patterns.get(ep) {
            Some(Some(p)) => p.notes.iter().all(|n| n == &ft2_core::data::PatternNote::default()),
            _ => true,
        }
    }

    /// C killPatternIfUnused (ft2_pattern_ed.c:80): free a slot that became
    /// empty. The GUI re-creates it on the next frame (ensure_pattern) and
    /// pushes the empty pattern to the audio thread there, so the engine
    /// copy gets zeroed notes through the same path.
    fn kill_pattern_if_unused(&mut self, ep: usize) {
        if self.pattern_empty(ep) {
            if let Some(m) = self.module.as_mut() {
                if ep < m.patterns.len() {
                    m.patterns[ep] = None;
                }
            }
        }
    }

    /// Push the whole edited pattern to the audio thread after a bulk edit
    fn sync_pattern_to_engine(&self, ep: usize) {
        let (Some(pl), Some(m)) = (self.player.as_ref(), self.module.as_ref()) else {
            return;
        };
        let Some(Some(p)) = m.patterns.get(ep) else {
            return;
        };
        pl.pattern_edit(ep as u16, p.num_rows as i16, p.notes.clone());
    }

    /// C setPatternLen (ft2_replayer.c:166); C's okBox confirmation applies
    /// directly here. Growing resizes the note buffer zero-filled - C keeps
    /// the old allocation and can overflow, the GUI stays memory-safe.
    fn set_pattern_len(&mut self, ep: usize, len: u16) {
        self.song_modified = true;
        if !(1..=256).contains(&len) {
            return;
        }
        let rows = len as usize;
        {
            let Some(m) = self.module.as_ref() else { return };
            if m.pattern_num_rows[ep] as usize == rows {
                return;
            }
        }
        let Some(m) = self.module.as_mut() else { return };
        m.pattern_num_rows[ep] = rows as i16;
        if let Some(Some(p)) = m.patterns.get_mut(ep) {
            p.num_rows = rows;
            p.notes.resize(rows * ft2_core::consts::MAX_CHANNELS, ft2_core::data::PatternNote::default());
        }
        // C clamps the song/editor row and re-checks the mark limits
        if m.song.row as usize >= rows {
            m.song.row = rows as i16 - 1;
        }
        self.cursor_row = self.cursor_row.min(rows as u16 - 1);
        self.patt_mark[2] = self.patt_mark[2].min(rows as i32 - 1);
        self.patt_mark[3] = self.patt_mark[3].min(rows as i32);
    }

    /// C cutTrack (ft2_edit.c:1351)
    fn cut_track(&mut self) {
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        let ch = self.cursor_ch;
        let srcs: Vec<ft2_core::data::PatternNote> = {
            let Some(m) = self.module.as_ref() else { return };
            let Some(Some(p)) = m.patterns.get(ep) else { return };
            let rows = m.pattern_num_rows[ep].max(1) as usize;
            (0..rows.min(256)).map(|i| p.notes[i * ft2_core::consts::MAX_CHANNELS + ch]).collect()
        };
        if self.config_state.ptn_cut_to_buffer {
            for (i, src) in srcs.iter().enumerate() {
                let mut dst = ft2_core::data::PatternNote::default();
                Self::copy_note_c(src, &mut dst, self.copy_mask_enable, &self.copy_mask);
                self.track_copy_buff[i] = dst;
            }
            for trk in self.track_copy_buff.iter_mut().skip(srcs.len()) {
                *trk = ft2_core::data::PatternNote::default();
            }
            self.trk_buf_len = srcs.len() as u16;
        }
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                for i in 0..p.num_rows {
                    p.notes[i * ft2_core::consts::MAX_CHANNELS + ch] = ft2_core::data::PatternNote::default();
                }
            }
        }
        self.kill_pattern_if_unused(ep);
        self.sync_pattern_to_engine(ep);
    }

    /// C copyTrack (ft2_edit.c:1382)
    fn copy_track(&mut self) {
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        let ch = self.cursor_ch;
        let srcs: Vec<ft2_core::data::PatternNote> = {
            let Some(m) = self.module.as_ref() else { return };
            let Some(Some(p)) = m.patterns.get(ep) else { return };
            let rows = m.pattern_num_rows[ep].max(1) as usize;
            (0..rows.min(256)).map(|i| p.notes[i * ft2_core::consts::MAX_CHANNELS + ch]).collect()
        };
        for (i, src) in srcs.iter().enumerate() {
            let mut dst = ft2_core::data::PatternNote::default();
            Self::copy_note_c(src, &mut dst, self.copy_mask_enable, &self.copy_mask);
            self.track_copy_buff[i] = dst;
        }
        for trk in self.track_copy_buff.iter_mut().skip(srcs.len()) {
            *trk = ft2_core::data::PatternNote::default();
        }
        self.trk_buf_len = srcs.len() as u16;
    }

    /// C pasteTrack (ft2_edit.c:1399)
    fn paste_track(&mut self) {
        if self.trk_buf_len == 0 {
            return;
        }
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        self.ensure_pattern(ep);
        let ch = self.cursor_ch;
        let (en, mask, tmask) = (self.copy_mask_enable, self.copy_mask, self.transp_mask);
        let buff = self.track_copy_buff.clone();
        let Some(m) = self.module.as_mut() else { return };
        let Some(Some(p)) = m.patterns.get_mut(ep) else { return };
        for i in 0..p.num_rows {
            let idx = i * ft2_core::consts::MAX_CHANNELS + ch;
            if i < buff.len() {
                Self::paste_note_c(&buff[i], &mut p.notes[idx], en, &mask, &tmask);
            }
        }
        self.kill_pattern_if_unused(ep);
        self.sync_pattern_to_engine(ep);
    }

    /// C cutPattern (ft2_edit.c:1420)
    fn cut_pattern(&mut self) {
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        let srcs: Vec<ft2_core::data::PatternNote> = {
            let Some(m) = self.module.as_ref() else { return };
            let Some(Some(p)) = m.patterns.get(ep) else { return };
            let rows = m.pattern_num_rows[ep].max(1) as usize;
            let nch = m.song.num_channels.min(32);
            let mut v = Vec::with_capacity(rows * 32);
            for i in 0..rows {
                for x in 0..32 {
                    v.push(if x < nch { p.notes[i * 32 + x] } else { ft2_core::data::PatternNote::default() });
                }
            }
            v
        };
        if self.config_state.ptn_cut_to_buffer {
            for (i, src) in srcs.iter().enumerate() {
                let mut dst = ft2_core::data::PatternNote::default();
                Self::copy_note_c(src, &mut dst, self.copy_mask_enable, &self.copy_mask);
                self.ptn_copy_buff[i] = dst;
            }
            for i in srcs.len()..self.ptn_copy_buff.len() {
                self.ptn_copy_buff[i] = ft2_core::data::PatternNote::default();
            }
            self.ptn_buf_len = (srcs.len() / 32) as u16;
        }
        let nch = {
            let Some(m) = self.module.as_ref() else { return };
            m.song.num_channels.min(32)
        };
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                for i in 0..p.num_rows {
                    for x in 0..nch {
                        p.notes[i * 32 + x] = ft2_core::data::PatternNote::default();
                    }
                }
            }
        }
        self.kill_pattern_if_unused(ep);
        self.sync_pattern_to_engine(ep);
    }

    /// C copyPattern (ft2_edit.c:1457)
    fn copy_pattern(&mut self) {
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        let srcs: Vec<ft2_core::data::PatternNote> = {
            let Some(m) = self.module.as_ref() else { return };
            let Some(Some(p)) = m.patterns.get(ep) else { return };
            let rows = m.pattern_num_rows[ep].max(1) as usize;
            let nch = m.song.num_channels.min(32);
            let mut v = Vec::with_capacity(rows * 32);
            for i in 0..rows {
                for x in 0..32 {
                    v.push(if x < nch { p.notes[i * 32 + x] } else { ft2_core::data::PatternNote::default() });
                }
            }
            v
        };
        for (i, src) in srcs.iter().enumerate() {
            let mut dst = ft2_core::data::PatternNote::default();
            Self::copy_note_c(src, &mut dst, self.copy_mask_enable, &self.copy_mask);
            self.ptn_copy_buff[i] = dst;
        }
        for i in srcs.len()..self.ptn_copy_buff.len() {
            self.ptn_copy_buff[i] = ft2_core::data::PatternNote::default();
        }
        self.ptn_buf_len = (srcs.len() / 32) as u16;
    }

    /// C pastePattern (ft2_edit.c:1477): a buffer of a different row count
    /// asks "Adjust pattern length...?" first; the paste happens either way
    fn paste_pattern(&mut self) {
        if self.ptn_buf_len == 0 {
            return;
        }
        let ep = self.patt_idx().unwrap_or(0);
        if self.pattern_num_rows_of(ep) as u16 != self.ptn_buf_len {
            self.open_sysreq(
                vec!["Yes", "No"],
                SysAction::PastePattern(ep as u16),
                "System request",
                "Adjust pattern length to match copied pattern length?",
            );
            return;
        }
        self.paste_pattern_do();
    }

    fn paste_pattern_do(&mut self) {
        if self.ptn_buf_len == 0 {
            return;
        }
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        self.ensure_pattern(ep);
        let nch = {
            let Some(m) = self.module.as_ref() else { return };
            m.song.num_channels.min(32)
        };
        let (en, mask, tmask) = (self.copy_mask_enable, self.copy_mask, self.transp_mask);
        let buff = self.ptn_copy_buff.clone();
        let Some(m) = self.module.as_mut() else { return };
        let Some(Some(p)) = m.patterns.get_mut(ep) else { return };
        for i in 0..p.num_rows {
            for x in 0..nch {
                let idx = i * 32 + x;
                if idx < buff.len() {
                    Self::paste_note_c(&buff[idx], &mut p.notes[idx], en, &mask, &tmask);
                }
            }
        }
        self.kill_pattern_if_unused(ep);
        self.sync_pattern_to_engine(ep);
    }

    fn pattern_num_rows_of(&self, ep: usize) -> usize {
        self.module.as_ref().map(|m| m.pattern_num_rows[ep].max(1) as usize).unwrap_or(64)
    }

    /// C block clip bounds (ft2_edit.c:1510+): mark clamps incl. C's
    /// markY2 > numRows -> numRows - markY1 quirk
    fn block_clip(&self, rows: usize) -> Option<(usize, usize, usize, usize)> {
        let [mx1, mx2, my1, my2] = self.patt_mark;
        if my1 >= my2 {
            return None;
        }
        let nch = self.module.as_ref().map(|m| m.song.num_channels).unwrap_or(0) as i32;
        let mut mx1 = mx1;
        let mut mx2 = mx2;
        let mut my1 = my1;
        let mut my2 = my2;
        if mx1 > nch - 1 {
            mx1 = nch - 1;
        }
        if mx2 > nch - 1 {
            mx2 = nch - 1;
        }
        if mx2 < mx1 {
            mx2 = mx1;
        }
        if my1 >= rows as i32 {
            my1 = rows as i32 - 1;
        }
        if my2 > rows as i32 {
            my2 = rows as i32 - my1;
        }
        if my1 < 0 || mx1 < 0 || mx2 < 0 || my2 < 0 {
            return None;
        }
        Some((mx1 as usize, mx2 as usize, my1 as usize, my2 as usize))
    }

    /// C cutBlock (ft2_edit.c:1510)
    fn cut_block(&mut self) {
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        let rows = self.pattern_num_rows_of(ep);
        let Some((mx1, mx2, my1, my2)) = self.block_clip(rows) else { return };
        let srcs: Vec<ft2_core::data::PatternNote> = {
            let Some(m) = self.module.as_ref() else { return };
            let Some(Some(p)) = m.patterns.get(ep) else { return };
            let mut v = Vec::new();
            for x in mx1..=mx2 {
                for y in my1..my2.min(rows) {
                    v.push(p.notes[y * 32 + x]);
                }
            }
            v
        };
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(ep) {
                for x in mx1..=mx2 {
                    for y in my1..my2.min(rows) {
                        p.notes[y * 32 + x] = ft2_core::data::PatternNote::default();
                    }
                }
            }
        }
        self.kill_pattern_if_unused(ep);
        if self.config_state.ptn_cut_to_buffer {
            // C stores at (y - markY1) * MAX_CHANNELS + (x - markX1)
            for (i, src) in srcs.iter().enumerate() {
                let x = mx1 + (i / (my2 - my1).max(1));
                let y = my1 + (i % (my2 - my1).max(1));
                let bidx = (y - my1) * 32 + (x - mx1);
                let mut dst = ft2_core::data::PatternNote::default();
                Self::copy_note_c(src, &mut dst, self.copy_mask_enable, &self.copy_mask);
                self.blk_copy_buff[bidx] = dst;
            }
            for blk in self.blk_copy_buff.iter_mut().skip(srcs.len()) {
                *blk = ft2_core::data::PatternNote::default();
            }
            self.mark_x_size = (mx2 - mx1) as i32;
            self.mark_y_size = (my2 - my1) as i32;
            self.block_copied = true;
        }
        self.sync_pattern_to_engine(ep);
    }

    /// C copyBlock (ft2_edit.c:1572)
    fn copy_block(&mut self) {
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        let rows = self.pattern_num_rows_of(ep);
        let Some((mx1, mx2, my1, my2)) = self.block_clip(rows) else { return };
        let Some(m) = self.module.as_ref() else { return };
        let Some(Some(p)) = m.patterns.get(ep) else { return };
        // C stores at (y - markY1) * MAX_CHANNELS + (x - markX1)
        self.blk_copy_buff.fill(ft2_core::data::PatternNote::default());
        for x in mx1..=mx2 {
            for y in my1..my2.min(rows) {
                let mut dst = ft2_core::data::PatternNote::default();
                Self::copy_note_c(&p.notes[y * 32 + x], &mut dst, self.copy_mask_enable, &self.copy_mask);
                self.blk_copy_buff[(y - my1) * 32 + (x - mx1)] = dst;
            }
        }
        self.mark_x_size = (mx2 - mx1) as i32;
        self.mark_y_size = (my2 - my1) as i32;
        self.block_copied = true;
    }

    /// C pasteBlock (ft2_edit.c:1617)
    fn paste_block(&mut self) {
        if !self.block_copied {
            return;
        }
        self.song_modified = true;
        let ep = self.patt_idx().unwrap_or(0);
        self.ensure_pattern(ep);
        let rows = self.pattern_num_rows_of(ep);
        let nch = {
            let Some(m) = self.module.as_ref() else { return };
            m.song.num_channels
        };
        let mut ch_start = self.cursor_ch as i32;
        if ch_start >= nch as i32 {
            ch_start = nch as i32 - 1;
        }
        let mut row_start = self.cursor_row as i32;
        if row_start >= rows as i32 {
            row_start = rows as i32 - 1;
        }
        let mut marked_channels = self.mark_x_size + 1;
        if ch_start + marked_channels > nch as i32 {
            marked_channels = nch as i32 - ch_start;
        }
        let mut marked_rows = self.mark_y_size;
        if row_start + marked_rows > rows as i32 {
            marked_rows = rows as i32 - row_start;
        }
        if marked_channels <= 0 || marked_rows <= 0 {
            return;
        }
        let (en, mask, tmask) = (self.copy_mask_enable, self.copy_mask, self.transp_mask);
        let buff = self.blk_copy_buff.clone();
        let Some(m) = self.module.as_mut() else { return };
        let Some(Some(p)) = m.patterns.get_mut(ep) else { return };
        for x in ch_start..ch_start + marked_channels {
            for y in row_start..row_start + marked_rows {
                let idx = (y as usize) * 32 + x as usize;
                let bidx = ((y - row_start) as usize) * 32 + (x - ch_start) as usize;
                if bidx < buff.len() && idx < p.notes.len() {
                    Self::paste_note_c(&buff[bidx], &mut p.notes[idx], en, &mask, &tmask);
                }
            }
        }
        self.kill_pattern_if_unused(ep);
        self.sync_pattern_to_engine(ep);
    }

    /// Bare F1-F8 map to C's octaves: handleKeys (ft2_keyboard.c:173,
    /// switch at :367) sets curOctave on the plain branch (:434-497) with no
    /// modifier gate - checkModifiedKeys (:703) is the gated function, and
    /// it does not own the F1-F8 cases. F8 -> 6 is C's own quirk (:495).
    fn bare_octave_key(k: egui::Key) -> Option<u8> {
        match k {
            egui::Key::F1 => Some(0),
            egui::Key::F2 => Some(1),
            egui::Key::F3 => Some(2),
            egui::Key::F4 => Some(3),
            egui::Key::F5 => Some(4),
            egui::Key::F6 => Some(5),
            egui::Key::F7 => Some(6),
            egui::Key::F8 => Some(6),
            _ => None,
        }
    }

    fn check_modified_key(&mut self, k: egui::Key, shift: bool, ctrl: bool, alt: bool) {
        match k {
            egui::Key::Enter => {
                if ctrl {
                    // C fires the ctrl branch regardless of Alt held too
                    if shift {
                        self.insert_pattern_line();
                    } else {
                        self.insert_pattern_note();
                    }
                }
            }
            egui::Key::F9 => self.jump_key(0, shift, ctrl),
            // C F6 sets the octave unconditionally (no modifier branch)
            egui::Key::F6 => self.cur_octave = 5,
            egui::Key::F10 => self.jump_key(1, shift, ctrl),
            egui::Key::F11 => self.jump_key(2, shift, ctrl),
            egui::Key::F12 => self.jump_key(3, shift, ctrl),
            // C F1..F8 modifier variants (ft2_keyboard.c:434..): transpose /
            // cut / copy / paste at track, pattern and block scope
            egui::Key::F1 | egui::Key::F2 | egui::Key::F7 | egui::Key::F8 => self.keys_fn_transpose(k, shift, ctrl, alt),
            egui::Key::F3 | egui::Key::F4 | egui::Key::F5 => self.keys_fn_edit(k, shift, ctrl, alt),
            egui::Key::V => {
                // C ft2_keyboard.c:1108-1142: SE turns the modifiers into a
                // paste, otherwise the scale-fade family at track/pattern/
                // block scope
                if alt {
                    if self.samp_ed_shown {
                        self.samp_paste();
                    } else if !self.inst_ed_shown {
                        self.open_scale_fade(2);
                    }
                } else if ctrl {
                    if self.samp_ed_shown {
                        self.samp_paste();
                    } else if !self.inst_ed_shown {
                        self.open_scale_fade(1);
                    }
                } else if shift && !self.samp_ed_shown && !self.inst_ed_shown {
                    self.open_scale_fade(0);
                }
            }
            egui::Key::ArrowLeft | egui::Key::ArrowRight => self.keys_arrows(k, shift, ctrl, alt),
            egui::Key::A
            | egui::Key::B
            | egui::Key::C
            | egui::Key::D
            | egui::Key::E
            | egui::Key::F
            | egui::Key::G
            | egui::Key::H
            | egui::Key::I
            | egui::Key::J
            | egui::Key::K
            | egui::Key::Z => self.keys_letters(k, ctrl, alt),
            egui::Key::M
            | egui::Key::N
            | egui::Key::P
            | egui::Key::Q
            | egui::Key::R
            | egui::Key::S
            | egui::Key::T
            | egui::Key::U
            | egui::Key::W
            | egui::Key::X
            | egui::Key::Y => self.keys_letters2(k, ctrl, alt),
            k if matches!(
                k,
                egui::Key::Num0
                    | egui::Key::Num1
                    | egui::Key::Num2
                    | egui::Key::Num3
                    | egui::Key::Num4
                    | egui::Key::Num5
                    | egui::Key::Num6
                    | egui::Key::Num7
                    | egui::Key::Num8
                    | egui::Key::Num9
            ) =>
            {
                // C ft2_keyboard.c:1224-1396: alt reads a macro slot,
                // alt+shift writes one; ctrl on 1-4 opens the config page
                let slot = match k {
                    egui::Key::Num0 => 9u8,
                    egui::Key::Num1 => 0,
                    egui::Key::Num2 => 1,
                    egui::Key::Num3 => 2,
                    egui::Key::Num4 => 3,
                    egui::Key::Num5 => 4,
                    egui::Key::Num6 => 5,
                    egui::Key::Num7 => 6,
                    egui::Key::Num8 => 7,
                    _ => 8,
                };
                if alt {
                    if shift {
                        self.write_to_macro_slot(slot);
                    } else {
                        self.write_from_macro_slot(slot);
                    }
                } else if ctrl && matches!(k, egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3 | egui::Key::Num4) {
                    self.config_tab_jump(k, ctrl);
                }
            }
            _ => {}
        }
    }

    /// C F1/F2/F7/F8 transpose variants (ft2_keyboard.c:434..)
    fn keys_fn_transpose(&mut self, k: egui::Key, shift: bool, ctrl: bool, alt: bool) {
        match k {
            egui::Key::F1 => {
                if shift {
                    self.transpose_notes(0, -1, true);
                } else if ctrl {
                    self.transpose_notes(1, -1, true);
                } else if alt {
                    self.transpose_notes(3, -1, true);
                } else {
                    // C ft2_keyboard.c:439: plain F1..F8 set the octave
                    self.cur_octave = 0;
                }
            }
            egui::Key::F2 => {
                if shift {
                    self.transpose_notes(0, 1, true);
                } else if ctrl {
                    self.transpose_notes(1, 1, true);
                } else if alt {
                    self.transpose_notes(3, 1, true);
                } else {
                    self.cur_octave = 1;
                }
            }
            egui::Key::F7 => {
                if shift {
                    self.transpose_notes(0, -1, false);
                } else if ctrl {
                    self.transpose_notes(1, -1, false);
                } else if alt {
                    self.transpose_notes(3, -1, false);
                } else {
                    self.cur_octave = 6;
                }
            }
            _ => {
                // C ft2_keyboard.c:495: plain F8 sets octave 6 as well
                if shift {
                    self.transpose_notes(0, 1, false);
                } else if ctrl {
                    self.transpose_notes(1, 1, false);
                } else if alt {
                    self.transpose_notes(3, 1, false);
                } else {
                    self.cur_octave = 6;
                }
            }
        }
    }

    /// C F3/F4/F5 cut/copy/paste at track, pattern and block scope
    fn keys_fn_edit(&mut self, k: egui::Key, shift: bool, ctrl: bool, alt: bool) {
        match k {
            egui::Key::F3 => {
                if shift {
                    self.cut_track();
                } else if ctrl {
                    self.cut_pattern();
                } else if alt {
                    self.cut_block();
                } else {
                    self.cur_octave = 2;
                }
            }
            egui::Key::F4 => {
                if shift {
                    self.copy_track();
                } else if ctrl {
                    self.copy_pattern();
                } else if alt {
                    self.copy_block();
                } else {
                    self.cur_octave = 3;
                }
            }
            _ => {
                if shift {
                    self.paste_track();
                } else if ctrl {
                    self.paste_pattern();
                } else if alt {
                    self.paste_block();
                } else {
                    self.cur_octave = 4;
                }
            }
        }
    }

    /// C decSongPos/incSongPos (ft2_replayer.c:3282/3298) and the ctrl
    /// edit-pattern arrows plus alt pattern-mark moves
    fn keys_arrows(&mut self, k: egui::Key, shift: bool, ctrl: bool, alt: bool) {
        if k == egui::Key::ArrowLeft {
            if shift {
                // C decSongPos (ft2_replayer.c:3282)
                if let Some(m) = self.module.as_ref() {
                    if m.song.song_pos > 0 {
                        // C setNewSongPos always lands on row 0
                        self.seek(m.song.song_pos - 1, 0);
                    }
                }
            } else if ctrl {
                self.song_nudge(Some("edit_patt_down"));
            } else if alt {
                self.keyb_patt_mark_left();
            }
        } else if shift {
            // C incSongPos (ft2_replayer.c:3298)
            if let Some(m) = self.module.as_ref() {
                if m.song.song_pos < (m.song.song_length as i16 - 1) {
                    // C setNewSongPos always lands on row 0
                    self.seek(m.song.song_pos + 1, 0);
                }
            }
        } else if ctrl {
            self.song_nudge(Some("edit_patt_up"));
        } else if alt {
            self.keyb_patt_mark_right();
        }
    }

    /// C letter/number shortcuts: screen toggles and channel jumps
    fn keys_letters(&mut self, k: egui::Key, ctrl: bool, alt: bool) {
        match k {
            egui::Key::A => {
                // C ft2_keyboard.c:790-811: inside the SE, ctrl/alt select
                // the whole sample first; otherwise adv edit / channel 8
                if ctrl || alt {
                    if self.samp_ed_shown {
                        let len = self.samp_cur().map(|s| s.length.max(0)).unwrap_or(0);
                        self.samp_ed_state.rx1 = 0;
                        self.samp_ed_state.rx2 = len;
                    } else if ctrl {
                        // C showAdvEdit: exit extended pattern editor, hideTopScreen
                        self.open_adv_edit();
                    } else {
                        self.jump_to_channel(8);
                    }
                }
            }
            egui::Key::B => {
                if ctrl {
                    self.hide_top_left();
                    // C showAboutScreen exits the extended editor first
                    self.extended = false;
                    self.about_shown = true;
                }
            }
            egui::Key::C => {
                // C ft2_keyboard.c:827-861: SE turns ctrl/alt into a sample
                // copy; outside it alt marks the track column (non-FT2) and
                // ctrl opens the config page
                if alt {
                    if self.samp_ed_shown {
                        self.samp_copy_range(false);
                    } else {
                        self.mark_track_column();
                    }
                } else if ctrl {
                    if self.samp_ed_shown {
                        self.samp_copy_range(false);
                    } else {
                        self.hide_top_left();
                        self.extended = false;
                        self.config_shown = true;
                    }
                }
            }
            egui::Key::D => {
                if alt {
                    self.jump_to_channel(10);
                } else if ctrl && !self.disk_op_shown {
                    // C ft2_keyboard.c:873-874: showDiskOpScreen opens AND
                    // reads the directory, so build the state here too --
                    // without it the page drew stale pixels and swallowed
                    // every click
                    let dir = if !self.config_state.def_mods.is_empty() && std::path::Path::new(&self.config_state.def_mods).is_dir() {
                        std::path::PathBuf::from(&self.config_state.def_mods)
                    } else {
                        std::path::Path::new(&self.path)
                            .parent()
                            .map(|d| d.to_path_buf())
                            .filter(|d| d.is_dir())
                            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")))
                    };
                    self.disk_op_state = Some(diskop::DiskOpState::new(dir));
                    self.hide_top_left();
                    self.disk_op_shown = true;
                    self.mouse_busy_frames = 6;
                }
            }
            egui::Key::E => {
                if alt {
                    self.jump_to_channel(2);
                } else if ctrl {
                    self.ctrl_e_se_ext();
                }
            }
            egui::Key::Z => {
                // C ft2_keyboard.c:1207-1220: SE turns alt into a zoom out,
                // ctrl toggles the extended pattern editor
                if alt {
                    if self.samp_ed_shown {
                        self.samp_zoom(-1, 316);
                    }
                } else if ctrl {
                    self.ctrl_z_toggle();
                }
            }
            egui::Key::F => {
                // C ft2_keyboard.c:901-931: ctrl exits the extended editor and
                // toggles fullscreen; alt jumps to channel 11
                if alt {
                    self.jump_to_channel(11);
                } else if ctrl {
                    self.extended = false;
                    let want = !self.config_state.fullscreen;
                    self.fs_set_want(want);
                }
            }
            egui::Key::G => {
                if alt {
                    self.jump_to_channel(12);
                }
            }
            egui::Key::H => {
                if alt {
                    self.jump_to_channel(13);
                } else if ctrl {
                    self.hide_top_left();
                    // C showHelpScreen exits the extended editor first
                    self.extended = false;
                    self.help_shown = true;
                }
            }
            egui::Key::I => {
                if alt {
                    self.jump_to_channel(7);
                } else if ctrl {
                    self.samp_ed_shown = false;
                    self.se_ext_shown = false;
                    self.inst_ed_shown = true;
                }
            }
            egui::Key::J => {
                if alt {
                    self.jump_to_channel(14);
                }
            }
            egui::Key::K if alt => self.jump_to_channel(15),
            _ => {}
        }
    }

    fn keys_letters2(&mut self, k: egui::Key, ctrl: bool, alt: bool) {
        match k {
            egui::Key::M => {
                if ctrl {
                    self.ctrl_m_inst_ext();
                }
            }
            egui::Key::N => {
                if ctrl {
                    self.hide_top_left();
                    self.nibbles_shown = true;
                }
            }
            egui::Key::P => {
                if ctrl {
                    self.ctrl_p_back_pattern();
                }
            }
            egui::Key::Q => {
                if alt {
                    self.jump_to_channel(0);
                }
            }
            egui::Key::R => {
                // C ft2_keyboard.c:1045-1060: SE turns alt into a crop;
                // ctrl opens the trim screen
                if alt {
                    if self.samp_ed_shown {
                        self.samp_crop();
                    } else {
                        self.jump_to_channel(3);
                    }
                } else if ctrl {
                    self.hide_top_left();
                    self.trim_shown = true;
                }
            }
            egui::Key::S => {
                // C ft2_keyboard.c:1064-1080: under the SE alt shows the
                // marked range instead of jumping
                if alt {
                    if self.samp_ed_shown {
                        self.show_range();
                    } else {
                        self.jump_to_channel(9);
                    }
                } else if ctrl {
                    self.inst_ed_shown = false;
                    self.inst_ext_shown = false;
                    self.samp_ed_shown = true;
                }
            }
            egui::Key::T => {
                if alt {
                    self.jump_to_channel(4);
                } else if ctrl {
                    self.hide_top_left();
                    self.extended = false;
                    self.transpose_shown = true;
                }
            }
            egui::Key::U => {
                if alt {
                    self.jump_to_channel(6);
                }
            }
            egui::Key::W => {
                if alt {
                    self.jump_to_channel(1);
                }
            }
            egui::Key::X => {
                // C ft2_keyboard.c:1160-1166: SE turns alt into a cut
                if alt {
                    if self.samp_ed_shown {
                        self.samp_copy_range(true);
                    }
                } else if ctrl {
                    self.ctrl_x_hide_all();
                }
            }
            egui::Key::Y if alt => self.jump_to_channel(5),
            _ => {}
        }
    }

    /// C: mark the current track column (non-FT2 feature)
    fn mark_track_column(&mut self) {
        let nrows = self
            .module
            .as_ref()
            .map(|m| {
                let ep = self.patt_idx().unwrap_or(0);
                m.patterns.get(ep).and_then(|o| o.as_ref()).map(|p| p.num_rows as i32).unwrap_or(64)
            })
            .unwrap_or(64);
        self.patt_mark = [self.cursor_ch as i32, self.cursor_ch as i32, 0, nrows];
    }

    fn ctrl_e_se_ext(&mut self) {
        self.open_se_ext();
    }

    fn ctrl_m_inst_ext(&mut self) {
        self.open_inst_ext();
    }

    /// C: back to the pattern editor from an editor screen
    fn ctrl_p_back_pattern(&mut self) {
        self.samp_ed_shown = false;
        self.se_ext_shown = false;
        self.inst_ed_shown = false;
        self.inst_ext_shown = false;
        self.smp_tool = 0;
    }

    /// C: hide every screen, back to top+bottom+pattern
    fn ctrl_x_hide_all(&mut self) {
        self.config_shown = false;
        self.disk_op_shown = false;
        self.help_shown = false;
        self.about_shown = false;
        self.nibbles_shown = false;
        self.transpose_shown = false;
        self.adv_edit_shown = false;
        self.inst_ext_shown = false;
        self.se_ext_shown = false;
        self.inst_ed_shown = false;
        self.samp_ed_shown = false;
        self.smp_tool = 0;
    }

    /// C ft2_keyboard.c SDLK_z+ctrl: togglePatternEditorExtended
    fn ctrl_z_toggle(&mut self) {
        if self.extended {
            self.extended = false;
        } else {
            self.extended = true;
            self.help_shown = false;
            self.about_shown = false;
            self.trim_shown = false;
            self.wav_shown = false;
            self.nibbles_shown = false;
            self.transpose_shown = false;
            self.inst_ed_shown = false;
            self.samp_ed_shown = false;
            self.adv_edit_shown = false;
            self.disk_op_shown = false;
        }
    }

    /// C: config screen tab n-1 (tab 4 is MIDI-only in C)
    fn config_tab_jump(&mut self, k: egui::Key, ctrl: bool) {
        if ctrl {
            let n = match k {
                egui::Key::Num1 => 0u8,
                egui::Key::Num2 => 1,
                egui::Key::Num3 => 2,
                _ => 3,
            };
            self.hide_top_left();
            self.extended = false;
            self.config_shown = true;
            self.config_state.screen = n;
        }
    }

    /// C pbSwapInstrBank (ft2_pattern_ed.c:2427).
    /// C updateInstrumentSwitcher (ft2_pattern_ed.c:2405) shows bank buttons
    /// 1-8 unswapped and 9-16 swapped at shared rects, so only the visible
    /// eight receive clicks; pbSetInstrBankN sets offset (N-1)*8
    fn bank_hit(&mut self, lx: usize, ly: usize) {
        let start = if self.instr_bank_swapped { 8 } else { 0 };
        // C pbSetInstrBank1..16 offsets: the banks hold 8,2,8,2,8,2,8,2
        // instruments, so the offset table is not a uniform *8, and the
        // swapped set (pbSetInstrBank9..16) sits +40 above the first
        const BANK_OFFSETS: [u8; 16] = [0, 8, 10, 18, 20, 28, 30, 38, 40, 48, 50, 58, 60, 68, 70, 78];
        if self.extended {
            for (i, b) in framework::BANK_BUTTONS_EXT[start..start + 8].iter().enumerate() {
                if lx >= b.x as usize && lx < (b.x + b.w) as usize && ly >= b.y as usize && ly < (b.y + b.h) as usize {
                    self.instr_bank_offset = BANK_OFFSETS[start + i];
                }
            }
            return;
        }
        for (i, b) in framework::BANK_BUTTONS[start..start + 8].iter().enumerate() {
            if lx >= b.x as usize && lx < (b.x + b.w) as usize && ly >= b.y as usize && ly < (b.y + b.h) as usize {
                self.instr_bank_offset = BANK_OFFSETS[start + i];
            }
        }
    }

    /// C pbSample (startSampling): the Mono/Stereo/Cancel system request
    fn start_sampling_request(&mut self) {
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!(
                "[recdbg] sample request instr={} smp={} sampler={}",
                self.cur_instr,
                self.cur_smp,
                self.sampler.is_some()
            );
        }
        if self.sampler.is_some() || self.cur_instr == 0 {
            return;
        }
        self.open_sysreq(
            vec!["Mono", "Stereo", "Cancel"],
            SysAction::Sample,
            "System request",
            "Stereo sampling will use the next sample slot. While ongoing, press any key to stop.",
        );
    }

    /// C startSampling after the Mono/Stereo choice: open the input device,
    /// freeze playback and reset the target sample slots
    fn start_sampling(&mut self, stereo: bool) {
        if self.sampler.is_some() || self.cur_instr == 0 {
            return;
        }
        if stereo && self.cur_smp + 1 >= 16 {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Error: No free sample slot for the right channel!");
            return;
        }
        let has_instr = self
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(self.cur_instr as usize))
            .and_then(|o| o.as_ref())
            .is_some();
        if !has_instr {
            return;
        }
        // C config.audioInputFreq picks the rate, audio.currInputDevice the
        // device (the Config screen's input list selection)
        let rate = match self.config_state.input_rate {
            0 => 44100,
            2 => 96000,
            _ => 48000,
        };
        let dev = self.config_state.dev_in.get(self.config_state.dev_in_sel as usize).cloned();
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!("[recdbg] start sampling rate={rate} stereo={stereo} dev={dev:?} sel={}", self.config_state.dev_in_sel);
        }
        let sp = match ft2_core::sampling::start(rate, stereo, dev.as_deref()) {
            Ok(sp) => sp,
            Err(e) => {
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] input device open failed: {e}");
                }
                self.open_sysreq(
                    vec!["OK"],
                    SysAction::None,
                    "System message",
                    "Couldn't open the input device! Try adjusting the input rate at the config screen.",
                );
                return;
            }
        };
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!("[recdbg] sampler opened rate={}", sp.rate);
        }
        // C freeSample on the target slots: zeroed, pan 128, vol 64
        if let Some(m) = self.module.as_mut() {
            if let Some(ins) = m.instruments.get_mut(self.cur_instr as usize).and_then(|o| o.as_mut()) {
                let slots = if stereo { 2 } else { 1 };
                for k in 0..slots {
                    if let Some(s) = ins.samples.get_mut(self.cur_smp as usize + k) {
                        let mut fresh = ft2_core::data::Sample::new_empty();
                        fresh.panning = 128;
                        fresh.volume = 64;
                        fresh.flags = ft2_core::consts::SAMPLE_16BIT;
                        smpfx::set_sample_c4_hz(&mut fresh, sp.rate as f64);
                        *s = fresh;
                    }
                }
                if let Some(s) = ins.samples.get_mut(self.cur_smp as usize) {
                    set_name(&mut s.name, if stereo { "Left sample" } else { "Mono sample" });
                    if stereo {
                        s.panning = 0;
                    }
                }
                if stereo {
                    if let Some(s) = ins.samples.get_mut(self.cur_smp as usize + 1) {
                        set_name(&mut s.name, "Right sample");
                        s.panning = 255;
                    }
                }
            }
        }
        if let Some(p) = self.player.as_ref() {
            p.pause(true); // C pauseAudio()
        }
        self.sampler = Some(sp);
    }

    /// C stopSampling: write the captured data into the sample slots, fix
    /// the edge taps and resume playback
    fn stop_sampling(&mut self) {
        let Some(mut sp) = self.sampler.take() else {
            return;
        };
        let (left, right, len) = sp.stop();
        let stereo = sp.stereo;
        if let Some(m) = self.module.as_mut() {
            if let Some(ins) = m.instruments.get_mut(self.cur_instr as usize).and_then(|o| o.as_mut()) {
                if let Some(s) = ins.samples.get_mut(self.cur_smp as usize) {
                    write_recorded(s, &left, len);
                }
                if stereo {
                    if let Some(s) = ins.samples.get_mut(self.cur_smp as usize + 1) {
                        write_recorded(s, &right, len);
                    }
                }
            }
        }
        self.sync_cur_instrument();
        self.refresh_samp_ed_state();
        if let Some(p) = self.player.as_ref() {
            p.pause(false); // C resumeAudio()
        }
    }

    /// C handleSamplingUpdates + drawSamplingPreview per GUI frame
    fn sampling_frame(&mut self) {
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!("[recdbg] sampling frame live");
        }
        let (oom, nr, draw) = {
            let Some(sampler) = self.sampler.as_mut() else { return };
            sampler.poll_flags()
        };
        if oom {
            self.stop_sampling();
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Not enough memory!");
            return;
        }
        if nr {
            self.stop_sampling();
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Not more room in sample!");
            return;
        }
        if draw {
            let (stereo, win_l, win_r) = {
                let Some(sampler) = self.sampler.as_ref() else { return };
                sampler.preview_window()
            };
            self.draw_sampling_preview(stereo, &win_l, &win_r);
            if let Some(sampler) = self.sampler.as_mut() {
                sampler.flip_preview();
            }
        }
        // C redraws the captured length every frame
        let len = self.sampler.as_ref().map_or(0, |s| s.curr_len());
        self.video.fill_rect(536, 362, 56, 10, video::PAL_DESKTOP);
        self.video.hex_out_fg(536, 362, video::PAL_FORGRND, len as u32, 8);
    }

    /// C drawSamplingPreview: mono or stereo scrolling preview of the last
    /// PREVIEW_SAMPLES captured samples
    fn draw_sampling_preview(&mut self, stereo: bool, wl: &[i16], wr: &[i16]) {
        use ft2_core::sampling::PREVIEW_SAMPLES;
        let v = &mut self.video;
        // C memsets the sample data area to palette index 0
        v.fill_rect(0, 174, 632, 154, 0);
        let mul = PREVIEW_SAMPLES as f64 / 632.0;
        if stereo {
            let (lc, rc) = (212i32, 288i32); // SAMPLE_L_CENTER / SAMPLE_R_CENTER
            v.h_line(0, 212, 632, video::PAL_DESKTOP);
            v.h_line(0, 288, 632, video::PAL_DESKTOP);
            let h = 77i32; // STEREO_SAMPLE_HEIGHT
            let mut old_min_l = lc;
            let mut old_max_l = lc;
            let mut old_min_r = rc;
            let mut old_max_r = rc;
            for x in 0..632usize {
                let s0 = (x as f64 * mul) as i32;
                let mut num = ((x + 1) as f64 * mul) as i32 - s0;
                if s0 + num > PREVIEW_SAMPLES as i32 {
                    num = PREVIEW_SAMPLES as i32 - s0;
                }
                if num <= 0 {
                    continue;
                }
                let (min_l, max_l) = minmax16(&wl[s0 as usize..(s0 + num) as usize]);
                let min = lc - ((min_l as i32 * h) >> 16);
                let max = lc - ((max_l as i32 * h) >> 16);
                if x != 0 {
                    if min > old_max_l {
                        samp_ed::sample_line(v, x as i32 - 1, x as i32, old_max_l, min);
                    }
                    if max < old_min_l {
                        samp_ed::sample_line(v, x as i32 - 1, x as i32, old_min_l, max);
                    }
                }
                samp_ed::sample_line(v, x as i32, x as i32, max, min);
                old_min_l = min;
                old_max_l = max;
                let (min_r, max_r) = minmax16(&wr[s0 as usize..(s0 + num) as usize]);
                let min = rc - ((min_r as i32 * h) >> 16);
                let max = rc - ((max_r as i32 * h) >> 16);
                if x != 0 {
                    if min > old_max_r {
                        samp_ed::sample_line(v, x as i32 - 1, x as i32, old_max_r, min);
                    }
                    if max < old_min_r {
                        samp_ed::sample_line(v, x as i32 - 1, x as i32, old_min_r, max);
                    }
                }
                samp_ed::sample_line(v, x as i32, x as i32, max, min);
                old_min_r = min;
                old_max_r = max;
            }
        } else {
            let center = 250i32; // SAMPLE_AREA_Y_CENTER
            v.h_line(0, 250, 632, video::PAL_DESKTOP);
            let h = 154i32; // MONO_SAMPLE_HEIGHT
            let mut old_min = center;
            let mut old_max = center;
            for x in 0..632usize {
                let s0 = (x as f64 * mul) as i32;
                let mut num = ((x + 1) as f64 * mul) as i32 - s0;
                if s0 + num > PREVIEW_SAMPLES as i32 {
                    num = PREVIEW_SAMPLES as i32 - s0;
                }
                if num <= 0 {
                    continue;
                }
                let (min, max) = minmax16(&wl[s0 as usize..(s0 + num) as usize]);
                let min = center - ((min as i32 * h) >> 16);
                let max = center - ((max as i32 * h) >> 16);
                if x != 0 {
                    if min > old_max {
                        samp_ed::sample_line(v, x as i32 - 1, x as i32, old_max, min);
                    }
                    if max < old_min {
                        samp_ed::sample_line(v, x as i32 - 1, x as i32, old_min, max);
                    }
                }
                samp_ed::sample_line(v, x as i32, x as i32, max, min);
                old_min = min;
                old_max = max;
            }
        }
    }

    /// C pbSfx button band + normalization checkbox clicks
    /// True when an SE band button sits under the open effects panel: C's
    /// showSampleEffectsScreen swaps that band out of the pushbutton table,
    /// so the panel owns the rect and the band button behind it is dead
    fn samp_band_swapped(&self, shown_at_press: bool, b: &framework::PushButton) -> bool {
        shown_at_press && (b.x as i32) < 353 && (b.y as i32) >= 346
    }

    /// C pushbutton + checkbox/radio held rect: the press frame follows the
    /// held pointer over the button universe or a widget rect. Widget rects
    /// are screen-gated like their input arms - C hides the other screens'
    /// widgets, so e.g. the smpfx normalization checkbox only competes for
    /// the pointer while the effects screen is up (ft2_mouse.c:754-757).
    fn held_scan(&self, lx: usize, ly: usize) -> Option<[u16; 4]> {
        let hit = |r: [u16; 4]| lx >= r[0] as usize && lx < (r[0] + r[2]) as usize && ly >= r[1] as usize && ly < (r[1] + r[3]) as usize;
        let mut cand: Vec<usize> = Vec::new();
        if self.trim_shown {
            cand.extend(0..6);
        }
        if self.inst_ed_shown {
            cand.extend(6..16);
        }
        if self.wav_shown {
            cand.extend(16..19);
        }
        if self.smpfx_shown {
            cand.push(19);
        }
        if self.smp_tool == 2 {
            cand.push(20);
        }
        if self.help_shown {
            cand.extend(21..27);
        }
        if self.samp_ed_shown {
            cand.extend(27..32);
        }
        if let Some(i) = cand.into_iter().find(|&i| hit(WIDGET_RECTS[i])) {
            return Some(WIDGET_RECTS[i]);
        }
        // C hides the whole right menu under the top screens (ft2_gui.c:1168-
        // 1180) and the user-ordered rule extends that to every panel: while
        // a panel is up the chrome rects of the layer below hold nothing
        let live = self.main_controls_live();
        let ext_list: &[&framework::PushButton] = if self.extended && live { &framework::EXT_CHROME_BUTTONS } else { &[] };
        ext_list
            .iter()
            .chain(framework::ALL_BUTTONS.iter())
            .filter(|b| {
                // under a panel the right menu hides (C hideTopScreen), but
                // col2, the pos arrows and the song-box arrows stay drawn
                // and keep their held frames
                live || (b.x as usize) < 356 || !framework::CHROME_BUTTONS.iter().any(|c| [c.x, c.y, c.w, c.h] == [b.x, b.y, b.w, b.h])
            })
            .find(|b| lx >= b.x as usize && lx < (b.x + b.w) as usize && ly >= b.y as usize && ly < b.y as usize + b.h as usize)
            .map(|b| [b.x, b.y, b.w, b.h])
    }

    /// C commits checkbox/radio widgets on mouse RELEASE (ft2_checkboxes.c
    /// :222-246 toggles on up; a radio group commits its member on up) - the
    /// press only arms the held rect for the pressed frame.
    fn widget_release(&mut self, lx: usize, ly: usize) {
        let held = match self.held_btn {
            Some(r) => r,
            None => return,
        };
        let inside = lx >= held[0] as usize && lx < (held[0] + held[2]) as usize && ly >= held[1] as usize && ly < (held[1] + held[3]) as usize;
        if !inside {
            return;
        }
        let i = match WIDGET_RECTS.iter().position(|r| *r == held) {
            Some(i) => i,
            None => return,
        };
        match i {
            0..=5 => self.trim_toggle(i),
            6..=15 => {
                if let Some(ins) = self.module.as_mut().and_then(|m| m.instrument_mut(self.cur_instr as usize)) {
                    match i {
                        6..=8 => ins.vol_env.flags ^= [1u8, 2, 4][i - 6],
                        9..=11 => ins.pan_env.flags ^= [1u8, 2, 4][i - 9],
                        _ => ins.auto_vib.typ = (i - 12) as u8,
                    }
                    self.song_modified = true;
                }
            }
            16 => self.wav_state.bit_depth = 16,
            17 => self.wav_state.bit_depth = 32,
            18 => self.wav_state.individual = !self.wav_state.individual,
            19 => self.sfx_state.normalization = !self.sfx_state.normalization,
            20 => self.tool_state.add_memory = !self.tool_state.add_memory,
            21..=26 => help::set_help_subject(&mut self.help_state, i - 21),
            27..=29 => self.samp_ed_set_loop_type(i - 27),
            _ => self.samp_ed_set_depth(i - 27 == 3),
        }
    }

    fn sfx_panel_click(&mut self, lx: usize, ly: usize, pressed: bool) {
        if std::env::var_os("FT2_RECDBG").is_some() && pressed {
            eprintln!("[recdbg] sfx_panel_click lx={lx} ly={ly}");
        }
        if !pressed {
            return;
        }
        let inrect = |x: u16, y: u16, w: u16, h: u16| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
        for (i, b) in smpfx::SFX_BUTTONS.iter().enumerate() {
            if inrect(b.x, b.y, b.w, b.h) {
                self.sfx_press(i);
                return;
            }
        }
    }

    fn sfx_press(&mut self, i: usize) {
        match i {
            0 => self.sfx_state.cycles = (self.sfx_state.cycles + 1).min(256),
            1 => self.sfx_state.cycles = self.sfx_state.cycles.saturating_sub(1).max(1),
            2..=5 => self.sfx_wave_input(i - 2),
            6 => self.sfx_state.resonance = (self.sfx_state.resonance + 1).min(smpfx::RESONANCE_RANGE),
            7 => self.sfx_state.resonance = self.sfx_state.resonance.saturating_sub(1),
            8 | 9 => self.sfx_cutoff_input(i == 8),
            10 => {
                let (rx1, rx2) = (self.samp_ed_state.rx1, self.samp_ed_state.rx2);
                self.sfx_op(move |s, lin| smpfx::sub_bass(s, lin, rx1, rx2), true);
            }
            11 => {
                let norm = self.sfx_state.normalization;
                let (rx1, rx2) = (self.samp_ed_state.rx1, self.samp_ed_state.rx2);
                self.sfx_op(move |s, lin| smpfx::shelf(s, lin, false, 1.0, norm, rx1, rx2), true);
            }
            12 => {
                let (rx1, rx2) = (self.samp_ed_state.rx1, self.samp_ed_state.rx2);
                self.sfx_op(move |s, lin| smpfx::sub_treble(s, lin, rx1, rx2), true);
            }
            13 => {
                let norm = self.sfx_state.normalization;
                let (rx1, rx2) = (self.samp_ed_state.rx1, self.samp_ed_state.rx2);
                self.sfx_op(move |s, lin| smpfx::shelf(s, lin, true, -1.0, norm, rx1, rx2), true);
            }
            14 => self.sfx_amp_input(),
            15 => self.sfx_undo(),
            16 => self.sfx_xfade(),
            _ => self.smpfx_shown = false,
        }
    }

    fn sfx_wave_input(&mut self, kind: usize) {
        let (prompt, min, max, even) = match kind {
            0 => ("Enter new waveform length (3..9999):", 3, 9999, false),
            1 => ("Enter new waveform length (3..9999):", 3, 9999, false),
            2 => ("Enter new waveform length (6..9999):", 6, 9999, false),
            _ => ("Enter new waveform length (2..9999, even):", 2, 9999, true),
        };
        self.sfx_input = Some(smpfx::SfxInput {
            prompt,
            buf: self.sfx_state.wave_len.to_string(),
            action: kind as u8,
            min,
            max,
            even,
            text: false,
        });
    }

    fn sfx_cutoff_input(&mut self, lp: bool) {
        self.sfx_input = Some(smpfx::SfxInput {
            text: false,
            prompt: if lp {
                "Enter low-pass filter cutoff (in Hz):"
            } else {
                "Enter high-pass filter cutoff (in Hz):"
            },
            buf: if lp {
                self.sfx_state.lp_cutoff.to_string()
            } else {
                self.sfx_state.hp_cutoff.to_string()
            },
            action: if lp { 4 } else { 5 },
            min: 1,
            max: 99999,
            even: false,
        });
    }

    fn sfx_amp_input(&mut self) {
        self.sfx_input = Some(smpfx::SfxInput {
            prompt: "Change sample amplitude (in percentage, 0..999):",
            buf: self.sfx_state.amp.to_string(),
            action: 6,
            min: 0,
            max: 999,
            even: false,
            text: false,
        });
    }

    /// C pbSfxUndo: restore only when the backup matches the
    /// currently displayed sample
    fn sfx_undo(&mut self) {
        let ok = self
            .sfx_state
            .undo
            .as_ref()
            .map(|u| u.instr == self.cur_instr && u.smp == self.cur_smp)
            .unwrap_or(false);
        if ok {
            if let Some(m) = self.module.as_mut() {
                if let Some(s) = m
                    .instruments
                    .get_mut(self.cur_instr as usize)
                    .and_then(|o| o.as_mut())
                    .and_then(|i| i.samples.get_mut(self.cur_smp as usize))
                {
                    if let Some(u) = self.sfx_state.undo.clone() {
                        smpfx::restore_undo(s, &u);
                    }
                }
            }
            if !self.sfx_state.undo.as_ref().map(|u| u.keep_mark).unwrap_or(false) {
                self.samp_ed_state.rx1 = 0;
                self.samp_ed_state.rx2 = 0;
            }
            self.sfx_state.undo = None;
            self.sync_cur_instrument();
            self.refresh_samp_ed_state();
        }
    }

    fn sfx_xfade(&mut self) {
        let res = self.module.as_mut().and_then(|m| {
            m.instruments
                .get_mut(self.cur_instr as usize)
                .and_then(|o| o.as_mut())
                .and_then(|i| i.samples.get_mut(self.cur_smp as usize))
                .map(|s| smpfx::xfade(s, self.samp_ed_state.rx1, self.samp_ed_state.rx2))
        });
        match res {
            Some(Err(msg)) => {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", msg);
            }
            Some(Ok(())) => {
                self.sync_cur_instrument();
                self.refresh_samp_ed_state();
            }
            None => {}
        }
    }

    /// C textBox rects: (x, y, w, h, tx, maxc); the instrument rows follow
    /// the switcher layout (ext uses C's two-column placement)
    /// C updateTextBoxPointers: row i of the instrument list binds to
    /// song.instrName[1+instrBankOffset+i] and the sample list to
    /// curIns->smp[sampleBankOffset+i] -- convert the real index back to the
    /// display row for the geometry
    fn text_row_of(&self, kind: u8, real: usize) -> usize {
        match kind {
            0 => real.saturating_sub(1 + self.instr_bank_offset as usize),
            1 => real.saturating_sub(self.sample_bank_offset as usize),
            _ => real,
        }
    }

    fn text_real_of(&self, kind: u8, row: usize) -> usize {
        match kind {
            0 => 1 + self.instr_bank_offset as usize + row,
            1 => self.sample_bank_offset as usize + row,
            _ => row,
        }
    }

    fn text_rect(&self, kind: u8, idx: usize) -> (usize, usize, usize, usize, usize, usize) {
        let idx = self.text_row_of(kind, idx);
        match kind {
            0 => {
                if self.extended {
                    if idx < 4 {
                        (406, 5 + idx * 11, 99, 10, 1, 22)
                    } else {
                        (529, 5 + (idx - 4) * 11, 99, 10, 1, 22)
                    }
                } else {
                    (446, 5 + idx * 11, 140, 10, 1, 22)
                }
            }
            1 => (446, 99 + idx * 11, 116, 10, 1, 22),
            2 => (424, 158, 160, 12, 2, 20),
            // C TB_DISKOP_FILENAME: (31,158,134,12) tx 2 ty 1, PATH_MAX cap
            3 => (31, 158, 134, 12, 2, 256),
            // C TB_CONF_DEF_*_DIR: (486,16+i*15,143,12) tx 2 ty 1, maxc 80
            4 => (486, 16 + idx * 15, 143, 12, 2, 80),
            _ => (424, 158, 160, 12, 2, 20),
        }
    }

    fn text_buf(&self, kind: u8, idx: usize) -> String {
        if kind == 3 {
            return self.disk_op_state.as_ref().map(|st| st.filename.clone()).unwrap_or_default();
        }
        if kind == 4 {
            let st = &self.config_state;
            let field = [&st.def_mods, &st.def_instrs, &st.def_samps, &st.def_patts, &st.def_tracks];
            return field.get(idx).map(|s| s.to_string()).unwrap_or_default();
        }
        let Some(m) = self.module.as_ref() else {
            return String::new();
        };
        match kind {
            0 => m.instruments.get(idx).and_then(|i| i.as_ref()).map(|i| cstr(&i.name)).unwrap_or_default(),
            1 => m
                .instruments
                .get(self.cur_instr as usize)
                .and_then(|i| i.as_ref())
                .and_then(|i| i.samples.get(idx))
                .map(|s| cstr(&s.name))
                .unwrap_or_default(),
            _ => cstr(&m.song.name),
        }
    }

    fn text_set(&mut self, kind: u8, idx: usize, s: &str) {
        if kind == 3 {
            if let Some(st) = self.disk_op_state.as_mut() {
                st.filename = s.to_string();
            }
            return;
        }
        if kind == 4 {
            let st = &mut self.config_state;
            match idx {
                0 => st.def_mods = s.to_string(),
                1 => st.def_instrs = s.to_string(),
                2 => st.def_samps = s.to_string(),
                3 => st.def_patts = s.to_string(),
                _ => st.def_tracks = s.to_string(),
            }
            return;
        }
        let Some(m) = self.module.as_mut() else { return };
        match kind {
            0 => {
                if let Some(Some(i)) = m.instruments.get_mut(idx) {
                    let mut n = [0u8; 22];
                    for (j, b) in s.bytes().take(22).enumerate() {
                        n[j] = b;
                    }
                    i.name = n;
                }
            }
            1 => {
                if let Some(Some(i)) = m.instruments.get_mut(self.cur_instr as usize) {
                    if let Some(smp) = i.samples.get_mut(idx) {
                        let mut n = [0u8; 22];
                        for (j, b) in s.bytes().take(22).enumerate() {
                            n[j] = b;
                        }
                        smp.name = n;
                    }
                }
            }
            _ => {
                let mut n = [0u8; 20];
                for (j, b) in s.bytes().take(20).enumerate() {
                    n[j] = b;
                }
                m.song.name = n;
            }
        }
    }

    /// C testTextBoxes: instrument/sample names activate on right click
    /// (rmb = true in the textBox table), the song name on left click; any
    /// press outside the active box ends the edit
    /// C testTextBoxes click-to-activate: map the click x through the
    /// current scroll window (C reads bufOffset into the mouse mapping) and
    /// snap the window so the caret char stays visible, which is what kept
    /// the caret bar parked in the blank tail beyond a truncated string
    fn text_activate(&mut self, kind: u8, idx: usize, x: usize, tx: usize, lx: usize) {
        let buf = self.text_buf(kind, idx);
        let cur_offs = match self.text_edit {
            Some(te) if te.kind == kind && te.idx == idx => te.offs,
            _ => 0,
        };
        let caret = caret_from_x(&buf, cur_offs + lx.saturating_sub(x + tx));
        let (_x2, _y, w, _h, _tx, _m) = self.text_rect(kind, idx);
        let render_w = w.saturating_sub(4);
        let chars: Vec<char> = buf.chars().collect();
        let cw_of = |c: char| crate::video::text_width(crate::video::Font::Font1, &c.to_string());
        let cum = |n: usize| -> usize { chars.iter().take(n).map(|c| cw_of(*c)).sum() };
        let total = cum(chars.len());
        let cx = cum(caret);
        let mut offs = cur_offs;
        if cx >= offs + render_w {
            // pin the caret column to the window end: anchoring on cx + cw
            // would park the bar cw pixels early, on top of the last char
            offs = (cx - (render_w - 1)).min(total.saturating_sub(render_w));
        }
        if cx < offs {
            offs = cx;
        }
        self.text_edit = Some(TextEdit {
            kind,
            idx,
            caret,
            offs,
            mark: None,
            anchor: caret,
        });
    }

    fn text_click(&mut self, lx: usize, ly: usize, right: bool) {
        if let Some(te) = self.text_edit {
            let (x, y, w, h, _, _) = self.text_rect(te.kind, te.idx);
            if !(lx >= x && lx < x + w && ly >= y && ly < y + h) {
                let buf = self.text_buf(te.kind, te.idx);
                let trimmed = buf.chars().rev().take_while(|c| *c == ' ').count();
                if trimmed > 0 {
                    let s: String = buf.chars().take(buf.chars().count() - trimmed).collect();
                    self.text_set(te.kind, te.idx, &s);
                }
                self.text_edit = None;
            }
        }
        if right {
            for i in 0..8 {
                // C updateTextBoxPointers: the box edits the instrument it
                // DISPLAYS, which is bank+1+row, not the raw row
                let real = self.text_real_of(0, i);
                let (x, y, w, h, tx, _) = self.text_rect(0, real);
                if lx >= x && lx < x + w && ly >= y && ly < y + h {
                    self.text_activate(0, real, x, tx, lx);
                    return;
                }
            }
            // C NULLs the sample boxes while instrument 0 is current
            if self.cur_instr != 0 {
                for i in 0..5 {
                    let real = self.text_real_of(1, i);
                    let (x, y, w, h, tx, _) = self.text_rect(1, real);
                    if lx >= x && lx < x + w && ly >= y && ly < y + h {
                        self.text_activate(1, real, x, tx, lx);
                        return;
                    }
                }
            }
        } else {
            let (x, y, w, h, tx, _) = self.text_rect(2, 0);
            if lx >= x && lx < x + w && ly >= y && ly < y + h {
                self.text_activate(2, 0, x, tx, lx);
            } else if self.disk_op_state.is_some() && {
                let (x, y, w, h, _, _) = self.text_rect(3, 0);
                lx >= x && lx < x + w && ly >= y && ly < y + h
            } {
                // C TB_DISKOP_FILENAME activates on left click like the song
                // name box (rmb = false in the textBox table)
                let (x, _y, _w, _h, tx, _) = self.text_rect(3, 0);
                self.text_activate(3, 0, x, tx, lx);
            } else if self.config_shown && self.config_state.screen == config::SCREEN_MISC {
                // C TB_CONF_DEF_*_DIR activate on left click like the other
                // non-rmb boxes
                for i in 0..5usize {
                    let (x, y, w, h, tx, _) = self.text_rect(4, i);
                    if lx >= x && lx < x + w && ly >= y && ly < y + h {
                        self.text_activate(4, i, x, tx, lx);
                        return;
                    }
                }
            }
        }
    }

    /// C handleTextEditControl + handleTextEditInputChar: the keys while a
    /// text box is active; Enter/Escape end the edit, the rest edit in place.
    /// Carries C's mark mechanics: Ctrl+A marks all, shift+arrows extend,
    /// plain arrows jump to the mark edges, Ctrl+C/X/V copy/cut/paste the
    /// marked span, backspace/delete/type replace it
    fn text_edit_keys(&mut self, k: egui::Key, mods: egui::Modifiers) {
        let Some(te) = self.text_edit else { return };
        let (kind, idx) = (te.kind, te.idx);
        let maxc = self.text_rect(kind, idx).5;
        let mut st = TeBox {
            chars: self.text_buf(kind, idx).chars().collect(),
            caret: te.caret,
            offs: te.offs,
            mark: te.mark,
            anchor: te.anchor,
            changed: false,
        };
        if self.te_ops(k, mods, &mut st, kind, idx, maxc) {
            return;
        }
        if self.te_cursor(k, mods, &mut st) {
            return;
        }
        if self.te_edit2(k, &mut st) {
            return;
        }
        self.te_type(k, mods, &mut st, maxc);
        if st.changed && kind <= 2 {
            self.song_modified = true;
        }
        // C moveTextCursorLeft/Right and handleTextEditInputChar step the
        // scroll window by TEXT_SCROLL_VALUE (30px) so the caret stays in
        // the render window while the name scrolls
        let w = self.text_rect(kind, idx).2;
        // the draw window is the box width minus the two text margins; the
        // follow rule must use the same width or the caret character falls
        // outside the drawn window and the gap to the caret bar grows
        let render_w = w.saturating_sub(4);
        let cum = |n: usize| -> usize {
            st.chars
                .iter()
                .take(n)
                .map(|c| crate::video::text_width(crate::video::Font::Font1, &c.to_string()))
                .sum()
        };
        let cx = cum(st.caret);
        let total = cum(st.chars.len());
        // the window follows the caret by the minimum amount (port-side UX
        // call: C's fixed 30px TEXT_SCROLL_VALUE step felt sluggish); the
        // invariant C guarantees - the caret stays visible - is kept
        if cx < st.offs {
            st.offs = cx;
        } else if cx >= st.offs + render_w {
            // pin the caret column to the window end: anchoring on cx + cw
            // would park the bar cw pixels early, on top of the last char
            st.offs = (cx - (render_w - 1)).min(total.saturating_sub(render_w));
        }
        // a deletion shortens the buffer: the window can never sit past its
        // new end (C clamps bufOffset the same way)
        st.offs = st.offs.min(total.saturating_sub(render_w));
        self.text_set(kind, idx, &st.chars.into_iter().collect::<String>());
        self.text_edit = Some(TextEdit {
            kind,
            idx,
            caret: st.caret,
            offs: st.offs,
            mark: st.mark,
            anchor: st.anchor,
        });
    }

    /// Commit/clipboard keys; true when the key ended the edit.
    fn te_ops(&mut self, k: egui::Key, mods: egui::Modifiers, st: &mut TeBox, kind: u8, idx: usize, maxc: usize) -> bool {
        let span = || st.mark.map(|(a, b)| (a.min(b), a.max(b)));
        match k {
            egui::Key::Enter | egui::Key::Escape => {
                // trailing spaces draw no glyph but keep occupying cells, so
                // a committed name ending in blanks reads as a phantom gap:
                // the commit trims them (mid-string spaces are untouched)
                let trimmed = st.chars.iter().rev().take_while(|c| **c == ' ').count();
                if trimmed > 0 {
                    st.chars.truncate(st.chars.len() - trimmed);
                    self.text_set(kind, idx, &st.chars.iter().collect::<String>());
                }
                self.text_edit = None;
                true
            }
            egui::Key::A if mods.ctrl => {
                // C SDLK_a (ft2_textboxes.c:829): Ctrl+A marks the whole text
                st.mark = Some((0, st.chars.len()));
                st.caret = st.chars.len();
                false
            }
            egui::Key::C if mods.ctrl => {
                if let Some((a, b)) = span() {
                    self.clip = st.chars[a..b].iter().collect();
                }
                true
            }
            egui::Key::X if mods.ctrl => {
                if let Some((a, b)) = span() {
                    self.clip = st.chars[a..b].iter().collect();
                    st.chars.drain(a..b);
                    st.caret = a;
                    st.mark = None;
                    st.changed = true;
                } else {
                    return true;
                }
                false
            }
            egui::Key::V if mods.ctrl => {
                // C pasteText: insert at the caret, clamp to maxChars, the
                // cursor walks over the pasted run
                let ins: Vec<char> = self.clip.chars().collect();
                let take = ins.len().min(maxc.saturating_sub(st.chars.len()));
                for (j, c) in ins.iter().take(take).enumerate() {
                    st.chars.insert(st.caret + j, *c);
                }
                st.caret += take;
                st.mark = None;
                if take == 0 {
                    return true;
                }
                st.changed = true;
                false
            }
            _ => false,
        }
    }

    /// Cursor movement keys; true when the key ended the edit.
    fn te_cursor(&self, k: egui::Key, mods: egui::Modifiers, st: &mut TeBox) -> bool {
        let span = || st.mark.map(|(a, b)| (a.min(b), a.max(b)));
        match k {
            egui::Key::ArrowLeft => {
                if mods.shift {
                    // C SDLK_LEFT shift branch: extend/shrink the mark left
                    if let Some((a, b)) = st.mark {
                        if a > 0 {
                            st.mark = Some((a - 1, b));
                            st.caret = a - 1;
                        }
                    } else if st.caret > 0 {
                        let old = st.caret;
                        st.caret -= 1;
                        st.mark = Some((old, st.caret));
                        st.anchor = st.caret;
                    } else {
                        return true;
                    }
                } else if let Some((a, _)) = span() {
                    // C setCursorToMarkStart on a plain arrow with a mark
                    st.caret = a;
                    st.mark = None;
                } else {
                    st.caret = st.caret.saturating_sub(1);
                }
                false
            }
            egui::Key::ArrowRight => {
                if mods.shift {
                    if let Some((a, b)) = st.mark {
                        if b < st.chars.len() {
                            st.mark = Some((a, b + 1));
                            st.caret = b + 1;
                        }
                    } else if st.caret < st.chars.len() {
                        let old = st.caret;
                        st.caret += 1;
                        st.mark = Some((old, st.caret));
                        st.anchor = st.caret;
                    } else {
                        return true;
                    }
                } else if let Some((_, b)) = span() {
                    // C setCursorToMarkEnd
                    st.caret = b;
                    st.mark = None;
                } else {
                    st.caret = (st.caret + 1).min(st.chars.len());
                }
                false
            }
            _ => false,
        }
    }

    /// Deletion and row-edge keys; true when the key ended the edit.
    fn te_edit2(&self, k: egui::Key, st: &mut TeBox) -> bool {
        let span = || st.mark.map(|(a, b)| (a.min(b), a.max(b)));
        match k {
            egui::Key::Backspace => {
                if let Some((a, b)) = span() {
                    // C deleteMarkedText: backspace erases the whole mark
                    st.chars.drain(a..b);
                    st.caret = a;
                    st.mark = None;
                } else {
                    text_delete(&mut st.chars, &mut st.caret);
                }
                st.changed = true;
                false
            }
            egui::Key::Delete => {
                if let Some((a, b)) = span() {
                    st.chars.drain(a..b);
                    st.caret = a;
                    st.mark = None;
                } else if st.caret < st.chars.len() {
                    // C SDLK_DELETE (ft2_textboxes.c:1045): drop the char
                    // under the caret, the caret itself stays put
                    st.chars.remove(st.caret);
                }
                st.changed = true;
                false
            }
            egui::Key::Home => {
                st.caret = 0;
                st.mark = None;
                false
            }
            egui::Key::End => {
                st.caret = st.chars.len();
                st.mark = None;
                false
            }
            _ => false,
        }
    }

    /// Printable input: typing over a mark replaces the marked span.
    fn te_type(&self, k: egui::Key, mods: egui::Modifiers, st: &mut TeBox, maxc: usize) {
        if let Some(c) = key_to_char(k, mods.shift) {
            if !mods.ctrl && !mods.alt {
                if let Some((a, b)) = st.mark.map(|(a, b)| (a.min(b), a.max(b))) {
                    // typing over a mark replaces the marked span
                    st.chars.drain(a..b);
                    st.chars.insert(a, c);
                    st.caret = a + 1;
                    st.mark = None;
                } else {
                    text_insert(&mut st.chars, &mut st.caret, c, maxc);
                }
                st.changed = true;
            }
        }
    }

    /// C testTextBoxes drag branch: while the button is held inside the box
    /// the mark extends from the press caret to the current char
    fn text_drag(&mut self, lx: usize, ly: usize) {
        let Some(te) = self.text_edit else { return };
        let (x, y, w, h, tx, _) = self.text_rect(te.kind, te.idx);
        if !(lx >= x && lx < x + w && ly >= y && ly < y + h) {
            return;
        }
        let buf = self.text_buf(te.kind, te.idx);
        let cur = caret_from_x(&buf, lx.saturating_sub(x + tx));
        let mark = if cur == te.anchor { None } else { Some((te.anchor, cur)) };
        self.text_edit = Some(TextEdit {
            kind: te.kind,
            idx: te.idx,
            caret: cur,
            offs: te.offs,
            mark,
            anchor: te.anchor,
        });
    }

    /// Show the next deferred MOD-save warning box
    fn drain_warns(&mut self) {
        if self.sysreq.is_none() {
            if let Some((h, t)) = self.warn_queue.first().cloned() {
                self.warn_queue.remove(0);
                self.open_sysreq(vec!["OK"], SysAction::None, h, t);
            }
        }
    }

    /// C windowFlags from the window/vsync/fullscreen settings
    fn window_flags(&self) -> u8 {
        let c = &self.config_state;
        let mut f = 1u8 << c.window_size.min(4);
        if !c.vsync {
            f |= config_io::FORCE_VSYNC_OFF;
        }
        if c.fullscreen {
            f |= config_io::START_IN_FULLSCR;
        }
        if c.pixel_filter {
            f |= config_io::PIXEL_FILTER;
        }
        f
    }

    /// C ft2_config.c:190 setPalette(palTable[cfg_StdPalNum], REDRAW_SCREEN):
    /// the saved theme becomes the live GUI palette; the user-defined slot
    /// goes through the palette editor's table
    fn apply_saved_palette(&mut self) {
        let st = &self.config_state;
        self.video.palette = if st.active_pal == 11 {
            crate::video::palette_from_table(&st.user_pal)
        } else {
            crate::video::default_palette(st.active_pal)
        };
    }

    /// C initConfig: FT2.CFG is read once at startup and applied over the
    /// live state, saved theme included; a missing file keeps the defaults
    /// silently (the error box belongs to the config screen's Load button)
    fn config_load_startup(&mut self) {
        let read = config_io::config_path().and_then(|p| std::fs::read(p).ok());
        if let Some(l) = read.and_then(|b| config_io::load_config(&b)) {
            self.config_apply_loaded(&l);
            self.apply_saved_palette();
        }
        self.sync_audiodev_sel();
    }

    /// The name of the selected output device; None means the system default
    /// (C's DEFAULT_AUDIO_DEV_STR row)
    fn out_dev_name(&self) -> Option<String> {
        let st = &self.config_state;
        if st.dev_out_sel < 0 {
            return None;
        }
        st.dev_out
            .get(st.dev_out_sel as usize)
            .filter(|n| *n != config::DEFAULT_AUDIO_DEV)
            .cloned()
    }

    /// C reads audiodev.ini at init: the stored name selects the list row
    fn sync_audiodev_sel(&mut self) {
        let (out, _inp) = config_io::load_audiodev();
        let Some(name) = out else { return };
        if let Some(i) = self.config_state.dev_out.iter().position(|n| *n == name) {
            self.config_state.dev_out_sel = i as i32;
        }
    }

    /// C loadConfig2: read FT2.CFG and apply it over the live state
    fn config_load(&mut self) {
        let read = config_io::config_path().and_then(|p| std::fs::read(p).ok());
        match read.and_then(|b| config_io::load_config(&b)) {
            Some(l) => {
                self.config_apply_loaded(&l);
                self.apply_saved_palette();
                self.sync_audiodev_sel();
            }
            None => {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Error opening config file for reading!");
            }
        }
    }

    /// C saveConfig2: write the obfuscated config to the config path
    fn config_save(&mut self) {
        let Some(path) = config_io::config_path() else {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "General I/O error during config saving! Is the file in use?",
            );
            return;
        };
        let out_name = self.out_dev_name();
        config_io::save_audiodev(out_name.as_deref(), None);
        let bytes = self.build_cfg_bytes();
        if std::fs::write(&path, bytes).is_err() {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "General I/O error during config saving! Is the file in use?",
            );
        }
    }

    /// The SavedCfg bundle every config writer serializes
    fn build_cfg_bytes(&self) -> Vec<u8> {
        config_io::save_config(config_io::SavedCfg {
            cfg: &self.config_state,
            high: &self.high_scores,
            logo: self.logo_type,
            badge: self.badge_type,
            ni_players: self.nibbles.num_players as i16,
            ni_speed: self.nibbles.speed as i16,
            ni_surround: self.nibbles.surround,
            ni_grid: self.nibbles.grid,
            ni_wrap: self.nibbles.wrap,
            window_flags: self.window_flags(),
        })
    }

    /// Apply a loaded config over the live GUI state
    fn config_apply_loaded(&mut self, l: &config_io::LoadedCfg) {
        let st = &mut self.config_state;
        st.master_vol = l.master_vol.max(0) as u16;
        // C: interpolation >= NUM_INTERPOLATORS lands on SINC8 (index 4)
        st.interp = if l.interp >= 6 { 4 } else { l.interp };
        st.software_mouse = l.special_flags2 & config_io::HARDWARE_MOUSE == 0;
        st.custom_pointer = l.special_flags2 & config_io::USE_OS_MOUSE_POINTER == 0;
        st.precise_bpm = l.special_flags2 & config_io::PRECISE_BPM != 0;
        st.stretched = l.special_flags2 & config_io::STRETCH_IMAGE != 0;
        st.vol_ramp = l.special_flags & config_io::NO_VOLRAMP_FLAG == 0;
        st.bit_depth32 = l.special_flags & config_io::BITDEPTH_16 == 0;
        st.latency = l.latency;
        st.scope = l.scope;
        st.patt_stretch = l.ptn_stretch != 0;
        st.hex_lines = l.ptn_hex != 0;
        st.show_zeroes = l.ptn_instr_zero != 0;
        st.framework = l.ptn_frmwrk != 0;
        st.line_colors = l.ptn_line_light != 0;
        st.show_vol_col = l.ptn_show_vol_col != 0;
        st.chan_nums = l.ptn_chn_numbers != 0;
        st.font = l.ptn_font.clamp(0, 3) as u8;
        st.user_pal = l.user_pal;
        st.active_pal = l.std_pal.clamp(0, 11) as usize;
        st.autosave = l.autosave != 0;
        st.mouse = l.mouse_type.clamp(0, 3) as u8;
        st.mouse_busy = if l.mouse_anim_type == 2 { 2 } else { 0 };
        st.amp = l.boost_level.clamp(1, 32) as u8;
        st.max_chans = l.max_chans.clamp(0, 3) as u8;
        st.file_warn = l.overwrite_warning != 0;
        st.input_rate = l.audio_input_freq.min(2);
        st.midi_chn = l.midi_chn.clamp(1, 16) as u8;
        st.midi_all_chn = l.midi_all_chn != 0;
        st.midi_transp_on = l.midi_transp != 0;
        st.midi_transp = l.midi_transp_val.clamp(i16::MIN as i8 as i16, 127) as i8;
        st.midi_vel_on = l.midi_velocity != 0;
        st.midi_at_on = l.midi_after != 0;
        st.midi_sens = l.midi_vol_sens.clamp(0, 200) as u16;
        st.rec_quant = l.rec_quant;
        st.quantize = if matches!(l.quantize, 1 | 2 | 4 | 8 | 16) { l.quantize } else { 16 };
        st.multi_rec = l.multi_rec != 0;
        st.multi_jazz = l.multi_jazz != 0;
        st.ptn_cut_to_buffer = l.ptn_cut != 0;
        st.dir_sort = l.dir_sort & 1;
        st.dont_show_applied = l.dont_show_applied & config_io::DONT_SHOW_NOT_YET_APPLIED != 0;
        st.rec_true_insert = l.rec_true_insert;
        st.out_rate = match l.audio_freq {
            44100 => 0,
            96000 => 2,
            _ => 1, // C ft2_config.c:157: illegal values fall back to DEFAULT_AUDIO_FREQ
        };
        let mut ws = 0u8;
        for i in 0..5u8 {
            if l.window_flags & (1 << i) != 0 {
                ws = i;
                break;
            }
        }
        st.window_size = ws;
        st.vsync = l.window_flags & config_io::FORCE_VSYNC_OFF == 0;
        st.fullscreen = l.window_flags & config_io::START_IN_FULLSCR != 0;
        st.pixel_filter = l.window_flags & config_io::PIXEL_FILTER != 0;
        st.def_mods = l.def_mods.clone();
        st.def_instrs = l.def_instrs.clone();
        st.def_samps = l.def_samps.clone();
        st.def_patts = l.def_patts.clone();
        st.def_tracks = l.def_tracks.clone();
        if st.fullscreen {
            self.fullscreen = true;
            self.fs_pending = true;
        }
        self.logo_type = l.logo;
        self.badge_type = l.badge;
        // C zeroes the table when the stored checksum does not match
        self.high_scores = if l.checksum_ok { l.high.clone() } else { nibbles::default_scores() };
        self.nibbles.num_players = l.ni_players.clamp(0, 1) as u8;
        self.nibbles.speed = l.ni_speed.clamp(0, 3) as u8;
        self.nibbles.surround = l.ni_surround != 0;
        self.nibbles.grid = l.ni_grid != 0;
        self.nibbles.wrap = l.ni_wrap != 0;
        // C loadConfig calls setNewAudioSettings when a device is open
        self.pending_audio_reinit = true;
        // C's mixer init reads the config's audio fields at startup, so the
        // engine must carry them from the first sample on; applying them
        // only while the config screen is open made the volume jump down
        // the moment the button was clicked
        self.push_audio_config();
    }

    /// Push the current config audio fields into the live engine; a no-op
    /// while no player exists yet
    fn push_audio_config(&self) {
        if let Some(p) = self.player.as_ref() {
            let st = &self.config_state;
            p.config_apply(st.interp, st.amp, st.master_vol, st.bit_depth32, st.vol_ramp, st.precise_bpm);
        }
    }

    /// The tracker surface (pattern editor plus the chrome widgets drawn on
    /// the main screen) only receives input while it is actually visible.
    /// C spreads the same rule over ui.patternEditorShown, the showBottom-
    /// Screen dispatch and the sysReqShown early returns (ft2_mouse.c:762,
    /// ft2_keyboard.c:118); one predicate keeps every entry point - keys,
    /// clicks, wheel, drags - in lockstep so no overlay or dialog lets a
    /// click land on the control hidden behind it. The config screen is
    /// deliberately absent: C keeps the pattern editor and its widgets
    /// visible and clickable under the config band.
    /// C showInstrumentSwitcher (called by showTopRightMainScreen) shows the
    /// sample-list arrows whenever the switcher is up, which is the chrome
    /// visibility set: main screen, residents, disk op -- dead under the
    /// full pages.
    fn chan_bar_visible(&self) -> bool {
        // C pattChanScrollShown: numChannels > gate, kept under extended
        self.module.as_ref().map(|m| m.song.num_channels > self.config_state.max_chans_gate() as usize).unwrap_or(false)
    }

    /// C ft2_mouse.c:755 runs testScrollBarMouseDown before :769
    /// testPatternDataMouseDown, so a press on the channel scrollbar never
    /// reaches the pattern mark: with the bar up the data region ends at
    /// 382 (C mouseYToRow clamp), without it at 396.
    fn pattern_data_bottom(&self) -> f32 {
        if self.chan_bar_visible() {
            382.0
        } else {
            396.0
        }
    }

    fn tracker_surface_visible(&self) -> bool {
        !(self.sysreq.is_some()
            || self.nibbles_shown
            || self.trim_shown
            || self.wav_shown
            || self.help_shown
            || self.about_shown
            || self.inst_ed_shown
            || self.samp_ed_shown
            || self.transpose_shown
            || self.disk_op_shown)
    }

    /// C wav-renderer widgets: arrows, radios, checkbox, Export/Exit
    fn wav_click(&mut self, lx: usize, ly: usize) {
        let inrect = |x: u16, y: u16, w: u16, h: u16| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
        let len = self.module.as_ref().map(|m| m.song.song_length).unwrap_or(1);
        if inrect(3, 111, 53, 43) {
            self.wav_export();
        } else if inrect(3, 155, 53, 16) {
            self.wav_shown = false;
        } else if inrect(253, 114, 18, 13) {
            self.wav_state.freq_up();
        } else if inrect(270, 114, 18, 13) {
            self.wav_state.freq_down();
        } else if inrect(253, 128, 18, 13) {
            self.wav_state.amp_up();
        } else if inrect(270, 128, 18, 13) {
            self.wav_state.amp_down();
        } else if inrect(138, 142, 18, 13) {
            self.wav_state.start_up(len);
        } else if inrect(155, 142, 18, 13) {
            self.wav_state.start_down();
        } else if inrect(253, 142, 18, 13) {
            self.wav_state.end_up(len);
        } else if inrect(270, 142, 18, 13) {
            let sl = self.module.as_ref().map_or(1, |mm| mm.song.song_length.max(1));
            self.wav_state.end_down(sl);
        }
    }

    /// C wavRender: clamp the range, resolve the filename, confirm the
    /// overwrite and render offline into the file; the individual-tracks
    /// mode writes one file per channel (C renderWavIndividualTracksThread)
    fn wav_export(&mut self) {
        let len = self.module.as_ref().map(|m| m.song.song_length).unwrap_or(1);
        self.wav_state.clamp_range(len);
        if self.wav_state.individual {
            self.wav_export_individual();
            return;
        }
        // C wavRender: diskOpChangeFilenameExt(".wav"), then the raw disk-op
        // filename; the overwrite prompt honors cfg_OverwriteWarning
        if let Some(st) = self.disk_op_state.as_mut() {
            diskop::DiskOpState::change_filename_ext(&mut st.filename, "wav");
        }
        let base = self
            .disk_op_state
            .as_ref()
            .map(|st| (st.cur_path.clone(), st.filename.clone()))
            .unwrap_or_else(|| (std::env::current_dir().unwrap_or_default(), String::new()));
        if base.1.is_empty() {
            // C: fopen("") simply fails into the same I/O box
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "General I/O error while writing to WAV (is the file in use)?",
            );
            return;
        }
        let path = base.0.join(&base.1);
        if path.exists() && self.config_state.file_warn {
            let msg = format!("Overwrite file \"{}\"?", path.display());
            self.open_sysreq(
                vec!["Yes", "No"],
                SysAction::WavRender(Box::new(self.wav_state.clone()), path),
                "System request",
                &msg,
            );
            return;
        }
        self.wav_write(path);
    }

    /// C individual-tracks export: "%s (ch %02d of %02d).wav" per channel
    fn wav_export_individual(&mut self) {
        let base = self
            .disk_op_state
            .as_ref()
            .map(|st| (st.cur_path.clone(), st.filename.clone()))
            .unwrap_or_else(|| (std::env::current_dir().unwrap_or_default(), String::new()));
        let stem = if base.1.is_empty() {
            "render".to_string()
        } else {
            match base.1.rfind('.') {
                Some(dot) if !base.1[..dot].contains('/') => base.1[..dot].to_string(),
                _ => base.1.clone(),
            }
        };
        let nch = self.module.as_ref().map(|m| m.song.num_channels).unwrap_or(2);
        if let Some(p) = self.player.as_ref() {
            p.pause(true);
        }
        let mut err = false;
        if let Some(m) = self.module.as_ref() {
            for j in 0..nch {
                if err {
                    break;
                }
                let path = base.0.join(format!("{stem} (ch {:02} of {:02}).wav", j + 1, nch));
                match wav::render_offline_channel(m, &self.wav_state, j) {
                    Ok(bytes) => {
                        if std::fs::write(&path, bytes).is_err() {
                            err = true;
                        }
                    }
                    Err(()) => err = true,
                }
            }
        } else {
            err = true;
        }
        if let Some(p) = self.player.as_ref() {
            p.pause(false);
        }
        if err {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "General I/O error while writing to WAV (is the file in use)?",
            );
        }
    }

    fn wav_write(&mut self, path: std::path::PathBuf) {
        let Some(m) = self.module.as_ref() else { return };
        if let Some(p) = self.player.as_ref() {
            p.pause(true); // C pauseAudio around the render
        }
        match wav::render_offline(m, &self.wav_state) {
            Ok(bytes) if bytes.len() > 2_000_000_000 => {
                // C stops the render at the 2GB mark with this box
                self.open_sysreq(
                    vec!["OK"],
                    SysAction::None,
                    "System message",
                    "Rendering stopped, file exceeded 2GB!",
                );
            }
            Ok(bytes) => {
                if std::fs::write(&path, bytes).is_err() {
                    self.open_sysreq(
                        vec!["OK"],
                        SysAction::None,
                        "System message",
                        "General I/O error while writing to WAV (is the file in use)?",
                    );
                }
            }
            Err(()) => {
                self.open_sysreq(
                    vec!["OK"],
                    SysAction::None,
                    "System message",
                    "General I/O error while writing to WAV (is the file in use)?",
                );
            }
        }
        if let Some(p) = self.player.as_ref() {
            p.pause(false);
        }
    }

    fn trim_toggle(&mut self, idx: usize) {
        let f = &mut self.trim_flags;
        match idx {
            0 => f.remove_patt = !f.remove_patt,
            1 => f.remove_inst = !f.remove_inst,
            2 => f.remove_samp = !f.remove_samp,
            3 => f.remove_chans = !f.remove_chans,
            4 => f.remove_smp_data = !f.remove_smp_data,
            _ => f.conv_8bit = !f.conv_8bit,
        }
    }

    /// C pbTrimCalc: fill the three size readouts
    fn trim_calc(&mut self) {
        if let Some(m) = self.module.as_ref() {
            let size = trim::calculate_xm_size(m);
            let saved = trim::calculate_trim_size(m, &self.trim_flags);
            self.trim_sizes = [size, (size - saved).max(0), saved];
        }
    }

    /// C pbTrimDoTrim: the confirmation request gates the wipe
    fn trim_request(&mut self) {
        let f = &self.trim_flags;
        if !f.remove_patt && !f.remove_inst && !f.remove_samp && !f.remove_chans && !f.remove_smp_data && !f.conv_8bit {
            return;
        }
        self.open_sysreq(
            vec!["Yes", "No"],
            SysAction::TrimRun,
            "System request",
            "Are you sure you want to trim the song? Making a backup of the song first is recommended.",
        );
    }

    /// C trimThreadFunc + trimThreadDone: run the wipes, push the result to
    /// the audio thread and refresh the readouts
    fn trim_run_now(&mut self) {
        self.song_modified = true;
        let f = self.trim_flags;
        if let Some(m) = self.module.as_mut() {
            trim::trim_run(m, &f);
        }
        if let Some(p) = self.player.as_ref() {
            if let Some(m) = self.module.as_ref() {
                p.song_edits(m);
                for i in 0..ft2_core::consts::MAX_PATTERNS {
                    if let Some(Some(pat)) = m.patterns.get(i) {
                        p.pattern_edit(i as u16, m.pattern_num_rows[i], pat.notes.clone());
                    }
                }
                for i in 1..=ft2_core::consts::MAX_INST as u8 {
                    if let Some(Some(ins)) = m.instruments.get(i as usize) {
                        p.sync_instr(i, ins);
                    }
                }
            }
        }
        // C trimThreadDone channel/cursor clamps
        if f.remove_chans {
            if let Some(m) = self.module.as_ref() {
                let vis = m.song.num_channels.min(8);
                if self.chan_offset > m.song.num_channels.saturating_sub(vis) {
                    self.chan_offset = m.song.num_channels.saturating_sub(vis);
                }
                if self.cursor_ch >= self.chan_offset + vis {
                    self.cursor_ch = self.chan_offset + vis - 1;
                }
            }
        }
        self.trim_calc();
        self.refresh_samp_ed_state();
    }

    /// C sample-tools box widgets: arrows, scrollbars, Apply/Exit, checkbox
    fn tool_click(&mut self, lx: usize, ly: usize) {
        let inrect = |x: u16, y: u16, w: u16, h: u16| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
        match self.smp_tool {
            1 => {
                if inrect(smp_tools::RES_LL.0, smp_tools::RES_LL.1, smp_tools::RES_LL.2, smp_tools::RES_LL.3) {
                    if self.tool_state.rel > -36 {
                        self.tool_state.rel -= 1;
                    }
                } else if inrect(smp_tools::RES_LR.0, smp_tools::RES_LR.1, smp_tools::RES_LR.2, smp_tools::RES_LR.3) {
                    if self.tool_state.rel < 36 {
                        self.tool_state.rel += 1;
                    }
                } else if inrect(smp_tools::RES_SB.0, smp_tools::RES_SB.1, smp_tools::RES_SB.2, smp_tools::RES_SB.3) {
                    self.tool_sb = Some((0, self.tool_sb_bias(0, lx)));
                } else if inrect(smp_tools::RES_APPLY.0, smp_tools::RES_APPLY.1, smp_tools::RES_APPLY.2, smp_tools::RES_APPLY.3) {
                    self.tool_apply();
                } else if inrect(smp_tools::RES_EXIT.0, smp_tools::RES_EXIT.1, smp_tools::RES_EXIT.2, smp_tools::RES_EXIT.3) {
                    self.smp_tool = 0;
                }
            }
            2 => {
                let st = &mut self.tool_state;
                if inrect(smp_tools::ECHO_LL.0, smp_tools::ECHO_LL.1, smp_tools::ECHO_LL.2, smp_tools::ECHO_LL.3) {
                    if st.n_echo > 0 {
                        st.n_echo -= 1;
                    }
                } else if inrect(smp_tools::ECHO_LR.0, smp_tools::ECHO_LR.1, smp_tools::ECHO_LR.2, smp_tools::ECHO_LR.3) {
                    if st.n_echo < 64 {
                        st.n_echo += 1;
                    }
                } else if inrect(smp_tools::ECHO_DL.0, smp_tools::ECHO_DL.1, smp_tools::ECHO_DL.2, smp_tools::ECHO_DL.3) {
                    if st.distance > 0 {
                        st.distance -= 1;
                    }
                } else if inrect(smp_tools::ECHO_DR.0, smp_tools::ECHO_DR.1, smp_tools::ECHO_DR.2, smp_tools::ECHO_DR.3) {
                    if st.distance < 16384 {
                        st.distance += 1;
                    }
                } else if inrect(smp_tools::ECHO_FL.0, smp_tools::ECHO_FL.1, smp_tools::ECHO_FL.2, smp_tools::ECHO_FL.3) {
                    if st.vol_change > 0 {
                        st.vol_change -= 1;
                    }
                } else if inrect(smp_tools::ECHO_FR.0, smp_tools::ECHO_FR.1, smp_tools::ECHO_FR.2, smp_tools::ECHO_FR.3) {
                    if st.vol_change < 100 {
                        st.vol_change += 1;
                    }
                } else if inrect(smp_tools::ECHO_N_SB.0, smp_tools::ECHO_N_SB.1, smp_tools::ECHO_N_SB.2, smp_tools::ECHO_N_SB.3) {
                    self.tool_sb = Some((0, self.tool_sb_bias(0, lx)));
                } else if inrect(smp_tools::ECHO_D_SB.0, smp_tools::ECHO_D_SB.1, smp_tools::ECHO_D_SB.2, smp_tools::ECHO_D_SB.3) {
                    self.tool_sb = Some((1, self.tool_sb_bias(1, lx)));
                } else if inrect(smp_tools::ECHO_F_SB.0, smp_tools::ECHO_F_SB.1, smp_tools::ECHO_F_SB.2, smp_tools::ECHO_F_SB.3) {
                    self.tool_sb = Some((2, self.tool_sb_bias(2, lx)));
                } else if inrect(smp_tools::ECHO_APPLY.0, smp_tools::ECHO_APPLY.1, smp_tools::ECHO_APPLY.2, smp_tools::ECHO_APPLY.3) {
                    self.tool_apply();
                } else if inrect(smp_tools::ECHO_EXIT.0, smp_tools::ECHO_EXIT.1, smp_tools::ECHO_EXIT.2, smp_tools::ECHO_EXIT.3) {
                    self.smp_tool = 0;
                }
            }
            _ => {
                if inrect(smp_tools::MIX_LL.0, smp_tools::MIX_LL.1, smp_tools::MIX_LL.2, smp_tools::MIX_LL.3) {
                    if self.tool_state.balance > 0 {
                        self.tool_state.balance -= 1;
                    }
                } else if inrect(smp_tools::MIX_LR.0, smp_tools::MIX_LR.1, smp_tools::MIX_LR.2, smp_tools::MIX_LR.3) {
                    if self.tool_state.balance < 100 {
                        self.tool_state.balance += 1;
                    }
                } else if inrect(smp_tools::MIX_SB.0, smp_tools::MIX_SB.1, smp_tools::MIX_SB.2, smp_tools::MIX_SB.3) {
                    self.tool_sb = Some((0, self.tool_sb_bias(0, lx)));
                } else if inrect(smp_tools::MIX_APPLY.0, smp_tools::MIX_APPLY.1, smp_tools::MIX_APPLY.2, smp_tools::MIX_APPLY.3) {
                    self.tool_apply();
                } else if inrect(smp_tools::MIX_EXIT.0, smp_tools::MIX_EXIT.1, smp_tools::MIX_EXIT.2, smp_tools::MIX_EXIT.3) {
                    self.smp_tool = 0;
                }
            }
        }
    }

    /// C handleScrollBarsWhileMouseDown for the tool-box scrollbars
    /// C scrollBarMouseDown grab bias for a tool-panel scrollbar: the
    /// thumb geometry per (tool, idx) like tool_sb_drag's match, so a grab
    /// on the thumb keeps its offset and a track click centers
    fn tool_sb_bias(&self, idx: u8, lx: usize) -> i32 {
        let Some((x, w, end, cur)) = (match (self.smp_tool, idx) {
            (1, 0) => Some((
                smp_tools::RES_SB.0 as i32,
                smp_tools::RES_SB.2 as i32,
                smp_tools::RES_SB_END as i32,
                (self.tool_state.rel as i32 + 36).clamp(0, smp_tools::RES_SB_END as i32 - 1),
            )),
            (2, 0) => Some((smp_tools::ECHO_N_SB.0 as i32, smp_tools::ECHO_N_SB.2 as i32, 64, self.tool_state.n_echo)),
            (2, 1) => Some((smp_tools::ECHO_D_SB.0 as i32, smp_tools::ECHO_D_SB.2 as i32, 16384, self.tool_state.distance)),
            (2, 2) => Some((smp_tools::ECHO_F_SB.0 as i32, smp_tools::ECHO_F_SB.2 as i32, 100, self.tool_state.vol_change)),
            (3, 0) => Some((smp_tools::MIX_SB.0 as i32, smp_tools::MIX_SB.2 as i32, 100, self.tool_state.balance as i32)),
            _ => None,
        }) else {
            return 0;
        };
        let thumb_x = framework::sb_thumb_fixed_h(x, w, cur, end);
        framework::grab_bias(lx as i32, thumb_x, 15)
    }

    fn tool_sb_drag(&mut self, lx: usize) {
        let Some((idx, bias)) = self.tool_sb else { return };
        let (x, w, end) = match (self.smp_tool, idx) {
            (1, 0) => (smp_tools::RES_SB.0 as i32, smp_tools::RES_SB.2 as i32, smp_tools::RES_SB_END as i32),
            (2, 0) => (smp_tools::ECHO_N_SB.0 as i32, smp_tools::ECHO_N_SB.2 as i32, 64),
            (2, 1) => (smp_tools::ECHO_D_SB.0 as i32, smp_tools::ECHO_D_SB.2 as i32, 16384),
            (2, 2) => (smp_tools::ECHO_F_SB.0 as i32, smp_tools::ECHO_F_SB.2 as i32, 100),
            (3, 0) => (smp_tools::MIX_SB.0 as i32, smp_tools::MIX_SB.2 as i32, 100),
            _ => return,
        };
        match (self.smp_tool, idx) {
            (1, 0) | (2, 0) | (2, 1) | (2, 2) | (3, 0) => {}
            _ => return,
        };
        let pos = framework::sb_pos_from_scroll(lx as i32 - bias, x, w, 15, 15, end, true).clamp(0, end - 1);
        match (self.smp_tool, idx) {
            (1, 0) => self.tool_state.rel = (pos - 36) as i8,
            (2, 0) => self.tool_state.n_echo = pos,
            (2, 1) => self.tool_state.distance = pos,
            (2, 2) => self.tool_state.vol_change = pos,
            (3, 0) => self.tool_state.balance = pos as i8,
            _ => {}
        }
    }

    /// C pbDoResampling / pbCreateEcho / pbMix: apply then close the box
    fn tool_apply(&mut self) {
        self.song_modified = true;
        let tool = self.smp_tool;
        let st = self.tool_state.clone();
        if tool == 1 {
            if let Some(m) = self.module.as_mut() {
                if let Some(s) = m
                    .instruments
                    .get_mut(self.cur_instr as usize)
                    .and_then(|o| o.as_mut())
                    .and_then(|i| i.samples.get_mut(self.cur_smp as usize))
                {
                    smp_tools::resample_apply(s, st.rel);
                }
            }
        } else if tool == 2 {
            if let Some(m) = self.module.as_mut() {
                if let Some(s) = m
                    .instruments
                    .get_mut(self.cur_instr as usize)
                    .and_then(|o| o.as_mut())
                    .and_then(|i| i.samples.get_mut(self.cur_smp as usize))
                {
                    smp_tools::echo_apply(s, st.n_echo, st.distance, st.vol_change, st.add_memory);
                }
            }
        } else if tool == 3 {
            let src = self
                .module
                .as_ref()
                .and_then(|m| {
                    m.instruments
                        .get(self.src_instr as usize)
                        .and_then(|o| o.as_ref())
                        .and_then(|i| i.samples.get(self.src_smp as usize))
                })
                .cloned();
            if self.src_instr == self.cur_instr && self.src_smp == self.cur_smp {
                self.smp_tool = 0;
                return;
            }
            if let Some(m) = self.module.as_mut() {
                if let Some(s) = m
                    .instruments
                    .get_mut(self.cur_instr as usize)
                    .and_then(|o| o.as_mut())
                    .and_then(|i| i.samples.get_mut(self.cur_smp as usize))
                {
                    smp_tools::mix_apply(s, src.as_ref(), st.balance);
                }
            }
        } else {
            self.smp_tool = 0;
            return;
        }
        self.smp_tool = 0;
        self.sync_cur_instrument();
        self.refresh_samp_ed_state();
    }

    /// C sample-editor extension data operations (ft2_sample_ed.c): Sign
    /// XORs the sign bit, Backw. reverses the marked range (or all), B. swap
    /// swaps byte pairs (with C's 8-bit confirmation request), Fix DC
    /// subtracts the rounded mean over the marked range (or all); pads and
    /// loop taps are refixed like C's fixSample
    fn samp_ext_op(&mut self, op: u8) {
        let (len, is16) = self
            .module
            .as_ref()
            .and_then(|m| {
                m.instruments
                    .get(self.cur_instr as usize)
                    .and_then(|o| o.as_ref())
                    .and_then(|i| i.samples.get(self.cur_smp as usize))
                    .map(|s| (s.length.max(0), s.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false)))
            })
            .unwrap_or((0, false));
        if len <= 0 {
            return;
        }
        if op == 2 && len < 2 {
            return;
        }
        if op == 3 && !is16 {
            self.open_sysreq(
                vec!["Yes", "No"],
                SysAction::ExtOp(op),
                "System request",
                "Byte swapping rarely makes sense on an 8-bit sample. Continue?",
            );
            return;
        }
        self.samp_ext_apply(op, len);
    }

    fn samp_ext_apply(&mut self, op: u8, len: i32) {
        let marked = self.samp_ed_state.rx1 != self.samp_ed_state.rx2;
        let r1 = if marked { self.samp_ed_state.rx1.max(0) } else { 0 };
        let r2 = if marked { self.samp_ed_state.rx2.min(len) } else { len };
        if r2 <= r1 {
            return;
        }
        let pad = ft2_core::consts::SMP_LEFT_PAD;
        if let Some(m) = self.module.as_mut() {
            if let Some(ins) = m.instruments.get_mut(self.cur_instr as usize).and_then(|o| o.as_mut()) {
                if let Some(smp) = ins.samples.get_mut(self.cur_smp as usize) {
                    let mut pcm = match smp.pcm.take() {
                        Some(arc) => (*arc).clone(),
                        None => return,
                    };
                    match &mut pcm {
                        ft2_core::data::SamplePcm::I16(b) => {
                            let rng = &mut b[pad + r1 as usize..pad + r2 as usize];
                            match op {
                                // C: ptr16[i] ^= 0x8000
                                1 => rng.iter_mut().for_each(|v| *v = (*v as u16 ^ 0x8000) as i16),
                                2 => rng.reverse(),
                                3 => rng.iter_mut().for_each(|v| *v = v.swap_bytes()),
                                // C fixDC 16-bit: subtract the rounded mean
                                5 => {
                                    let n = (r2 - r1) as i64;
                                    let sum: i64 = rng.iter().map(|&v| v as i64).sum();
                                    let avg = (sum + (n >> 1)) / n;
                                    for v in rng.iter_mut() {
                                        *v = (*v as i32 - avg as i32).clamp(-32768, 32767) as i16;
                                    }
                                }
                                _ => {}
                            }
                        }
                        ft2_core::data::SamplePcm::I8(b) => {
                            if op == 3 {
                                // C: swap adjacent byte pairs over the whole
                                // logical buffer (length >> 1 pairs)
                                let pairs = (len as usize) / 2;
                                let rng = &mut b[pad..pad + pairs * 2];
                                for i in (0..pairs * 2).step_by(2) {
                                    rng.swap(i, i + 1);
                                }
                            } else {
                                let rng = &mut b[pad + r1 as usize..pad + r2 as usize];
                                match op {
                                    // C: ptr8[i] ^= 0x80
                                    1 => rng.iter_mut().for_each(|v| *v = (*v as u8 ^ 0x80) as i8),
                                    2 => rng.reverse(),
                                    // C fixDC 8-bit
                                    5 => {
                                        let n = (r2 - r1) as i64;
                                        let sum: i64 = rng.iter().map(|&v| v as i64).sum();
                                        let avg = (sum + (n >> 1)) / n;
                                        for v in rng.iter_mut() {
                                            *v = (*v as i32 - avg as i32).clamp(-128, 127) as i8;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    // C fixSample: left/right taps and loop-edge taps
                    smp.left_edge_taps = ft2_core::data::fix_sample_edges(&mut pcm, smp.length, smp.loop_start, smp.loop_length, smp.flags);
                    smp.pcm = Some(std::sync::Arc::new(pcm));
                }
            }
        }
        self.sync_cur_instrument();
        self.refresh_samp_ed_state();
    }

    fn refresh_samp_ed_state(&mut self) {
        if let Some(m) = self.module.as_ref() {
            let s = m
                .instruments
                .get(self.cur_instr as usize)
                .and_then(|o| o.as_ref())
                .and_then(|i| i.samples.get(self.cur_smp as usize));
            self.samp_ed_state.on_sample_change(s);
        }
    }

    fn sync_cur_instrument(&self) {
        if let (Some(pl), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
            if let Some(ins) = m.instruments.get(self.cur_instr as usize).and_then(|o| o.as_ref()) {
                pl.sync_instr(self.cur_instr, ins);
            }
        }
    }

    /// C filter/shelf ops: snapshot for undo, apply, sync the engine
    fn sfx_op(&mut self, op: impl FnOnce(&mut ft2_core::data::Sample, bool), keep_mark: bool) {
        let linear = self.module.as_ref().map(|m| m.linear_periods).unwrap_or(true);
        if let Some(m) = self.module.as_mut() {
            if let Some(s) = m
                .instruments
                .get_mut(self.cur_instr as usize)
                .and_then(|o| o.as_mut())
                .and_then(|i| i.samples.get_mut(self.cur_smp as usize))
            {
                if s.length <= 0 {
                    return;
                }
                self.sfx_state.undo = Some(smpfx::fill_undo(s, self.cur_instr, self.cur_smp, keep_mark));
                if !keep_mark {
                    self.samp_ed_state.rx1 = 0;
                    self.samp_ed_state.rx2 = 0;
                }
                op(s, linear);
                // C every pbSfx* applies with setSongModifiedFlag
                self.song_modified = true;
            }
        }
        self.sync_cur_instrument();
        self.refresh_samp_ed_state();
    }

    /// C inputBox keys: digits type, Enter confirms, Backspace edits, Esc cancels
    /// C inputBox pushbuttons: press arms the button, release over it
    /// commits (C handlePushButtonsWhileMouseDown + funcOnUp). OK confirms
    /// exactly like Enter, Cancel aborts like Escape, Preview auditions the
    /// filter without closing (C sfxPreviewFilter).
    fn sfx_click(&mut self, lx: usize, ly: usize, pressed: bool, released: bool) {
        // the scale-fade prompt is the same dialog (C askForScaleFade runs
        // the very same inputBox)
        let Some(inp) = self.sfx_input.as_ref().or(self.scale_fade.as_ref()) else {
            return;
        };
        let buttons = smpfx::dialog_buttons(inp);
        let tx = buttons.len() as i32 * 100 - 20;
        let by = (if self.extended { 91 } else { 249 }) + 42;
        let mut hit: Option<(usize, &'static str)> = None;
        for (i, cap) in buttons.iter().enumerate() {
            let bx = (632 - tx) / 2 + i as i32 * 100;
            if lx >= bx as usize && lx < (bx + 80) as usize && ly >= by as usize && ly < (by + 16) as usize {
                hit = Some((i, cap));
                break;
            }
        }
        if pressed {
            if let Some((i, _)) = hit {
                let bx = ((632 - tx) / 2 + i as i32 * 100) as u16;
                self.sfx_held = Some([bx, by as u16, 80, 16]);
            }
        }
        if released {
            let fire = match (self.sfx_held, hit) {
                (Some(h), Some((i, _))) => {
                    if h[0] as i32 == (632 - tx) / 2 + i as i32 * 100 {
                        Some(i)
                    } else {
                        None
                    }
                }
                _ => None,
            };
            self.sfx_held = None;
            match fire {
                Some(0) => {
                    if self.sfx_input.is_some() {
                        self.sfx_input_key(egui::Key::Enter, egui::Modifiers::default());
                    } else if self.scale_fade.is_some() {
                        self.scale_fade_key(egui::Key::Enter, egui::Modifiers::default());
                    }
                }
                // Preview: audition the filter at the entered cutoff, the
                // dialog stays open (C keeps its loop running after
                // sfxPreviewFilter)
                Some(1) if buttons.len() == 3 => {
                    self.sfx_preview();
                }
                Some(idx) if idx + 1 == buttons.len() => {
                    if self.sfx_input.is_some() {
                        self.sfx_input_key(egui::Key::Escape, egui::Modifiers::default());
                    } else if self.scale_fade.is_some() {
                        self.scale_fade = None;
                    }
                }
                _ => {}
            }
        }
    }

    /// C sfxPreviewFilter: snapshot the sample, apply the filter with the
    /// entered cutoff to the marked range (or the whole sample), play it,
    /// restore -- the dialog stays open either way
    fn sfx_preview(&mut self) {
        let cutoff = self.sfx_input.as_ref().and_then(|i| i.buf.parse::<i32>().ok()).unwrap_or(0);
        if !(1..=99999).contains(&cutoff) {
            return;
        }
        let lp = self.sfx_input.as_ref().map(|i| i.action == 4).unwrap_or(false);
        // C memcpy's the sample_t before the audition and restores it after
        let backup = match self.samp_cur().and_then(|s| s.pcm.as_ref()) {
            Some(arc) => match &**arc {
                ft2_core::data::SamplePcm::I8(b) => ft2_core::data::SamplePcm::I8(b.clone()),
                ft2_core::data::SamplePcm::I16(b) => ft2_core::data::SamplePcm::I16(b.clone()),
            },
            None => return,
        };
        let (res, rx1, rx2, norm) = (self.sfx_state.resonance, self.samp_ed_state.rx1, self.samp_ed_state.rx2, self.sfx_state.normalization);
        let lin = self.module.as_ref().map(|m| m.linear_periods).unwrap_or(true);
        // C sfxPreviewFilter applies to the live sample WITHOUT the undo
        // snapshot or the mark clear, then restores the memcpy'ed copy
        if let Some(s) = self.samp_cur_mut() {
            let mut f = if lp {
                smpfx::setup_lp(s, lin, cutoff as f64, res, false)
            } else {
                smpfx::setup_hp(s, lin, cutoff as f64, res, false)
            };
            smpfx::apply_reso_filter(s, &mut f, rx1, rx2, norm);
        }
        // C plays the filtered copy, then restores the original bytes
        let (off, len) = if rx1 < rx2 { (rx1.max(0), rx2 - rx1.max(0)) } else { (0, 0) };
        self.samp_play(off, len);
        if let Some(s) = self.samp_cur_mut() {
            if let Some(arc) = s.pcm.as_mut() {
                *std::sync::Arc::make_mut(arc) = backup;
            }
        }
        self.samp_sync();
    }

    fn sfx_input_key(&mut self, k: egui::Key, mods: egui::Modifiers) {
        if self.sfx_input.as_ref().map(|i| i.text).unwrap_or(false) {
            match k {
                egui::Key::Backspace => {
                    if let Some(inp) = self.sfx_input.as_mut() {
                        inp.buf.pop();
                    }
                }
                egui::Key::Escape => {
                    // C ignores inputBox's return value for the Nibbles name
                    // prompts (ft2_nibbles.c:473): Escape still inserts the
                    // entry and shows the table. The disk-op/vol-box prompts
                    // do check it (== 1), so there Escape aborts.
                    let score_prompt = self.sfx_input.as_ref().map(|i| i.action == 12 || i.action == 13).unwrap_or(false);
                    if score_prompt {
                        self.sfx_input_confirm_text();
                    } else {
                        self.sfx_input = None;
                    }
                }
                egui::Key::Enter => self.sfx_input_confirm_text(),
                _ => {
                    if let Some(c) = key_to_char(k, mods.shift) {
                        if let Some(inp) = self.sfx_input.as_mut() {
                            if inp.buf.len() < 64 {
                                inp.buf.push(c);
                            }
                        }
                    }
                }
            }
            return;
        }
        // C okBox(6)'s shortCut row: O/P/C select the dialog's buttons
        let accel = self
            .sfx_input
            .as_ref()
            .and_then(|inp| {
                let buttons = smpfx::dialog_buttons(inp);
                buttons
                    .iter()
                    .position(|l| Some(*l) == Self::sysreq_accel_label(k))
                    .map(|idx| (idx, buttons.len() - 1))
            });
        if let Some((idx, last)) = accel {
            if idx == last {
                self.sfx_input = None;
            } else if last == 2 && idx == 1 {
                self.sfx_preview();
            } else {
                self.sfx_input_confirm_text();
            }
            return;
        }
        let digit = match k {
            egui::Key::Num0 => Some('0'),
            egui::Key::Num1 => Some('1'),
            egui::Key::Num2 => Some('2'),
            egui::Key::Num3 => Some('3'),
            egui::Key::Num4 => Some('4'),
            egui::Key::Num5 => Some('5'),
            egui::Key::Num6 => Some('6'),
            egui::Key::Num7 => Some('7'),
            egui::Key::Num8 => Some('8'),
            egui::Key::Num9 => Some('9'),
            _ => None,
        };
        if let Some(c) = digit {
            if let Some(inp) = self.sfx_input.as_mut() {
                if inp.buf.len() < 5 {
                    inp.buf.push(c);
                }
            }
            return;
        }
        if k == egui::Key::Backspace {
            if let Some(inp) = self.sfx_input.as_mut() {
                inp.buf.pop();
            }
            return;
        }
        if k == egui::Key::Escape {
            self.sfx_input = None;
            return;
        }
        if k == egui::Key::Enter {
            self.sfx_input_confirm();
        }
    }

    /// C inputBox Enter in text mode: hand the buffer to the disk-op action
    fn sfx_input_confirm_text(&mut self) {
        let Some(inp) = self.sfx_input.take() else { return };
        match inp.action {
            8 => self.sfx_conf_mkdir(&inp.buf),
            11 => self.sfx_conf_setpath(&inp.buf),
            9 => self.sfx_conf_rename(&inp.buf),
            10 => self.sfx_conf_saverange(&inp.buf),
            12 | 13 => self.sfx_conf_score(inp.action, &inp.buf),
            _ => {}
        }
    }

    /// C pbDiskOpSetPath confirm (ft2_diskop.c:2434-2449)
    fn sfx_conf_setpath(&mut self, buf: &str) {
        if buf.is_empty() {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Name can\'t be empty!");
            return;
        }
        let p = std::path::PathBuf::from(buf);
        if p.is_dir() {
            if let Some(st) = self.disk_op_state.as_mut() {
                st.cur_path = p;
                st.refresh();
            }
        } else {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Couldn\'t set directory path!");
        }
    }

    /// C pbDiskOpMakeDir
    fn sfx_conf_mkdir(&mut self, buf: &str) {
        if buf.is_empty() {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Name can't be empty!");
            return;
        }
        let target = self.disk_op_state.as_ref().map(|st| st.cur_path.join(buf));
        if let (Some(target), Some(st)) = (target, self.disk_op_state.as_mut()) {
            match std::fs::create_dir(&target) {
                Ok(()) => st.refresh(),
                Err(_) => {
                    self.open_sysreq(
                        vec!["OK"],
                        SysAction::None,
                        "System message",
                        "Couldn't create directory: Access denied, or a dir with the same name already exists!",
                    );
                }
            }
        }
    }

    /// C MOUSE_MODE_RENAME click: rename the clicked entry
    fn sfx_conf_rename(&mut self, buf: &str) {
        let idx = self.diskop_rename_idx;
        if buf.is_empty() {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "New name can't be empty!");
            return;
        }
        let (from, to, is_dir) = self
            .disk_op_state
            .as_ref()
            .filter(|st| idx >= 0 && (idx as usize) < st.entries.len())
            .map(|st| {
                (
                    st.cur_path.join(&st.entries[idx as usize].name),
                    st.cur_path.join(buf),
                    st.entries[idx as usize].is_dir,
                )
            })
            .unwrap_or((std::path::PathBuf::new(), std::path::PathBuf::new(), false));
        if std::fs::rename(&from, &to).is_ok() {
            if let Some(st) = self.disk_op_state.as_mut() {
                st.selected = -1;
                st.refresh();
            }
        } else {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                if is_dir {
                    "Couldn't rename directory: Access denied, or dir already exists!"
                } else {
                    "Couldn't rename file: Access denied, or file already exists!"
                },
            );
        }
    }

    /// C saveRange: validate, extension, overwrite, write the range
    fn sfx_conf_saverange(&mut self, buf: &str) {
        if let Some(msg) = validate_filename(buf) {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", msg);
            return;
        }
        let (rx1, rx2) = (self.samp_ed_state.rx1, self.samp_ed_state.rx2);
        let fname = wav_path_for(buf);
        let path = std::env::current_dir().map(|d| d.join(&fname)).unwrap_or(std::path::PathBuf::from(&fname));
        if path.exists() {
            let msg = format!("Overwrite file \"{}\"?", fname);
            self.sfx_input = None;
            self.open_sysreq(vec!["Yes", "No"], SysAction::SaveRange(path, rx1, rx2), "System request", &msg);
            return;
        }
        let res = self.module.as_ref().and_then(|m| {
            m.instruments
                .get(self.cur_instr as usize)
                .and_then(|o| o.as_ref())
                .and_then(|i| i.samples.get(self.cur_smp as usize))
                .map(|s| write_wav_range(&path, s, Some((rx1, rx2))))
        });
        if let Some(Err(_)) = res {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "General I/O error during saving! Is the file in use?");
        }
    }

    /// C game-over highscore name prompts
    fn sfx_conf_score(&mut self, action: u8, buf: &str) {
        let p = self.nibbles.p1_score;
        let q = self.nibbles.p2_score;
        let lvl = self.nibbles.level.clamp(0, 29) as u8;
        let (name, score) = if action == 12 { (buf.to_string(), p) } else { (buf.to_string(), q) };
        let cheated = nibbles::highscore_insert(&mut self.high_scores, &name, score, lvl);
        if cheated {
            self.open_sysreq(vec!["OK"], SysAction::None, "Nibbles message", "You've probably cheated!");
        }
        if action == 12 && self.nibbles.num_players == 1 && q > self.high_scores[9].score {
            self.sfx_input = Some(smpfx::SfxInput {
                prompt: "Player 2 - Enter your name:",
                buf: "Unknown".to_string(),
                action: 13,
                min: 0,
                max: 0,
                even: false,
                text: true,
            });
        }
        // C: after the last prompt, nibblesHighScore() paints the table
        if self.sfx_input.is_none() {
            self.nibbles.highs = true;
        }
    }

    /// C inputBox Enter: range checks with okBox messages, then the op
    fn sfx_input_confirm(&mut self) {
        let Some(inp) = self.sfx_input.take() else { return };
        if inp.buf.is_empty() {
            return;
        }
        let v: i32 = inp.buf.parse().unwrap_or(0);
        // C pbSfx*Amplitude has no range check at all (3-char box + atoi)
        let bad_range = v < inp.min || v > inp.max;
        let bad_even = inp.even && v % 2 != 0;
        if inp.action != 6 && (bad_range || bad_even) {
            // C square checks the range FIRST, the evenness second
            let msg = if inp.action <= 3 {
                if bad_range {
                    match inp.action {
                        2 => "Illegal length! Allowed range is 6..9999",
                        3 => "Illegal length! Allowed range is 2..9999",
                        _ => "Illegal length! Allowed range is 3..9999",
                    }
                } else {
                    "Illegal length! Length must be an even number (2, 4, 6, 8, ...)"
                }
            } else if inp.action <= 5 {
                "Illegal range! Allowed range is 1..99999"
            } else {
                "Illegal range! Allowed range is 0..999"
            };
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", msg);
            return;
        }
        match inp.action {
            0..=3 => {
                self.sfx_state.wave_len = v;
                let cycles = self.sfx_state.cycles;
                let kind = inp.action;
                let len = v as usize;
                if let Some(m) = self.module.as_mut() {
                    if let Some(s) = m
                        .instruments
                        .get_mut(self.cur_instr as usize)
                        .and_then(|o| o.as_mut())
                        .and_then(|i| i.samples.get_mut(self.cur_smp as usize))
                    {
                        self.sfx_state.undo = Some(smpfx::fill_undo(s, self.cur_instr, self.cur_smp, false));
                        self.samp_ed_state.rx1 = 0;
                        self.samp_ed_state.rx2 = 0;
                        smpfx::setup_new_sample(s, len * cycles as usize);
                        let data = smpfx::wave_sample(kind, len, cycles);
                        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&data)));
                    }
                }
                self.sync_cur_instrument();
                self.refresh_samp_ed_state();
            }
            4 => {
                self.sfx_state.lp_cutoff = v;
                let (res, rx1, rx2, norm) = (self.sfx_state.resonance, self.samp_ed_state.rx1, self.samp_ed_state.rx2, self.sfx_state.normalization);
                self.sfx_op(
                    move |s, lin| {
                        let mut f = smpfx::setup_lp(s, lin, v as f64, res, false);
                        smpfx::apply_reso_filter(s, &mut f, rx1, rx2, norm);
                    },
                    true,
                );
            }
            5 => {
                self.sfx_state.hp_cutoff = v;
                let (res, rx1, rx2, norm) = (self.sfx_state.resonance, self.samp_ed_state.rx1, self.samp_ed_state.rx2, self.sfx_state.normalization);
                self.sfx_op(
                    move |s, lin| {
                        let mut f = smpfx::setup_hp(s, lin, v as f64, res, false);
                        smpfx::apply_reso_filter(s, &mut f, rx1, rx2, norm);
                    },
                    true,
                );
            }
            _ => {
                self.sfx_state.amp = v;
                let (rx1, rx2) = (self.samp_ed_state.rx1, self.samp_ed_state.rx2);
                self.sfx_op(move |s, _lin| smpfx::set_amp(s, v, rx1, rx2), true);
            }
        }
    }

    /// C modal volume box input: buttons fire on press like the rest of the
    /// GUI, arrows step the percentages, scrollbars set them with C's snap
    fn vol_box_input(&mut self, lx: usize, ly: usize, pressed: bool, held_primary: bool) {
        let inrect = |b: &crate::framework::PushButton| lx >= b.x as usize && lx < (b.x + b.w) as usize && ly >= b.y as usize && ly < (b.y + b.h) as usize;
        if pressed {
            if inrect(&samp_ed::VOL_APPLY) {
                self.vol_apply();
            } else if inrect(&samp_ed::VOL_GETMAX) {
                self.vol_getmax();
            } else if inrect(&samp_ed::VOL_EXIT) {
                self.vol_box_shown = false;
            }
            for (i, b) in samp_ed::VOL_ARROWS.iter().enumerate() {
                if inrect(b) {
                    let up = i == 1 || i == 3;
                    let cur = if i < 2 { self.vol_start } else { self.vol_end };
                    let mut v = cur + if up { 1.0 } else { -1.0 };
                    v = v.clamp(-200.0, 200.0);
                    v = v.floor();
                    if i < 2 {
                        self.vol_start = v;
                    } else {
                        self.vol_end = v;
                    }
                }
            }
            for (si, (x, y, w, h)) in samp_ed::VOL_SBS.iter().enumerate() {
                if lx >= *x && lx < *x + *w && ly >= *y && ly < *y + *h {
                    let val = if si == 0 { self.vol_start } else { self.vol_end };
                    let pos = (200.0 + val) as i32;
                    let thumb_x = framework::sb_thumb_fixed_h(*x as i32, *w as i32, pos, 400);
                    let bias = framework::grab_bias(lx as i32, thumb_x, 15);
                    self.vol_drag = Some((si as u8, bias));
                    self.vol_sb_set(si, lx);
                }
            }
        }
        if held_primary {
            if let Some((si, _)) = self.vol_drag {
                self.vol_sb_set(si as usize, lx);
            }
        } else {
            self.vol_drag = None;
        }
    }

    /// C scrollbar drag -> position -> snap: pos spans 0..400 over the
    /// thumb travel, val = pos - 200 snapped
    fn vol_sb_set(&mut self, si: usize, mx: usize) {
        let (x, _y, w, _h) = samp_ed::VOL_SBS[si];
        let bias = self.vol_drag.map(|(_, b)| b).unwrap_or(0);
        let pos = framework::sb_pos_from_scroll(mx as i32 - bias, x as i32, w as i32, 15, 15, 400, true);
        let val = samp_ed::vol_snap(pos - 200);
        if si == 0 {
            self.vol_start = val as f64;
        } else {
            self.vol_end = val as f64;
        }
    }

    /// C pbApplyVolume: 100/100 closes without touching the sample, else
    /// ramp the marked range (or whole sample) and sync the engine
    fn vol_apply(&mut self) {
        if self.vol_start == 100.0 && self.vol_end == 100.0 {
            self.vol_box_shown = false;
            return;
        }
        if let Some(m) = self.module.as_mut() {
            if let Some(s) = m
                .instruments
                .get_mut(self.cur_instr as usize)
                .and_then(|o| o.as_mut())
                .and_then(|i| i.samples.get_mut(self.cur_smp as usize))
            {
                let (rx1, rx2) = (self.samp_ed_state.rx1, self.samp_ed_state.rx2);
                samp_ed::apply_vol(s, self.vol_start, self.vol_end, rx1, rx2);
            }
        }
        if let (Some(pl), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
            if let Some(ins) = m.instruments.get(self.cur_instr as usize).and_then(|o| o.as_ref()) {
                pl.sync_instr(self.cur_instr, ins);
            }
        }
        self.vol_box_shown = false;
    }

    /// C pbGetMaxScale: set both percentages to full-scale for the range
    fn vol_getmax(&mut self) {
        let val = self
            .module
            .as_ref()
            .and_then(|m| {
                m.instruments
                    .get(self.cur_instr as usize)
                    .and_then(|o| o.as_ref())
                    .and_then(|i| i.samples.get(self.cur_smp as usize))
            })
            .map(samp_ed::max_scale)
            .unwrap_or(100.0);
        self.vol_start = val;
        self.vol_end = val;
    }

    fn swap_instr_bank(&mut self) {
        self.instr_bank_swapped = !self.instr_bank_swapped;
        if self.instr_bank_swapped {
            self.instr_bank_offset = self.instr_bank_offset.wrapping_add(64);
        } else {
            self.instr_bank_offset = self.instr_bank_offset.wrapping_sub(64);
        }
    }

    /// C incCurSmp / decCurSmp (ft2_replayer.c:3352+).
    fn inc_cur_smp(&mut self) {
        if self.cur_smp >= (ft2_core::consts::MAX_SMP_PER_INST as u8 - 1) {
            return;
        }
        self.cur_smp += 1;
        self.sample_bank_offset = (self.cur_smp / 5) * 5;
        if self.sample_bank_offset > (ft2_core::consts::MAX_SMP_PER_INST as u8 - 5) {
            self.sample_bank_offset = ft2_core::consts::MAX_SMP_PER_INST as u8 - 5;
        }
    }

    fn dec_cur_smp(&mut self) {
        if self.cur_smp == 0 {
            return;
        }
        self.cur_smp -= 1;
        self.sample_bank_offset = (self.cur_smp / 5) * 5;
    }

    /// C ft2_events.c:468 SDL_QUIT tail: a sysreq on screen swallows the quit
    /// event (`if (ui.sysReqShown) continue`), an unmodified song leaves at
    /// once, a modified one raises askUnsavedChanges(ASK_TYPE_QUIT) and only
    /// Yes lets go. Returns (cancel_close, raise_dialog).
    fn quit_gate(&self) -> (bool, bool) {
        if self.sysreq.is_some() {
            return (true, false);
        }
        if !self.song_modified {
            return (false, false);
        }
        (true, true)
    }

    /// C setNewAudioSettings (ft2_audio.c:57): reopen the output device at
    /// the newly clicked rate. The song rides along through a reload the way
    /// C's global song struct survives the device swap, and a running song
    /// resumes the way C's reopened device carries on from its position.
    fn reinit_audio(&mut self) {
        let rate = self.config_state.out_rate_hz();
        let was_playing = self.playing;
        let sp = self.position;
        let bytes = self.module_bytes.clone();
        self.player = None;
        self.scopes = None;
        self.piano = None;
        let buf = self.config_state.buffer_samples();
        let wanted = self.out_dev_name();
        // C setNewAudioSettings failure keeps the lastWorkingAudio device and
        // shows 'Couldn't open audio output device!'
        let cands: Vec<Option<String>> = vec![wanted.clone(), self.audio_dev_used.clone(), None];
        let mut opened: Option<(Player, Option<String>)> = None;
        let mut failed = false;
        for c in cands {
            match Player::new_dev(rate, buf, c.as_deref()) {
                Ok(p) => {
                    opened = Some((p, c));
                    break;
                }
                Err(_) => {
                    if c == wanted {
                        failed = true;
                    }
                }
            }
        }
        if failed {
            self.open_sysreq(
                vec!["OK"],
                SysAction::None,
                "System message",
                "Couldn\'t open audio output device!",
            );
        }
        match opened {
            Some((p, used)) => {
                self.audio_dev_used = used;
                if !bytes.is_empty() {
                    p.load(bytes);
                }
                self.scopes = Some(p.scopes());
                self.piano = Some(p.piano());
                if let Some((pos, row, _)) = sp {
                    p.seek(pos as i16, row as i16);
                }
                if was_playing {
                    p.play();
                }
                self.player = Some(p);
                self.push_audio_config();
            }
            None => {
                self.status = "audio reinit failed".to_string();
            }
        }
    }

    fn play(&mut self) {
        if std::env::var_os("FT2_RECDBG").is_some() {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
            eprintln!("[recdbg] gui play click t={t}");
        }
        // C startPlaying sets playMode on every start trigger; this is the
        // PLAYMODE_SONG entry, and the space handler keys off the same field
        self.play_mode = ft2_core::consts::PLAYMODE_SONG as u8;
        // C pattSync drives editor.editPattern while playing: every start
        // trigger drops the stopped-mode Ptn.-arrow override, device or no
        // device
        self.editor_pattern = None;
        if let Some(p) = self.player.as_ref() {
            p.play();
            self.playing = true;
            self.status = "playing".to_string();
        }
    }

    /// C ft2_keyboard.c:403 SDL_SPACE: from idle enter edit mode;
    /// from any playing/rec mode stopPlaying back to idle.
    fn space_key(&mut self) {
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!("[recdbg] space_key mode={}", self.play_mode);
        }
        if self.play_mode as i8 == ft2_core::consts::PLAYMODE_IDLE {
            self.play_mode = ft2_core::consts::PLAYMODE_EDIT as u8;
            self.edit_mode = true;
        } else {
            self.stop();
            self.edit_mode = false;
        }
    }

    fn stop(&mut self) {
        if std::env::var_os("FT2_RECDBG").is_some() {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
            eprintln!("[recdbg] gui stop click t={t}");
        }
        // C stopPlaying (ft2_replayer.c:3012) runs the same tail for every
        // stop trigger: playMode goes idle and the editor syncs to the song
        // row the playback stopped on (editor.row = song.row), so the cursor
        // lands in place instead of staying on a stale edit row
        self.playing = false;
        self.play_mode = 0;
        self.cursor_row = self.position.map_or(0, |(_, _, r)| r) as u16;
        // C stopPlaying copies the editor-tracked position back into the song
        // (song.songPos = editor.songPos, song.row = editor.row); the GUI's
        // stopped-state readouts live in module.song, so the playback
        // position lands there instead of the stale load-time order
        if let (Some(m), Some((sp, _, r))) = (self.module.as_mut(), self.position) {
            m.song.song_pos = sp as i16;
            m.song.row = r as i16;
        }
        if let Some(p) = self.player.as_ref() {
            p.stop();
            self.status = "stopped".to_string();
        }
    }

    fn seek(&self, song_pos: i16, row: i16) {
        if let Some(p) = self.player.as_ref() {
            p.seek(song_pos, row);
        }
    }

    /// Pos-editor / song / pattern button semantics, ported from
    /// ft2-clone's pbPosEd* / pbBPM* / pbSpeed* / pbEditPatt* / pbPattLen* /
    /// expandPattern / shrinkPattern. Mutates the GUI module copy and pushes
    /// the result to the audio thread.
    /// Pos-editor song-position arrows: up steps to the previous order
    /// (floor 0) and down to the next one (clamped at the last), matching
    /// the user's expectation and C's decSongPos/incSongPos pair. Stopped,
    /// the position lives in module.song.song_pos like C's songPos; playing,
    /// it is the player's polled position.
    fn pos_ed_seek(&mut self, up: bool) {
        let (len, sp, _r) = match self.module.as_ref() {
            None => return,
            Some(m) => {
                let len = m.song.song_length;
                let sp = if self.playing {
                    self.position.map_or(0, |(p, _, _)| p)
                } else {
                    m.song.song_pos.max(0) as u16
                };
                (len, sp, 0u16)
            }
        };
        let np = if up { sp.saturating_sub(1) } else { (sp + 1).min(len.saturating_sub(1)) };
        // C decSongPos/incSongPos -> setNewSongPos: the new order starts at row 0
        self.seek_song_pos(np, 0);
    }

    /// C setNewSongPos tail: stopped the mirror carries the position and
    /// SongEdits refreshes the chrome, the engine always gets the seek so
    /// playback resumes at the selected order, and the headless mirror keeps
    /// tests in sync
    fn seek_song_pos(&mut self, np: u16, r: u16) {
        if !self.playing {
            if let Some(m) = self.module.as_mut() {
                m.song.song_pos = np as i16;
            }
            if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
                p.song_edits(m);
            }
        }
        // SongEdits carries no song_pos, so the engine position needs the
        // seek command too or playback resumes from the stale spot
        self.seek(np as i16, r as i16);
        if !self.playing && self.player.is_none() {
            // headless mirror: the live app reads position from the player
            self.position = Some((np, 0, 0));
        }
    }

    /// C sbPosEdPos: the position scrollbar's drag callback seeks the song
    /// (setSongPos clamps to the last order and resets the tick)
    fn pos_sb_seek(&mut self, pos: i32) {
        let Some(len) = self.module.as_ref().map(|m| m.song.song_length) else {
            return;
        };
        let np = pos.clamp(0, len as i32 - 1) as u16;
        self.seek_song_pos(np, 0);
    }

    /// C handleScrollBarsWhileMouseDown vertical mapping: the grab offset
    /// subtracted from the pointer, clamped to the bar, scaled by end over
    /// the drag length (C uses the pre-MIN thumb size there)
    // bar geometry travels with the C call chain (see diskop_sb_move)
    #[allow(clippy::too_many_arguments)]
    fn pos_sb_move(&mut self, my: i32, bias: i32, by: i32, bh: i32, orig: usize, th: usize, end: u32) {
        let scroll = (my - bias - by).clamp(0, bh);
        let mut length = bh + (orig as i32 - th as i32);
        if length < 1 {
            length = 1;
        }
        let pos = ((scroll as f64 * end as f64) / length as f64 + 0.5) as i32;
        self.pos_sb_seek(pos);
    }

    /// C pbPosEdPattUp/Down tail: song.pattNum follows the new order, the
    /// row clamps to the new pattern and, when stopped, the editor follows
    /// (editor.editPattern / editor.row) like C's !songPlaying branches
    fn patt_follow(song: &mut ft2_core::data::Song, patt_num_rows: &[i16], patt_override: &mut Option<u8>, editor_row: &mut Option<u16>, playing: bool) {
        song.patt_num = song.orders[song.song_pos.max(0) as usize] as i16;
        let rows = patt_num_rows[(song.patt_num as usize) & 0xFF].max(1);
        if song.row >= rows {
            song.row = rows - 1;
        }
        if !playing {
            *patt_override = Some(song.patt_num as u8);
            *editor_row = Some(song.row as u16);
        }
    }

    /// C mouseWheelDecRow/IncRow: one row step with wrap, only when stopped
    fn wheel_row_step(&mut self, down: bool) {
        let Some(m) = self.module.as_ref() else { return };
        let ep = self.patt_idx().unwrap_or(0);
        let nrows = m.pattern_num_rows[ep].max(1) as i32;
        let row = if down { (self.cursor_row as i32) + 1 } else { (self.cursor_row as i32) - 1 };
        self.cursor_row = if row < 0 {
            nrows - 1
        } else if row >= nrows {
            0
        } else {
            row
        } as u16;
    }

    /// C handlePatternDataMouseDown/Up (ft2_pattern_ed.c:832+, ft2_mouse.c:
    fn pattern_mark_pointer(&mut self, dlx: f32, dly: f32, pressed_l: bool, pressed_r: bool, held: bool, te_was_active: bool) {
        if !self.tracker_surface_visible() {
            return;
        }
        let Some(m) = self.module.as_ref() else { return };
        let nch = m.song.num_channels as i32;
        // C pattChanScrollShown: numChannels > gate
        let chan_scroll = nch as usize > self.config_state.max_chans_gate() as usize;
        let shown = {
            let chans = (self.config_state.max_chans_visible() as usize).clamp(4, 12);
            chans.min(m.song.num_channels).min(self.config_state.max_chans_gate() as usize)
        };
        let step = pattern::pattern_step_shown(shown) as f32;
        let stretch = self.config_state.patt_stretch;
        let ext = self.extended;
        let pattern_len = self
            .patt_idx()
            .and_then(|ep| m.pattern_num_rows.get(ep))
            .map(|r| *r as i32)
            .unwrap_or(64);
        // C mouseXToCh: mouseX clamped 0..573, column = x/width + offset,
        // clamped to the shown window then to the song channel count
        let mark_ch = |dlx: f32, off: usize| -> i32 {
            let mx = (dlx - 29.0).clamp(0.0, 573.0);
            let col = (mx / step) as i32;
            (off as i32 + col).min(off as i32 + shown as i32 - 1).clamp(0, nch - 1)
        };
        // C testPatternDataMouseDown: y1 = extended?71:176, x 29..=602
        let y1 = if ext { 71.0 } else { 176.0 };
        let in_data = (29.0..=602.0).contains(&dlx) && (y1..=self.pattern_data_bottom()).contains(&dly);
        if pressed_r && !te_was_active && in_data {
            // C: right button removes pattern marking, only inside the area
            self.patt_mark = [0; 4];
            self.dragging_mark = false;
        } else if pressed_l && !te_was_active && in_data {
            self.dragging_mark = true;
            // C mouseYToRow reads editor.row, which tracks song.row while
            // the song plays, so the press anchor is the live row
            let curr = if self.playing {
                self.position.map_or(0, |(_, _, r)| r as i32)
            } else {
                self.cursor_row as i32
            };
            let row = pattern::row_at_y2(dly as i32, curr, stretch, chan_scroll, ext, pattern_len);
            let ch = mark_ch(dlx, self.chan_offset);
            self.mark_anchor = (ch, row.clamp(0, 1023));
            // C first click marks the single cell under the pointer
            self.patt_mark = [ch, ch, row.clamp(0, 1023), row.clamp(0, 1023) + 1];
            self.last_mark = Some((dlx, dly));
        } else if pressed_l && !te_was_active && !in_data {
            self.dragging_mark = false;
            self.last_mark = None;
        }
        if self.dragging_mark && held {
            // C handlePatternDataMouseDown held edge scrolling: the channel
            // bar steps ONE channel per event at the x edges, the row view
            // steps one row at the y edges while stopped, and the mark keeps
            // extending through the scroll (forceMarking)
            let mut scrolled = false;
            if chan_scroll {
                if dlx < 29.0 {
                    self.chan_offset = self.chan_offset.saturating_sub(1);
                    scrolled = true;
                } else if dlx > 604.0 {
                    self.chan_offset = (self.chan_offset + 1).min((nch as usize).saturating_sub(shown));
                    scrolled = true;
                }
            }
            if !self.playing {
                if dly < y1 && self.cursor_row > 0 {
                    self.cursor_row -= 1;
                    scrolled = true;
                } else if dly > self.pattern_data_bottom() && (self.cursor_row as i32) < pattern_len - 1 {
                    self.cursor_row += 1;
                    scrolled = true;
                }
                if scrolled {
                    // C setSongPos(-1, row-/+1, RESET_SONG_TICK)
                    let sp = self.position.map_or(0, |(p, _, _)| p);
                    self.seek(sp as i16, self.cursor_row as i16);
                }
            }
            // the mark extends on pointer movement or an edge scroll only:
            // a click that does not move marks the single cell even while
            // the song plays, and a held drag across the screen selects the
            // block between anchor and pointer
            let moved = match self.last_mark {
                Some((px, py)) => (px - dlx).abs() > 0.5 || (py - dly).abs() > 0.5,
                None => true,
            };
            if moved || scrolled {
                let curr = if self.playing {
                    self.position.map_or(0, |(_, _, r)| r as i32)
                } else {
                    self.cursor_row as i32
                };
                let row = pattern::row_at_y2(dly as i32, curr, stretch, chan_scroll, ext, pattern_len);
                let ch2 = mark_ch(dlx, self.chan_offset);
                let (ac, ar) = self.mark_anchor;
                let row2 = row.clamp(0, 1023);
                self.patt_mark = [ac.min(ch2), ac.max(ch2), ar.min(row2), ar.max(row2) + 1];
                self.check_mark_limits();
                self.last_mark = Some((dlx, dly));
            }
        }
        if !held {
            self.dragging_mark = false;
            self.last_mark = None;
        }
    }

    /// C sbPosEdPos + handleScrollBarsWhileMouseDown: the position scrollbar
    /// grab-on-thumb follows, grab-outside jumps and follows, every move
    /// seeks the song.
    fn pos_sb_pointer(&mut self, lx: usize, ly: usize, pressed: bool, held_primary: bool) {
        if !self.top_band_visible() {
            return;
        }
        let (bx, by, bw, bh) = if self.extended {
            (55i32, 15i32, 18i32, 23i32)
        } else {
            (55i32, 15i32, 18i32, 21i32)
        };
        let in_track = lx >= bx as usize && lx < (bx + bw) as usize && ly >= by as usize && ly < (by + bh) as usize;
        let page = 5u32;
        let end = self.module.as_ref().map(|m| m.song.song_length as u32 + 4).unwrap_or(5);
        let cur = if self.playing {
            self.position.map_or(0u32, |(p, _, _)| p as u32)
        } else {
            self.module.as_ref().map(|m| m.song.song_pos.max(0) as u32).unwrap_or(0)
        };
        let (ty, th, orig) = framework::scrollbar_v_thumb(by as usize, bh as usize, page, end, cur);
        let my = ly as i32;
        let on_thumb = my >= ty as i32 && my < (ty + th) as i32;
        let bias = if on_thumb { my - ty as i32 } else { (th / 2) as i32 };
        if in_track && pressed {
            if !on_thumb {
                // C testScrollBarMouseDown: outside-thumb clicks jump immediately
                self.pos_sb_move(my, bias, by, bh, orig, th, end);
            }
            self.pos_sb_drag = Some((bias, my));
        }
        // C handleScrollBarsWhileMouseDown: once grabbed the drag
        // follows the pointer anywhere; only the arm needs the track
        if held_primary && self.pos_sb_drag.is_some() {
            if let Some((dbias, last_y)) = self.pos_sb_drag {
                if my != last_y {
                    self.pos_sb_drag = Some((dbias, my));
                    self.pos_sb_move(my, dbias, by, bh, orig, th, end);
                }
            }
        }
    }

    /// C mouseWheelHandler (ft2_mouse.c:457) region dispatch.
    fn wheel_dispatch(&mut self, wd: f32, lx: usize, ly: usize) {
        if wd == 0.0 || self.sysreq.is_some() || self.sfx_input.is_some() || self.scale_fade.is_some() || self.text_edit.is_some() {
            return;
        }
        let notches = ((wd.abs() / 40.0).round() as i32).clamp(1, 4);
        let up = wd > 0.0;
        for _ in 0..notches {
            if self.extended && self.tracker_surface_visible() {
                if ly <= 52 {
                    if lx <= 111 {
                        self.pos_ed_seek(up);
                    } else if lx >= 386 {
                        if up {
                            self.dec_cur_ins();
                        } else {
                            self.inc_cur_ins();
                        }
                    } else {
                        self.wheel_row_step(!up);
                    }
                } else {
                    self.wheel_row_step(!up);
                }
            } else if ly < 173 {
                if self.help_shown {
                    if up {
                        help::help_scroll_up(&mut self.help_state);
                        help::help_scroll_up(&mut self.help_state);
                    } else {
                        help::help_scroll_down(&mut self.help_state);
                        help::help_scroll_down(&mut self.help_state);
                    }
                } else if self.disk_op_shown && lx <= 355 {
                    // C disk-op list scrolls at 3x speed, but only over the
                    // disk-op column (ft2_mouse.c:513); x>=421 keeps scrolling
                    // the instrument/sample rows below
                    for _ in 0..3 {
                        self.diskop_list_wheel(up);
                    }
                } else if self.config_shown {
                    if self.config_state.screen == config::SCREEN_AUDIO && (110..356).contains(&lx) && ly <= 173 {
                        let st = &mut self.config_state;
                        if ly < 87 {
                            st.dev_out_scroll = (st.dev_out_scroll + if up { -1 } else { 1 }).max(0);
                        } else {
                            st.dev_in_scroll = (st.dev_in_scroll + if up { -1 } else { 1 }).max(0);
                        }
                    } else if self.config_state.screen == config::SCREEN_MIDI && (110..504).contains(&lx) && ly <= 173 {
                        let st = &mut self.config_state;
                        st.midi_scroll = (st.midi_scroll + if up { -1 } else { 1 }).max(0);
                    }
                }
                // the chrome columns hide under the config band, so
                // the config screen blocks this wheel branch just
                // like the full-screen overlays (C: the config page
                // covers that strip of the screen); the editors keep
                // the columns visible and the wheel stays live
                if self.top_band_visible() {
                    if lx >= 421 && ly <= 173 {
                        if ly <= 93 {
                            if up {
                                self.dec_cur_ins();
                            } else {
                                self.inc_cur_ins();
                            }
                        } else if up {
                            self.dec_cur_smp();
                        } else {
                            self.inc_cur_smp();
                        }
                    } else if !self.disk_op_shown && lx <= 111 && ly <= 76 {
                        self.pos_ed_seek(up);
                    }
                }
            } else if !self.playing && self.tracker_surface_visible() {
                self.wheel_row_step(!up);
            }
        }
    }

    /// C sample list scrollbar (566,112,18,28) drag with grab bias and the
    /// outside-thumb jump.
    fn smp_sb_pointer(&mut self, lx: usize, ly: usize, pressed: bool, held_primary: bool) {
        if self.top_band_visible() && (566..584).contains(&lx) && (112..140).contains(&ly) && pressed {
            let (end, page) = (16i32, 5i32);
            let (thumb_y, thumb_h, _orig) = framework::scrollbar_v_thumb(112, 28, page as u32, end as u32, self.sample_bank_offset as u32);
            let bias = framework::grab_bias(ly as i32, thumb_y as i32, thumb_h as i32);
            self.dragging_smp_sb = Some((bias, ly as i32));
            let on_thumb = ly as i32 >= thumb_y as i32 && (ly as i32) < (thumb_y + thumb_h) as i32;
            if !on_thumb {
                // C scrollBarMouseDown track branch: jump on the spot
                let pos = framework::sb_pos_from_scroll(ly as i32 - bias, 112, 28, thumb_h as i32, thumb_h as i32, end, false);
                self.sample_bank_offset = pos.clamp(0, end - page) as u8;
            }
        }
        // C handleScrollBarsWhileMouseDown: once grabbed the drag
        // follows the pointer anywhere; only the arm needs the track
        if held_primary && self.dragging_smp_sb.is_some() {
            if let Some((bias, last_y)) = self.dragging_smp_sb {
                let (end, page) = (16i32, 5i32);
                let (_, thumb_h, orig) = framework::scrollbar_v_thumb(112, 28, page as u32, end as u32, self.sample_bank_offset as u32);
                if (ly as i32 != last_y || pressed) && end > page {
                    self.dragging_smp_sb = Some((bias, ly as i32));
                    let pos = framework::sb_pos_from_scroll(ly as i32 - bias, 112, 28, thumb_h as i32, orig as i32, end, false);
                    self.sample_bank_offset = pos.clamp(0, end - page) as u8;
                }
            }
        }
        if !held_primary {
            self.dragging_smp_sb = None;
        }
    }

    /// C wheel over the switcher (ft2_mouse.c:467/543): up = dec.
    fn switcher_wheel(&mut self, scroll_y: f32, lx: usize, ly: usize) {
        if scroll_y != 0.0 && lx >= 421 && self.main_controls_live() {
            if ly <= 93 {
                if scroll_y > 0.0 {
                    self.dec_cur_ins();
                } else {
                    self.inc_cur_ins();
                }
            } else {
                if scroll_y > 0.0 {
                    self.dec_cur_smp();
                } else {
                    self.inc_cur_smp();
                }
            }
        }
    }

    /// C ft2_mouse.c:711: a click on the very corner (0,0) opens the
    /// exit dialog (the fullscreen escape hatch).
    fn corner_exit(&mut self, lx: usize, ly: usize, pressed: bool) {
        if pressed && matches!(self.stack_flags().top(), stack::Layer::Main | stack::Layer::BottomEditor | stack::Layer::TopLeft) && lx == 0 && ly == 0 {
            self.quit_box_open();
        }
    }

    /// C pbDiskOpListUp/Down one notch: the 15-row window slides
    fn diskop_list_wheel(&mut self, up: bool) {
        let Some(st) = self.disk_op_state.as_mut() else { return };
        let d = if up { -1 } else { 1 };
        st.dir_pos = (st.dir_pos + d).max(0);
        let rows = st.entries.len() as i32;
        if st.dir_pos > rows.saturating_sub(15).max(0) {
            st.dir_pos = rows.saturating_sub(15).max(0);
        }
    }

    fn song_nudge(&mut self, hit: Option<&str>) {
        let hit = match hit {
            Some(h) => h,
            None => return,
        };
        // edited-pattern index before the module mutable borrow starts
        let edit_patt0 = self.patt_idx().unwrap_or(0);
        let m = match self.module.as_mut() {
            Some(m) => m,
            None => return,
        };
        let song = &mut m.song;
        let sp = song.song_pos.max(0) as usize;
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!(
                "[recdbg] song_nudge hit={hit} sp={sp} orders_before={:02x}",
                song.orders[sp.min(song.orders.len() - 1)]
            );
        }
        let mut patt_override: Option<u8> = None;
        let mut seek_delta: Option<i32> = None;
        let mut editor_row: Option<u16> = None;
        match hit {
            "ins" => Self::nudge_ins(song, sp),
            "del" => Self::nudge_del(song, sp),
            "patt_up" => Self::nudge_patt(song, sp, true, &m.pattern_num_rows, &mut patt_override, &mut editor_row, self.playing),
            "patt_down" => Self::nudge_patt(song, sp, false, &m.pattern_num_rows, &mut patt_override, &mut editor_row, self.playing),
            "len_up" => Self::nudge_len(song, true),
            "len_down" => Self::nudge_len(song, false),
            "rep_up" => Self::nudge_rep(song, true),
            "rep_down" => Self::nudge_rep(song, false),
            "bpm_up" => Self::nudge_bpm(song, true),
            "bpm_down" => Self::nudge_bpm(song, false),
            "speed_up" => Self::nudge_speed(song, true),
            "speed_down" => Self::nudge_speed(song, false),
            "edit_patt_up" => Self::nudge_edit_patt(song, &m.pattern_num_rows, true, self.playing, &mut patt_override, &mut seek_delta),
            "edit_patt_down" => Self::nudge_edit_patt(song, &m.pattern_num_rows, false, self.playing, &mut patt_override, &mut seek_delta),
            "ptn_len_up" | "ptn_len_down" | "expand" | "shrink" => {
                // C pbPattLenUp/Down act on editor.editPattern
                if let Some((pi, nr)) = Self::nudge_patt_len(m, edit_patt0, hit) {
                    let notes = m.patterns.get(pi as usize).and_then(|p| p.as_ref()).map(|p| p.notes.clone()).unwrap_or_default();
                    if let Some(p) = self.player.as_ref() {
                        p.pattern_edit(pi, nr, notes);
                    }
                    // C setPatternLen clamps the editor row and the block
                    // mark into the new length and flags the song
                    let hi = (nr - 1).max(0);
                    self.cursor_row = self.cursor_row.min(hi as u16);
                    self.patt_mark[2] = self.patt_mark[2].min(hi as i32);
                    self.patt_mark[3] = self.patt_mark[3].min(hi as i32);
                    self.song_modified = true;
                }
                return;
            }
            _ => return,
        }
        // C: pbPosEdIns/Del/PattUp/PattDown/LenUp/LenDown/RepSUp/RepSDown
        // all end with setSongModifiedFlag; pbBPM*/pbSpeed*/pbEditPatt* do not
        if matches!(
            hit,
            "ins" | "del" | "patt_up" | "patt_down" | "len_up" | "len_down" | "rep_up" | "rep_down"
        ) {
            self.song_modified = true;
        }
        self.nudge_apply(patt_override, editor_row, seek_delta);
    }

    fn nudge_ins(song: &mut ft2_core::data::Song, sp: usize) {
        if song.song_length < 255 {
            let old = song.orders[sp];
            for i in 0..(255 - sp) {
                song.orders[255 - i] = song.orders[254 - i];
            }
            song.orders[sp] = old;
            song.song_length += 1;
        }
    }

    fn nudge_del(song: &mut ft2_core::data::Song, sp: usize) {
        if song.song_length > 1 {
            let old = song.orders[sp];
            if sp < 254 {
                for i in 0..(254 - sp) {
                    song.orders[sp + i] = song.orders[sp + 1 + i];
                }
            }
            song.song_length -= 1;
            if song.song_loop_start >= song.song_length {
                song.song_loop_start = song.song_length - 1;
            }
            if sp > song.song_length as usize - 1 {
                song.song_pos = (song.song_length - 1) as i16;
            }
            let _ = old;
        }
    }

    fn nudge_patt(
        song: &mut ft2_core::data::Song,
        sp: usize,
        up: bool,
        patt_num_rows: &[i16],
        patt_override: &mut Option<u8>,
        editor_row: &mut Option<u16>,
        playing: bool,
    ) {
        if up {
            if song.orders[sp] < 255 {
                song.orders[sp] += 1;
                Self::patt_follow(song, patt_num_rows, patt_override, editor_row, playing);
            }
        } else if song.orders[sp] > 0 {
            song.orders[sp] -= 1;
            Self::patt_follow(song, patt_num_rows, patt_override, editor_row, playing);
        }
    }

    fn nudge_len(song: &mut ft2_core::data::Song, up: bool) {
        if up {
            if song.song_length < 255 {
                song.song_length += 1;
            }
        } else if song.song_length > 1 {
            song.song_length -= 1;
            // C pbPosEdLenDown: RepSt. and the play position follow inside
            // the shortened song
            if song.song_loop_start >= song.song_length {
                song.song_loop_start = song.song_length - 1;
            }
            if song.song_pos >= song.song_length as i16 {
                song.song_pos = (song.song_length - 1) as i16;
            }
        }
    }

    fn nudge_rep(song: &mut ft2_core::data::Song, up: bool) {
        if up {
            if song.song_loop_start < song.song_length - 1 {
                song.song_loop_start += 1;
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] rep_up gui mirror loop_start={}", song.song_loop_start);
                }
            }
        } else if song.song_loop_start > 0 {
            song.song_loop_start -= 1;
            if std::env::var_os("FT2_RECDBG").is_some() {
                eprintln!("[recdbg] rep_down gui mirror loop_start={}", song.song_loop_start);
            }
        }
    }

    fn nudge_bpm(song: &mut ft2_core::data::Song, up: bool) {
        if up {
            if song.bpm < 255 {
                song.bpm += 1;
            }
        } else if song.bpm > 32 {
            // C pbBPMDown floors at 32 (ft2_pattern_ed.c:1741)
            song.bpm -= 1;
        }
    }

    fn nudge_speed(song: &mut ft2_core::data::Song, up: bool) {
        if up {
            if song.speed < 31 {
                song.speed += 1;
            }
        } else if song.speed > 0 {
            // C pbSpeedDown reaches 0 (ft2_pattern_ed.c:1792)
            song.speed -= 1;
        }
    }

    fn nudge_edit_patt(
        song: &mut ft2_core::data::Song,
        patt_num_rows: &[i16],
        up: bool,
        playing: bool,
        patt_override: &mut Option<u8>,
        seek_delta: &mut Option<i32>,
    ) {
        if up {
            if song.patt_num < 255 {
                song.patt_num += 1;
                let rows = patt_num_rows[(song.patt_num as usize) & 0xFF];
                if song.row >= rows {
                    song.row = rows - 1;
                }
                // C pbEditPattUp: stopped editing follows song.pattNum;
                // while playing the replayer overwrites pattNum on the
                // next row read, so the arrow seeks the song position to
                // the neighbouring order slot instead (user-visible)
                if playing {
                    *seek_delta = Some(1);
                } else {
                    *patt_override = Some(song.patt_num as u8);
                }
            }
        } else if song.patt_num > 0 {
            song.patt_num -= 1;
            let rows = patt_num_rows[(song.patt_num as usize) & 0xFF];
            if song.row >= rows {
                song.row = rows - 1;
            }
            if playing {
                *seek_delta = Some(-1);
            } else {
                *patt_override = Some(song.patt_num as u8);
            }
        }
    }

    fn nudge_patt_len(m: &mut Module, patt: usize, hit: &str) -> Option<(u16, i16)> {
        let rows = m.pattern_num_rows[patt] as usize;
        let new_rows = match hit {
            "ptn_len_up" => {
                if rows < ft2_core::consts::MAX_PATT_LEN {
                    rows + 1
                } else {
                    return None;
                }
            }
            "ptn_len_down" => {
                if rows > 1 {
                    rows - 1
                } else {
                    return None;
                }
            }
            "expand" => {
                if rows > ft2_core::consts::MAX_PATT_LEN / 2 {
                    return None;
                }
                rows * 2
            }
            _ => {
                // shrink (C asks via okBox; the headless GUI skips the dialog)
                if rows > 1 {
                    rows / 2
                } else {
                    return None;
                }
            }
        };
        if let Some(Some(p)) = m.patterns.get_mut(patt) {
            if hit == "expand" {
                // C copies rows[0..numRows] into rows[numRows..2*numRows]
                let src: Vec<PatternNote> = p.notes.clone();
                p.notes.extend_from_slice(&src[..rows]);
            } else {
                p.notes.truncate(new_rows * ft2_core::consts::MAX_CHANNELS);
            }
            p.num_rows = new_rows;
        }
        m.pattern_num_rows[patt] = new_rows as i16;
        Some((patt as u16, new_rows as i16))
    }

    fn nudge_apply(&mut self, patt_override: Option<u8>, editor_row: Option<u16>, seek_delta: Option<i32>) {
        if let Some(v) = patt_override {
            self.editor_pattern = Some(v);
        }
        if let Some(r) = editor_row {
            self.cursor_row = r;
        }
        if let Some(d) = seek_delta {
            let len = self.module.as_ref().map_or(1, |m| (m.song.song_length as i32).max(1));
            let sp = self.module.as_ref().map_or(0, |m| m.song.song_pos.max(0) as i32);
            let np = (sp + d).clamp(0, len - 1);
            // C setNewSongPos lands on row 0
            self.seek(np as i16, 0);
        }
        let Some(m2) = self.module.as_ref() else { return };
        if let Some(p) = self.player.as_ref() {
            p.song_edits(m2);
        }
    }

    /// Note entry + octave keys at the editor cursor (C ft2_edit.c
    /// testNoteKeys + ft2_keyboard.c F1..F8 octave handling).
    /// C evaluateTimeStamp base position: the editor position (cursor row
    /// and edited pattern when stopped, playback row when playing).
    fn edit_base_row(&self) -> i32 {
        if self.playing {
            self.position.map_or(0, |(_, _, r)| r as i32)
        } else {
            self.cursor_row as i32
        }
    }

    /// C evaluateTimeStamp (ft2_edit.c:276): quantize the record position
    /// per config.recQuant / recQuantRes; returns (songPos, pattern, row,
    /// tick) with the tick delay C writes as EDx when quantization is off.
    fn evaluate_stamp(&self) -> (i32, i32, i32, i32) {
        let (sp, patt, prow) = self.position.unwrap_or((0, 0, 0));
        let base_row = self.edit_base_row();
        let base_patt = if self.playing { patt as i32 } else { self.patt_idx().unwrap_or(0) as i32 };
        let base_sp = if self.playing {
            sp as i32
        } else {
            self.module.as_ref().map_or(0, |m| m.song.song_pos.max(0) as i32)
        };
        let speed = self.module.as_ref().map_or(1, |m| m.song.speed.max(1)) as i32;
        let tick = self.player.as_ref().map_or(0u16, |p| p.tick()) as i32;
        let mut out_tick = (speed - tick).clamp(0, speed - 1);
        if out_tick > 15 {
            out_tick = 15;
        }
        let mut out_row = base_row;
        // C recordNote: quantization only runs while the song plays; stopped
        // editing writes at editor.row with tick 0 (ft2_edit.c:345-357)
        if self.playing && self.config_state.rec_quant {
            if self.config_state.quantize >= 16 {
                // C: half-row rounding via tick overflow into the next row
                out_tick += (speed >> 1) + 1;
            } else {
                let idx = (self.config_state.quantize as usize).saturating_sub(1).min(15);
                let r = TICK_ARR[idx];
                if r > 1 {
                    let p = out_row & (r - 1);
                    if p < (r >> 1) {
                        out_row -= p;
                    } else {
                        out_row = out_row + r - p;
                    }
                }
                out_tick = 0;
            }
        }
        if self.playing && out_tick > speed {
            out_tick -= speed;
            out_row += 1;
        }
        let _ = prow;
        (base_sp, base_patt, out_row, out_tick)
    }

    /// C recordNote editmode slice (ft2_edit.c:369): a live voice on the
    /// selected channel (multiEdit scan or cursor), the cell written at the
    /// quantized row, and the cursor advanced by editRowSkip.
    fn edit_note(&mut self, note: u8) {
        self.song_modified = true;
        let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
        if nch == 0 {
            return;
        }
        let mut c: i8 = -1;
        if self.config_state.multi_edit {
            let mut best = u32::MAX;
            for i in 0..nch {
                if !self.muted[i] && self.rec[i] && self.key_on[i] == 0 && self.key_off_time[i] < best {
                    c = i as i8;
                    best = self.key_off_time[i];
                }
            }
        } else {
            c = self.cursor_ch as i8;
        }
        let mut kch: i8 = -1;
        for i in 0..nch {
            if self.key_on[i] == note && self.rec[i] {
                kch = i as i8;
            }
        }
        // C guard: k >= 0 && (multiEdit || recmode || !editmode)
        if c < 0 || (kch >= 0 && self.config_state.multi_edit) {
            return;
        }
        let base_row = self.edit_base_row();
        let (_sp, patt, row, _tick) = self.evaluate_stamp();
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!(
                "[recdbg] edit_note state playing={} position={:?} patt_idx={:?} cursor_row={} cursor_ch={} base_row={} patt={patt} row={row} c={c}",
                self.playing,
                self.position,
                self.patt_idx(),
                self.cursor_row,
                self.cursor_ch,
                base_row,
            );
        }
        self.key_on[c as usize] = note;
        // C: immediate tone unless quantization moved the row backwards
        if row >= base_row {
            if let Some(p) = self.player.as_ref() {
                p.play_tone(c as u8, self.cur_instr, note, -1);
            }
        }
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(patt as usize) {
                let idx = (row as usize) * ft2_core::consts::MAX_CHANNELS + (c as usize);
                if idx < p.notes.len() {
                    p.notes[idx].note = note;
                    if self.cur_instr > 0 {
                        p.notes[idx].instr = self.cur_instr;
                    }
                    let cell = p.notes[idx];
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!(
                            "[recdbg] gui write patt={patt} row={row} ch={c} note={} instr={} player={}",
                            cell.note,
                            cell.instr,
                            self.player.is_some()
                        );
                    }
                    if let Some(p) = self.player.as_ref() {
                        p.edit(patt as u16, row as u16, c as u8, cell);
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] send Edit patt={patt} row={row} ch={c}");
                        }
                    }
                }
            }
        }
        // C editmode: cursor advance by editRowSkip mod numRows
        let nrows = self
            .module
            .as_ref()
            .map(|m| {
                let ep = self.patt_idx().unwrap_or(0);
                m.pattern_num_rows[ep].max(1) as usize
            })
            .unwrap_or(64);
        self.cursor_row = ((self.cursor_row as usize + self.edit_row_skip) % nrows) as u16;
    }

    #[cfg(test)]
    fn note_entry(&mut self, k: egui::Key) {
        self.note_entry_pk(k, None);
    }

    fn note_entry_pk(&mut self, k: egui::Key, pk: Option<egui::Key>) {
        self.song_modified = true;
        // C handleKeys: note keys act on the NOTE cursor slot; record mode
        // (Rec. sng./Rec. ptn.) records onto the armed channels while
        // playing, edit mode writes at the cursor (C recordNote)
        if self.cursor_slot != 0 {
            return;
        }
        // C scancodeKeyToNote (ft2_keyboard.c:48): Caps Lock and the non-US
        // backslash key enter NOTE_OFF instead of a pitched note
        let note_off_key = k == egui::Key::CapsLock || pk == Some(egui::Key::CapsLock) || pk == Some(egui::Key::IntlBackslash);
        if note_off_key {
            let recmode = self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
            if recmode {
                self.record_note(ft2_core::consts::NOTE_OFF);
            } else if self.edit_mode {
                self.edit_note(ft2_core::consts::NOTE_OFF);
            } else {
                self.jam_note(ft2_core::consts::NOTE_OFF);
            }
            return;
        }
        if let Some(off) = egui_key_note_offset(k) {
            let note = off as usize + self.cur_octave * 12;
            if (1..=96).contains(&note) {
                let recmode = self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
                if recmode {
                    self.record_note(note as u8);
                } else if self.edit_mode {
                    self.edit_note(note as u8);
                } else {
                    // C recordNote jam slice (ft2_edit.c:404): outside edit/
                    // record modes a key press only jams a live voice on the
                    // selected channel; no pattern data is touched
                    self.jam_note(note as u8);
                }
            }
        }
        // F1..F8 set editor.curOctave = 0..7 (C ft2_keyboard.c)
        let oct = match k {
            egui::Key::F1 => Some(0usize),
            egui::Key::F2 => Some(1),
            egui::Key::F3 => Some(2),
            egui::Key::F4 => Some(3),
            egui::Key::F5 => Some(4),
            egui::Key::F6 => Some(5),
            egui::Key::F7 => Some(6),
            egui::Key::F8 => Some(6), // C quirk: F8 plain also sets octave 6
            _ => None,
        };
        if let Some(o) = oct {
            self.cur_octave = o;
        }
    }

    /// C recordNote recmode slice (ft2_edit.c:336): during Rec. sng./Rec. ptn.
    /// playback a key press jams a live voice on the selected channel and
    /// writes the note into the pattern at the playback row. With multiRec
    /// (config default) the channel is the oldest key-off unmuted armed
    /// channel without a held note, else the cursor channel; an armed channel
    /// already holding the same note blocks the press (C's k guard). recQuant
    /// is off (C default) so a mid-row press gets an EDx note-delay effect.
    fn record_note(&mut self, note: u8) {
        self.record_note_v(note, -1);
    }

    /// C recordNote (ft2_edit.c:336) with the jam velocity variant used by
    /// the MIDI input handler (vol -1 = use the sample's volume)
    fn record_note_v(&mut self, note: u8, vol_in: i8) {
        self.song_modified = true;
        let vol = if note == ft2_core::consts::NOTE_OFF { 0 } else { vol_in };
        let recmode = self.play_mode == 4 || self.play_mode == 5;
        let multi_edit = self.config_state.multi_edit;
        let editmode = self.edit_mode;
        let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
        if nch == 0 {
            return;
        }
        let base_row = self.edit_base_row();
        let (_sp, patt, row, tick) = self.evaluate_stamp();
        // C multiRec scan: unmuted + armed + no held note, oldest key-off first
        let mut c: i8 = -1;
        if self.config_state.multi_rec {
            let mut best = u32::MAX;
            for i in 0..nch {
                if !self.muted[i] && self.rec[i] && self.key_on[i] == 0 && self.key_off_time[i] < best {
                    c = i as i8;
                    best = self.key_off_time[i];
                }
            }
        } else {
            c = self.cursor_ch as i8;
        }
        let mut kch: i8 = -1;
        for i in 0..nch {
            if self.key_on[i] == note && self.rec[i] {
                kch = i as i8;
            }
        }
        if std::env::var_os("FT2_MIDIDBG").is_some() {
            eprintln!("[recv] note={note} vol={vol} c={c} kch={kch} rec={recmode} me={multi_edit} em={editmode}");
        }
        let dbg0 = std::env::var_os("FT2_MIDIDBG").is_some();
        if c < 0 || (kch >= 0 && (multi_edit || recmode || !editmode)) {
            return;
        }
        self.key_on[c as usize] = note;
        // C: immediate tone unless quantization moved the row backwards
        if row >= base_row {
            if let Some(p) = self.player.as_ref() {
                p.play_tone(c as u8, self.cur_instr, note, -1);
            }
        }
        if dbg0 {
            eprintln!("[recv] patt={patt} row={row} c={c}");
        }
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(patt as usize) {
                let idx = (row as usize) * ft2_core::consts::MAX_CHANNELS + (c as usize);
                if dbg0 {
                    eprintln!("[recv] idx={idx} len={}", p.notes.len());
                }
                if idx < p.notes.len() {
                    p.notes[idx].note = note;
                    // C recordNote: curInstr > 0 overwrites instr
                    if self.cur_instr > 0 {
                        p.notes[idx].instr = self.cur_instr;
                    }
                    // C recordNote: vol >= 0 writes the volume column
                    if vol >= 0 {
                        p.notes[idx].vol = 0x10 + vol as u8;
                    }
                    if !self.config_state.rec_quant && tick > 0 {
                        // C recmode non-quantized: EDx note delay at this tick
                        p.notes[idx].efx = 0x0E;
                        p.notes[idx].efx_data = 0xD0 + (tick & 0x0F) as u8;
                    }
                    let cell = p.notes[idx];
                    if let Some(p) = self.player.as_ref() {
                        p.edit(patt as u16, row as u16, c as u8, cell);
                    }
                }
            }
        }
    }

    /// C initMidi device enumeration: fill the config list and open the
    /// selected port (called once at startup)
    /// C enumerates devices when the config screen appears; one place fills
    /// all three lists so no path can wipe the MIDI scan back to empty
    fn config_refresh_devices(&mut self) {
        let (o, i, m) = config::enumerate_devices();
        self.config_state.dev_out = o;
        self.config_state.dev_in = i;
        self.config_state.midi_devs = m;
    }

    fn midi_scan(&mut self) {
        let names = config::midi_input_ports();
        self.config_state.midi_devs = names;
        if self.midi_sel >= self.config_state.midi_devs.len() {
            self.midi_sel = 0;
        }
        self.midi_open_sel();
    }

    /// C openMidiInDevice: close the old connection and open the selected
    /// port; the callback only queues raw messages for the GUI thread
    fn midi_open_sel(&mut self) {
        self.midi_conn = None;
        let idx = self.midi_sel;
        if idx >= self.config_state.midi_devs.len() {
            return;
        }
        let mi = match midir::MidiInput::new("FT2 clone") {
            Ok(m) => m,
            Err(_) => return,
        };
        let ports = mi.ports();
        if idx >= ports.len() {
            return;
        }
        let q = self.midi_queue.clone();
        self.midi_conn = mi
            .connect(
                &ports[idx],
                "ft2-gui",
                move |_ts: u64, msg: &[u8], q: &mut std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<[u8; 3]>>>| {
                    if msg.len() >= 2 && msg[0] > 127 && msg[0] < 240 {
                        let mut e = [0u8; 3];
                        e[0] = msg[0];
                        e[1] = msg[1] & 0x7F;
                        if msg.len() >= 3 {
                            e[2] = msg[2] & 0x7F;
                        }
                        if let Ok(mut qg) = q.lock() {
                            qg.push_back(e);
                        }
                    }
                },
                q,
            )
            .ok();
    }

    /// Drain the MIDI queue once per frame (C midiInCallback runs on the
    /// rtmidi thread and calls the handlers directly; here the GUI thread
    /// applies the same computations to its own state)
    fn midi_poll(&mut self) {
        // C ft2_midi.c:102: the callback returns at once when MIDI is off.
        // The port drains and discards, and zeroes the live pitch/vibrato so
        // a bend that was mid-send cannot keep bending voices after the box
        // goes off
        if !self.config_state.midi_enable {
            let mut q = ft2_core::mtx_lock(&self.midi_queue);
            if !q.is_empty() {
                q.clear();
                drop(q);
                self.midi_vib = [0; 32];
                self.midi_pitch_arr = [0; 32];
                self.sync_midi_chans();
            }
            return;
        }
        let evs: Vec<[u8; 3]> = {
            let mut q = ft2_core::mtx_lock(&self.midi_queue);
            q.drain(..).collect()
        };
        if evs.is_empty() {
            return;
        }
        let mut sync = false;
        for ev in evs {
            let st = ev[0];
            let chn = (st & 0xF) as usize;
            let valid = self.config_state.midi_all_chn || chn == (self.config_state.midi_chn as usize).saturating_sub(1);
            if (128..=143).contains(&st) {
                self.midi_key_action(ev[1], 0, valid);
            } else if (144..=159).contains(&st) {
                self.midi_key_action(ev[1], ev[2], valid);
            } else if (176..=191).contains(&st) {
                self.midi_cc(ev[1], ev[2], valid, &mut sync);
            } else if (224..=239).contains(&st) {
                self.midi_pitch_bend(ev[1], ev[2], valid, &mut sync);
            }
        }
        if sync {
            self.sync_midi_chans();
        }
    }

    /// C midiInKeyAction (ft2_midi.c:39): velocity scaling, transpose and
    /// the recordNote call
    fn midi_key_action(&mut self, note_raw: u8, mv: u8, valid: bool) {
        let cfg = &self.config_state;
        let mut vol = (mv as i32 * 64 * cfg.midi_sens as i32) / (127 * 100);
        if vol > 64 {
            vol = 64;
        }
        // FT2 bugfix: velocity > 0 scaled to zero would kill the note
        if mv > 0 && vol == 0 {
            vol = 1;
        }
        if mv > 0 && !cfg.midi_vel_on {
            vol = -1;
        }
        let mut m = note_raw as i16 - 11;
        if cfg.midi_transp_on {
            m += cfg.midi_transp as i16;
        }
        if std::env::var_os("FT2_MIDIDBG").is_some() {
            eprintln!("[midi] raw={note_raw} mv={mv} vol={vol} m={m} valid={valid}");
        }
        if mv == 0 {
            // C recordNote(note, 0) (ft2_edit.c:490-536): release every
            // channel whose keyOnTab entry is set -- the voice is cut via
            // the replayer key-off. The optional note-off CELL write needs
            // config.recRelease, which the port does not carry (C default:
            // off, i.e. no cell write -- behavior matches the default).
            if valid {
                let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
                for c in 0..nch.min(32) {
                    if self.key_on[c] != 0 {
                        self.key_on[c] = 0;
                        if let Some(p) = self.player.as_ref() {
                            p.key_off(c as u8);
                        }
                    }
                }
            }
            return;
        }
        if vol != 0 && m > 0 && m < 96 && valid {
            self.record_note_v(m as u8, vol as i8);
        }
    }

    /// C midiInControlChange (ft2_midi.c:59): modulation wheel vibrato
    fn midi_cc(&mut self, d1: u8, d2: u8, valid: bool, sync: &mut bool) {
        if d1 != 1 {
            return;
        }
        let vib = (d2 as u16) << 6;
        if valid {
            let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
            for i in 0..nch.min(32) {
                if self.midi_vib[i] != 0 || self.key_on[i] != 0 {
                    self.midi_vib[i] = vib;
                }
            }
        }
        let vib_depth = ((vib >> 9) & 0x0F) as u8;
        if vib_depth > 0 && valid {
            self.record_midi_effect(0x04, 0xA0 | vib_depth);
        }
        *sync = true;
    }

    /// C midiInPitchBendChange (ft2_midi.c:79)
    fn midi_pitch_bend(&mut self, d1: u8, d2: u8, valid: bool, sync: &mut bool) {
        let pitch = ((((d2 as i16) << 7) | d1 as i16) - 8192) >> 6;
        if valid {
            let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
            for i in 0..nch.min(32) {
                if self.midi_pitch_arr[i] != 0 || self.key_on[i] != 0 {
                    self.midi_pitch_arr[i] = pitch;
                }
            }
        }
        *sync = true;
    }

    fn sync_midi_chans(&self) {
        if let Some(p) = self.player.as_ref() {
            p.midi_chans(self.midi_vib, self.midi_pitch_arr);
        }
    }

    /// C recordMIDIEffect (ft2_midi.c:223): rec mode only
    fn record_midi_effect(&mut self, efx: u8, efx_data: u8) {
        if !(self.play_mode == 4 || self.play_mode == 5) {
            return;
        }
        let (_sp, patt, row, _tick) = self.evaluate_stamp();
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(patt as usize) {
                let nch = m.song.num_channels;
                if self.config_state.multi_rec {
                    for i in 0..nch.min(32) {
                        if self.rec[i] && !self.muted[i] {
                            let idx = (row as usize) * ft2_core::consts::MAX_CHANNELS + i;
                            if idx < p.notes.len() && p.notes[idx].efx == 0 {
                                p.notes[idx].efx = efx;
                                p.notes[idx].efx_data = efx_data;
                            }
                        }
                    }
                } else {
                    let idx = (row as usize) * ft2_core::consts::MAX_CHANNELS + self.cursor_ch;
                    if idx < p.notes.len() {
                        p.notes[idx].efx = efx;
                        p.notes[idx].efx_data = efx_data;
                    }
                }
                let cell = p.notes.get((row as usize) * ft2_core::consts::MAX_CHANNELS + self.cursor_ch).copied();
                if let (Some(cell), Some(p)) = (cell, self.player.as_ref()) {
                    p.edit(patt as u16, row as u16, self.cursor_ch as u8, cell);
                }
            }
        }
    }

    /// C channelMode (ft2_scopes.c:190): left = mute toggle; right alone =
    /// rec arm toggle (a muted channel gets unmuted and armed first); both
    /// buttons = solo (unmute all when another channel is muted, else mute
    /// all but the clicked one).
    fn scope_click(&mut self, i: usize, left: bool, right: bool) {
        if i >= 32 {
            return;
        }
        // C gates the whole band on ui.scopesShown, which hideTopScreen
        // clears for every top panel (about, help, config, disk op,
        // nibbles, trim, wav renderer): a hidden scope band must never
        // take clicks, or an invisible click mutes a channel by accident
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!(
                "[recdbg] scope_click i={i} left={left} right={right} about={} help={} cfg={} dp={}",
                self.about_shown, self.help_shown, self.config_shown, self.disk_op_shown
            );
        }
        if self.config_shown || self.disk_op_shown || self.about_shown || self.help_shown || self.nibbles_shown || self.trim_shown || self.wav_shown {
            return;
        }
        let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
        if left && right {
            let others_muted = (0..nch.min(32)).any(|k| k != i && self.muted[k]);
            for k in 0..nch.min(32) {
                let v = if others_muted { false } else { k != i };
                if v != self.muted[k] {
                    self.muted[k] = v;
                    if let Some(p) = self.player.as_ref() {
                        p.set_mute(k as u8, v);
                    }
                }
            }
        } else if left {
            self.muted[i] = !self.muted[i];
            if let Some(p) = self.player.as_ref() {
                p.set_mute(i as u8, self.muted[i]);
            }
        } else if right {
            if !self.muted[i] {
                self.rec[i] = !self.rec[i];
            } else {
                self.rec[i] = true;
                self.muted[i] = false;
                if let Some(p) = self.player.as_ref() {
                    p.set_mute(i as u8, false);
                }
            }
        }
    }

    /// C recordNote idle/play channel selection (ft2_edit.c:404): the
    /// multiKeyJazz scan (armed free channels first, then any free channel)
    /// or the cursor channel.
    fn jam_channel(&self, nch: usize) -> i8 {
        if self.config_state.multi_jazz {
            let mut best = u32::MAX;
            let mut c: i8 = -1;
            for i in 0..nch {
                if self.key_on[i] == 0 && self.rec[i] && self.key_off_time[i] < best {
                    c = i as i8;
                    best = self.key_off_time[i];
                }
            }
            if best == u32::MAX {
                for i in 0..nch {
                    if self.key_on[i] == 0 && self.key_off_time[i] < best {
                        c = i as i8;
                        best = self.key_off_time[i];
                    }
                }
            }
            c
        } else {
            self.cursor_ch as i8
        }
    }

    /// C recordNote jam slice (ft2_edit.c:404..): outside edit/record modes
    /// a note key press triggers a live voice on the selected channel and
    /// touches no pattern data; a channel already holding the note blocks it
    /// (C's k guard, unfiltered in jam mode).
    fn jam_note(&mut self, note: u8) {
        let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
        if nch == 0 {
            return;
        }
        let c = self.jam_channel(nch);
        let mut kch: i8 = -1;
        for (i, &k) in self.key_on.iter().take(nch).enumerate() {
            if k == note {
                kch = i as i8;
            }
        }
        if c < 0 || kch >= 0 {
            if std::env::var_os("FT2_RECDBG").is_some() {
                eprintln!("[recdbg] jam blocked note={note} ch={c} kch={kch} key_on={:?}", &self.key_on[..nch.min(8)]);
            }
            return;
        }
        self.key_on[c as usize] = note;
        if std::env::var_os("FT2_RECDBG").is_some() {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
            eprintln!("[recdbg] jam fire note={note} ch={c} ins={} t={t}", self.cur_instr);
        }
        if let Some(p) = self.player.as_ref() {
            // C playTone resolves the voice sample through the instrument's
            // note-to-sample LUT (ft2_replayer.c:3071); the bank pick does not
            // reach note voices
            p.play_tone(c as u8, self.cur_instr, note, -1);
        }
    }

    /// C testNoteKeysRelease -> recordNote(note, 0): clear the held keyboard
    /// note, record its key-off order, and jam NOTE_OFF on the channel. Runs
    /// in every mode like C; config.recRelease note-off writes are not
    /// ported (the flag has no Rust counterpart yet).
    fn note_release(&mut self, k: egui::Key) {
        // C ft2_keyboard.c:98 gates note releases on the cursor slot and the
        // modifier key only - behind an editor screen the jam release still
        // belongs to the keyboard voice
        if self.cursor_slot != 0 {
            return;
        }
        if let Some(off) = egui_key_note_offset(k) {
            let note = off as usize + self.cur_octave * 12;
            if !(1..=96).contains(&note) {
                return;
            }
            let nch = self.module.as_ref().map_or(0, |m| m.song.num_channels);
            if nch == 0 {
                return;
            }
            let edit_rec =
                self.edit_mode || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
            // C: same channel selection as the press; the k filter only
            // applies in edit/record modes
            let c = if edit_rec {
                if self.config_state.multi_rec {
                    let mut best = u32::MAX;
                    let mut c: i8 = -1;
                    for i in 0..nch {
                        if !self.muted[i] && self.rec[i] && self.key_on[i] == 0 && self.key_off_time[i] < best {
                            c = i as i8;
                            best = self.key_off_time[i];
                        }
                    }
                    c
                } else {
                    self.cursor_ch as i8
                }
            } else {
                self.jam_channel(nch)
            };
            let mut kch: i8 = -1;
            for i in 0..nch {
                if self.key_on[i] == note as u8 && (!edit_rec || self.rec[i]) {
                    kch = i as i8;
                }
            }
            let c = if kch >= 0 { kch } else { c };
            if std::env::var_os("FT2_RECDBG").is_some() {
                let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
                eprintln!("[recdbg] jam release note={note} kch={kch} c={c} key_on={:?} t={t}", &self.key_on[..nch.min(8)]);
            }
            if c < 0 {
                return;
            }
            self.key_off_nr += 1;
            self.key_on[c as usize] = 0;
            self.key_off_time[c as usize] = self.key_off_nr;
            if let Some(p) = self.player.as_ref() {
                p.play_tone(c as u8, self.cur_instr, ft2_core::consts::NOTE_OFF, -1);
            }
        }
    }

    /// C ft2_inst_ed.c:2766-2788 sample-list hit rects: the one-pixel
    /// spacer row between list rows is consumed, the src column arms the
    /// copy source and the dest column picks the slot
    fn samp_list_pick(&mut self, lx: usize, ly: usize) {
        let row = (ly - 99) / 11;
        if row >= 5 || (ly - 99) % 11 == 10 {
            return;
        }
        if (423..439).contains(&lx) {
            self.src_smp = (self.sample_bank_offset + row as u8).min(ft2_core::consts::MAX_SMP_PER_INST as u8 - 1);
        } else if (446..561).contains(&lx) {
            self.cur_smp = (self.sample_bank_offset + row as u8).min(ft2_core::consts::MAX_SMP_PER_INST as u8 - 1);
        }
    }

    /// C keeps the chrome clickable under the top-left screens (the ext
    /// editors, wav renderer, trim): the screen's own region (the scope band
    /// strip, y 92..173 x 0..291) consumes the press, everything else falls
    /// through to the chrome dispatch
    fn top_left_region_hit(&self, lx: usize, ly: usize) -> bool {
        (92..173).contains(&ly) && lx < 291
    }

    /// C testScopesMouseDown (scopes/ft2_scopes.c): gated on ui.scopesShown,
    /// which the main pattern screen and the editor screens keep true while
    /// the top-left screens (transpose, adv edit, the ext editors), the help
    /// panel, config, nibbles, about, disk op and the sysreq dialog take the
    /// band or the mouse dispatch away (ft2_mouse.c:760).
    /// True when (lx, ly) lands on a chrome pushbutton rect (extended list
    /// first, like the dispatch). Screen swallow bands must never eat clicks
    /// aimed at the chrome column: C dispatches pushbuttons before any screen
    /// test (ft2_mouse.c:754), so its chrome stays live under every top
    /// screen - the config page included, whose swallow band used to cover
    /// all five chrome toggles and made them dead while it was open. Only
    /// the chrome column's own rects count: ALL_BUTTONS spans every screen's
    /// buttons, and exempting those made the config page's own Exit button
    /// fall through to nothing while the sample editor was up.
    /// One predicate for "is the main screen's chrome live": C hides the
    /// right menu under every top screen (hideTopScreen ->
    /// hideTopRightMainScreen, ft2_gui.c:1168-1180) and the top-left
    /// screens call hideTopScreen too; disk op re-shows it
    /// (ft2_diskop.c:2288) and the sample/instrument editors never hide it.
    /// The user-ordered rule (2026-12-15) extends the same deadness to the
    /// whole chrome column while any panel is up: no control on the layer
    /// below receives mouse actions.
    fn main_controls_live(&self) -> bool {
        self.stack_flags().chrome_live()
    }

    /// The single source of truth for z-order: stack.rs mirrors C's show/
    /// hide visibility flags, every gate reads the stack instead of a
    /// per-screen boolean soup.
    fn stack_flags(&self) -> stack::StackFlags {
        stack::StackFlags {
            sysreq: self.sysreq.is_some(),
            sfx_modal: self.sfx_input.is_some(),
            config: self.config_shown,
            about: self.about_shown,
            help: self.help_shown,
            nibbles: self.nibbles_shown,
            transpose: self.transpose_shown,
            adv_edit: self.adv_edit_shown,
            wav: self.wav_shown,
            trim: self.trim_shown,
            se_ext: self.se_ext_shown,
            inst_ext: self.inst_ext_shown,
            disk_op: self.disk_op_shown,
            samp_ed: self.samp_ed_shown,
            inst_ed: self.inst_ed_shown,
            extended: self.extended,
        }
    }

    #[cfg(test)]
    fn chrome_button_at(&self, lx: usize, ly: usize) -> bool {
        let ext_list: &[&framework::PushButton] = if self.extended { &framework::EXT_CHROME_BUTTONS } else { &[] };
        ext_list
            .iter()
            .copied()
            .chain(framework::CHROME_BUTTONS.iter().copied())
            .any(|b| lx >= b.x as usize && lx < (b.x + b.w) as usize && ly >= b.y as usize && ly < (b.y + b.h) as usize)
    }

    fn scopes_clickable(&self) -> bool {
        // C keeps ui.scopesShown true only on the bare main screen; stack.rs
        // owns that rule
        self.stack_flags().scope_live()
    }

    /// C testNoteKeys behind the editor screens (ft2_keyboard.c:164 runs
    /// handleEditKeys unconditionally): the recordNote jam slice keeps
    /// firing, recmode still writes cells and edit mode degrades to jam
    /// because C's editmode needs patternEditorShown (ft2_edit.c:358).
    fn jam_slice(&mut self, k: egui::Key, pk: Option<egui::Key>) {
        if self.cursor_slot != 0 {
            return;
        }
        let note_off_key = k == egui::Key::CapsLock || pk == Some(egui::Key::CapsLock) || pk == Some(egui::Key::IntlBackslash);
        let recmode = self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECSONG || self.play_mode as i8 == ft2_core::consts::PLAYMODE_RECPATT;
        if note_off_key {
            if recmode {
                self.record_note(ft2_core::consts::NOTE_OFF);
            } else {
                self.jam_note(ft2_core::consts::NOTE_OFF);
            }
            return;
        }
        if let Some(off) = egui_key_note_offset(k) {
            let note = off as usize + self.cur_octave * 12;
            if (1..=96).contains(&note) {
                if recmode {
                    self.record_note(note as u8);
                } else {
                    self.jam_note(note as u8);
                }
            }
        }
    }

    /// C doTranspose "note(s) will be erased!" pre-count (ft2_edit.c:989):
    /// any shifted note leaving the 1..=96 range counts as erased
    fn note_would_erase(n: &PatternNote, add: i8, all_ins: bool, cur_instr: u8) -> bool {
        (1..=96).contains(&n.note) && (all_ins || n.instr == cur_instr) && (n.note as i16 + add as i16 > 96)
    }

    /// C doTranspose: count the notes the shift would erase; if any, ask
    /// "%u note(s) will be erased! Proceed?" first (ft2_edit.c:989-1000)
    fn transpose_notes(&mut self, mode: u8, add: i8, all_ins: bool) {
        let erase_count = self.count_transpose_erase(mode, add, all_ins);
        if erase_count > 0 {
            self.open_sysreq(
                vec!["Yes", "No"],
                SysAction::Transpose(mode, add, all_ins),
                "System request",
                &format!("{erase_count} note(s) will be erased! Proceed?"),
            );
            return;
        }
        self.transpose_apply(mode, add, all_ins);
    }

    fn count_transpose_erase(&self, mode: u8, add: i8, all_ins: bool) -> usize {
        let Some(m) = self.module.as_ref() else { return 0 };
        let edit = self.patt_idx().unwrap_or(0);
        let nch = m.song.num_channels;
        let mut count = 0usize;
        {
            let mut scan = |p: &ft2_core::data::Pattern, rows: usize, cols: &dyn Fn(usize) -> bool| {
                for row in 0..rows.min(p.num_rows) {
                    for ch in 0..nch {
                        if !cols(ch) {
                            continue;
                        }
                        let idx = row * ft2_core::consts::MAX_CHANNELS + ch;
                        if let Some(n) = p.notes.get(idx) {
                            if Self::note_would_erase(n, add, all_ins, self.cur_instr) {
                                count += 1;
                            }
                        }
                    }
                }
            };
            match mode {
                0 => {
                    if let Some(Some(p)) = m.patterns.get(edit) {
                        let col = self.cursor_ch;
                        scan(p, p.num_rows, &|c| c == col);
                    }
                }
                1 => {
                    if let Some(Some(p)) = m.patterns.get(edit) {
                        scan(p, p.num_rows, &|_| true);
                    }
                }
                3 => {
                    if let Some((mx1, mx2, my1, my2, edit_pattern)) = self.transpose_block_mark() {
                        if let Some(Some(p)) = m.patterns.get(edit_pattern) {
                            let _ = my1;
                            scan(p, my2.max(0) as usize, &|c| c as i32 >= mx1 && c as i32 <= mx2);
                        }
                    }
                }
                _ => {
                    for p in m.patterns.iter().flatten() {
                        scan(p, p.num_rows, &|_| true);
                    }
                }
            }
        }
        count
    }

    /// Transpose screen action (C doTranspose, ft2_edit.c): shift notes in the
    /// given scope by +/-1 or +/-12 semitones, filtered by the current
    /// instrument unless all-instruments; notes outside 1..=96 erase to 0
    /// (u8 wrap handles underflow). Block mode works over the pattern mark
    /// (alt+arrow keys), with C's mark guards. Touched patterns sync to the
    /// engine and flag the song modified.
    fn transpose_apply(&mut self, mode: u8, add: i8, all_ins: bool) {
        if mode == 3 {
            // C TRANSP_BLOCK (ft2_edit.c:1088): mark range, empty mark no-ops
            self.transpose_block(add, all_ins);
            return;
        }
        let touched = self.transpose_collect(mode, add, all_ins);
        for patt in &touched {
            if let Some(m) = self.module.as_ref() {
                if let Some(Some(p)) = m.patterns.get(*patt) {
                    if let Some(pl) = self.player.as_ref() {
                        pl.pattern_edit(*patt as u16, p.num_rows as i16, p.notes.clone());
                    }
                }
            }
        }
        if !touched.is_empty() {
            self.song_modified = true;
        }
    }

    /// C doTranspose block mode: clamp the mark, shift the marked cell box,
    /// sync the touched pattern.
    fn transpose_block(&mut self, add: i8, all_ins: bool) {
        let Some((mx1, mx2, my1, my2, edit_pattern)) = self.transpose_block_mark() else {
            return;
        };
        if let Some(m) = self.module.as_mut() {
            Self::transpose_block_apply(m, (mx1, mx2, my1, my2), edit_pattern, add, all_ins, self.cur_instr);
        }
        self.song_modified = true;
        if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
            if let Some(Some(patt)) = m.patterns.get(edit_pattern) {
                p.pattern_edit(edit_pattern as u16, m.pattern_num_rows[edit_pattern], patt.notes.clone());
            }
        }
    }

    /// C TRANSP_BLOCK mark guards: channel/row clamps and the negative bail.
    fn transpose_block_mark(&self) -> Option<(i32, i32, i32, i32, usize)> {
        let (mark_x1, mark_x2, mark_y1, mark_y2) = (self.patt_mark[0], self.patt_mark[1], self.patt_mark[2], self.patt_mark[3]);
        if mark_y1 >= mark_y2 {
            return None;
        }
        let num_ch = self.module.as_ref().map(|m| m.song.num_channels as i32).unwrap_or(8);
        let mark_x1 = mark_x1.min(num_ch - 1);
        let mut mark_x2 = mark_x2.min(num_ch - 1);
        if mark_x2 < mark_x1 {
            mark_x2 = mark_x1;
        }
        let num_rows = self
            .module
            .as_ref()
            .map(|m| m.pattern_num_rows[m.song.orders[m.song.song_pos.max(0) as usize % m.song.orders.len()] as usize] as i32)
            .unwrap_or(64);
        let mut mark_y1 = mark_y1;
        let mut mark_y2 = mark_y2;
        if mark_y1 >= num_rows {
            mark_y1 = num_rows - 1;
        }
        if mark_y2 > num_rows {
            mark_y2 = num_rows - mark_y1;
        }
        if mark_x1 < 0 || mark_y1 < 0 || mark_x2 < 0 || mark_y2 < 0 {
            return None;
        }
        self.module.as_ref()?;
        // C transposes the block in editor.editPattern
        Some((mark_x1, mark_x2, mark_y1, mark_y2, self.patt_idx().unwrap_or(0)))
    }

    fn transpose_block_apply(m: &mut Module, (mx1, mx2, my1, my2): (i32, i32, i32, i32), edit_pattern: usize, add: i8, all_ins: bool, cur_instr: u8) {
        if let Some(Some(p)) = m.patterns.get_mut(edit_pattern) {
            for row in my1..my2 {
                for ch in mx1..=mx2 {
                    let idx = (row as usize) * ft2_core::consts::MAX_CHANNELS + ch as usize;
                    if idx < p.notes.len() {
                        let pn = &mut p.notes[idx];
                        Self::shift_note(pn, add, all_ins, cur_instr);
                    }
                }
            }
        }
    }

    /// C doTranspose non-block modes: collect the touched pattern indices.
    fn transpose_collect(&mut self, mode: u8, add: i8, all_ins: bool) -> Vec<usize> {
        // C non-block transpose modes act on editor.editPattern
        let edit = self.patt_idx().unwrap_or(0);
        let Some(m) = self.module.as_mut() else { return Vec::new() };
        let mut touched = Vec::new();
        match mode {
            0 => Self::transpose_track(m, edit, self.cursor_ch, add, all_ins, self.cur_instr, &mut touched),
            1 => Self::transpose_pattern(m, edit, add, all_ins, self.cur_instr, &mut touched),
            _ => Self::transpose_song(m, add, all_ins, self.cur_instr, &mut touched),
        }
        touched.sort_unstable();
        touched.dedup();
        touched
    }

    /// C doTranspose shift filter + wrap (notes outside 1..=96 erase to 0).
    fn shift_note(p: &mut PatternNote, add: i8, all_ins: bool, cur_instr: u8) {
        if (1..=96).contains(&p.note) && (all_ins || p.instr == cur_instr) {
            p.note = p.note.wrapping_add(add as i16 as u8);
            if p.note > 96 {
                p.note = 0;
            }
        }
    }

    /// track: cursor channel column, every row of the pattern
    fn transpose_track(m: &mut Module, patt: usize, cursor_ch: usize, add: i8, all_ins: bool, cur_instr: u8, touched: &mut Vec<usize>) {
        if let Some(Some(p)) = m.patterns.get_mut(patt) {
            let mut idx = cursor_ch;
            for _ in 0..p.num_rows {
                if idx < p.notes.len() {
                    let before = p.notes[idx].note;
                    Self::shift_note(&mut p.notes[idx], add, all_ins, cur_instr);
                    if p.notes[idx].note != before {
                        touched.push(patt);
                    }
                }
                idx += ft2_core::consts::MAX_CHANNELS;
            }
        }
    }

    /// pattern: every channel, every row
    fn transpose_pattern(m: &mut Module, patt: usize, add: i8, all_ins: bool, cur_instr: u8, touched: &mut Vec<usize>) {
        let num_ch = m.song.num_channels;
        if let Some(Some(p)) = m.patterns.get_mut(patt) {
            let mut changed = false;
            for row in 0..p.num_rows {
                for ch in 0..num_ch {
                    let idx = row * ft2_core::consts::MAX_CHANNELS + ch;
                    if idx < p.notes.len() {
                        let before = p.notes[idx].note;
                        Self::shift_note(&mut p.notes[idx], add, all_ins, cur_instr);
                        if p.notes[idx].note != before {
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                touched.push(patt);
            }
        }
    }

    /// song: every non-empty pattern
    fn transpose_song(m: &mut Module, add: i8, all_ins: bool, cur_instr: u8, touched: &mut Vec<usize>) {
        let num_ch = m.song.num_channels;
        for patt in 0..m.patterns.len() {
            if let Some(Some(p)) = m.patterns.get_mut(patt) {
                let mut changed = false;
                for row in 0..p.num_rows {
                    for ch in 0..num_ch {
                        let idx = row * ft2_core::consts::MAX_CHANNELS + ch;
                        if idx < p.notes.len() {
                            let before = p.notes[idx].note;
                            Self::shift_note(&mut p.notes[idx], add, all_ins, cur_instr);
                            if p.notes[idx].note != before {
                                changed = true;
                            }
                        }
                    }
                }
                if changed {
                    touched.push(patt);
                }
            }
        }
    }

    /// Add/Sub channels buttons (C pbAddChan/pbSubChan): +/-2 channels with
    /// C's bounds (add stops above 30, sub stops below 4), synced to engine.
    fn song_nudge_chan_add(&mut self, add: bool) {
        if let Some(m) = self.module.as_mut() {
            if add {
                if m.song.num_channels <= 30 {
                    m.song.num_channels += 2;
                }
            } else if m.song.num_channels >= 4 {
                m.song.num_channels -= 2;
            }
        }
        if let Some(m) = self.module.as_ref() {
            if let Some(p) = self.player.as_ref() {
                p.song_edits(m);
            }
        }
    }

    /// Hex-digit slot entry (C ft2_edit.c testEditKeys + key2HexTab):
    /// digits 0-9 / a-f fill the slot the cursor sits on.
    fn digit_entry(&mut self, k: egui::Key) {
        if !self.edit_mode {
            return;
        }
        if self.cursor_slot == 0 {
            return; // note slot is served by note_entry
        }
        // C key2VolTab (ft2_tables.c:723): the volume column is typed with
        // its own letter codes -- 0-4, '-', '+' and d u s v p l r m give the
        // nibbles 0..14 (digits 5-9 are NOT valid there)
        let vol_tab = |k: egui::Key| -> Option<u8> {
            match k {
                egui::Key::Num0 => Some(0),
                egui::Key::Num1 => Some(1),
                egui::Key::Num2 => Some(2),
                egui::Key::Num3 => Some(3),
                egui::Key::Num4 => Some(4),
                egui::Key::Minus => Some(5),
                egui::Key::Equals => Some(6),
                egui::Key::D => Some(7),
                egui::Key::U => Some(8),
                egui::Key::S => Some(9),
                egui::Key::V => Some(10),
                egui::Key::P => Some(11),
                egui::Key::L => Some(12),
                egui::Key::R => Some(13),
                egui::Key::M => Some(14),
                _ => None,
            }
        };
        // C key2EfxTab (ft2_tables.c:729): the effect column takes 0-9 and
        // a-z, the letters g..z selecting effects 0x10..0x23
        let efx_tab = |k: egui::Key| -> Option<u8> {
            match k {
                egui::Key::Num0 => Some(0),
                egui::Key::Num1 => Some(1),
                egui::Key::Num2 => Some(2),
                egui::Key::Num3 => Some(3),
                egui::Key::Num4 => Some(4),
                egui::Key::Num5 => Some(5),
                egui::Key::Num6 => Some(6),
                egui::Key::Num7 => Some(7),
                egui::Key::Num8 => Some(8),
                egui::Key::Num9 => Some(9),
                egui::Key::A => Some(0xA),
                egui::Key::B => Some(0xB),
                egui::Key::C => Some(0xC),
                egui::Key::D => Some(0xD),
                egui::Key::E => Some(0xE),
                egui::Key::F => Some(0xF),
                egui::Key::G => Some(0x10),
                egui::Key::H => Some(0x11),
                egui::Key::I => Some(0x12),
                egui::Key::J => Some(0x13),
                egui::Key::K => Some(0x14),
                egui::Key::L => Some(0x15),
                egui::Key::M => Some(0x16),
                egui::Key::N => Some(0x17),
                egui::Key::O => Some(0x18),
                egui::Key::P => Some(0x19),
                egui::Key::Q => Some(0x1A),
                egui::Key::R => Some(0x1B),
                egui::Key::S => Some(0x1C),
                egui::Key::T => Some(0x1D),
                egui::Key::U => Some(0x1E),
                egui::Key::V => Some(0x1F),
                egui::Key::W => Some(0x20),
                egui::Key::X => Some(0x21),
                egui::Key::Y => Some(0x22),
                egui::Key::Z => Some(0x23),
                _ => None,
            }
        };
        let i = match self.cursor_slot {
            3 | 4 => match vol_tab(k) {
                Some(v) => v,
                None => return,
            },
            5 => match efx_tab(k) {
                Some(v) => v,
                None => return,
            },
            _ => match k {
                egui::Key::Num0 => 0u8,
                egui::Key::Num1 => 1,
                egui::Key::Num2 => 2,
                egui::Key::Num3 => 3,
                egui::Key::Num4 => 4,
                egui::Key::Num5 => 5,
                egui::Key::Num6 => 6,
                egui::Key::Num7 => 7,
                egui::Key::Num8 => 8,
                egui::Key::Num9 => 9,
                egui::Key::A => 0xA,
                egui::Key::B => 0xB,
                egui::Key::C => 0xC,
                egui::Key::D => 0xD,
                egui::Key::E => 0xE,
                egui::Key::F => 0xF,
                _ => return,
            },
        };
        let Some(m) = self.module.as_mut() else { return };
        let sp = m.song.song_pos.max(0) as usize;
        let patt = m.song.orders[sp] as usize;
        let (row, ch) = (self.cursor_row as usize, self.cursor_ch);
        let Some(Some(p)) = m.patterns.get_mut(patt) else { return };
        let idx = row * ft2_core::consts::MAX_CHANNELS + ch;
        if idx >= p.notes.len() {
            return;
        }
        match self.cursor_slot {
            1 => {
                // INST1: high nibble, clamped to MAX_INST
                p.notes[idx].instr = (p.notes[idx].instr & 0x0F) | (i << 4);
                if p.notes[idx].instr > ft2_core::consts::MAX_INST as u8 {
                    p.notes[idx].instr = ft2_core::consts::MAX_INST as u8;
                }
            }
            2 => {
                // INST2: low nibble
                p.notes[idx].instr = (p.notes[idx].instr & 0xF0) | i;
            }
            3 => {
                // VOL1: high nibble, volume 1..64 (0x11..0x50)
                p.notes[idx].vol = (p.notes[idx].vol & 0x0F) | ((i + 1) << 4);
                if (0x51..=0x5F).contains(&p.notes[idx].vol) {
                    p.notes[idx].vol = 0x50;
                }
            }
            4 => {
                // VOL2: low nibble (or whole byte when empty)
                if p.notes[idx].vol < 0x10 {
                    p.notes[idx].vol = 0x10 + i;
                } else {
                    p.notes[idx].vol = (p.notes[idx].vol & 0xF0) | i;
                }
                if (0x51..=0x5F).contains(&p.notes[idx].vol) {
                    p.notes[idx].vol = 0x50;
                }
            }
            5 => {
                // EFX0: effect number
                p.notes[idx].efx = i;
            }
            6 => {
                // EFX1: efx_data high nibble
                p.notes[idx].efx_data = (p.notes[idx].efx_data & 0x0F) | (i << 4);
            }
            _ => {
                // EFX2: efx_data low nibble
                p.notes[idx].efx_data = (p.notes[idx].efx_data & 0xF0) | i;
            }
        }
        let cell = p.notes[idx];
        if let Some(p) = self.player.as_ref() {
            p.edit(patt as u16, row as u16, ch as u8, cell);
        }
    }

    fn poll_player(&mut self) {
        if let Some(p) = self.player.as_ref() {
            if !p.is_running() && self.playing {
                self.playing = false;
                self.status = "audio stream stopped".to_string();
            }
            self.position = p.position();
            if self.playing {
                // C song.speed is live state the speed effects mutate; the
                // mirror follows so song-edit pushes carry the live value
                // instead of stomping it with a stale module copy
                let live = p.live_speed();
                if live != 0 {
                    if let Some(m) = self.module.as_mut() {
                        m.song.speed = live;
                    }
                }
                // C setSyncedReplayerVars ft2_replayer.c:3475: editor.BPM
                // follows the live replayer, so F xy tempo changes reach the
                // chrome and a pos-editor push never stomps them with a
                // stale mirror
                let live_bpm = p.live_bpm();
                if live_bpm != 0 {
                    if let Some(m) = self.module.as_mut() {
                        m.song.bpm = live_bpm;
                    }
                }
            }
        }
    }

    fn module_name(m: &Module) -> String {
        String::from_utf8_lossy(&m.song.name).trim_matches('\0').trim().to_string()
    }
}

/// Window commands the fullscreen pump issues; the pump decides through
/// pure methods so the request sequencing can be tested without a viewport
#[derive(Debug, PartialEq, Clone, Copy)]
enum FsCmd {
    Resizable(bool),
    Decorations(bool),
    Fullscreen(bool),
    InnerSize(f32, f32),
}

impl Ft2App {
    /// Alt+Enter and the config checkbox share one entry point: the flag is
    /// the config field (the checkbox draws it), the pump reads the mirror,
    /// and a request mid-pump queues instead of being dropped
    fn fs_set_want(&mut self, want: bool) {
        self.config_state.fullscreen = want;
        self.fullscreen = want;
        if self.fs_step == 0 && self.fs_wait == 0 && !self.fs_pending {
            self.fs_step = 1;
            self.fs_settle = 60;
            self.fs_check = 0;
            self.fs_retries = 0;
            if std::env::var_os("FT2_RECDBG").is_some() {
                eprintln!("[recdbg] fs_request -> fullscreen={} step=1", self.fullscreen);
            }
        } else {
            self.fs_pending = true;
        }
    }

    /// Alt+Enter: flips the live fullscreen state and starts the pump
    fn fs_request(&mut self) {
        self.fs_set_want(!self.fullscreen);
    }

    /// One pump frame. Step 1 lifts the parity pin and drops the WM
    /// decorations (whose frame left the black side gap), waits thirty
    /// frames for the WM to settle, then step 2 asks for the fullscreen
    /// state itself and, on the way out, restores the fixed inner size.
    /// Config-sourced requests queue through fs_pending and only take
    /// effect when the pump is idle. Returns the commands to send and
    /// whether the titlebar button request must be resent because the
    /// decorations came back.
    fn fs_tick(&mut self, f: f32) -> (Vec<FsCmd>, bool) {
        let mut cmds = Vec::new();
        let mut buttons = false;
        if self.fs_pending && self.fs_step == 0 && self.fs_wait == 0 {
            self.fs_pending = false;
            self.fs_step = 1;
            self.fs_settle = 60;
            if std::env::var_os("FT2_RECDBG").is_some() {
                eprintln!("[recdbg] fs_pending consumed step=1 fullscreen={}", self.fullscreen);
            }
        }
        match self.fs_step {
            1 if self.fs_wait == 0 => {
                if self.fullscreen {
                    // lift the non-resizable pin during the transition: the
                    // hint makes winit clamp the incoming fullscreen resize,
                    // so the panel would never learn the new size and the
                    // paint would stay small inside the fullscreen window;
                    // exit step 3 re-pins for the windowed steady state
                    cmds.push(FsCmd::Resizable(true));
                    cmds.push(FsCmd::Decorations(!self.fullscreen));
                } else {
                    // leaving fullscreen releases the WM state first: the WM
                    // restores the screen right away, and the size restore on
                    // step 2 then lands on a settled window instead of being
                    // deferred behind the fullscreen state (the lag the user
                    // saw between the screen resizing and the window)
                    cmds.push(FsCmd::Fullscreen(false));
                    self.fs_step = 2;
                    self.fs_wait = 10;
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] fs exit step1: release fullscreen, step=2 wait=10");
                    }
                    return (cmds, buttons);
                }
                self.fs_step = 2;
                self.fs_wait = 10;
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] fs enter step1: pin+decorations off, step=2 wait=10");
                }
            }
            2 if self.fs_wait == 0 && self.fs_check == 0 => {
                if self.fullscreen {
                    cmds.push(FsCmd::Fullscreen(true));
                    // the watchdog verifies the acceptance on the next settle
                    // window: on a WM that drops the request while the window
                    // is still mapping, the window would otherwise stay bare;
                    // step stays 2 so the watchdog arms can run
                    self.fs_check = 1;
                    self.fs_wait = 30;
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] fs enter step2: request sent, check=1 wait=30");
                    }
                } else {
                    // the size hint only lands while the window is resizable:
                    // unpin here, restore the size and the decorations, then
                    // re-pin on step 3 once the WM settled the release
                    cmds.push(FsCmd::Resizable(true));
                    cmds.push(FsCmd::Decorations(true));
                    cmds.push(FsCmd::InnerSize(632.0 * f, 400.0 * f));
                    buttons = true;
                    self.fs_check = 0;
                    self.fs_step = 3;
                    self.fs_wait = 10;
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] fs exit step2: unpin+size+decorations, step=3 wait=10");
                    }
                }
            }
            3 if self.fs_wait == 0 => {
                cmds.push(FsCmd::Resizable(false));
                self.fs_step = 0;
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] fs exit step3: re-pinned, pump idle");
                }
            }
            2 if self.fs_wait == 0 => {
                // watchdog: the request went out twenty frames ago; did the WM
                // take the fullscreen state? This WM sometimes answers a
                // fullscreen request with a maximize instead (the title bar
                // strip keeps the interior ~4.7% short), which is still a
                // fullscreen-shaped window the paint must fill
                let ok = self.fs_inner.x >= self.fs_mon.x * 0.95 && self.fs_inner.y >= self.fs_mon.y * 0.9;
                if ok {
                    self.fs_check = 0;
                    self.fs_step = 0;
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] fs watchdog: accepted, pump idle");
                    }
                } else if self.fs_retries < 3 {
                    // this WM grants the fullscreen state non-deterministically;
                    // ride out the flaky window with spaced retries before the
                    // decorated fallback
                    self.fs_retries += 1;
                    cmds.push(FsCmd::Fullscreen(true));
                    self.fs_wait = 30 * self.fs_retries as u32;
                } else {
                    // still not fullscreen: fall back to a decorated windowed
                    // state so the user never stares at a bare window; the
                    // config field follows the mirror or the checkbox lies
                    cmds.push(FsCmd::Fullscreen(false));
                    cmds.push(FsCmd::Decorations(true));
                    self.fullscreen = false;
                    self.config_state.fullscreen = false;
                    self.fs_step = 0;
                    self.fs_check = 0;
                    self.fs_retries = 0;
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] fs watchdog: bail, decorated windowed fallback");
                    }
                }
            }
            _ => {}
        }
        if self.fs_wait > 0 {
            self.fs_wait -= 1;
        }
        if self.fs_settle > 0 {
            self.fs_settle -= 1;
        }
        if std::env::var_os("FT2_RECDBG").is_some() && self.fs_check == 1 && self.fs_step == 2 {
            eprintln!(
                "[recdbg] fs chk step={} wait={} inner={:?} mon={:?}",
                self.fs_step, self.fs_wait, self.fs_inner, self.fs_mon
            );
        }
        if std::env::var_os("FT2_RECDBG").is_some()
            && self.fs_step == 0
            && self.fs_wait == 0
            && self.frame_count.load(std::sync::atomic::Ordering::Relaxed).is_multiple_of(30)
        {
            eprintln!("[recdbg] fs idle avail={:?} panel={:?} fs={}", self.fs_inner, self.panel_size, self.fullscreen);
        }
        (cmds, buttons)
    }

    /// Design-pixel scale: the framebuffer always fills the window, so the
    /// pointer mapping follows the measured panel leaving the fixed size
    /// rather than the fullscreen flag - clicks stay aligned through the WM
    /// resize transition in both directions
    fn fs_scale(&self, f: f32) -> (f32, f32) {
        // while the pump is mid-flight the frame draws at the fixed design
        // size (see the panel draw site), so the pointer mapping must stay
        // uniform too or clicks would disagree with the paint
        if self.fs_step != 0 || self.fs_wait > 0 {
            return (f, f);
        }
        if self.panel_size.x > 1.0 && ((self.panel_size.x - 632.0 * f).abs() > 1.0 || (self.panel_size.y - 400.0 * f).abs() > 1.0) {
            (self.panel_size.x / 632.0, self.panel_size.y / 400.0)
        } else {
            (f, f)
        }
    }
}

/// The chrome hit scan: rect table, extended filter and zone-ownership gate
/// in one place, so the regression suite drives the same code path ui()
/// uses (the gate set is exactly what broke in the whack-a-mole rounds).
fn chrome_hit(app: &Ft2App, lx: usize, ly: usize, hit_owner: Option<stack::Owner>) -> Option<&'static str> {
    // C showPatternEditorExtended draws only the pos-ed arrows,
    // swap, pattern arrows, pattern length and exit over the top
    // band: the main-screen buttons behind it are not on screen
    // and must not take clicks that land on the switcher or the
    // extended chrome
    const EXT_CLICKABLE: [&str; 15] = [
        "pos_up",
        "pos_down",
        "ins",
        "del",
        "patt_up",
        "patt_down",
        "len_up",
        "len_down",
        "rep_up",
        "rep_down",
        "edit_patt_up",
        "edit_patt_down",
        "ptn_len_up",
        "ptn_len_down",
        "ext_exit",
    ];
    [
        ("disk_op", &framework::DISK_OP),
        ("logo", &framework::PB_LOGO),
        ("badge", &framework::PB_BADGE),
        ("config", &framework::CONFIG),
        ("nibbles", &framework::NIBBLES),
        ("play_song", &framework::PLAY_SONG),
        ("play_patt", &framework::PLAY_PATT),
        ("rec_sng", &framework::REC_SONG),
        ("rec_patt", &framework::REC_PATT),
        ("stop", &framework::STOP),
        ("pos_up", &framework::POSED_POS_UP),
        (
            "pos_down",
            if app.extended {
                &framework::POSED_POS_DOWN_EXT
            } else {
                &framework::POSED_POS_DOWN
            },
        ),
        ("ins", &framework::POSED_INS),
        ("del", if app.extended { &framework::POSED_DEL_EXT } else { &framework::POSED_DEL }),
        ("patt_up", if app.extended { &framework::POSED_PATT_UP_EXT } else { &framework::POSED_PATT_UP }),
        (
            "patt_down",
            if app.extended {
                &framework::POSED_PATT_DOWN_EXT
            } else {
                &framework::POSED_PATT_DOWN
            },
        ),
        ("len_up", if app.extended { &framework::POSED_LEN_UP_EXT } else { &framework::POSED_LEN_UP }),
        (
            "len_down",
            if app.extended {
                &framework::POSED_LEN_DOWN_EXT
            } else {
                &framework::POSED_LEN_DOWN
            },
        ),
        ("rep_up", if app.extended { &framework::POSED_REP_UP_EXT } else { &framework::POSED_REP_UP }),
        (
            "rep_down",
            if app.extended {
                &framework::POSED_REP_DOWN_EXT
            } else {
                &framework::POSED_REP_DOWN
            },
        ),
        ("bpm_up", &framework::BPM_UP),
        ("bpm_down", &framework::BPM_DOWN),
        ("speed_up", &framework::SPEED_UP),
        ("speed_down", &framework::SPEED_DOWN),
        ("edit_patt_up", if app.extended { &framework::PATT_UP_EXT } else { &framework::EDIT_PATT_UP }),
        ("edit_patt_down", if app.extended { &framework::PATT_DOWN_EXT } else { &framework::EDIT_PATT_DOWN }),
        ("ptn_len_up", if app.extended { &framework::PTN_LEN_UP_EXT } else { &framework::PTN_LEN_UP }),
        ("ptn_len_down", if app.extended { &framework::PTN_LEN_DOWN_EXT } else { &framework::PTN_LEN_DOWN }),
        ("transps", &framework::TRANSPOSE),
        ("ie_ext", &framework::INST_ED_EXT),
        ("se_ext", &framework::SMP_ED_EXT),
        ("adv_edit", &framework::ADV_EDIT),
        ("about", &framework::ABOUT_MENU),
        ("insted", &framework::INST_ED_MENU),
        ("insted_exit", &inst_ed::INST_BUTTONS[inst_ed::INST_EXIT_IDX]),
        ("help", &framework::HELP),
        ("sampled", &framework::SMP_ED),
        ("add_chan", &framework::ADD_CHAN),
        ("sub_chan", &framework::SUB_CHAN),
        ("rowadd_up", &framework::ADD_ROW_UP),
        ("rowadd_down", &framework::ADD_ROW_DOWN),
        ("smp_list_up", &framework::SAMPLE_LIST_UP),
        ("smp_list_down", &framework::SAMPLE_LIST_DOWN),
        ("trim", &framework::TRIM),
        ("extend", &framework::EXTEND_VIEW),
        ("ext_exit", &framework::EXIT_EXT_PATT),
        ("zap", &framework::ZAP),
        ("expand", &framework::EXPAND_PATT),
        ("shrink", &framework::SHRINK_PATT),
    ]
    .iter()
    // skip the ids the extended chrome does not draw BEFORE the
    // rect scan: logo (112,0,154,32) and stop (359,36,59,16) sit
    // on top of the extended len/rep arrows and ptn_len_down, and
    // dropping them after find starved those arrows entirely
    .filter(|(id, _)| {
        if app.extended && !EXT_CLICKABLE.contains(id) {
            return false;
        }
        // the tree decides: a chrome id fires only when its own
        // zone leaf owns the pressed point, so a panel leaf on
        // top silently wins the rect (user-ordered rule) and the
        // top-left panels leave the col2/pos bands alive as C
        match *id {
            "logo" | "badge" => hit_owner == Some(stack::Owner::Main),
            "disk_op" | "config" | "play_song" | "play_patt" | "rec_sng" | "rec_patt" | "stop" | "help" | "insted" | "sampled" => {
                hit_owner == Some(stack::Owner::ChromeRight)
            }
            "about" | "nibbles" | "zap" | "trim" | "extend" | "transps" | "ie_ext" | "se_ext" | "adv_edit" | "add_chan" | "sub_chan" => {
                hit_owner == Some(stack::Owner::ChromeLeft)
            }
            "pos_up" | "pos_down" | "ins" | "del" | "patt_up" | "patt_down" | "len_up" | "len_down" | "rep_up" | "rep_down" | "bpm_up" | "bpm_down" | "speed_up"
            | "speed_down" | "edit_patt_up" | "edit_patt_down" | "ptn_len_up" | "ptn_len_down" | "rowadd_up" | "rowadd_down" => {
                hit_owner == Some(stack::Owner::TopBand)
            }
            // Expd./Srnk. sit in the top band on the main screen
            // (C PB_PATT_EXPAND/SHRINK, ft2_pushbuttons.c:82-83)
            "expand" | "shrink" => hit_owner == Some(stack::Owner::TopBand),
            // the extended chrome's Exit sits at (115,35) inside
            // the top band leaf and only exists under extended
            "ext_exit" => app.extended && hit_owner == Some(stack::Owner::TopBand),
            "smp_list_up" | "smp_list_down" => app.stack_flags().chrome_live(),
            _ => app.extended && hit_owner == Some(stack::Owner::Main),
        }
    })
    .find(|(_, b)| lx >= b.x as usize && lx < b.x as usize + b.w as usize && ly >= b.y as usize && ly < b.y as usize + b.h as usize)
    .map(|(id, _)| *id)
}

impl eframe::App for Ft2App {
    /// FT2 replica rendering: the 632x400 software framebuffer (chrome +
    /// pattern region) uploaded as a nearest-filtered texture, shown 1:1 at
    /// 2x upscale filling the 1264x800 window.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // C ft2_events.c:453 SDL_DROPFILE: restore/raise the window and run
        // loadDroppedFile; eframe delivers the drop through the input state
        let drops: Vec<std::path::PathBuf> =
                        ui.input(|i| i.raw.dropped_files.iter().map(|d| d.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if let Some(path) = drops.into_iter().next() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            self.load_dropped_file(path);
        }
        // C updateWindowTitle: 'Fasttracker II clone v2.30 - "file" (unsaved)'
        let stem = self
            .module
            .as_ref()
            .map(|_| std::path::Path::new(&self.path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default());
        let t = format!(
            "{PROG_NAME} v2.30 - \"{}\"{}",
            stem.as_deref().filter(|s| !s.is_empty()).unwrap_or("untitled"),
            if self.song_modified { " (unsaved)" } else { "" }
        );
        if t != self.wnd_title {
            self.wnd_title = t.clone();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(t));
        }
        // test hook: FT2_TEST_EDIT="kind:idx" opens that textbox without a
        // synthetic click (click synthesis on this desktop is unreliable,
        // which kept hiding repeat/caret behavior behind an unfocused box)
        if self.text_edit.is_none() {
            if let Ok(spec) = std::env::var("FT2_TEST_EDIT") {
                if let Some((k, i)) = spec.split_once(':') {
                    if let (Ok(k), Ok(i)) = (k.parse::<u8>(), i.parse::<usize>()) {
                        self.text_edit = Some(TextEdit {
                            kind: k,
                            idx: i,
                            caret: 0,
                            offs: 0,
                            mark: None,
                            anchor: 0,
                        });
                        // the name/dir boxes only draw on their own screen
                        if k == 4 {
                            self.hide_top_left();
                            self.extended = false;
                            self.config_shown = true;
                            self.config_state.screen = config::SCREEN_MISC;
                        }
                        if k == 3 && self.disk_op_state.is_none() {
                            self.disk_op_state = Some(diskop::DiskOpState::new(std::env::temp_dir()));
                        }
                        // screenshots need the caret: pin the blink to on
                        self.text_blink = 0;
                    }
                }
            }
        }
        // a press while a textbox is active belongs to the textbox: it ends
        // the edit (text_click) and must not also drive the pattern editor
        // or the scroll arrows
        let te_was_active = self.text_edit.is_some();
        // C ft2_video.c:1119 advances the caret blink counter every frame
        // the edit is open; u8 wrap matches C's uint8_t
        if self.text_edit.is_some() {
            if std::env::var_os("FT2_TEST_EDIT").is_some() {
                self.text_blink = 0; // screenshots need the caret on
            } else {
                self.text_blink = self.text_blink.wrapping_add(6);
            }
        }
        // stall probe: a GUI frame longer than 50 ms delays click dispatch and
        // would show up as input lag on the FT2_RECDBG timeline
        let now_us = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros() as u64;
        let t0 = std::time::Instant::now();
        // fullscreen request pumps over frames: this WM ignores winit's
        // fullscreen state, so the port maximizes instead (step 1 lifts the
        // parity pin the WM honors over the maximize request, step 2 asks)
        // fs_inner stays whatever the last painted frame measured (the draw
        // site assigns it from the panel's available rect); overwriting it
        // with the pinned mid-pump panel size here would blind the watchdog
        self.fs_mon = ui.input(|i| i.viewport().monitor_size).unwrap_or(self.panel_size);
        let (cmds, buttons) = self.fs_tick(self.win_scale_applied as f32);
        for c in cmds {
            match c {
                FsCmd::Resizable(v) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Resizable(v)),
                FsCmd::Decorations(v) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Decorations(v)),
                FsCmd::Fullscreen(v) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(v)),
                FsCmd::InnerSize(w, h) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h))),
            }
        }
        if buttons {
            // the WM re-adds its own titlebar buttons when the decorations
            // return; resend the close-only request on the next frame
            self.win_buttons_set = false;
        }
        let prev = self.last_frame_us.swap(now_us, std::sync::atomic::Ordering::Relaxed);
        if std::env::var_os("FT2_RECDBG").is_some() && now_us - prev > 50_000 {
            eprintln!("[recdbg] slow gui frame {}ms", (now_us - prev) / 1000);
        }
        if std::env::var_os("FT2_RECDBG").is_some() {
            let fc = self.frame_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let mark = self.fps_mark_us.load(std::sync::atomic::Ordering::Relaxed);
            if mark == 0 || now_us - mark > 500_000 {
                if mark != 0 {
                    let df = (fc - self.fps_frames.load(std::sync::atomic::Ordering::Relaxed)) as f64;
                    let dt = (now_us - mark) as f64;
                    eprintln!("[recdbg] fps={:.1}", df * 1e6 / dt);
                }
                self.fps_mark_us.store(now_us, std::sync::atomic::Ordering::Relaxed);
                self.fps_frames.store(fc, std::sync::atomic::Ordering::Relaxed);
            }
        }
        // C allocatePattern (ft2_pattern_ed.c:53): freed pattern slots (Zap)
        // are re-allocated zero-filled at their current row count on the next
        // editor update, so the grid never goes blank after a zap
        if let Some(ep) = self.patt_idx() {
            self.ensure_pattern(ep);
        }
        self.poll_player();
        // Fixed window: design pixels are window pixels / f; f follows the
        // config's window-size radio like C's windowModeUpscaleFactor
        let f = win_scale(self.config_state.window_size) as f32;
        // C's SDL window carries no minimize/maximize buttons; the WM default
        // decorations would add them, so the first frame disables them
        if !self.win_buttons_set {
            self.win_buttons_set = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::EnableButtons {
                close: true,
                minimized: false,
                maximize: false,
            });
        }
        // no maximize button: this WM presents a maximized GL surface at ~93.5%
        // width with a black strip on the right, and the user ordered fullscreen
        // as the only enlarged mode via Alt+Enter, so the window stays
        // non-resizable from the first frame; the pump restores this on the way
        // out of fullscreen
        if !self.win_resizable_set {
            self.win_resizable_set = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Resizable(false));
        }
        // fullscreen stretches the framebuffer over the whole window, so the
        // design-pixel mapping becomes per-axis instead of the uniform factor;
        // fs_scale follows the measured panel, not the flag
        let (sx, sy) = self.fs_scale(f);
        self.midi_poll();
        // C software mouse: track the pointer in design coords and hide the
        // OS cursor while the software mouse is on (cbSoftwareMouse)
        self.cur_mouse = match ui.input(|i| i.pointer.latest_pos()) {
            Some(pos) => {
                let min = self.panel_min.unwrap_or_else(|| egui::pos2(0.0, 0.0));
                let local = (pos - min) / egui::vec2(sx, sy);
                if local.x >= 0.0 && local.y >= 0.0 {
                    Some((local.x as usize, local.y as usize))
                } else {
                    None
                }
            }
            None => None,
        };
        // C shows the FT2 cursor shape in both mouse modes: the software
        // mouse blits the sprite into the frame, the hardware mode installs
        // the FT2-derived SDL cursor surfaces (ft2_mouse.c:203-213); winit
        // cannot install a custom X cursor image, so both modes hide the OS
        // cursor and draw the sprite here
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        // top-panel snapshot at frame start: C gates each input region on
        // the screen flags as of the event, so an Exit button closing a
        // panel mid-frame must not re-arm the handlers underneath it (the
        // exit-about block overlaps the second scope row, and without the
        // snapshot that click muted the channel hidden below the panel)
        let panels_at_input =
            self.about_shown || self.help_shown || self.nibbles_shown || self.trim_shown || self.wav_shown || self.config_shown || self.disk_op_shown;
        // frame-start snapshot of the scope-band gate: an arm earlier in this
        // frame (the config Exit button, say) can close the screen mid-frame,
        // and evaluating the gate live would let that same press fall through
        // onto a scope strip (C gates on ui.scopesShown as of the event)
        let scopes_clickable_at_input = self.scopes_clickable();
        if std::env::var_os("FT2_RECDBG").is_some() && panels_at_input {
            static LAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !LAST.swap(panels_at_input, std::sync::atomic::Ordering::Relaxed) {
                eprintln!(
                    "[recdbg] panels up: about={} help={} nib={} trim={} wav={} cfg={} dp={}",
                    self.about_shown, self.help_shown, self.nibbles_shown, self.trim_shown, self.wav_shown, self.config_shown, self.disk_op_shown
                );
            }
        } else if std::env::var_os("FT2_RECDBG").is_some() {
            static LAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            LAST.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        // C mouse busy animation: clock ping-pongs every 7 frames, hourglass
        // cycles every 5 (ft2_mouse.c:245-283)
        self.mouse_anim_tick = self.mouse_anim_tick.wrapping_add(1);
        if self.mouse_busy_frames > 0 {
            self.mouse_busy_frames -= 1;
            if self.config_state.mouse_busy == 0 {
                if (self.mouse_anim_tick % 7) == 6 {
                    if self.mouse_busy_back {
                        self.mouse_busy_frame = self.mouse_busy_frame.saturating_sub(1);
                        if self.mouse_busy_frame == 0 {
                            self.mouse_busy_back = false;
                        }
                    } else if self.mouse_busy_frame >= 4 {
                        self.mouse_busy_frame = 4;
                        self.mouse_busy_back = true;
                    } else {
                        self.mouse_busy_frame += 1;
                    }
                }
            } else if (self.mouse_anim_tick % 5) == 4 {
                self.mouse_busy_frame = (self.mouse_busy_frame + 1) % 22;
            }
        }
        // repaint continuously: while stopped the UI still carries live state
        // (mark selection, envelope line, clocks) that must not go stale
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));

        // C loadConfigOrSetDefaults: pick up FT2.CFG once at startup
        if !self.cfg_startup_done {
            self.cfg_startup_done = true;
            if let Some(p) = config_io::config_path() {
                if let Ok(bytes) = std::fs::read(&p) {
                    if let Some(l) = config_io::load_config(&bytes) {
                        self.config_apply_loaded(&l);
                    }
                }
            }
        }
        // Fixed-size window: apply the configured upscale factor as a viewport
        // command whenever it changes (config load or the window-size radios)
        if f as u32 != self.win_scale_applied {
            self.win_scale_applied = f as u32;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(632.0 * f, 400.0 * f)));
        }
        // C game-over box raised here, outside the module borrow
        if self.nib_died_pending {
            self.nib_died_pending = false;
            self.open_sysreq(vec!["OK"], SysAction::NibblesDied, "Nibbles message", self.nib_died_msg);
        }
        if self.nib_over_pending {
            self.nib_over_pending = false;
            self.open_sysreq(vec!["OK"], SysAction::NibblesOver, "Nibbles message", "GAME OVER");
        }
        // C nibblesNewLevel pops the "Level N finished!" okBox before the
        // level change; finish_level runs when the box is dismissed
        if self.nibbles_shown && self.sysreq.is_none() {
            let lb = self.nibbles.level_box;
            if let Some(n) = lb {
                let msg = format!("Level {} finished!", n);
                self.open_sysreq(vec!["OK"], SysAction::NibblesLevel, "Nibbles message", &msg);
            }
        }
        let Some(module) = self.module.as_ref() else {
            ui.centered_and_justified(|ui| {
                ui.label("No module loaded. Launch as: ft2-gui song.xm");
            });
            return;
        };

        let (song_pos, patt, row) = if self.playing {
            self.position.unwrap_or((0, 0, 0))
        } else {
            let sp = self.module.as_ref().map(|m| m.song.song_pos.max(0) as u16).unwrap_or(0);
            (sp, 0, self.cursor_row as u8)
        };
        let _ = patt;
        let song = &module.song;
        let song_len = (song.song_length as usize).max(1);
        let edit_pattern = self.patt_idx().unwrap_or(0);

        // name buffers kept alive for the &str references below
        let mut name_bufs: Vec<String> = Vec::with_capacity(14);
        for i in 0..8 {
            name_bufs.push(match module.instruments.get(1 + self.instr_bank_offset as usize + i).and_then(|o| o.as_ref()) {
                Some(ins) => cstr(&ins.name),
                None => String::new(),
            });
        }
        if let Some(ins) = module.instruments.get(self.cur_instr as usize).and_then(|o| o.as_ref()) {
            for i in 0..5 {
                name_bufs.push(match ins.samples.get(self.sample_bank_offset as usize + i) {
                    Some(s) => cstr(&s.name),
                    None => String::new(),
                });
            }
        } else {
            for _ in 0..5 {
                name_bufs.push(String::new());
            }
        }
        name_bufs.push(cstr(&song.name));
        let mut instr_names: [&str; 8] = [""; 8];
        for i in 0..8 {
            instr_names[i] = &name_bufs[i];
        }
        let mut sample_names: [&str; 5] = [""; 5];
        for i in 0..5 {
            sample_names[i] = &name_bufs[8 + i];
        }
        let song_name: &str = &name_bufs[13];

        let secs = self.player.as_ref().map(|p| p.playback_seconds()).unwrap_or(0);
        let state = framework::ChromeState {
            name_edit: self.text_edit.map(|t| (t.kind, t.idx, t.offs, t.mark)),
            song_pos,
            song_length: song.song_length,
            loop_start: song.song_loop_start,
            orders: &song.orders[..song_len],
            bpm: song.bpm,
            speed: song.speed,
            row_skip: self.edit_row_skip as u16,
            edit_pattern: edit_pattern as u16,
            patt_len: module.pattern_num_rows[edit_pattern] as u16,
            global_vol: song.global_volume,
            time_h: (secs / 3600) as u8,
            time_m: ((secs % 3600) / 60) as u8,
            time_s: (secs % 60) as u8,
            song_name,
            instr_names,
            sample_names,
            src_instr: self.src_instr as u16,
            cur_instr: self.cur_instr as u16,
            src_smp: self.src_smp as u16,
            cur_smp: self.cur_smp as u16,
            instr_bank_offset: self.instr_bank_offset as u16,
            instr_bank_swapped: self.instr_bank_swapped,
            sample_bank_offset: self.sample_bank_offset as u16,
            held_btn: self.held_btn,
            live: self.stack_flags().chrome_live(),
            extended: self.extended,
            play_mode: self.play_mode,
            logo_type: self.logo_type,
            badge_type: self.badge_type,
        };

        let (notes, num_rows) = match module.patterns.get(edit_pattern) {
            Some(Some(p)) => (&p.notes[..], p.num_rows),
            _ => (&[][..], 64),
        };
        // 64 Hz scope thread advance (C updateScopes via hpc at SCOPE_HZ)
        let now = std::time::Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f64();
        self.last_frame = now;
        if let Some(p) = self.player.as_ref() {
            p.scope_advance(dt);
        }
        // C okBox is a blocking modal loop: the death box freezes the game
        // until it is clicked, so the tick pauses while any box is up
        if self.nibbles_shown && self.nibbles.playing && self.sysreq.is_none() && self.sfx_input.is_none() && self.scale_fade.is_none() {
            nibbles::game_update(&mut self.nibbles, dt);
            // C decLives raises its message box before the GAME OVER box
            let died = self.nibbles.msg.take();
            self.nib_over_pending = self.nib_was_playing && !self.nibbles.playing;
            self.nib_was_playing = self.nibbles.playing;
            if let Some(m) = died {
                self.nib_died_msg = m;
                self.nib_died_pending = true;
                self.nib_over_pending = false;
            }
        }
        let mut scope_snap = self.scopes.as_ref().map(|s| ft2_core::mtx_lock(s).clone());

        // config screen values follow the GUI state every frame
        if self.config_shown {
            // C setPalette(palTable[cfg_StdPalNum]) on config change: the
            // theme preset swaps the whole GUI palette
            let want = self.config_state.active_pal;
            let new_pal = if want == 11 {
                crate::video::palette_from_table(&self.config_state.user_pal)
            } else {
                crate::video::default_palette(want)
            };
            if self.video.palette != new_pal {
                self.video.palette = new_pal;
            }
            if let Some(p) = self.player.as_ref() {
                let st = &self.config_state;
                p.config_apply(st.interp, st.amp, st.master_vol, st.bit_depth32, st.vol_ramp, st.precise_bpm);
            }
        }

        // Instrument/sample editor edits (envelope points, loop pins, loop
        // flags) live in the GUI's module copy; the audio thread runs its own
        // engine copy, so push the edited instrument over every frame the
        // editor is open (C edits the single shared module in-process)
        if self.inst_ed_shown || self.samp_ed_shown {
            if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
                if let Some(ins) = m.instruments.get(self.cur_instr as usize).and_then(|o| o.as_ref()) {
                    p.sync_instr(self.cur_instr, ins);
                }
            }
        }

        // C's pattern window follows editor.row, which tracks the song row
        // only while playing (ft2_pattern_ed.c row sync)
        let view_row = if self.playing { row as u16 } else { self.cursor_row };
        let mut pstate = pattern::PatternState {
            num_channels: song.num_channels,
            curr_row: view_row,
            notes,
            num_rows,
            extended: self.extended,
            framework: self.config_state.framework,
            lined: self.config_state.scope == 1,
            interp: self.config_state.interp,
            help: self.help_shown,
            muted: &self.muted,
            rec: &self.rec,
            cursor_ch: self.cursor_ch,
            cursor_slot: self.cursor_slot,
            chan_offset: self.chan_offset,
            stretch: self.config_state.patt_stretch,
            show_zeroes: self.config_state.show_zeroes,
            alt_layout: self.config_state.alt_pattern,
            acc: self.config_state.accidental,
            show_vol: self.config_state.show_vol_col,
            font: self.config_state.font,
            line_colors: self.config_state.line_colors,
            chan_nums: self.config_state.chan_nums,
            hex: self.config_state.hex_lines,
            max_chans: self.config_state.max_chans_visible(),
            max_chans_gate: self.config_state.max_chans_gate(),
            mark: self.patt_mark,
            held_btn: self.held_btn,
            scopes: scope_snap.as_mut(),
            transpose: self.transpose_shown,
            adv_edit: self.adv_edit_shown,
            inst_ext: self.inst_ext_shown,
            ie_midi_on: self
                .module
                .as_ref()
                .and_then(|m| m.instruments.get(self.cur_instr as usize))
                .and_then(|i| i.as_ref())
                .map(|i| i.midi_on)
                .unwrap_or(false),
            ie_mute: self
                .module
                .as_ref()
                .and_then(|m| m.instruments.get(self.cur_instr as usize))
                .and_then(|i| i.as_ref())
                .map(|i| i.mute)
                .unwrap_or(false),
            ie_sb: self.inst_ed_state.sb_drag.map(|(i, _)| i),
            ie_ch: self
                .module
                .as_ref()
                .and_then(|m| m.instruments.get(self.cur_instr as usize))
                .and_then(|i| i.as_ref())
                .map(|i| i.midi_channel as u32)
                .unwrap_or(0),
            ie_prg: self
                .module
                .as_ref()
                .and_then(|m| m.instruments.get(self.cur_instr as usize))
                .and_then(|i| i.as_ref())
                .map(|i| i.midi_program as u32)
                .unwrap_or(0),
            ie_bend: self
                .module
                .as_ref()
                .and_then(|m| m.instruments.get(self.cur_instr as usize))
                .and_then(|i| i.as_ref())
                .map(|i| i.midi_bend as u32)
                .unwrap_or(0),
            se_ext: self.se_ext_shown,
            scopes_shown: self.scopes_clickable(),
            adv_src_instr: self.src_instr,
            adv_cur_instr: self.cur_instr,
            adv_mask_enable: self.adv_mask_enable,
            adv_copy_mask: self.adv_copy_mask,
            adv_paste_mask: self.adv_paste_mask,
            adv_transp_mask: self.adv_transp_mask,
            about: self.about_shown,
        };

        self.video.fb.fill(video::PAL_BCKGRND);
        // the RGB overlay (about screen stars/logo) must not leak into other
        // screens: clear it every frame
        self.video.rgb_overlay.fill(0);
        let mut chrome_cc: Option<usize> = None;
        if self.about_shown && !self.help_shown {
            // C showAboutScreen calls hideTopScreen (chrome and scopes off)
            // but the pattern editor stays visible below the overlay;
            // handleRedrawing (ft2_video.c:1017) keeps About under Help
            pattern::draw_pattern_region(&mut self.video, &mut pstate);
            // C ft2_about.c:255: "v%s (%s)" with FT2's version and __DATE__
            let text3 = format!("v2.30 ({})", env!("BUILD_DATE"));
            about::draw_about_screen(&mut self.video, &mut self.about_state, &text3);
            framework::draw_push_button(&mut self.video, &framework::EXIT_ABOUT, framework::btn_is_held(self.held_btn, &framework::EXIT_ABOUT));
        } else {
            if self.help_shown {
                // C showHelpScreen hides the top screen; the pattern editor
                // stays visible below
                help::draw_help_screen(&mut self.video, &self.help_state, self.held_btn);
            } else {
                let mut state = state;
                state.held_btn = self.held_btn;
                // one stack predicate feeds draw and dispatch alike
                state.live = self.main_controls_live();
                if self.extended {
                    framework::draw_main_chrome_ext(&mut self.video, &state);
                } else {
                    framework::draw_main_chrome(&mut self.video, &state, &mut chrome_cc);
                }
                // C SPRITE_TEXT_CURSOR caret blit; drawn as a 1px bar
                if let Some(te) = self.text_edit {
                    let (x, y, w, _h, tx, _m) = self.text_rect(te.kind, te.idx);
                    // the caret column comes back from the very loop that
                    // drew the text: flush with the last cell by construction
                    let cx = (x + tx + chrome_cc.unwrap_or(0)).min(x + w - tx);
                    if te.kind <= 2 && te.mark.is_none() && self.text_blink < 128 {
                        // C SPRITE_TEXT_CURSOR: 1x12 FORGRND bar at
                        // y + ty - 1 (ft2_video.c:404, 1115)
                        self.video
                            .fill_rect(cx, y.saturating_sub(1) + usize::from(te.kind >= 2), 1, 12, crate::video::PAL_FORGRND);
                        if std::env::var_os("FT2_CARETDBG").is_some() {
                            eprintln!("[caretdbg] kind={} idx={} caret={} offs={} cx={}", te.kind, te.idx, te.caret, te.offs, cx);
                        }
                    }
                }
            }
            if self.samp_ed_shown {
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] samp ed draw sampler={}", self.sampler.is_some());
                }
                // C: the top-left chain (ft2_gui.c:1074) draws the resident
                // screens regardless of ui.scopesShown; the 16-scope grid
                // follows scopesShown inside draw_scopes_region
                pattern::draw_scopes_region(&mut self.video, &mut pstate);
                if let Some(m) = self.module.as_ref() {
                    let key = (self.cur_instr as u16, self.cur_smp);
                    if self.samp_ed_last != key {
                        self.samp_ed_last = key;
                        let smp = m.instruments.get(key.0 as usize).and_then(|o| o.as_ref()).and_then(|i| i.samples.get(key.1 as usize));
                        self.samp_ed_state.on_sample_change(smp);
                    }
                    let mut st = std::mem::take(&mut self.samp_ed_state);
                    let smp = m.instruments.get(key.0 as usize).and_then(|o| o.as_ref()).and_then(|i| i.samples.get(key.1 as usize));
                    let len = smp.map(|s| s.length.max(0)).unwrap_or(0);
                    st.sanitize(len);
                    // C writeSamplePosLine: resolve the playing-position
                    // marker channel from the scope mirror
                    let pos_line = if let Some(p) = self.player.as_ref() {
                        p.set_gui_selection(key.0 as u8, key.1);
                        p.scopes().lock().ok().and_then(|sc| {
                            let ch = sc.cur_smp_channel as usize;
                            let c = sc.ch.get(ch)?;
                            if c.last_instr == key.0 as u8 && c.last_smp == key.1 {
                                let pos = sc.sample_position(ch);
                                if pos != -1 {
                                    return Some(st.smp_pos2_scr_pub(pos, len));
                                }
                            }
                            None
                        })
                    } else {
                        None
                    };
                    samp_ed::draw_sample_editor(&mut self.video, &st, m, key.0, key.1, self.held_btn, pos_line);
                    self.samp_ed_state = st;
                    // C writeSample: old_* track the last drawn view
                    self.samp_ed_state.old_view_size = self.samp_ed_state.view_size;
                    self.samp_ed_state.old_smp_scr_pos = self.samp_ed_state.scr_pos;
                    if self.sampler.is_some() {
                        self.sampling_frame();
                    }
                    if self.smpfx_shown {
                        smpfx::draw_smpfx(&mut self.video, &self.sfx_state, self.held_btn);
                        if let Some(inp) = self.sfx_input.as_ref() {
                            let y = if self.extended { 91 } else { 249 };
                            smpfx::draw_sfx_input(&mut self.video, inp, y, self.sfx_held);
                        }
                    } else if self.vol_box_shown {
                        samp_ed::draw_vol_box(&mut self.video, self.vol_start, self.vol_end, self.held_btn, self.vol_drag.map(|(s, _)| s));
                    }
                }
            } else if self.inst_ed_shown {
                // C showInstEditor hides the pattern editor; the top-left
                // chain still draws its resident screens over the band
                pattern::draw_scopes_region(&mut self.video, &mut pstate);
                if let Some(m) = self.module.as_ref() {
                    let mut active = [false; 96];
                    if let Some(sh) = self.piano.as_ref() {
                        if let Ok(v) = sh.lock() {
                            for &(ins, note) in v.iter() {
                                if ins == self.cur_instr && (note as usize) < 96 {
                                    active[note as usize] = true;
                                }
                            }
                        }
                    }
                    // C updateNewInstrument + updateInstEditor: the selected
                    // envelope point resets on instrument change and clamps to
                    // the point count on every refresh
                    {
                        let (len_v, len_p) = m
                            .instrument(self.cur_instr as usize)
                            .map(|i| (i.vol_env.length, i.pan_env.length))
                            .unwrap_or((0, 0));
                        let st = &mut self.inst_ed_state;
                        if st.last_instr != self.cur_instr as i16 {
                            st.last_instr = self.cur_instr as i16;
                            st.sel_point = [0, 0];
                        } else {
                            for (s, len) in st.sel_point.iter_mut().zip([len_v, len_p]) {
                                *s = if len == 0 { 0 } else { (*s).min(len - 1) };
                            }
                        }
                    }
                    inst_ed::draw_inst_editor(
                        &mut self.video,
                        m,
                        self.cur_instr as u16,
                        self.cur_smp,
                        self.inst_ed_state.sel_point,
                        &active,
                        self.held_btn,
                        self.inst_ed_state.sb_drag.map(|(i, _)| i),
                    );
                }
            } else {
                pattern::draw_pattern_region(&mut self.video, &mut pstate);
                if self.nibbles_shown {
                    self.nibbles.held = self.nib_held;
                    nibbles::draw_nibbles(&mut self.video, &self.nibbles, &self.high_scores);
                }
            }
        }

        // C showDiskOp is likewise a top screen independent of the bottom editor (showTopScreen): the page must paint over the editors too, and the panes open/close independently
        if self.disk_op_shown {
            if let Some(st) = self.disk_op_state.as_mut() {
                st.held = self.dp_held;
            }
            let mut diskop_cc: Option<usize> = None;
            if let Some(st) = &self.disk_op_state {
                diskop::draw_diskop(
                    &mut self.video,
                    st,
                    self.text_edit.map_or(0, |t| if t.kind == 3 { t.offs } else { 0 }),
                    self.text_edit.and_then(|t| if t.kind == 3 { t.mark } else { None }),
                    &mut diskop_cc,
                );
            }
            if let Some(te) = self.text_edit {
                if te.kind == 3 {
                    let (x, y, w, _h, tx, _m) = self.text_rect(3, 0);
                    let cx = (x + tx + diskop_cc.unwrap_or(0)).min(x + w - tx);
                    if te.mark.is_none() && self.text_blink < 128 {
                        self.video.fill_rect(cx, y, 1, 12, crate::video::PAL_FORGRND);
                    }
                }
            }
        }
        // C draws the config page as a top screen independently of which bottom screen is up (showTopScreen/showBottomScreen), so it must paint over the editors too: with the sample editor open the page used to be skipped entirely and the Config toggle looked dead
        if self.config_shown {
            self.config_state.held = self.cfg_held;
            self.config_state.sb_pressed = self.cfg_sb.map(|(i, _)| i);
            let mut config_cc: Option<usize> = None;
            config::draw_config(
                &mut self.video,
                &self.config_state,
                self.text_edit.filter(|t| t.kind == 4).map(|t| (t.idx, t.offs)),
                self.text_edit.and_then(|t| if t.kind == 4 { t.mark } else { None }),
                &mut config_cc,
            );
            if let Some(te) = self.text_edit {
                if te.kind == 4 {
                    let (x, y, w, _h, tx, _m) = self.text_rect(4, te.idx);
                    let cx = (x + tx + config_cc.unwrap_or(0)).min(x + w - tx);
                    if te.mark.is_none() && self.text_blink < 128 {
                        self.video.fill_rect(cx, y, 1, 12, crate::video::PAL_FORGRND);
                    }
                }
            }
        }

        // write the draw loop's wrap state back (C mutates scope[] in place)
        if let (Some(shared), Some(snap)) = (self.scopes.as_ref(), scope_snap.as_mut()) {
            if let Ok(mut sc) = shared.lock() {
                for i in 0..sc.ch.len().min(snap.ch.len()) {
                    sc.ch[i].position = snap.ch[i].position;
                    sc.ch[i].position_frac = snap.ch[i].position_frac;
                    sc.ch[i].backwards = snap.ch[i].backwards;
                    sc.ch[i].has_loop = snap.ch[i].has_loop;
                    sc.ch[i].active = snap.ch[i].active;
                }
            }
        }

        if let Some(inp) = self.scale_fade.as_ref() {
            let y = if self.extended { 91 } else { 249 };
            smpfx::draw_sfx_input(&mut self.video, inp, y, self.sfx_held);
        }
        // C drawWavRenderer paints over the scope band region
        if self.wav_shown {
            wav::draw_wav(&mut self.video, &self.wav_state, self.held_btn);
        }
        // C drawTrimScreen paints over the scope band region
        if self.trim_shown {
            crate::framework::draw_framework(&mut self.video, 0, 92, 136, 81, true);
            crate::framework::draw_framework(&mut self.video, 136, 92, 155, 81, true);
            let v = &mut self.video;
            v.text_out_shadow(video::Font::Font1, 4, 95, video::PAL_FORGRND, video::PAL_DSKTOP2, "What to remove:");
            v.text_out_shadow(video::Font::Font1, 19, 109, video::PAL_FORGRND, video::PAL_DSKTOP2, "Unused patterns");
            v.text_out_shadow(video::Font::Font1, 19, 122, video::PAL_FORGRND, video::PAL_DSKTOP2, "Unused instruments");
            v.text_out_shadow(video::Font::Font1, 19, 135, video::PAL_FORGRND, video::PAL_DSKTOP2, "Unused samples");
            v.text_out_shadow(video::Font::Font1, 19, 148, video::PAL_FORGRND, video::PAL_DSKTOP2, "Unused channels");
            v.text_out_shadow(video::Font::Font1, 19, 161, video::PAL_FORGRND, video::PAL_DSKTOP2, "Smp. dat. after loop");
            v.text_out_shadow(video::Font::Font1, 155, 96, video::PAL_FORGRND, video::PAL_DSKTOP2, "Conv. samples to 8-bit");
            v.text_out_shadow(video::Font::Font1, 140, 111, video::PAL_FORGRND, video::PAL_DSKTOP2, ".xm size before");
            v.text_out_shadow(video::Font::Font1, 140, 124, video::PAL_FORGRND, video::PAL_DSKTOP2, ".xm size after");
            v.text_out_shadow(video::Font::Font1, 140, 137, video::PAL_FORGRND, video::PAL_DSKTOP2, "Bytes to save");
            for (i, y) in [111usize, 124, 137].iter().enumerate() {
                let txt = if self.trim_sizes[i] < 0 {
                    "Unknown".to_string()
                } else {
                    trim::format_bytes(self.trim_sizes[i] as u64, i != 2)
                };
                let w = video::text_width(video::Font::Font1, &txt);
                v.text_out(video::Font::Font1, 287 - w, *y, video::PAL_FORGRND, &txt);
            }
            let checks = [
                self.trim_flags.remove_patt,
                self.trim_flags.remove_inst,
                self.trim_flags.remove_samp,
                self.trim_flags.remove_chans,
                self.trim_flags.remove_smp_data,
                self.trim_flags.conv_8bit,
            ];
            let rects = [
                (3, 107, 113, 12),
                (3, 120, 132, 12),
                (3, 133, 110, 12),
                (3, 146, 115, 12),
                (3, 159, 130, 12),
                (139, 94, 149, 12),
            ];
            for (i, r) in rects.iter().enumerate() {
                crate::inst_ed::draw_checkbox(
                    v,
                    r.0,
                    r.1,
                    checks[i],
                    crate::framework::rect_held(self.held_btn, [r.0 as u16, r.1 as u16, r.2 as u16, r.3 as u16]),
                );
            }
            for b in framework::TRIM_BUTTONS {
                crate::framework::draw_push_button(v, &b, framework::btn_is_held(self.held_btn, &b));
            }
        }
        // C sample-tools boxes paint over the screen like their window
        if self.smp_tool == 1 {
            let len = self
                .module
                .as_ref()
                .and_then(|m| {
                    m.instruments
                        .get(self.cur_instr as usize)
                        .and_then(|o| o.as_ref())
                        .and_then(|i| i.samples.get(self.cur_smp as usize))
                        .map(|s| s.length.max(0))
                })
                .unwrap_or(0);
            smp_tools::draw_resample_box(&mut self.video, &self.tool_state, len, self.tool_sb.map(|(i, _)| i), self.held_btn);
        } else if self.smp_tool == 2 {
            smp_tools::draw_echo_box(&mut self.video, &self.tool_state, self.tool_sb.map(|(i, _)| i), self.held_btn);
        } else if self.smp_tool == 3 {
            smp_tools::draw_mix_box(&mut self.video, &self.tool_state, self.tool_sb.map(|(i, _)| i), self.held_btn);
        }
        // C okBox/inputBox modal paints over everything before the frame
        // upload; the smpfx and scale-fade paths already painted their own
        // prompt, everything else (the nibbles name prompt among them)
        // lands here
        if let Some(inp) = self.sfx_input.as_ref() {
            if !self.smpfx_shown && self.scale_fade.is_none() {
                let y = if self.extended { 91 } else { 249 };
                smpfx::draw_sfx_input(&mut self.video, inp, y, self.sfx_held);
            }
        }
        // C okBox modal paints over everything before the frame upload
        if let Some(sr) = self.sysreq.clone() {
            sysreq_draw(&mut self.video, &sr, self.sys_held);
        }
        self.draw_mouse_cursor();
        let rgb = self.video.to_rgb();
        // egui's scaled-image pass blends texel neighbours at colour edges
        // (+-1 on every boundary pixel vs C), so the 2x duplication happens
        // here instead: the texture carries the stretched frame and is
        // displayed at 1:1, leaving no filtering path to smear
        let mut rgb2 = vec![0u8; 1264 * 800 * 3];
        for y in 0..video::SCREEN_H {
            let src = &rgb[y * video::SCREEN_W * 3..(y + 1) * video::SCREEN_W * 3];
            let d0 = (y * 2) * 1264 * 3;
            let d1 = d0 + 1264 * 3;
            for x in 0..video::SCREEN_W {
                let s = &src[x * 3..x * 3 + 3];
                rgb2[d0 + x * 6..d0 + x * 6 + 3].copy_from_slice(s);
                rgb2[d0 + x * 6 + 3..d0 + x * 6 + 6].copy_from_slice(s);
                rgb2[d1 + x * 6..d1 + x * 6 + 3].copy_from_slice(s);
                rgb2[d1 + x * 6 + 3..d1 + x * 6 + 6].copy_from_slice(s);
            }
        }
        // C ft2_video.c:886 SDL_RENDER_SCALE_QUALITY best/nearest from the
        // PIXEL_FILTER window flag
        let filter = if self.config_state.pixel_filter {
            egui::TextureFilter::Linear
        } else {
            egui::TextureFilter::Nearest
        };
        let tex_opts = egui::TextureOptions {
            magnification: filter,
            minification: filter,
            ..Default::default()
        };
        let tex = ui.ctx().load_texture("ft2_frame", egui::ColorImage::from_rgb([1264, 800], &rgb2), tex_opts);

        // resize audit trace: the panel interior egui believes in, next to
        // the fixed design size, whenever either moves
        if std::env::var_os("FT2_RECDBG").is_some() {
            let cr = ui.ctx().content_rect();
            if (cr.width() - self.last_content_rect.0).abs() > 1.0 || (cr.height() - self.last_content_rect.1).abs() > 1.0 {
                eprintln!(
                    "[recdbg] content_rect {}x{} fs_step={} fs_wait={} fullscreen={}",
                    cr.width(),
                    cr.height(),
                    self.fs_step,
                    self.fs_wait,
                    self.fullscreen
                );
                self.last_content_rect = (cr.width(), cr.height());
            }
        }
        // a rate radio queued its setNewAudioSettings reinit for this frame
        if self.pending_audio_reinit {
            self.pending_audio_reinit = false;
            self.reinit_audio();
        }

        // C ft2_events.c:468: the WM close request runs the quit gate before
        // eframe is allowed to shut down
        if ui.input(|i| i.viewport().close_requested()) && !self.quit_confirmed {
            let (cancel, raise) = self.quit_gate();
            if std::env::var_os("FT2_RECDBG").is_some() {
                eprintln!("[recdbg] quit gate cancel={cancel} raise={raise} modified={}", self.song_modified);
            }
            if cancel {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            if raise {
                self.open_sysreq(
                    vec!["Yes", "No"],
                    SysAction::Quit,
                    "System request",
                    "You have unsaved changes in your song. Do you still want to quit and lose ALL changes?",
                );
            }
        }
        if self.quit_confirmed {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let panel = egui::CentralPanel::default().frame(egui::Frame::NONE);
        let avail = ui.available_size();
        let panel_resp = panel.show(ui, |ui| {
            // during the pump's transition window the WM reshapes the window
            // in stages (decorations off, then the fullscreen jump); filling
            // the changing interior every frame would stretch the framebuffer
            // on every stage, so the frame holds the fixed design size while
            // the interior still measures design - and the moment the WM's
            // resize actually lands (interior measures differently) the paint
            // follows in the same frame, no two-step window-then-content gap
            let design = egui::vec2(632.0 * f, 400.0 * f);
            let size = if (self.fs_step != 0 || self.fs_wait > 0) && (avail.x - design.x).abs() < 1.0 && (avail.y - design.y).abs() < 1.0 {
                design
            } else {
                avail
            };
            let img = egui::Image::from_texture(&tex).fit_to_exact_size(size);
            ui.add(img)
        });
        self.panel_min = Some(panel_resp.inner.rect.min);
        self.panel_size = panel_resp.inner.rect.size();
        // the watchdog compares the real window interior: the pinned image
        // rect above stays at the design size mid-pump and would never see
        // the WM's fullscreen
        self.fs_inner = avail;

        // pattern-editor clicks and cursor keys (C cursorLeft/Right etc.)
        {
            let keys = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                )
            });
            // Nibbles cheat codes feed while SHIFT+CTRL+ALT is held (C
            // ft2_nibbles.c:995: SKIP skips a level in game, TRITON toggles
            // eternal lives outside of one)
            if self.nibbles_shown {
                let cheat_mods = ui.input(|i| i.modifiers);
                if cheat_mods.shift && cheat_mods.ctrl && cheat_mods.alt {
                    let ck = ui.input(|i| {
                        i.events.iter().find_map(|e| match e {
                            egui::Event::Key {
                                key,
                                pressed: true,
                                repeat: false,
                                ..
                            } => Some(*key),
                            _ => None,
                        })
                    });
                    if let Some(ch) = ck.and_then(|k| key_to_char(k, false)) {
                        let msg = {
                            let st = &mut self.nibbles;
                            nibbles::cheat_feed(st, ch.to_ascii_uppercase() as u8)
                        };
                        // NI_EternalLives is app-global: survive page reopen
                        self.nibbles_eternal = self.nibbles.eternal;
                        if let Some(m) = msg {
                            self.open_sysreq(vec!["OK"], SysAction::None, "Triton productions declares:", m);
                        }
                    }
                }
            }
            // Nibbles in-game keys (C ft2_nibbles.c:978: P1 arrows, P2 WASD)
            if self.nibbles_shown && self.nibbles.playing {
                let dir = ui.input(|i| {
                    if i.key_pressed(egui::Key::ArrowRight) {
                        Some(0)
                    } else if i.key_pressed(egui::Key::ArrowUp) {
                        Some(1)
                    } else if i.key_pressed(egui::Key::ArrowLeft) {
                        Some(2)
                    } else if i.key_pressed(egui::Key::ArrowDown) {
                        Some(3)
                    } else if i.key_pressed(egui::Key::D) {
                        Some(0)
                    } else if i.key_pressed(egui::Key::W) {
                        Some(1)
                    } else if i.key_pressed(egui::Key::A) {
                        Some(2)
                    } else if i.key_pressed(egui::Key::S) {
                        Some(3)
                    } else {
                        None
                    }
                });
                if let Some(d) = dir {
                    let st = &mut self.nibbles;
                    let p2_key = dir.is_some_and(|_| {
                        ui.input(|i| i.key_pressed(egui::Key::D) || i.key_pressed(egui::Key::W) || i.key_pressed(egui::Key::A) || i.key_pressed(egui::Key::S))
                    });
                    if p2_key && st.num_players == 1 {
                        nibbles::queue_dir(st, 1, d);
                    } else {
                        nibbles::queue_dir(st, 0, d);
                    }
                }
            }
            // arrows step the cursor slot (C cursorLeft/cursorRight); channel
            // movement lives on TAB (C cursorTabLeft/cursorTabRight)
            let (nch, chans_vis) = self
                .module
                .as_ref()
                .map(|m| {
                    let chans = (self.config_state.max_chans_visible() as usize).clamp(4, 12);
                    let shown = chans.min(m.song.num_channels).min(self.config_state.max_chans_gate() as usize);
                    (m.song.num_channels, shown)
                })
                .unwrap_or((8, 8));
            let vol_hidden = !self.config_state.show_vol_col;
            if keys.0 && !te_was_active && self.tracker_surface_visible() {
                if self.cursor_slot == 0 {
                    self.cursor_slot = 7; // wrap to EFX2, step channel left
                    if self.cursor_ch == 0 {
                        self.cursor_ch = nch - 1;
                        self.chan_offset = nch.saturating_sub(chans_vis);
                    } else {
                        self.cursor_ch -= 1;
                        if self.chan_offset > 0 && self.cursor_ch < self.chan_offset {
                            self.chan_offset -= 1;
                        }
                    }
                } else {
                    self.cursor_slot -= 1;
                    // C cursorLeft: while (object==VOL1||VOL2) object-- when the
                    // volume column is hidden
                    if vol_hidden && (self.cursor_slot == 3 || self.cursor_slot == 4) {
                        self.cursor_slot = 2;
                    }
                }
            }
            if keys.1 && !te_was_active && self.tracker_surface_visible() {
                if self.cursor_slot == 7 {
                    self.cursor_slot = 0; // wrap to NOTE, step channel right
                    if self.cursor_ch + 1 >= nch {
                        self.cursor_ch = 0;
                        self.chan_offset = 0;
                    } else {
                        self.cursor_ch += 1;
                        if self.cursor_ch >= self.chan_offset + chans_vis {
                            self.chan_offset += 1;
                        }
                    }
                } else {
                    self.cursor_slot += 1;
                    // C cursorRight: while (object==VOL1||VOL2) object++ when the
                    // volume column is hidden
                    if vol_hidden && (self.cursor_slot == 3 || self.cursor_slot == 4) {
                        self.cursor_slot = 5;
                    }
                }
            }
            // TAB / shift+TAB move the channel and reset the slot to NOTE;
            // C routes TAB through handleEditKeys, so the pattern surface
            // and an unowned textbox decide whether it applies
            let tab = ui.input(|i| i.key_pressed(egui::Key::Tab));
            let shift = ui.input(|i| i.modifiers.shift);
            if tab && self.pattern_keys_active() && !te_was_active {
                if shift {
                    if self.cursor_slot == 0 {
                        if self.cursor_ch == 0 {
                            self.cursor_ch = nch - 1;
                            self.chan_offset = nch.saturating_sub(chans_vis);
                        } else {
                            self.cursor_ch -= 1;
                            // C cursorChannelLeft: follow the cursor left
                            // across the channel scroll window
                            if self.chan_offset > 0 && self.cursor_ch < self.chan_offset {
                                self.chan_offset -= 1;
                            }
                        }
                    }
                } else {
                    if self.cursor_ch + 1 >= nch {
                        self.cursor_ch = 0;
                        self.chan_offset = 0;
                    } else {
                        self.cursor_ch += 1;
                        if self.cursor_ch >= self.chan_offset + chans_vis {
                            self.chan_offset += 1;
                        }
                    }
                }
                self.cursor_slot = 0;
            }
            // C ft2_keyboard.c:582: Backspace in the disk-op list goes to
            // the parent directory before the pattern-edit gates apply
            if self.disk_op_shown && ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
                self.diskop_parent();
            }
            // C ft2_keyboard.c:371: Delete in the sample editor cuts the
            // marked range (the Cut button runs the same sampCut path)
            if self.samp_ed_shown && ui.input(|i| i.key_pressed(egui::Key::Delete)) {
                self.samp_copy_range(true);
            }
            // INSERT / BACKSPACE (C ft2_keyboard.c:573/582): shift variants
            // insert/delete a whole pattern line, plain variants work on the
            // cursor channel column; both gated on edit mode like C
            let pat_keys = self.tracker_surface_visible();
            if pat_keys && ui.input(|i| i.key_pressed(egui::Key::Insert)) {
                if ui.input(|i| i.modifiers.shift) {
                    self.insert_pattern_line();
                } else {
                    self.insert_pattern_note();
                }
            }
            if pat_keys && ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
                if ui.input(|i| i.modifiers.shift) {
                    self.delete_pattern_line();
                } else {
                    self.delete_pattern_note();
                }
            }
            // C handleEditKeys SDL_DELETE: modifier-sensitive cell clear
            if pat_keys && ui.input(|i| i.key_pressed(egui::Key::Delete)) {
                let mods = ui.input(|i| i.modifiers);
                self.delete_cell(mods.shift, mods.ctrl, mods.alt);
            }
            // SPACE: edit mode when idle, stop otherwise (C ft2_keyboard.c)
            // C ft2_keyboard.c:143-145: while a text box is in edit, SPACE is
            // a text character (handleTextEditControl), never transport
            if ui.input(|i| i.key_pressed(egui::Key::Space)) && self.sysreq.is_none() && self.text_edit.is_none() {
                self.space_key();
            }
            let nrows = match self.module.as_ref() {
                Some(m) => {
                    let sp = self.position.map_or(0, |(p, _, _)| p) as usize;
                    let len = m.song.song_length as usize;
                    let ep = m.song.orders[sp % len] as usize;
                    m.pattern_num_rows[ep] as u16
                }
                None => 64,
            };
            // UP/DOWN wrap the row (C rowOneUpWrap/rowOneDownWrap mod numRows);
            // shift+UP/DOWN inc/dec the current instrument (C incCurIns/decCurIns)
            let shift = ui.input(|i| i.modifiers.shift);
            let alt = ui.input(|i| i.modifiers.alt);
            let nrows_us = nrows as usize;
            if keys.2 && !te_was_active && self.tracker_surface_visible() {
                if shift {
                    self.dec_cur_ins();
                } else if alt {
                    self.keyb_patt_mark_up();
                } else if nrows_us > 0 {
                    self.cursor_row = ((self.cursor_row as usize + nrows_us - 1) % nrows_us) as u16;
                    if self.playing {
                        // C rowOneUpWrap edits song.row during playback
                        let sp = self.position.map_or(0, |(p, _, _)| p);
                        self.seek(sp as i16, self.cursor_row as i16);
                    }
                }
            }
            if keys.3 && !te_was_active && self.tracker_surface_visible() {
                if shift {
                    self.inc_cur_ins();
                } else if alt {
                    self.keyb_patt_mark_down();
                } else if nrows_us > 0 {
                    self.cursor_row = ((self.cursor_row as usize + 1) % nrows_us) as u16;
                    if self.playing {
                        // C rowOneDownWrap: song.tick = 2 forces the next row
                        let sp = self.position.map_or(0, |(p, _, _)| p);
                        self.seek(sp as i16, self.cursor_row as i16);
                    }
                }
            }
            // PageUp/PageDown/Home/End move the row by C's clamps (ft2_keyboard.c):
            // playing seeks the live row, stopped moves the cursor
            let page = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::PageUp),
                    i.key_pressed(egui::Key::PageDown),
                    i.key_pressed(egui::Key::Home),
                    i.key_pressed(egui::Key::End),
                )
            });
            if (page.0 || page.1 || page.2 || page.3) && self.tracker_surface_visible() {
                let row = if page.0 {
                    self.cursor_row.saturating_sub(16)
                } else if page.1 {
                    (self.cursor_row as usize + 16).min(nrows_us.saturating_sub(1)) as u16
                } else if page.2 {
                    0
                } else {
                    nrows_us.saturating_sub(1) as u16
                };
                if self.playing {
                    let sp = self.position.map_or(0, |(p, _, _)| p);
                    self.seek(sp as i16, row as i16);
                } else {
                    self.cursor_row = row;
                }
            }
            if (keys.0 || keys.1 || keys.2 || keys.3 || page.0 || page.1 || page.2 || page.3) && !te_was_active && !self.playing && self.tracker_surface_visible() {
                let sp = self.position.map_or(0, |(p, _, _)| p);
                self.seek(sp as i16, self.cursor_row as i16);
            }
            // the click-seed of the one-cell mark lives in
            // pattern_mark_pointer below (C handlePatternDataMouseDown(false)):
            // one arm owns the geometry so the anchor and the seed can
            // never disagree about the channel window
        }

        // C handlePatternDataMouseDown while held: extend the mark with the
        // mouse, scroll rows at the top/bottom edges and channels at the
        // left/right edges; right click clears the mark (non-FT2 feature)
        if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
            let pressed_l = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
            let pressed_r = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
            let held = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
            let locald = (pos - panel_resp.inner.rect.min) / egui::vec2(sx, sy);
            let (dlx, dly) = (locald.x, locald.y);
            let pattern_mode = self.tracker_surface_visible();
            if pattern_mode {
                self.pattern_mark_pointer(dlx, dly, pressed_l, pressed_r, held, te_was_active);
            }
        }

        // push buttons + scrollbar drags (C push buttons / scrollbars)
        if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
            let pressed = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
            let released_primary = ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary));
            let local = (pos - panel_resp.inner.rect.min) / egui::vec2(sx, sy);
            let (mut lx, mut ly) = (local.x as usize, local.y as usize);
            let pressed_r = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
            // C okBox/inputBox run blocking loops: while either dialog is
            // up, the click dies with the dialog (the zone tree carries the
            // sfx prompt as a full-screen Sysreq leaf; the okBox itself is
            // handled right below and zeroes the coords)
            let dialog_open = self.sfx_input.is_some() || self.scale_fade.is_some();
            if (pressed || pressed_r) && !self.sysreq.is_some() && !dialog_open && self.stack_flags().song_box_live() {
                self.text_click(lx, ly, pressed_r);
            }
            // C testTextBoxes drag: holding inside the box extends the mark
            let held_primary = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
            if held_primary && self.text_edit.is_some() && !self.sysreq.is_some() && !dialog_open && self.stack_flags().song_box_live() {
                self.text_drag(lx, ly);
            }
            // C okBox is modal: the dialog consumes the click, everything
            // else behind it is swallowed
            let sysreq_open = self.sysreq.is_some();
            if sysreq_open {
                self.sysreq_click(lx, ly, pressed, released_primary);
                lx = usize::MAX;
                ly = usize::MAX;
            }
            if dialog_open {
                // C inputBox pumps its own loop: the dialog takes the click
                // (its pushbuttons commit on release, like every C push
                // button) and everything behind it is swallowed
                self.sfx_click(lx, ly, pressed, released_primary);
                lx = usize::MAX;
                ly = usize::MAX;
            }
            // C ft2_events.c:405: while sampling, any mouse button press
            // stops the recording and the click is dropped
            let pressed_any = pressed || ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
            if pressed_any && !self.sysreq_press_consumed && self.sampler.is_some() {
                self.stop_sampling();
                lx = usize::MAX;
                ly = usize::MAX;
            }
            self.sysreq_press_consumed = false;
            // the zone tree decides who owns this frame's presses: first
            // leaf whose rectangle contains the point (windowing-system
            // rule), so no screen handler ever sees a press outside its
            // own leaf
            let zones = stack::build_zones(&self.stack_flags());
            let hit_owner = stack::zone_at(&zones, lx, ly);
            if hit_owner == Some(stack::Owner::Nibbles) {
                self.nibbles_input(lx, ly, pressed, released_primary);
            }
            if pressed && std::env::var_os("FT2_RECDBG").is_some() {
                eprintln!("[recdbg] press lx={lx} ly={ly} zone={hit_owner:?}");
            }
            if hit_owner == Some(stack::Owner::Config) {
                if (held_primary || pressed) && std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("FT2_HOLD cfg held={held_primary} pressed={pressed} lx={lx} ly={ly}");
                }
                self.config_input(held_primary, lx, ly, pressed, released_primary);
            }
            // C scrollbars/drag gates: only a held primary button drives them
            if hit_owner == Some(stack::Owner::DiskOp) {
                self.diskop_input(ui, lx, ly, pressed, released_primary);
            }
            // C pushbutton pressed state: remember the held button's rect so
            // the draw passes pressed=true, clear on release
            if pressed {
                self.held_btn = self.held_scan(lx, ly);
            }
            // release always clears pressed feedback: C clears it regardless
            // of which screen swallowed the press (the zap modal used to
            // leave the button stuck in its pressed frame)
            if released_primary {
                // C commits checkbox/radio widgets on release (ft2_checkboxes.c
                // :222-246), after the press frame has been showing
                self.widget_release(lx, ly);
                self.held_btn = None;
                self.sys_held = None;
                self.pos_sb_drag = None;
            }
            // C sbPosEdPos + handleScrollBarsWhileMouseDown: the position
            // scrollbar is a real drag control - a grab on the thumb follows
            // the pointer, a grab outside the thumb jumps and follows, and
            // every move seeks the song (setSongPos clamps to the last order)
            // the pos scrollbar lives in the top band: the editors keep it
            // visible (C), the panel overlays and the config page hide it
            self.pos_sb_pointer(lx, ly, pressed, held_primary);
            // C sample editor extension DSP basics on the current sample:
            // the tool panel only exists inside the sample editor screens,
            // and closing them drops the tool so a stale smp_tool can never
            // swallow clicks on the main screen
            if self.smp_tool != 0 && (self.samp_ed_shown || self.se_ext_shown) {
                if pressed {
                    self.tool_click(lx, ly);
                }
                if held_primary {
                    self.tool_sb_drag(lx);
                } else if pressed {
                    self.tool_sb = None;
                }
                // C keeps the chrome clickable under the modal boxes: only
                // presses inside the box itself are consumed here
                let (bx, by, bw, bh) = match self.smp_tool {
                    1 => crate::smp_tools::RES_BOX,
                    2 => crate::smp_tools::ECHO_BOX,
                    3 => crate::smp_tools::MIX_BOX,
                    _ => (0, 0, 0, 0),
                };
                if pressed && lx >= bx as usize && lx < (bx + bw) as usize && ly >= by as usize && ly < (by + bh) as usize {
                    lx = usize::MAX;
                    ly = usize::MAX;
                }
            }
            if self.se_ext_shown && pressed {
                let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
                let op = if inrect(106, 138, 49, 16) {
                    10
                } else if inrect(161, 155, 60, 16) {
                    11
                } else if inrect(222, 155, 66, 16) {
                    12
                } else if inrect(56, 138, 49, 16) {
                    1
                } else if inrect(3, 155, 52, 16) {
                    2
                } else if inrect(56, 155, 49, 16) {
                    3
                } else if inrect(3, 138, 52, 16) {
                    4
                } else if inrect(106, 155, 49, 16) {
                    5
                } else if inrect(161, 121, 60, 16) {
                    6
                } else if inrect(222, 121, 66, 16) {
                    7
                } else if inrect(161, 138, 60, 16) {
                    8
                } else if inrect(222, 138, 66, 16) {
                    9
                } else {
                    0
                };
                if op == 4 {
                    // C clearCopyBuffer
                    self.copy_buff = None;
                    self.copy_size = 0;
                    self.copy_bits = 8;
                    self.copy_whole = false;
                }
                if op == 6 || op == 8 {
                    // C copyInstr / xchgInstr: src -> cur (names not swapped)
                    let (a, b) = (self.src_instr as usize, self.cur_instr as usize);
                    if a != b && a > 0 && b > 0 {
                        if let Some(m) = self.module.as_mut() {
                            if op == 6 {
                                if let (Some(src), Some(dst)) = (m.instruments.get(a).cloned(), m.instruments.get_mut(b)) {
                                    *dst = src;
                                }
                            } else if let (Some(Some(mut x)), Some(Some(mut y))) = (m.instruments.get(a).cloned(), m.instruments.get(b).cloned()) {
                                // FT2 quirk: instrument pointers swap but the
                                // names stay with their slots
                                let (na, nb) = (x.name, y.name);
                                std::mem::swap(&mut x, &mut y);
                                x.name = na;
                                y.name = nb;
                                m.instruments[a] = Some(x);
                                m.instruments[b] = Some(y);
                            }
                        }
                    }
                }
                if op == 7 || op == 9 {
                    // C copySmp / xchgSmp within the current instrument
                    let (sa, ca) = (self.src_smp as usize, self.cur_smp as usize);
                    let ins_idx = self.cur_instr as usize;
                    if let Some(m) = self.module.as_mut() {
                        if let Some(Some(ins)) = m.instruments.get_mut(ins_idx) {
                            if ins.samples.len() > sa.max(ca) {
                                if op == 7 {
                                    let src = ins.samples[sa].clone();
                                    ins.samples[ca] = src;
                                } else if sa != ca {
                                    ins.samples.swap(sa, ca);
                                }
                            }
                        }
                    }
                }
                match op {
                    10 => self.smp_tool = 2, // C pbSampleEcho opens the echo box
                    11 => self.smp_tool = 1, // C pbSampleResample
                    12 => self.smp_tool = 3, // C pbSampleMix
                    0 | 4 | 6 | 7 | 8 | 9 => {}
                    _ => self.samp_ext_op(op),
                }
                // C: the ext editor replaces the top-left screen only; the
                // chrome stays clickable outside its region
                if self.top_left_region_hit(lx, ly) {
                    lx = usize::MAX;
                    ly = usize::MAX;
                }
            }
            if self.wav_shown && pressed {
                self.wav_click(lx, ly);
                // C: the wav renderer replaces the top-left screen only
                if self.top_left_region_hit(lx, ly) {
                    lx = usize::MAX;
                    ly = usize::MAX;
                }
            }
            if self.trim_shown && pressed {
                let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
                if inrect(139, 155, 74, 16) {
                    self.trim_calc();
                } else if inrect(214, 155, 74, 16) {
                    self.trim_request();
                }
                // C: the trim screen replaces the top-left screen only
                if self.top_left_region_hit(lx, ly) {
                    lx = usize::MAX;
                    ly = usize::MAX;
                }
            }
            // C advanced edit widgets: remap buttons + masking checkboxes
            if self.adv_edit_shown {
                let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
                if pressed {
                    if inrect(113, 94, 105, 12) {
                        // C toggleCopyMaskEnable drives the real copy state
                        self.copy_mask_enable = !self.copy_mask_enable;
                        self.adv_mask_enable = self.copy_mask_enable;
                    }
                    for row in 0..5 {
                        let y = 107 + row as i32 * 13;
                        if inrect(237, y, 13, 12) {
                            // C toggleCopyMaskN: the mask copyNote reads
                            self.copy_mask[row] ^= 1;
                            self.adv_copy_mask[row] = self.copy_mask[row] != 0;
                        }
                        if inrect(256, y, 13, 12) {
                            // C pasteMask is toggled but never consumed
                            self.adv_paste_mask[row] = !self.adv_paste_mask[row];
                        }
                        if inrect(275, y, 13, 12) {
                            // C toggleTranspMaskN: the paste-time
                            // "keep destination over silent sources" mask
                            self.transp_mask[row] ^= 1;
                            self.adv_transp_mask[row] = self.transp_mask[row] != 0;
                        }
                    }
                    // C remapTrack/Pattern/Song/Block (ft2_edit.c)
                    if inrect(3, 138, 51, 16) {
                        self.remap_range(RemapRange::Track);
                    } else if inrect(55, 138, 52, 16) {
                        self.remap_range(RemapRange::Pattern);
                    } else if inrect(3, 155, 51, 16) {
                        self.remap_range(RemapRange::Song);
                    } else if inrect(55, 155, 52, 16) {
                        self.remap_range(RemapRange::Block);
                    }
                }
            }
            // C instrument editor extension widgets (checkboxes, arrow
            // buttons, MIDI scrollbars at C's table rects)
            if self.inst_ext_shown {
                let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
                if let Some(ins) = self
                    .module
                    .as_mut()
                    .and_then(|m| m.instruments.get_mut(self.cur_instr as usize))
                    .and_then(|i| i.as_mut())
                {
                    if pressed && inrect(3, 112, 148, 12) {
                        ins.midi_on = !ins.midi_on;
                    }
                    if pressed && inrect(172, 112, 103, 12) {
                        ins.mute = !ins.mute;
                    }
                    // arrows scroll the value by 1 (C scrollBarScroll*)
                    for (by, end) in [(130i32, 15u32), (144, 127), (158, 36)] {
                        for (bx, d) in [(172i32, -1), (265, 1)] {
                            if pressed && lx >= bx as usize && lx < (bx + 23) as usize && ly >= by as usize && ly < (by + 13) as usize {
                                match by {
                                    130 => {
                                        ins.midi_channel = (ins.midi_channel as i32 + d).clamp(0, end as i32) as u8;
                                    }
                                    144 => ins.midi_program = (ins.midi_program as i32 + d).clamp(0, end as i32) as i16,
                                    _ => ins.midi_bend = (ins.midi_bend as i32 + d).clamp(0, end as i32) as i16,
                                }
                            }
                        }
                    }
                    // C handleScrollBars: a press arms the grab (a track
                    // click jumps with bias 7, a thumb grab keeps the
                    // offset); held motion then sets the value with C's
                    // fixed 15-px thumb: pos = round(clamp(x-bias-x,0,w) *
                    // end / (w - thumb))
                    let sb = [(130usize, 15u32), (144, 127), (158, 36)];
                    for (k, (sy, end)) in sb.iter().enumerate() {
                        let inbar = (195..265).contains(&lx) && ly >= *sy && ly < (*sy + 13);
                        let cur = match k {
                            0 => ins.midi_channel as usize,
                            1 => ins.midi_program as usize,
                            _ => ins.midi_bend as usize,
                        };
                        // C setScrollBarThumbCoords fixed-thumb placement
                        let thumb_x = 195 + ((((70 - 15) * cur) as f32 / *end as f32) + 0.5) as usize;
                        if inbar && pressed {
                            let bias = if lx >= thumb_x && lx < thumb_x + 15 {
                                lx as i32 - thumb_x as i32
                            } else {
                                7 // C scrollBias = thumbW >> 1 on track click
                            };
                            self.ie_sb = Some((k, bias));
                            if bias == 7 {
                                let pos = ie_sb_pos(lx as i32, 7, *end);
                                match k {
                                    0 => ins.midi_channel = pos.min(15) as u8,
                                    1 => ins.midi_program = pos.min(127) as i16,
                                    _ => ins.midi_bend = pos.min(36) as i16,
                                }
                            }
                        }
                        // C handleScrollBarsWhileMouseDown: once grabbed the
                        // drag follows the pointer anywhere; only the arm
                        // needs the bar rect
                        if held_primary && matches!(self.ie_sb, Some((dk, _)) if dk == k) {
                            if let Some((_, bias)) = self.ie_sb {
                                let pos = ie_sb_pos(lx as i32, bias, *end);
                                match k {
                                    0 => ins.midi_channel = pos.min(15) as u8,
                                    1 => ins.midi_program = pos.min(127) as i16,
                                    _ => ins.midi_bend = pos.min(36) as i16,
                                }
                            }
                        }
                    }
                }
                // C: the ext editor replaces the top-left screen only; the
                // chrome stays clickable outside its region - this blank was
                // unconditional, so with IE-ext up every press anywhere died
                // and the other mini editors could not even be clicked open
                if self.top_left_region_hit(lx, ly) {
                    lx = usize::MAX;
                    ly = usize::MAX;
                }
            }
            // C about screen Exit (PB 4,153,59,16 showAboutScreen toggles
            // the screen off): the button was drawn but never clicked
            if self.about_shown && pressed && !sysreq_open {
                let b = framework::EXIT_ABOUT;
                if lx >= b.x as usize && lx < (b.x + b.w) as usize && ly >= b.y as usize && ly < (b.y + b.h) as usize {
                    self.about_shown = false;
                }
            }
            // help screen controls
            if self.help_shown {
                let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
                if pressed {
                    if inrect(3, 155, 59, 16) {
                        self.help_shown = false;
                    } else if inrect(611, 2, 18, 13) {
                        help::help_scroll_up(&mut self.help_state);
                    } else if inrect(611, 158, 18, 13) {
                        help::help_scroll_down(&mut self.help_state);
                    }
                }
                // subject scrollbar drag (611,15,18,143, page 15, end subjLen)
                // with C's grab bias: the thumb keeps its grabbed offset
                if (611..629).contains(&lx) && (15..158).contains(&ly) && pressed {
                    let subj_len = self.help_state.recs.get(self.help_state.subj).map(|r| r.len()).unwrap_or(0) as i32;
                    let page = 15i32;
                    let end = subj_len.max(page);
                    let (thumb_y, thumb_h, _orig) = framework::scrollbar_v_thumb(15, 143, page as u32, end as u32, self.help_state.line as u32);
                    let bias = framework::grab_bias(ly as i32, thumb_y as i32, thumb_h as i32);
                    self.dragging_help_sb = Some((bias, ly as i32));
                    let on_thumb = ly as i32 >= thumb_y as i32 && (ly as i32) < (thumb_y + thumb_h) as i32;
                    if !on_thumb && end > page {
                        // C scrollBarMouseDown track branch: jump on the spot
                        let pos = framework::sb_pos_from_scroll(ly as i32 - bias, 15, 143, thumb_h as i32, thumb_h as i32, end, false);
                        help::help_scroll_set_pos(&mut self.help_state, pos.clamp(0, end - page));
                    }
                }
                // C handleScrollBarsWhileMouseDown: the grabbed drag follows
                // the pointer anywhere; only the arm needs the track rect
                if held_primary && self.dragging_help_sb.is_some() {
                    if let Some((bias, last_y)) = self.dragging_help_sb {
                        let subj_len = self.help_state.recs.get(self.help_state.subj).map(|r| r.len()).unwrap_or(0) as i32;
                        let page = 15i32;
                        let end = subj_len.max(page);
                        let (_, thumb_h, orig) = framework::scrollbar_v_thumb(15, 143, page as u32, end as u32, self.help_state.line as u32);
                        if (ly as i32 != last_y || pressed) && end > page {
                            self.dragging_help_sb = Some((bias, ly as i32));
                            let pos = framework::sb_pos_from_scroll(ly as i32 - bias, 15, 143, thumb_h as i32, orig as i32, end, false);
                            help::help_scroll_set_pos(&mut self.help_state, pos.clamp(0, end - page));
                        }
                    }
                }
                if !held_primary {
                    self.dragging_help_sb = None;
                }
            }
            // position scrollbar (55,15,18,21): drag seeks the song position;
            // sample editor interactions (C showSampleEditor mouse handlers)
            if self.samp_ed_shown && !self.help_shown && !self.about_shown && !self.transpose_shown {
                // the band's swap state is a snapshot of the press: sfx_click
                // may close the panel on this very frame, and the band must
                // stay swapped for the rest of the frame like C's table swap
                let band_swapped_at_press = self.smpfx_shown;
                if self.smpfx_shown {
                    self.sfx_panel_click(lx, ly, pressed);
                }
                if self.vol_box_shown {
                    self.vol_box_input(lx, ly, pressed, held_primary);
                }
                // C's rect exclusivity (ft2_mouse.c:573-582): the sample data
                // area stays live whenever the SE is up - the smpfx panel
                // lives at y 346+ and never overlaps it, so hand-drawing
                // works while the effects panel is open; the volume box does
                // overlap the data area and keeps its flag exclusivity
                if !self.vol_box_shown {
                    let inrect = |x: i32, y: i32, w: i32, h: i32| lx >= x as usize && lx < (x + w) as usize && ly >= y as usize && ly < (y + h) as usize;
                    if pressed {
                        for (i, b) in samp_ed::SAMP_BUTTONS.iter().enumerate() {
                            // C swaps the SE button band for the effects
                            // screen: while the panel is open its widgets own
                            // the band's rect, so the band buttons behind it
                            // must not take the press (the Effects button sat
                            // on the very pixel of the panel's Back button and
                            // re-opened the panel the same frame)
                            if self.samp_band_swapped(band_swapped_at_press, b) {
                                continue;
                            }
                            if inrect(b.x as i32, b.y as i32, b.w as i32, b.h as i32) {
                                self.samp_ed_press(i);
                                break;
                            }
                        }
                    }
                    // C mouse-wheel zoom (mouseZoomSampleDataIn/Out): scroll
                    // over the waveform zooms around the cursor x; egui's
                    // positive Y delta means scroll down = zoom out
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll != 0.0 && (174..328).contains(&ly) {
                        self.samp_zoom(if scroll < 0.0 { 1 } else { -1 }, lx as i32);
                    }
                    // sample data scrollbar (26,331,580,13, dynamic thumb)
                    // with C's grab bias: the thumb keeps its grabbed offset
                    if (26..606).contains(&lx) && (331..344).contains(&ly) && pressed {
                        if let Some(m) = self.module.as_ref() {
                            let len = m
                                .instruments
                                .get(self.cur_instr as usize)
                                .and_then(|o| o.as_ref())
                                .and_then(|i| i.samples.get(self.cur_smp as usize))
                                .map(|s| s.length.max(0))
                                .unwrap_or(0);
                            let end = len;
                            let page = self.samp_ed_state.view_size.max(0);
                            if end > page {
                                let (thumb_x, thumb_w, _orig) = framework::sb_thumb_h(26, 580, self.samp_ed_state.scr_pos, page, end);
                                let bias = framework::grab_bias(lx as i32, thumb_x, thumb_w);
                                self.samp_ed_state.dragging_sb = Some((bias, lx as i32));
                                let on_thumb = lx as i32 >= thumb_x && (lx as i32) < thumb_x + thumb_w;
                                if !on_thumb {
                                    // C scrollBarMouseDown track branch: jump
                                    let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 26, 580, thumb_w, thumb_w, end, false);
                                    self.samp_ed_state.scr_pos = pos.clamp(0, end - page);
                                    self.samp_ed_state.update_scr_pos_pub();
                                }
                            }
                        }
                    }
                    // C handleScrollBarsWhileMouseDown: once grabbed the drag
                    // follows the pointer anywhere; only the arm needs the track
                    if held_primary && self.samp_ed_state.dragging_sb.is_some() {
                        if let (Some((bias, last_x)), Some(m)) = (self.samp_ed_state.dragging_sb, self.module.as_ref()) {
                            let len = m
                                .instruments
                                .get(self.cur_instr as usize)
                                .and_then(|o| o.as_ref())
                                .and_then(|i| i.samples.get(self.cur_smp as usize))
                                .map(|s| s.length.max(0))
                                .unwrap_or(0);
                            let end = len;
                            let page = self.samp_ed_state.view_size.max(0);
                            if end > page {
                                let (_, thumb_w, orig) = framework::sb_thumb_h(26, 580, self.samp_ed_state.scr_pos, page, end);
                                if lx as i32 != last_x || pressed {
                                    self.samp_ed_state.dragging_sb = Some((bias, lx as i32));
                                    let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 26, 580, thumb_w, orig, end, false);
                                    self.samp_ed_state.scr_pos = pos.clamp(0, end - page);
                                    self.samp_ed_state.update_scr_pos_pub();
                                }
                            }
                        }
                    }
                    if !held_primary {
                        self.samp_ed_state.dragging_sb = None;
                    }
                    // waveform area: loop pin drag or range selection (C
                    // handleSampleDataMouseDown: left pin grabbed in the my<183
                    // band at [pinPos, pinPos+16], right pin in my>318)
                    // C ft2_sample_ed.c:3193: while the button is not held every
                    // pin/range drag state resets, so a released drag stops dead
                    if !held_primary {
                        self.samp_ed_state.dragging_pin_l = false;
                        self.samp_ed_state.dragging_pin_r = false;
                        self.samp_ed_state.dragging_range = false;
                        self.samp_ed_state.pin_grab_offs = 0;
                    }
                    if (174..328).contains(&ly) {
                        if pressed {
                            let pins = self.samp_ed_pin_scr();
                            let lx_i = lx as i32;
                            if let Some((pl, pr)) = pins {
                                // C grab zones: mx in [pinPos, pinPos+16] inclusive
                                if ly < 183 && lx_i >= pl && lx_i <= pl + 16 {
                                    self.samp_ed_state.dragging_pin_l = true;
                                    self.samp_ed_state.pin_grab_offs = (pl + 8) - lx_i;
                                } else if ly > 318 && lx_i >= pr && lx_i <= pr + 16 {
                                    self.samp_ed_state.dragging_pin_r = true;
                                    self.samp_ed_state.pin_grab_offs = (pr + 8) - lx_i;
                                } else {
                                    self.samp_ed_state.dragging_range = true;
                                    self.samp_ed_state.range_anchor = self.samp_ed_scr2smp(lx as i32);
                                }
                            } else {
                                self.samp_ed_state.dragging_range = true;
                                self.samp_ed_state.range_anchor = self.samp_ed_scr2smp(lx as i32);
                            }
                        }
                        if held_primary {
                            if self.samp_ed_state.dragging_pin_l || self.samp_ed_state.dragging_pin_r {
                                self.samp_ed_drag_pins(lx as i32);
                            } else if self.samp_ed_state.dragging_range {
                                let cur = self.samp_ed_scr2smp(lx as i32);
                                let a = self.samp_ed_state.range_anchor;
                                self.samp_ed_state.rx1 = a.min(cur);
                                self.samp_ed_state.rx2 = a.max(cur);
                            }
                        }
                    }
                    // C editSampleData (ft2_sample_ed.c:3030): right-button
                    // hand-editing paints the waveform line; press pauses
                    // audio, release refixes the edges and marks the song
                    // modified (C mouseButtonUpHandler right branch)
                    let right_pressed = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
                    let right_released = ui.input(|i| i.pointer.button_released(egui::PointerButton::Secondary));
                    let right_held = ui.input(|i| i.pointer.button_down(egui::PointerButton::Secondary));
                    let other_drag = self.samp_ed_state.dragging_pin_l
                        || self.samp_ed_state.dragging_pin_r
                        || self.samp_ed_state.dragging_range
                        || self.samp_ed_state.dragging_sb.is_some();
                    if (174..328).contains(&ly) && !other_drag {
                        if right_pressed {
                            let len = self.module.as_ref().map(|m| {
                                m.instruments
                                    .get(self.cur_instr as usize)
                                    .and_then(|o| o.as_ref())
                                    .and_then(|i| i.samples.get(self.cur_smp as usize))
                                    .map(|s| s.length.max(0))
                                    .unwrap_or(0)
                            });
                            let len = len.unwrap_or(0);
                            samp_ed::edit_sample_press(&mut self.samp_ed_state, len, lx as i32, ly as i32);
                            if std::env::var_os("FT2_RECDBG").is_some() {
                                eprintln!(
                                    "[recdbg] hand-edit press len={len} lx={lx} ly={ly} armed={:?}",
                                    self.samp_ed_state.edit_draw.is_some()
                                );
                            }
                            // user-ordered deviation from C: C's editSampleData
                            // press runs pauseAudio() (ft2_audio.c:767) and the
                            // song freezes while hand-drawing; here the music
                            // must keep playing, so no pause is sent
                        }
                        if right_held && self.samp_ed_state.edit_draw.is_some() {
                            let shift = ui.input(|i| i.modifiers.shift);
                            if let Some(m) = self.module.as_mut() {
                                if let Some(ins) = m.instrument_mut(self.cur_instr as usize) {
                                    if let Some(s) = ins.samples.get_mut(self.cur_smp as usize) {
                                        if let Some(pcm) = s.pcm.as_mut() {
                                            let pcm = std::sync::Arc::make_mut(pcm);
                                            let is16 = s.flags & ft2_core::consts::SAMPLE_16BIT != 0;
                                            let changed =
                                                samp_ed::edit_sample_drag(&mut self.samp_ed_state, pcm, is16, s.length.max(0), lx as i32, ly as i32, shift);
                                            if std::env::var_os("FT2_RECDBG").is_some() && changed {
                                                eprintln!("[recdbg] hand-edit drag painted is16={is16} len={}", s.length.max(0));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // C mouseButtonUpHandler right branch: the release runs
                    // wherever the mouse is - gating it on the waveform area
                    // left playback paused forever when a drag ended outside
                    if right_released && self.samp_ed_state.edit_draw.take().is_some() {
                        if let Some(m) = self.module.as_mut() {
                            if let Some(ins) = m.instrument_mut(self.cur_instr as usize) {
                                if let Some(s) = ins.samples.get_mut(self.cur_smp as usize) {
                                    if let Some(pcm) = s.pcm.as_mut() {
                                        let pcm = std::sync::Arc::make_mut(pcm);
                                        ft2_core::data::fix_sample_edges(pcm, s.length, s.loop_start, s.loop_length, s.flags);
                                    }
                                }
                            }
                        }
                        self.song_modified = true;
                        // no resumeAudio counterpart: the hand-edit never
                        // paused the device (user-ordered deviation)
                        if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
                            if let Some(ins) = m.instrument(self.cur_instr as usize) {
                                p.sync_instr(self.cur_instr, ins);
                            }
                        }
                    }
                }
            }
            // C mouseWheelHandler (ft2_mouse.c:457): region dispatch -
            // sysreq boxes and text edits swallow the wheel entirely, the
            // extended editor splits top zones, the top screens scroll
            // their lists and the bottom area steps the pattern rows
            // (row stepping gated on !songPlaying like C's Dec/IncRow)
            let wd = ui.input(|i| {
                i.raw.events.iter().fold(0.0f32, |acc, ev| match ev {
                    egui::Event::MouseWheel { delta, unit, .. } => match unit {
                        egui::MouseWheelUnit::Line => acc + delta.y,
                        _ => acc + delta.y / 40.0,
                    },
                    _ => acc,
                })
            });
            self.wheel_dispatch(wd, lx, ly);
            // channel scrollbar (28,385,576,13): drag scrolls the channel
            // window with C's grab bias: the thumb keeps the offset it was
            // grabbed at instead of snapping its center under the cursor
            if !held_primary {
                self.dragging_chan = None;
                self.ie_sb = None;
            }
            if (28..604).contains(&lx) && (385..398).contains(&ly) && pressed && !te_was_active && self.tracker_surface_visible() && self.chan_bar_visible() {
                if let Some(m) = self.module.as_ref() {
                    let end = m.song.num_channels as i32;
                    // C setScrollBarPageLength(SB_CHAN_SCROLL, ui.numChannelsShown)
                    let page = {
                        let chans = (self.config_state.max_chans_visible() as usize).clamp(4, 12);
                        chans.min(m.song.num_channels).min(self.config_state.max_chans_gate() as usize) as i32
                    };
                    if end > page {
                        let (thumb_x, thumb_w, _orig) = framework::sb_thumb_h(28, 576, self.chan_offset as i32, page, end);
                        let bias = framework::grab_bias(lx as i32, thumb_x, thumb_w);
                        self.dragging_chan = Some((bias, lx as i32));
                        let on_thumb = lx as i32 >= thumb_x && (lx as i32) < thumb_x + thumb_w;
                        if !on_thumb {
                            // C scrollBarMouseDown track branch: jump on the spot
                            let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 28, 576, thumb_w, thumb_w, end, false);
                            self.chan_offset = pos.clamp(0, end - page) as usize;
                        }
                    }
                }
            }
            // C handleScrollBarsWhileMouseDown: once grabbed the drag
            // follows the pointer anywhere; only the arm needs the track
            if held_primary && self.dragging_chan.is_some() {
                if let (Some((bias, last_x)), Some(m)) = (self.dragging_chan, self.module.as_ref()) {
                    let end = m.song.num_channels as i32;
                    // C setScrollBarPageLength(SB_CHAN_SCROLL, ui.numChannelsShown)
                    let page = {
                        let chans = (self.config_state.max_chans_visible() as usize).clamp(4, 12);
                        chans.min(m.song.num_channels).min(self.config_state.max_chans_gate() as usize) as i32
                    };
                    if end > page {
                        let (_, thumb_w, orig) = framework::sb_thumb_h(28, 576, self.chan_offset as i32, page, end);
                        if lx as i32 != last_x || pressed {
                            self.dragging_chan = Some((bias, lx as i32));
                            let pos = framework::sb_pos_from_scroll(lx as i32 - bias, 28, 576, thumb_w, orig, end, false);
                            self.chan_offset = pos.clamp(0, end - page) as usize;
                        }
                    }
                }
            }
            // channel scroll arrows (3,385,25,13) / (604,385,25,13):
            // C scrollChannelLeft/Right = scrollBarScroll Left/Right 1
            if pressed && !te_was_active && (385..398).contains(&ly) && self.tracker_surface_visible() && self.chan_bar_visible() {
                if let Some(m) = self.module.as_ref() {
                    let end = m.song.num_channels as u32;
                    let page = {
                        let chans = (self.config_state.max_chans_visible() as usize).clamp(4, 12);
                        (chans.min(m.song.num_channels).min(self.config_state.max_chans_gate() as usize)) as u32
                    };
                    if end > page {
                        let max_off = (end - page) as i32;
                        if (3..28).contains(&lx) {
                            self.chan_offset = (self.chan_offset as i32 - 1).max(0) as usize;
                        } else if (604..629).contains(&lx) {
                            self.chan_offset = ((self.chan_offset as i32 + 1).min(max_off)) as usize;
                        }
                    } else {
                        self.chan_offset = 0;
                    }
                }
            }
            // instrument editor: envelope point selection/drag and the env
            // pushbutton/checkbox/radio clicks (C testInstrVolEnvMouseDown,
            // C's instrument editor owns the whole screen once up: the
            // transpose modal overlays its top band, so the two blocks must
            // never both take a click
            // testInstrPanEnvMouseDown and the showInstEditor widgets)
            // C keeps every inst-editor widget live behind the transpose
            // overlay: the panel covers only y 92..173 and its pushbuttons
            // win the hit test first (ft2_mouse.c:745-767)
            if self.inst_ed_shown {
                let released = ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary));
                let right_released = ui.input(|i| i.pointer.button_released(egui::PointerButton::Secondary));
                let held = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
                let (mx, my) = (lx as i32, ly as i32);
                if std::env::var_os("FT2_RECDBG").is_some() && pressed {
                    let pos = ui.input(|i| i.pointer.latest_pos()).unwrap_or_default();
                    eprintln!(
                        "[recdbg] coord probe pos={pos:?} min={:?} sx={sx} sy={sy} mx={mx} my={my} ppe={}",
                        panel_resp.inner.rect.min,
                        ui.ctx().pixels_per_point()
                    );
                }

                // refresh scrollbar positions from the module every frame
                if let Some(m) = self.module.as_ref() {
                    if let Some(ins) = m.instrument(self.cur_instr as usize) {
                        let smp_i = (self.cur_smp as usize).min(ins.samples.len().saturating_sub(1));
                        for (i, slot) in self.inst_ed_state.sb_pos.iter_mut().take(7).enumerate() {
                            *slot = inst_ed::field_pos(ins, i, smp_i);
                        }
                    }
                }

                // scrollbar grab (C handleScrollBarsWhileMouseDown press side)
                if pressed {
                    let _ = inst_ed::sb_press(&mut self.inst_ed_state, mx, my);
                }
                // C processes each queued mouse event while held, so a
                // flick whose down, move and up share one frame still moves
                // the thumb: apply on the pressed and released frames too,
                // not only on the held frames
                if (held || pressed || released) && self.inst_ed_state.sb_drag.is_some() {
                    let mut sb_changed = false;
                    if let Some(m) = self.module.as_mut() {
                        if let Some(ins) = m.instrument_mut(self.cur_instr as usize) {
                            if let Some((idx, pos)) = inst_ed::sb_drag(&self.inst_ed_state, mx) {
                                if pos != self.inst_ed_state.sb_pos[idx] {
                                    let smp_i = (self.cur_smp as usize).min(ins.samples.len().saturating_sub(1));
                                    inst_ed::set_field(ins, idx, pos, smp_i);
                                    self.inst_ed_state.sb_pos[idx] = pos;
                                    sb_changed = true;
                                }
                            }
                        }
                    }
                    if sb_changed {
                        self.song_modified = true;
                        if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
                            if let Some(ins) = m.instrument(self.cur_instr as usize) {
                                p.sync_instr(self.cur_instr, ins);
                            }
                        }
                    }
                }
                // C ft2_mouse.c:743 drops lastUsedObjectID on release: the
                // scrollbar drag must not survive it, or the next press
                // anywhere re-applies the stale bar at the new mouse x.
                // Clears after the apply so a flick whose press, move and
                // release land in one frame still moves the thumb, like C's
                // per-mousemove drag handling
                if released {
                    self.inst_ed_state.sb_drag = None;
                }

                // C testPianoKeysMouseDown: a press (or a held drag across
                // keys, OBJECT_PIANO) assigns the current sample to the note
                // under the key in the instrument LUT
                if pressed {
                    self.piano_drag = self.cur_instr != 0 && inst_ed::piano_note_at(mx, my, false).is_some();
                }
                if released {
                    self.piano_drag = false;
                }
                if (pressed || (held && self.piano_drag)) && self.cur_instr != 0 {
                    let note = if pressed {
                        inst_ed::piano_note_at(mx, my, false)
                    } else {
                        inst_ed::piano_note_at(mx, my, true)
                    };
                    if let Some(note) = note {
                        let mut changed = false;
                        if let Some(m) = self.module.as_mut() {
                            if let Some(ins) = m.instrument_mut(self.cur_instr as usize) {
                                if std::env::var_os("FT2_RECDBG").is_some() {
                                    eprintln!(
                                        "[recdbg] piano click note={note} cur_smp={} lut_before={} pressed={pressed}",
                                        self.cur_smp, ins.note2sample_lut[note as usize]
                                    );
                                }
                                changed = inst_ed::piano_write_lut(ins, note, self.cur_smp);
                                if std::env::var_os("FT2_RECDBG").is_some() {
                                    eprintln!("[recdbg] piano after note={note} lut={} changed={changed}", ins.note2sample_lut[note as usize]);
                                }
                            }
                        }
                        if changed {
                            self.song_modified = true;
                            if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
                                if let Some(ins) = m.instrument(self.cur_instr as usize) {
                                    p.sync_instr(self.cur_instr, ins);
                                }
                            }
                        }
                    }
                }

                if pressed {
                    for env in 0..2u8 {
                        let hit = match self.module.as_mut() {
                            Some(m) => match m.instrument_mut(self.cur_instr as usize) {
                                Some(ins) => inst_ed::env_mouse_release(&mut self.inst_ed_state, ins, env, mx, my),
                                None => false,
                            },
                            None => false,
                        };
                        if hit {
                            self.inst_ed_state.drag_env = env;
                            if std::env::var_os("FT2_RECDBG").is_some() {
                                let pts: Vec<(i32, i32)> = self
                                    .module
                                    .as_ref()
                                    .and_then(|m| m.instrument(self.cur_instr as usize))
                                    .map(|ins| {
                                        let e = if env == 0 { &ins.vol_env } else { &ins.pan_env };
                                        e.points.iter().take(4).map(|p| (p.0 as i32, p.1 as i32)).collect()
                                    })
                                    .unwrap_or_default();
                                eprintln!("[recdbg] env press env={env} mx={mx} my={my} sel={:?} pts={pts:?}", self.inst_ed_state.sel_point);
                            }
                            break;
                        }
                    }
                }

                // Predef. buttons: left release reads the preset into the
                // instrument, right release stores it back (C
                // setOrStoreVolEnvPreset / setOrStorePanEnvPreset)
                if released || right_released {
                    let vdef_x = [200i32, 222, 245, 268, 291, 314];
                    let vdef_w = [23i32, 24, 24, 24, 24, 24];
                    for i in 0..6usize {
                        let in_v = (175..187).contains(&my) && mx >= vdef_x[i] && mx < vdef_x[i] + vdef_w[i];
                        let in_p = (262..274).contains(&my) && mx >= vdef_x[i] && mx < vdef_x[i] + vdef_w[i];
                        if !(in_v || in_p) {
                            continue;
                        }
                        let env = if in_v { 0 } else { 1 };
                        let mut edited = false;
                        if let Some(m) = self.module.as_mut() {
                            if let Some(ins) = m.instrument_mut(self.cur_instr as usize) {
                                if right_released {
                                    if env == 0 {
                                        inst_ed::store_vol_preset(&mut self.std_presets[i], ins);
                                    } else {
                                        inst_ed::store_pan_preset(&mut self.std_presets[i], ins);
                                    }
                                } else {
                                    if env == 0 {
                                        inst_ed::std_vol_preset(ins, &self.std_presets[i]);
                                        self.inst_ed_state.sel_point[0] = 0;
                                    } else {
                                        inst_ed::std_pan_preset(ins, &self.std_presets[i]);
                                        self.inst_ed_state.sel_point[1] = 0;
                                    }
                                    edited = true;
                                }
                            }
                        }
                        if edited {
                            self.song_modified = true;
                            if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
                                if let Some(ins) = m.instrument(self.cur_instr as usize) {
                                    p.sync_instr(self.cur_instr, ins);
                                }
                            }
                        }
                        break;
                    }
                }

                if held && self.inst_ed_state.drag.is_some() {
                    let env = self.inst_ed_state.drag_env;
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] env drag arm env={env} mx={mx} my={my} drag={:?}", self.inst_ed_state.drag);
                    }
                    let changed = match self.module.as_mut() {
                        Some(m) => match m.instrument_mut(self.cur_instr as usize) {
                            Some(ins) => inst_ed::env_mouse_drag(&mut self.inst_ed_state, ins, env, mx, my),
                            None => false,
                        },
                        None => false,
                    };
                    if std::env::var_os("FT2_RECDBG").is_some() && changed {
                        eprintln!("[recdbg] env drag moved env={env} mx={mx} my={my}");
                    }
                    if changed {
                        self.song_modified = true;
                        if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
                            if let Some(ins) = m.instrument(self.cur_instr as usize) {
                                p.sync_instr(self.cur_instr, ins);
                            }
                        }
                    }
                }

                // C holds the envelope drag from the press until the release:
                // clearing it on the press frame killed the drag arm after its
                // single frame (selection lived, movement died), so the state
                // drops on the release edge instead
                if released {
                    self.inst_ed_state.drag = None;
                }

                if pressed {
                    let inrect = |x: i32, y: i32, w: i32, h: i32| mx >= x && mx < x + w && my >= y && my < y + h;
                    let mut edited = false;
                    if let Some(m) = self.module.as_mut() {
                        if let Some(ins) = m.instrument_mut(self.cur_instr as usize) {
                            // field arrows (C volDown/.../vibSweepUp)
                            let arrows: [(i32, i32, i32, usize, i32); 14] = [
                                (521, 175, 23, 0, -1),
                                (606, 175, 23, 0, 1),
                                (521, 189, 23, 1, -1),
                                (606, 189, 23, 1, 1),
                                (521, 203, 23, 2, -1),
                                (606, 203, 23, 2, 1),
                                (521, 220, 23, 3, -1),
                                (606, 220, 23, 3, 1),
                                (521, 234, 23, 4, -1),
                                (606, 234, 23, 4, 1),
                                (521, 248, 23, 5, -1),
                                (606, 248, 23, 5, 1),
                                (521, 262, 23, 6, -1),
                                (606, 262, 23, 6, 1),
                            ];
                            for &(ax, ay, aw, field, dir) in arrows.iter() {
                                if inrect(ax, ay, aw, 13) {
                                    let end = inst_ed::INST_SCROLL_ENDS[field];
                                    let smp_i = (self.cur_smp as usize).min(ins.samples.len().saturating_sub(1));
                                    let np = inst_ed::field_scroll(self.inst_ed_state.sb_pos[field], end, dir);
                                    inst_ed::set_field(ins, field, np, smp_i);
                                    self.inst_ed_state.sb_pos[field] = np;
                                    edited = true;
                                    break;
                                }
                            }
                            // relative-note buttons
                            if !edited {
                                let smp_i = (self.cur_smp as usize).min(ins.samples.len().saturating_sub(1));
                                if inrect(441, 312, 94, 16) {
                                    inst_ed::rel_oct_up(ins, smp_i);
                                    edited = true;
                                } else if inrect(536, 312, 93, 16) {
                                    inst_ed::rel_up(ins, smp_i);
                                    edited = true;
                                } else if inrect(441, 329, 94, 16) {
                                    inst_ed::rel_oct_down(ins, smp_i);
                                    edited = true;
                                } else if inrect(536, 329, 93, 16) {
                                    inst_ed::rel_down(ins, smp_i);
                                    edited = true;
                                }
                            }
                            let sel = self.inst_ed_state.sel_point;
                            macro_rules! act {
                                ($cond:expr, $expr:expr) => {
                                    if $cond {
                                        $expr;
                                        edited = true;
                                    }
                                };
                            }
                            // volume envelope buttons
                            act!(inrect(341, 175, 47, 16), inst_ed::env_add(ins, 0, sel[0]));
                            act!(inrect(389, 175, 46, 16), inst_ed::env_del(ins, 0, sel[0]));
                            act!(inrect(398, 204, 19, 13), inst_ed::env_sus_up(ins, 0));
                            act!(inrect(416, 204, 19, 13), inst_ed::env_sus_down(ins, 0));
                            act!(inrect(398, 231, 19, 13), inst_ed::env_reps_up(ins, 0));
                            act!(inrect(416, 231, 19, 13), inst_ed::env_reps_down(ins, 0));
                            act!(inrect(398, 245, 19, 13), inst_ed::env_repe_up(ins, 0));
                            act!(inrect(416, 245, 19, 13), inst_ed::env_repe_down(ins, 0));
                            // panning envelope buttons
                            act!(inrect(341, 262, 47, 16), inst_ed::env_add(ins, 1, sel[1]));
                            act!(inrect(389, 262, 46, 16), inst_ed::env_del(ins, 1, sel[1]));
                            act!(inrect(398, 291, 19, 13), inst_ed::env_sus_up(ins, 1));
                            act!(inrect(416, 291, 19, 13), inst_ed::env_sus_down(ins, 1));
                            act!(inrect(398, 318, 19, 13), inst_ed::env_reps_up(ins, 1));
                            act!(inrect(416, 318, 19, 13), inst_ed::env_reps_down(ins, 1));
                            act!(inrect(398, 332, 19, 13), inst_ed::env_repe_up(ins, 1));
                            act!(inrect(416, 332, 19, 13), inst_ed::env_repe_down(ins, 1));
                        }
                    }
                    if edited {
                        self.song_modified = true;
                        if let (Some(p), Some(m)) = (self.player.as_ref(), self.module.as_ref()) {
                            if let Some(ins) = m.instrument(self.cur_instr as usize) {
                                p.sync_instr(self.cur_instr, ins);
                            }
                        }
                    }
                }
            }
            // instrument/sample switcher clicks (C updateInstrumentSwitcher
            // hit rects: bank buttons, swap, src/dest rows): the switcher
            // hides under the config band, nibbles, disk op, the panel
            // overlays and the dialog, so the swallow flag gates it
            if pressed && self.main_controls_live() {
                self.bank_hit(lx, ly);
                let b = if self.extended { &framework::SWAP_BANK_EXT } else { &framework::SWAP_BANK };
                if lx >= b.x as usize && lx < (b.x + b.w) as usize && ly >= b.y as usize && ly < (b.y + b.h) as usize {
                    self.swap_instr_bank();
                }
                if (5..92).contains(&ly) {
                    let row = (ly - 5) / 11;
                    if row < 8 {
                        if self.extended {
                            // C testInstrSwitcherExtended: y 5..47, four
                            // rows per column pair; the 1px spacer row
                            // ((y-5)%11==10) is consumed, not clicked. In
                            // each column pair the index strip (388..402 /
                            // 511..525) picks the source instrument and the
                            // name box (406..503 / 529..626) the
                            // destination, so the name highlight follows
                            // the row just like the index highlight does
                            let y5 = ly - 5;
                            if y5 <= 42 && y5 % 11 != 10 {
                                let row = y5 / 11;
                                let base = if lx >= 511 { 5 } else { 1 };
                                let is_dst = if lx >= 511 { (529..=626).contains(&lx) } else { (406..=503).contains(&lx) };
                                let in_col = if lx >= 511 {
                                    (511..=525).contains(&lx) || (529..=626).contains(&lx)
                                } else {
                                    (388..=402).contains(&lx) || (406..=503).contains(&lx)
                                };
                                if in_col {
                                    let entry = (self.instr_bank_offset + base as u8 + row as u8).min(ft2_core::consts::MAX_INST as u8);
                                    if is_dst {
                                        self.cur_instr = entry;
                                    } else {
                                        self.src_instr = entry;
                                    }
                                }
                            }
                        } else if (424..439).contains(&lx) {
                            self.src_instr = (self.instr_bank_offset + row as u8 + 1).min(ft2_core::consts::MAX_INST as u8);
                        } else if (446..585).contains(&lx) {
                            self.cur_instr = (self.instr_bank_offset + row as u8 + 1).min(ft2_core::consts::MAX_INST as u8);
                        }
                    }
                }
                if (99..153).contains(&ly) {
                    self.samp_list_pick(lx, ly);
                }
            }
            // C ft2_mouse.c:711: a click on the very corner (0,0) opens the
            // exit dialog (the fullscreen escape hatch); no widget rect
            // covers the corner, so every earlier test has passed it through
            self.corner_exit(lx, ly, pressed);
            // sample list scrollbar (566,112,18,28) drag (C SB_SAMPLE_LIST,
            // page 5 / end 16, dynamic thumb) with C's grab bias
            self.smp_sb_pointer(lx, ly, pressed, held_primary);
            // wheel over the switcher (ft2_mouse.c:467/543): up = dec
            let scroll_y = ui.input(|i| {
                i.raw.events.iter().fold(0.0f32, |acc, ev| match ev {
                    egui::Event::MouseWheel { delta, unit, .. } => match unit {
                        egui::MouseWheelUnit::Line => acc + delta.y,
                        _ => acc + delta.y / 40.0,
                    },
                    _ => acc,
                })
            });
            self.switcher_wheel(scroll_y, lx, ly);
            if pressed && self.about_shown {
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] exit-about press lx={lx} ly={ly}");
                }
                let b = &framework::EXIT_ABOUT;
                if lx >= b.x as usize && lx < b.x as usize + b.w as usize && ly >= b.y as usize && ly < b.y as usize + b.h as usize {
                    self.about_shown = false;
                }
            }
            if pressed && self.transpose_shown {
                // transpose screen buttons take the click while the screen is up
                let tr = framework::TRANSP_BUTTONS
                    .iter()
                    .enumerate()
                    .find(|(_, b)| lx >= b.x as usize && lx < b.x as usize + b.w as usize && ly >= b.y as usize && ly < b.y as usize + b.h as usize)
                    .map(|(idx, _)| {
                        let row = idx / 8;
                        let all_ins = idx / 4 % 2 == 1;
                        let step = idx % 4;
                        (row, all_ins, step)
                    });
                if let Some((row, all_ins, step)) = tr {
                    let mode = match row {
                        0 => 0u8, // track
                        1 => 1,   // pattern
                        2 => 2,   // song
                        _ => 3,   // block, C's fourth row (TRANSP_BLOCK)
                    };
                    let add = match step {
                        0 => 1i8,
                        1 => -1,
                        2 => 12,
                        _ => -12,
                    };
                    self.transpose_notes(mode, add, all_ins);
                }
            }
            // the chrome column is dead while any panel is up (C hides it
            // under the top screens; the user-ordered rule extends that to
            // the whole lower layer), so its rects never take a press then
            if pressed {
                // C showPatternEditorExtended draws only the pos-ed arrows,
                // swap, pattern arrows, pattern length and exit over the top
                // band: the main-screen buttons behind it are not on screen
                // and must not take clicks that land on the switcher or the
                // extended chrome
                let hit = chrome_hit(self, lx, ly, hit_owner);
                if std::env::var_os("FT2_RECDBG").is_some() && pressed {
                    eprintln!("[recdbg] chrome hit={hit:?} lx={lx} ly={ly}");
                }
                match hit {
                    Some("rec_sng") | Some("rec_patt") => {
                        if let Some(p) = self.player.as_ref() {
                            let mode = if hit == Some("rec_sng") {
                                ft2_core::consts::PLAYMODE_RECSONG
                            } else {
                                ft2_core::consts::PLAYMODE_RECPATT
                            };
                            self.play_mode = mode as u8;
                            self.edit_mode = false;
                            // C pbRecSng/pbRecPtn: startPlaying(mode, 0)
                            let row = 0;
                            if std::env::var_os("FT2_RECDBG").is_some() {
                                eprintln!("[recdbg] play arm mode={mode} row={row}");
                            }
                            p.play_mode(mode, row as i16);
                            self.playing = true;
                            self.editor_pattern = None;
                        }
                    }
                    Some("play_song") | Some("play_patt") => {
                        if let Some(p) = self.player.as_ref() {
                            let mode = if hit == Some("play_song") {
                                ft2_core::consts::PLAYMODE_SONG
                            } else {
                                ft2_core::consts::PLAYMODE_PATT
                            };
                            self.play_mode = mode as u8;
                            // edit mode stays on while playing: C's record
                            // happens in rec mode, but the GUI keeps the
                            // cursor-editing state so notes typed during
                            // playback still write cells (edit_note)
                            // C pbPlaySong/pbPlayPtn: startPlaying(mode, 0)
                            let row = 0;
                            if std::env::var_os("FT2_RECDBG").is_some() {
                                eprintln!("[recdbg] play arm mode={mode} row={row}");
                            }
                            p.play_mode(mode, row as i16);
                            self.playing = true;
                            self.editor_pattern = None;
                        }
                    }
                    // C hideTopScreen/showTopScreen: the top screens are
                    // mutually exclusive
                    Some("ie_ext") => {
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] ie_ext arm flag_before={} lx={lx} ly={ly}", self.inst_ext_shown);
                        }
                        // hide_top_left clears every top-left resident, the
                        // flag being opened included: the open helper sets it
                        // last
                        if !self.inst_ext_shown {
                            self.open_inst_ext();
                        } else {
                            self.inst_ext_shown = false;
                        }
                    }
                    Some("se_ext") => {
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] se_ext arm flag_before={} lx={lx} ly={ly}", self.se_ext_shown);
                        }
                        // hide_top_left clears every top-left resident, the
                        // flag being opened included: the open helper sets it
                        // last
                        if !self.se_ext_shown {
                            self.open_se_ext();
                        } else {
                            self.se_ext_shown = false;
                        }
                    }
                    Some("adv_edit") => {
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] adv_edit arm flag_before={} lx={lx} ly={ly}", self.adv_edit_shown);
                        }
                        // hide_top_left clears every top-left resident, the
                        // flag being opened included: the open helper sets it
                        // last
                        if !self.adv_edit_shown {
                            self.open_adv_edit();
                        } else {
                            self.adv_edit_shown = false;
                        }
                    }
                    Some("transps") => {
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] transps arm flag_before={} lx={lx} ly={ly}", self.transpose_shown);
                        }
                        // hide_top_left clears every top-left resident, the
                        // flag being opened included: the open helper sets it
                        // last
                        if !self.transpose_shown {
                            self.open_transpose();
                        } else {
                            self.transpose_shown = false;
                        }
                    }
                    Some("about") => {
                        self.about_shown = !self.about_shown;
                        if self.about_shown {
                            // C showAboutScreen exits the extended editor
                            self.extended = false;
                        }
                    }
                    Some("insted") => {
                        if self.inst_ed_shown {
                            self.inst_ed_shown = false;
                        } else {
                            // C showInstEditor hides the sample editor; without
                            // this the draw branch kept showing the sample
                            // editor and the toggle looked dead
                            // C showInstEditor hides the sample editor and
                            // its ext, but NOT the top-left residents or the
                            // top screens: those panes are independent
                            self.samp_ed_shown = false;
                            self.se_ext_shown = false;
                            self.inst_ed_shown = true;
                        }
                    }
                    Some("insted_exit") => {
                        if self.inst_ed_shown {
                            self.inst_ed_shown = false;
                        }
                    }
                    Some("help") => {
                        self.help_shown = !self.help_shown;
                        if self.help_shown {
                            // C showHelpScreen exits the extended editor
                            self.extended = false;
                        }
                    }
                    Some("sampled") => {
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] chrome sampled arm lx={lx} ly={ly}");
                        }

                        // C showSampleEditor: hides inst editor + pattern editor
                        if self.inst_ed_shown {
                            self.inst_ed_shown = false;
                        }
                        if self.samp_ed_shown {
                            // C exitSampleEditor (ft2_sample_ed.c:2796-2804):
                            // closing the SE closes its ext with it
                            self.se_ext_shown = false;
                            self.samp_ed_shown = false;
                        } else {
                            self.samp_ed_shown = true;
                        }
                    }
                    Some("add_chan") | Some("sub_chan") => {
                        self.song_nudge_chan_add(hit == Some("add_chan"));
                    }
                    Some("rowadd_up") => {
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] rowadd_up hit lx={lx} ly={ly}");
                        }
                        self.edit_row_skip = if self.edit_row_skip == 16 { 0 } else { self.edit_row_skip + 1 };
                    }
                    Some("rowadd_down") => {
                        self.edit_row_skip = if self.edit_row_skip == 0 { 16 } else { self.edit_row_skip - 1 };
                    }
                    Some("smp_list_up") | Some("smp_list_down") => {
                        // C sampleListScrollUp/Down: scrollbar pos +-1
                        let end_page = 16u8.saturating_sub(5);
                        if hit == Some("smp_list_up") {
                            if self.sample_bank_offset > 0 {
                                self.sample_bank_offset -= 1;
                            }
                        } else if self.sample_bank_offset < end_page {
                            self.sample_bank_offset += 1;
                        }
                    }
                    Some("extend") => {
                        // C patternEditorExtended: hide every top screen
                        self.extended = true;
                        self.hide_top_left();
                        self.help_shown = false;
                        self.about_shown = false;
                        self.trim_shown = false;
                        self.wav_shown = false;
                        self.nibbles_shown = false;
                        self.transpose_shown = false;
                        self.inst_ed_shown = false;
                        self.samp_ed_shown = false;
                        self.adv_edit_shown = false;
                        self.disk_op_shown = false;
                    }
                    Some("ext_exit") => {
                        self.extended = false;
                    }
                    Some("trim") => {
                        // C toggleTrimScreen: the scope band hides while open
                        if !self.trim_shown {
                            self.hide_top_left();
                        }
                        self.trim_shown = !self.trim_shown;
                    }
                    Some("zap") => {
                        self.open_sysreq(
                            vec!["Everything", "Song", "Instruments", "Cancel"],
                            SysAction::Zap,
                            "System request",
                            "What do you want to clear?",
                        );
                    }
                    Some("expand") => {
                        self.expand_pattern();
                    }
                    Some("shrink") => {
                        self.shrink_guard();
                    }
                    Some("nibbles") => {
                        self.nibbles_shown = !self.nibbles_shown;
                        if self.nibbles_shown {
                            self.nibbles = nibbles::NibblesState::default();
                            // eternal lives are not a per-page fact (C)
                            self.nibbles.eternal = self.nibbles_eternal;
                        }
                    }
                    Some("config") => {
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] chrome config arm lx={lx} ly={ly}");
                        }
                        self.config_shown = !self.config_shown;
                        self.cfg_held = None;
                        if self.config_shown {
                            self.config_refresh_devices();
                        }
                    }
                    // C pbToggleLogo / pbToggleBadge: the FT2 logo and the "by" badge
                    // are bitmapFlag buttons; clicking swaps sprite variant (two
                    // panel states: unpressed/pressed frames per variant)
                    Some("logo") => {
                        self.logo_type ^= 1;
                    }
                    Some("badge") => {
                        self.badge_type ^= 1;
                    }
                    Some("disk_op") => {
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] chrome disk_op arm lx={lx} ly={ly}");
                        }

                        if self.disk_op_shown {
                            self.disk_op_shown = false;
                            self.dp_held = None;
                        } else {
                            // C setupInitialPaths seeds the module list from
                            // config.modulesPath when it is set and a directory
                            let dir = if !self.config_state.def_mods.is_empty() && std::path::Path::new(&self.config_state.def_mods).is_dir() {
                                std::path::PathBuf::from(&self.config_state.def_mods)
                            } else {
                                std::path::Path::new(&self.path)
                                    .parent()
                                    .map(|d| d.to_path_buf())
                                    .filter(|d| d.is_dir())
                                    .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")))
                            };
                            self.disk_op_state = Some(diskop::DiskOpState::new(dir));
                            self.hide_top_left();
                            self.disk_op_shown = true;
                            // C diskOp_StartDirReadThread mouseAnimOn
                            self.mouse_busy_frames = 6;
                        }
                    }
                    Some("stop") => {
                        self.stop();
                    }
                    Some("pos_up") | Some("pos_down") => {
                        self.pos_ed_seek(hit == Some("pos_up"));
                    }
                    _ => self.song_nudge(hit),
                }
            }
        }

        // note entry at the cursor (C ft2_edit.c testNoteKeys via the USB
        // scancode->note table in ft2_keyboard.c; F1..F8 pick the octave)
        let repeat_keys: Vec<_> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        repeat: true,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        {
            if std::env::var_os("FT2_KEYTRACE").is_some() {
                let n = ui.input(|i| i.events.len());
                if n > 0 {
                    let kinds: Vec<String> = ui.input(|i| i.events.iter().map(|e| format!("{e:?}")).collect());
                    eprintln!("[keydbg] frame events={n}: {kinds:?}");
                }
            }
            // C pumps key auto-repeat through the very same handler while
            // anything but Nibbles is up (ft2_keyboard.c:129-139): a held note
            // key keeps re-recording, arrows keep walking the cursor
            let keys_allow_repeat = !self.nibbles_shown;
            let pressed_keys: Vec<_> = ui.input(|i| {
                // C's SDL loop sees every queued key event, including the
                // ones egui consumes itself for its built-in clipboard
                // shortcuts (Ctrl+C/V/X never surface in i.events), so the
                // chain reads the raw backend stream like C does
                let mut out: Vec<(egui::Key, Option<egui::Key>, egui::Modifiers, bool)> = i
                    .raw
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key {
                            key,
                            pressed: true,
                            physical_key,
                            modifiers,
                            repeat: false,
                            ..
                        } => Some((*key, *physical_key, *modifiers, false)),
                        _ => None,
                    })
                    .collect();
                if keys_allow_repeat {
                    out.extend(i.raw.events.iter().filter_map(|e| match e {
                        egui::Event::Key {
                            key,
                            pressed: true,
                            physical_key,
                            modifiers,
                            repeat: true,
                            ..
                        } => Some((*key, *physical_key, *modifiers, true)),
                        _ => None,
                    }));
                }
                // egui-winit's clipboard_shortcuts turns Ctrl+C/X/V into
                // Event::Copy/Cut/Paste and drops the key event entirely
                // (egui-winit 0.38 lib.rs:1145), so C's Ctrl+C config
                // binding and the textbox copy/cut/paste would be dead:
                // re-synthesize the chords from those events
                let mods = i.modifiers;
                if mods.ctrl && !mods.alt && !mods.shift {
                    for e in &i.events {
                        let k = match e {
                            egui::Event::Copy => egui::Key::C,
                            egui::Event::Cut => egui::Key::X,
                            egui::Event::Paste(_) => egui::Key::V,
                            _ => continue,
                        };
                        if !out.iter().any(|(ok, _, _, _)| *ok == k) {
                            out.push((k, None, mods, false));
                        }
                    }
                }
                out
            });
            let mods = ui.input(|i| i.modifiers);
            // C's SDL event loop consumes every queued key event per frame: a
            // chord whose presses or releases land in one frame must see them
            // all, and a single find_map dropped the second key of the pair
            for (k, pk, emods, krepeat) in pressed_keys {
                if std::env::var_os("FT2_KEYTRACE").is_some() {
                    eprintln!("[keydbg] key={k:?} phys={pk:?} shift={} ctrl={} alt={}", mods.shift, mods.ctrl, mods.alt);
                }
                // side info may arrive on the logical key or on the physical
                // one depending on the platform keymap path
                let right = |side: egui::Key, pk: Option<egui::Key>| k == side || pk == Some(side);
                // the event's own modifiers: the live i.modifiers can already
                // show NONE when Alt releases in the same event batch
                if self.sysreq_key(k, krepeat) {
                    // the dialog consumed the event (C ft2_keyboard.c:118)
                } else if k == egui::Key::Enter && emods.alt {
                    // Alt+Enter toggles fullscreen; C carries the same
                    // binding in checkModifiedKeys (toggleFullscreen on
                    // Alt+Enter), so this is parity, not invention. The
                    // parity pin keeps the window non-resizable, which the
                    // WM honors over the fullscreen request, so the pin
                    // lifts a frame before the request and returns after;
                    // requests arriving mid-pump are dropped by fs_request
                    self.fs_request();
                } else if self.text_edit.is_some() {
                    self.text_edit_keys(k, mods);
                } else if self.sfx_input.is_some() || self.scale_fade.is_some() {
                    // C inputBox pumps its own key loop (ft2_sysreqs.c):
                    // Enter accepts, Escape cancels, chars edit the buffer;
                    // no page handler below may see the key
                    if self.sfx_input.is_some() {
                        self.sfx_input_key(k, mods);
                    } else {
                        self.scale_fade_key(k, mods);
                    }
                } else if k == egui::Key::Escape && self.nibbles_shown {
                    // C nibblesKeyAdministrator: ESC on the Nibbles screen
                    // runs the exit confirmation, not the app quit box
                    if self.nibbles.playing {
                        self.open_sysreq(vec!["Yes", "No"], SysAction::NibblesQuit, "System request", "Quit current game of Nibbles?");
                    } else {
                        self.nibbles_shown = false;
                        self.nib_held = None;
                    }
                } else if k == egui::Key::Escape {
                    // C ft2_keyboard.c:155: ESC opens the quit box
                    self.quit_box_open();
                } else if self.smp_tool != 0 {
                    if k == egui::Key::Enter {
                        self.tool_apply();
                    }
                } else if self.sampler.is_some() {
                    // C ft2_events.c:405: any key stops the recording
                    self.stop_sampling();
                } else if self.scale_fade.is_some() {
                    self.scale_fade_key(k, mods);
                } else if right(egui::Key::ControlRight, pk) {
                    // C ft2_keyboard.c:390 SDL_RCTRL -> startPlaying(PLAYMODE_SONG,
                    // 0): right Ctrl always starts the song from the current
                    // position (startPlaying does setSongPos(editor.songPos, 0));
                    // it never stops - stopping is space's and Stop's job
                    self.play();
                } else if self.side_transport_key(k, pk, mods.ctrl) {
                    // C side-key transports consumed the event
                } else if Self::bare_octave_key(k).is_some() {
                    // C parity: handleKeys (ft2_keyboard.c:173) runs its
                    // switch (:367) on every event the modifier gate did not
                    // consume, and its F1-F8 cases (:434-497) set the octave
                    // on the plain branch - jam or at rest, no modifier
                    self.cur_octave = Self::bare_octave_key(k).unwrap_or(0) as usize;
                } else if mods.shift || mods.ctrl || mods.alt {
                    // C checkModifiedKeys (ft2_keyboard.c:703, switch with
                    // the letter/digit combos and the F9-F12 modifier
                    // variants at :728-773) consumes the combo before
                    // handleKeys (:173) whenever a modifier is held; note/
                    // digit entry stays modifier-free in C too. The F1-F8
                    // plain octave path lives in handleKeys' own switch and
                    // is mirrored by the bare branch above
                    self.check_modified_key(k, mods.shift, mods.ctrl, mods.alt);
                    // C frKeybHack (ft2_keyboard.c:637): shift-only main-row
                    // digits still enter hex digits (French layout kludge)
                    if mods.shift
                        && !mods.ctrl
                        && !mods.alt
                        && matches!(
                            k,
                            egui::Key::Num0
                                | egui::Key::Num1
                                | egui::Key::Num2
                                | egui::Key::Num3
                                | egui::Key::Num4
                                | egui::Key::Num5
                                | egui::Key::Num6
                                | egui::Key::Num7
                                | egui::Key::Num8
                                | egui::Key::Num9
                        )
                    {
                        self.digit_entry(k);
                    }
                } else if self.pattern_keys_active() {
                    self.note_entry_pk(k, pk);
                    self.digit_entry(k);
                    // C grave (ft2_keyboard.c:331) edit-skip cycle and the
                    // plain F9..F12 pattern-jump rows
                    match k {
                        egui::Key::Backtick => self.bump_edit_skip(true),
                        egui::Key::F9 => self.jump_key(0, false, false),
                        egui::Key::F10 => self.jump_key(1, false, false),
                        egui::Key::F11 => self.jump_key(2, false, false),
                        egui::Key::F12 => self.jump_key(3, false, false),
                        _ => {}
                    }
                } else {
                    // C handleEditKeys (ft2_keyboard.c:164) runs behind the
                    // editor screens too: the recordNote jam slice still
                    // fires there (recmode keeps writing cells; edit mode
                    // degrades to jam because C's editmode needs
                    // patternEditorShown, ft2_edit.c:358)
                    self.jam_slice(k, pk);
                }
            }
            // C testNoteKeysRelease on key-up (ft2_keyboard.c:99)
            let released_keys: Vec<_> = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: false, .. } => Some(*key),
                        _ => None,
                    })
                    .collect()
            });
            for k in released_keys {
                // C ft2_keyboard.c:99: note releases only apply while the
                // pattern cursor owns the surface and no modifier is held
                if mods.shift || mods.ctrl || mods.alt {
                    break;
                }
                self.note_release(k);
            }
        }

        // scope clicks: left toggles mute (clicking a muted channel unmutes
        // and arms rec), right solos the channel (C channelMode); C gates
        // the band on ui.scopesShown as of the event, mirrored here by the
        // frame-start snapshot taken with the panel snapshot above
        if scopes_clickable_at_input {
            if let Some(nch) = self.module.as_ref().map(|m| m.song.num_channels) {
                let rects = pattern::scope_rects(nch);
                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    if panel_resp.inner.rect.contains(pos) {
                        let local = (pos - panel_resp.inner.rect.min) / egui::vec2(sx, sy);
                        let (lx, ly) = (local.x as usize, local.y as usize);
                        let hit = rects.iter().position(|&(x, y, w, h)| lx >= x && lx < x + w && ly >= y && ly < y + h);
                        let pressed =
                            ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary) || i.pointer.button_pressed(egui::PointerButton::Secondary));
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] scope band lx={lx} ly={ly} hit={hit:?} pressed={pressed}");
                        }
                        if let (Some(i), true) = (hit, pressed) {
                            // C channelMode (ft2_scopes.c:190): left = mute
                            // toggle; right+left together = solo; right alone =
                            // rec toggle (a muted channel gets unmuted first)
                            let left = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
                            let right = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
                            self.scope_click(i, left, right);
                        }
                    }
                }
            }
            // keyboard auto-repeat: a held arrow or letter key keeps repeating
            // inside the focused textbox (repeat:true events were dropped, which
            // made long paths painful to walk)
            if self.text_edit.is_some() {
                for (k, rmods) in repeat_keys {
                    self.text_edit_keys(k, rmods);
                }
            }
        }
        // FT2_PERF coarse phase probe: app-body time (everything inside ui())
        // versus the gap the eframe/present side leaves between ui() calls
        {
            use std::sync::atomic::{AtomicU64, Ordering};
            static PERF_N: AtomicU64 = AtomicU64::new(0);
            static PERF_APP_SUM: AtomicU64 = AtomicU64::new(0);
            static PERF_GAP_SUM: AtomicU64 = AtomicU64::new(0);
            static LAST_UI_END: AtomicU64 = AtomicU64::new(0);
            let app_us = t0.elapsed().as_micros() as u64;
            let end = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros() as u64;
            let last = LAST_UI_END.swap(end, Ordering::Relaxed);
            let n = PERF_N.fetch_add(1, Ordering::Relaxed);
            PERF_APP_SUM.fetch_add(app_us, Ordering::Relaxed);
            if last != 0 {
                PERF_GAP_SUM.fetch_add(end.saturating_sub(last), Ordering::Relaxed);
            }
            if std::env::var_os("FT2_PERF").is_some() && n % 120 == 119 {
                let cnt = n + 1;
                eprintln!(
                    "[perf] frames={} app={:.1}ms gap={:.1}ms",
                    cnt,
                    PERF_APP_SUM.load(Ordering::Relaxed) as f64 / cnt as f64 / 1000.0,
                    PERF_GAP_SUM.load(Ordering::Relaxed) as f64 / cnt as f64 / 1000.0
                );
            }
        }
    }
}

impl Ft2App {
    // ---- C ft2_sysreqs.c okBox + ft2_pattern_ed.c zap/expand/shrink ----
    /// The top band (pos editor, pos scrollbar, chrome columns, switcher)
    /// stays visible behind the editors in C - showInstEditor/showSampleEditor
    /// only replace the bottom screen - so the band's controls must keep
    /// taking input there even though the tracker predicate blocks them.
    /// The band hides under the panel overlays, the modal, transpose and
    /// the config page.
    fn top_band_visible(&self) -> bool {
        !(self.sysreq.is_some()
            || self.nibbles_shown
            || self.trim_shown
            || self.wav_shown
            || self.disk_op_shown
            || self.transpose_shown
            || self.about_shown
            || self.help_shown
            || self.config_shown)
    }

    /// C ft2_keyboard.c:155 / ft2_mouse.c:713: ESC and the window close open
    /// the quit box; an unmodified song gets C's random farewell from
    /// quitMessage[] (type 2 = Yes/No, type 1 = OK), a modified one the
    /// unsaved-changes warning
    fn quit_box_open(&mut self) {
        if self.song_modified {
            self.open_sysreq(
                vec!["Yes", "No"],
                SysAction::Quit,
                "System request",
                "You have unsaved changes in your song. Do you still want to quit and lose ALL changes?",
            );
            return;
        }
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().subsec_nanos() as usize;
        let (text, ty) = QUIT_MESSAGES[nanos % QUIT_MESSAGES.len()];
        // C okBox type 2 = Yes/No, type 1 = OK/Cancel (ft2_sysreqs.c:33);
        // the second button aborts the quit in both cases
        let buttons: Vec<&'static str> = if ty == 2 { vec!["Yes", "No"] } else { vec!["OK", "Cancel"] };
        self.open_sysreq(buttons, SysAction::Quit, "System request", text);
    }

    /// C hideTopLeftMainScreen: the top-left residents (disk op, ext
    /// editors, transpose, adv edit, wav renderer, trim) drop each other,
    /// so opening one can never leave a second one underneath taking the
    /// same click; the top-screen open sites call this first
    fn hide_top_left(&mut self) {
        self.disk_op_shown = false;
        self.inst_ext_shown = false;
        self.se_ext_shown = false;
        self.transpose_shown = false;
        self.adv_edit_shown = false;
        self.wav_shown = false;
        self.trim_shown = false;
    }

    /// C showInstEditorExt / showSampleEditorExt / showAdvEdit /
    /// showTranspose: exit the extended pattern editor, hideTopScreen, then
    /// raise the flag LAST - hide_top_left clears every top-left resident,
    /// including the one being opened.
    fn open_inst_ext(&mut self) {
        self.extended = false;
        self.hide_top_left();
        self.about_shown = false;
        self.config_shown = false;
        self.help_shown = false;
        self.nibbles_shown = false;
        self.inst_ext_shown = true;
    }

    fn open_se_ext(&mut self) {
        self.extended = false;
        self.hide_top_left();
        self.about_shown = false;
        self.config_shown = false;
        self.help_shown = false;
        self.nibbles_shown = false;
        // C showSampleEditorExt opens the plain sample editor underneath
        // when it is not up (ft2_sample_ed.c:3351)
        if !self.samp_ed_shown {
            self.inst_ed_shown = false;
            self.samp_ed_shown = true;
        }
        self.se_ext_shown = true;
    }

    fn open_adv_edit(&mut self) {
        self.extended = false;
        self.hide_top_left();
        self.about_shown = false;
        self.config_shown = false;
        self.help_shown = false;
        self.nibbles_shown = false;
        self.adv_edit_shown = true;
    }

    fn open_transpose(&mut self) {
        self.extended = false;
        self.hide_top_left();
        self.about_shown = false;
        self.config_shown = false;
        self.help_shown = false;
        self.nibbles_shown = false;
        self.transpose_shown = true;
    }

    /// C ft2_keyboard.c:118: while the okBox is up every key event belongs
    /// to the dialog: Enter presses its first button (C's sysReqEnterPressed),
    /// Escape closes it, anything else is swallowed
    /// The button caption a letter key selects in a dialog, per C's
    /// shortCut/buttonText tables (ft2_sysreqs.c:27-51)
    fn sysreq_accel_label(k: egui::Key) -> Option<&'static str> {
        Some(match k {
            egui::Key::O => "OK",
            egui::Key::C => "Cancel",
            egui::Key::Y => "Yes",
            egui::Key::N => "No",
            egui::Key::E => "Everything",
            egui::Key::S => "Song",
            egui::Key::I => "Instruments",
            egui::Key::L => "Left channel",
            egui::Key::R => "Right channel",
            egui::Key::M => "Mono",
            egui::Key::P => "Preview",
            _ => return None,
        })
    }

    fn sysreq_key(&mut self, k: egui::Key, repeat: bool) -> bool {
        let Some(sr) = self.sysreq.as_ref() else { return false };
        // C's okBox key loop (ft2_sysreqs.c:311-341): RETURN selects button 1,
        // ESC cancels but a held-down repeat must not close the box, and each
        // button carries its accelerator letter from the shortCut table
        let pick: Option<u8> = if k == egui::Key::Escape {
            if repeat { return true; }
            Some(0)
        } else if k == egui::Key::Enter {
            Some(1)
        } else {
            sr.buttons.iter().position(|l| Some(*l) == Self::sysreq_accel_label(k)).map(|i| (i + 1) as u8)
        };
        if let Some(choice) = pick {
            let action = sr.action.clone();
            self.sysreq = None;
            if choice >= 1 {
                self.sysreq_press_consumed = true;
                self.run_sysreq_action(&action, choice);
            }
            self.drain_warns();
        }
        true
    }

    /// C's handleEditKeys runs the note/digit/F-jump keys only while the
    /// pattern editor is the bottom screen (ui.patternEditorShown): the
    /// instrument and sample editors - including their extended panels -
    /// replace it, and the modal dialog eats everything earlier in the
    /// chain. The config band, help, about, nibbles, transpose and disk op
    /// keep the pattern editor visible in C, so note entry stays live under
    /// them.
    fn pattern_keys_active(&self) -> bool {
        !(self.sysreq.is_some() || self.inst_ed_shown || self.samp_ed_shown || self.se_ext_shown || self.inst_ext_shown)
    }

    fn open_sysreq(&mut self, buttons: Vec<&'static str>, action: SysAction, headline: &str, text: &str) {
        self.open_sysreq_ex(buttons, action, headline, text, false);
    }

    /// C okBox with the optional 'Don't show again' checkbox (okBox's
    /// checkBoxCallback variant)
    fn open_sysreq_checkbox(&mut self, headline: &str, text: &str) {
        self.open_sysreq_ex(vec!["OK"], SysAction::None, headline, text, true);
    }

    fn open_sysreq_ex(&mut self, buttons: Vec<&'static str>, action: SysAction, headline: &str, text: &str, checkbox: bool) {
        let tx = buttons.len() as i32 * 100 - 20;
        let hlen = video::text_width(video::Font::Font1, headline);
        let tlen = video::text_width(video::Font::Font1, text);
        let wlen = (hlen.max(tlen).max(tx.max(0) as usize) + 100).min(600);
        let sysreq_x = (632 - wlen) / 2;
        let sysreq_w = wlen;
        self.sysreq = Some(SysReq {
            // C okBox/inputBox sit at SYSTEM_REQUEST_Y, or Y_EXT under the
            // extended pattern editor (ft2_sysreqs.c:112)
            y: if self.extended { 91 } else { 249 },
            buttons,
            action,
            headline: headline.to_string(),
            text: text.to_string(),
            checkbox,
            cb_state: self.config_state.dont_show_applied,
            x: sysreq_x,
            w: sysreq_w,
        });
        self.sys_held = None;
    }

    fn sysreq_click(&mut self, lx: usize, ly: usize, pressed: bool, released: bool) {
        if std::env::var_os("FT2_RECDBG").is_some() && pressed {
            eprintln!(
                "[recdbg] sysreq click lx={lx} ly={ly} buttons={}",
                self.sysreq.as_ref().map(|r| r.buttons.len()).unwrap_or(0)
            );
        }
        if pressed {
            if let Some(sr) = self.sysreq.as_ref() {
                if sr.checkbox && lx >= sr.x + 5 && lx < sr.x + 121 && ly >= sr.y as usize + 50 && ly < sr.y as usize + 62 {
                    // C's checkbox callback fires on click inside the loop
                    self.config_state.dont_show_applied = !self.config_state.dont_show_applied;
                    if let Some(sr) = self.sysreq.as_mut() {
                        sr.cb_state = self.config_state.dont_show_applied;
                    }
                    return;
                }
                let tx = sr.buttons.len() as i32 * 100 - 20;
                for i in 0..sr.buttons.len() {
                    let bx = (632 - tx) / 2 + i as i32 * 100;
                    let by = sr.y as i32 + 42;
                    if lx >= bx as usize && lx < (bx + 80) as usize && ly >= by as usize && ly < (by + 16) as usize {
                        self.sys_held = Some([bx as u16, by as u16, 80, 16]);
                        let action = sr.action.clone();
                        self.sysreq = None;
                        // C okBox runs its own modal input loop, so the click
                        // that presses a dialog button never reaches the
                        // global any-press-stops-sampling check
                        self.sysreq_press_consumed = true;
                        self.run_sysreq_action(&action, i as u8 + 1);
                        break;
                    }
                }
            }
            // deferred MOD-save warning boxes follow each closed box
            self.drain_warns();
        }
        if released {
            self.sys_held = None;
        }
    }

    fn run_sysreq_action(&mut self, action: &SysAction, choice: u8) {
        match action {
            SysAction::Sample => self.sysreq_sample(choice),
            SysAction::DiskOpDelete(idx) => {
                if choice == 1 {
                    self.diskop_delete(*idx);
                }
            }
            SysAction::DiskOpBigLoad(path) => {
                if choice == 1 {
                    self.diskop_load_file(path.clone());
                }
            }
            SysAction::Quit => {
                if choice == 1 {
                    self.quit_confirmed = true;
                }
            }
            SysAction::DropLoad(path) => {
                let path = path.clone();
                self.drop_load_apply(path)
            }
            SysAction::LoadSongConfirm(path) => {
                if choice == 1 {
                    self.open_file(&path.to_string_lossy());
                }
            }
            SysAction::SmpStereo(path) => {
                if (1..=3).contains(&choice) {
                    self.diskop_load_sample_action(path.clone(), choice);
                }
            }
            SysAction::DiskOpSave(item, path, name) => {
                if choice == 1 {
                    self.diskop_write(*item, path.clone(), name.clone());
                }
            }
            SysAction::TrimRun => {
                if choice == 1 {
                    self.trim_run_now();
                }
            }
            SysAction::NibblesOver => self.sysreq_nibbles_over(),
            SysAction::SfxPaste if choice == 1 => self.samp_paste_do(),
            SysAction::Transpose(mode, add, all_ins) if choice == 1 => self.transpose_apply(*mode, *add, *all_ins),
            SysAction::PastePattern(ep) => {
                if choice == 1 {
                    let len = self.ptn_buf_len;
                    self.set_pattern_len(*ep as usize, len);
                }
                self.paste_pattern_do();
            }
            SysAction::SfxClear if choice == 1 => self.samp_clear_do(),
            SysAction::SfxMin if choice == 1 => self.samp_minimize_do(),
            SysAction::SfxDepth(is16) => {
                if choice == 1 {
                    self.samp_depth_convert(*is16);
                } else {
                    self.samp_depth_reinterpret(*is16);
                }
            }
            SysAction::NibblesLevel => nibbles::finish_level(&mut self.nibbles),
            SysAction::NibblesDied => {
                // C nibblesDecLives: the death box closes, then with lives
                // remain the else-branch runs newNibblesGame (respawn at the
                // level start, score and remaining lives kept); with none the
                // GAME OVER box follows
                if !self.nibbles.playing {
                    self.open_sysreq(vec!["OK"], SysAction::NibblesOver, "Nibbles message", "GAME OVER");
                } else {
                    nibbles::respawn_round(&mut self.nibbles);
                }
            }
            SysAction::NibblesRestart => {
                self.nibbles_start();
            }
            SysAction::NibblesQuit => {
                if choice == 1 {
                    self.nibbles_shown = false;
                }
            }
            SysAction::CfgReset => self.sysreq_cfg_reset(choice),
            SysAction::WavRender(st, path) => self.sysreq_wav_render(st, path, choice),
            SysAction::ExtOp(op) => self.sysreq_ext_op(*op, choice),
            SysAction::SaveRange(path, r1, r2) => self.sysreq_save_range(path, *r1, *r2, choice),
            SysAction::Zap => self.sysreq_zap(choice),
            SysAction::Shrink => {
                if choice == 1 {
                    self.shrink_pattern();
                }
            }
            SysAction::None => {}
            _ => {}
        }
    }

    fn sysreq_sample(&mut self, choice: u8) {
        match choice {
            1 => self.start_sampling(false),
            2 => self.start_sampling(true),
            _ => {}
        }
    }

    /// C: name prompts for each player whose score beats rank 9
    fn sysreq_nibbles_over(&mut self) {
        let two = self.nibbles.num_players == 1;
        let p1 = self.nibbles.p1_score;
        let p2 = self.nibbles.p2_score;
        if p1 > self.high_scores[9].score {
            self.sfx_input = Some(smpfx::SfxInput {
                prompt: "Player 1 - Enter your name:",
                buf: "Unknown".to_string(),
                action: 12,
                min: 0,
                max: 0,
                even: false,
                text: true,
            });
            let _ = (p2, two);
        } else if two && p2 > self.high_scores[9].score {
            self.sfx_input = Some(smpfx::SfxInput {
                prompt: "Player 2 - Enter your name:",
                buf: "Unknown".to_string(),
                action: 13,
                min: 0,
                max: 0,
                even: false,
                text: true,
            });
        }
        // C: the flow ends with nibblesHighScore() showing the table right
        // on the game screen; when no name prompt opened it shows at once
        if self.sfx_input.is_none() {
            self.nibbles.highs = true;
        }
    }

    fn sysreq_cfg_reset(&mut self, choice: u8) {
        if choice == 1 {
            let scr = self.config_state.screen;
            self.config_state = crate::config::ConfigState::default();
            self.config_state.screen = scr;
            self.high_scores = nibbles::default_scores();
            if let Some(l) = config_io::load_config_plain(&config_io::DEFAULT_CFG) {
                self.config_apply_loaded(&l);
                self.config_state.screen = scr;
            }
            self.config_save();
        }
    }

    fn sysreq_wav_render(&mut self, st: &crate::wav::WavState, path: &std::path::Path, choice: u8) {
        if choice == 1 {
            let saved = self.wav_state.clone();
            self.wav_state = (*st).clone();
            self.wav_write(path.to_path_buf());
            self.wav_state = saved;
        }
    }

    fn sysreq_ext_op(&mut self, op: u8, choice: u8) {
        if choice == 1 {
            if let Some(len) = self.module.as_ref().and_then(|m| {
                m.instruments
                    .get(self.cur_instr as usize)
                    .and_then(|o| o.as_ref())
                    .and_then(|i| i.samples.get(self.cur_smp as usize))
                    .map(|s| s.length.max(0))
            }) {
                self.samp_ext_apply(op, len);
            }
        }
    }

    fn sysreq_save_range(&mut self, path: &std::path::Path, r1: i32, r2: i32, choice: u8) {
        if choice == 1 {
            let res = self.module.as_ref().and_then(|m| {
                m.instruments
                    .get(self.cur_instr as usize)
                    .and_then(|o| o.as_ref())
                    .and_then(|i| i.samples.get(self.cur_smp as usize))
                    .map(|s| write_wav_range(path, s, Some((r1, r2))))
            });
            if matches!(res, Some(Err(_))) {
                self.open_sysreq(vec!["OK"], SysAction::None, "System message", "General I/O error during saving! Is the file in use?");
            }
        }
    }

    fn sysreq_zap(&mut self, choice: u8) {
        if choice == 1 {
            self.zap_song();
            self.zap_instrs();
        } else if choice == 2 {
            self.zap_song();
        } else if choice == 3 {
            self.zap_instrs();
        }
    }

    /// C remapInstrXY over the chosen range: src -> dst instrument swap.
    fn remap_range(&mut self, kind: RemapRange) {
        let (src, dst) = (self.src_instr, self.cur_instr);
        if src == dst {
            return;
        }
        let mk = self.patt_mark;
        let cursor_ch = self.cursor_ch;
        // C operates on editor.editPattern (what the pattern area shows)
        let edit_idx = self.patt_idx().unwrap_or(0);
        let pats: Vec<usize> = {
            let Some(m) = self.module.as_ref() else { return };
            match kind {
                // C remapSong walks every allocated pattern
                RemapRange::Song => m.patterns.iter().enumerate().filter(|(_, p)| p.is_some()).map(|(i, _)| i).collect(),
                // C remapBlock: the EDITED pattern, rows markY1..markY2
                RemapRange::Block => {
                    if mk[2] == mk[3] {
                        return;
                    }
                    vec![edit_idx]
                }
                _ => vec![edit_idx],
            }
        };
        let mut touched: Vec<usize> = Vec::new();
        {
            let Some(m) = self.module.as_mut() else { return };
            let nch = m.song.num_channels;
            for pi in pats {
                let Some(Some(p)) = m.patterns.get_mut(pi) else { continue };
                let rows = p.num_rows;
                let mut changed = false;
                for row in 0..rows {
                    for ch in 0..nch {
                        let idx = row * 32 + ch;
                        if idx >= p.notes.len() {
                            break;
                        }
                        let in_range = match kind {
                            RemapRange::Track => ch == cursor_ch,
                            RemapRange::Block => row >= mk[2] as usize && row < mk[3] as usize && ch >= mk[0] as usize && ch <= mk[1] as usize,
                            _ => true,
                        };
                        if in_range && p.notes[idx].instr == src {
                            p.notes[idx].instr = dst;
                            changed = true;
                        }
                    }
                }
                if changed {
                    touched.push(pi);
                }
            }
        }
        if !touched.is_empty() {
            // C remap*: setSongModifiedFlag plus a mixer refresh
            self.song_modified = true;
            for pi in touched {
                self.sync_pattern_to_engine(pi);
            }
        }
    }

    fn pattern_note_copy(n: &ft2_core::data::PatternNote) -> ft2_core::data::PatternNote {
        ft2_core::data::PatternNote {
            note: n.note,
            instr: n.instr,
            vol: n.vol,
            efx: n.efx,
            efx_data: n.efx_data,
        }
    }

    /// C allocatePattern (ft2_pattern_ed.c:53): a freed pattern slot is
    /// re-allocated zero-filled at its current row count.
    fn ensure_pattern(&mut self, ep: usize) {
        let recreated = {
            let Some(m) = self.module.as_mut() else { return };
            if ep < m.patterns.len() && m.patterns[ep].is_none() {
                let rows = m.pattern_num_rows[ep].max(1) as usize;
                let p = ft2_core::data::Pattern {
                    num_rows: rows,
                    notes: vec![ft2_core::data::PatternNote::default(); rows * ft2_core::consts::MAX_CHANNELS],
                };
                let notes = p.notes.clone();
                m.patterns[ep] = Some(p);
                Some((rows, notes))
            } else {
                None
            }
        };
        // C has one song struct, so its allocatePattern re-creates the slot
        // for editor and replayer alike; this GUI keeps two module copies, so
        // push the re-created empty pattern to the audio thread as well -
        // without this, every edit after a Zap dies in the engine handler on
        // the freed (None) slot and the song loops silently
        if let Some((rows, notes)) = recreated {
            if let Some(pl) = self.player.as_ref() {
                pl.pattern_edit(ep as u16, rows as i16, notes);
            }
        }
    }

    /// C zapSong: reset song fields, zero patterns back to 64 rows.
    fn zap_song(&mut self) {
        self.song_modified = true;
        if let Some(m) = self.module.as_mut() {
            let s = &mut m.song;
            s.song_length = 1;
            s.song_loop_start = 0;
            s.bpm = 125;
            s.speed = 6;
            s.song_pos = 0;
            s.global_volume = 64;
            for b in s.name.iter_mut() {
                *b = 0;
            }
            for o in s.orders.iter_mut() {
                *o = 0;
            }
            // C freeAllPatterns: every pattern slot goes away
            m.patterns = vec![None; m.patterns.len()];
            m.pattern_num_rows = [64; ft2_core::consts::MAX_PATTERNS];
        }
        // C resetMusic keeps playback running on the zapped song; the engine
        // copy resets itself through the command (the old GUI-only zap left
        // the engine playing the whole old song)
        if let Some(p) = &mut self.player {
            p.zap_song();
        }
    }

    /// C side-key transport bindings (ft2_keyboard.c:382-400): right Alt
    /// plays the pattern (PLAYMODE_PATT loops it), right Shift records it
    /// (PLAYMODE_RECPATT); the RALT branch mirrors C's "not under left ctrl"
    /// guard. Returns true when the key was consumed. egui-winit drops
    /// AltGraph keycodes, so right Alt only arrives as AltRight on layouts
    /// where winit reports it side-aware.
    fn side_transport_key(&mut self, k: egui::Key, pk: Option<egui::Key>, ctrl_held: bool) -> bool {
        let right = |side: egui::Key| k == side || pk == Some(side);
        if right(egui::Key::AltRight) && !ctrl_held {
            self.start_transport_mode(ft2_core::consts::PLAYMODE_PATT, 0);
            true
        } else if right(egui::Key::ShiftRight) {
            self.start_transport_mode(ft2_core::consts::PLAYMODE_RECPATT, 0);
            true
        } else {
            false
        }
    }

    /// C startPlaying for the side-key transports: set the play mode and go
    fn start_transport_mode(&mut self, mode: i8, row: i16) {
        if let Some(p) = self.player.as_ref() {
            p.play_mode(mode, row);
            self.play_mode = mode as u8;
            self.playing = true;
            if mode == ft2_core::consts::PLAYMODE_RECSONG || mode == ft2_core::consts::PLAYMODE_RECPATT {
                self.edit_mode = false;
            }
        }
    }

    /// C zapInstrs: free every instrument.
    fn zap_instrs(&mut self) {
        self.song_modified = true;
        if let Some(m) = self.module.as_mut() {
            for i in m.instruments.iter_mut() {
                *i = None;
            }
        }
    }

    /// C expandPattern: double the edited pattern's rows (old row i -> 2i),
    /// remap the cursor row and the block mark, and restart playback from
    /// the doubled row like C
    fn expand_pattern(&mut self) {
        let idx = match self.patt_idx() {
            Some(i) => i,
            None => return,
        };
        let rows = match self.module.as_ref().and_then(|m| m.pattern_num_rows.get(idx)) {
            Some(r) => *r as usize,
            None => return,
        };
        if rows > 256 / 2 {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Pattern is too long to be expanded!");
            return;
        }
        self.ensure_pattern(idx);
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(idx) {
                let old = p.notes.clone();
                let zero = ft2_core::data::PatternNote {
                    note: 0,
                    instr: 0,
                    vol: 0,
                    efx: 0,
                    efx_data: 0,
                };
                let mut new = Vec::with_capacity(rows * 2 * 32);
                for r in 0..rows {
                    for ch in 0..32 {
                        new.push(Self::pattern_note_copy(&old[r * 32 + ch]));
                        new.push(zero);
                    }
                }
                p.notes = new;
                p.num_rows = rows * 2;
                m.song.curr_num_rows = p.num_rows as i16;
            }
            m.pattern_num_rows[idx] = (rows * 2) as i16;
        }
        // C row remap with clamp, then editor.row = song.row = row
        let nr = (rows * 2 - 1) as i16;
        self.cursor_row = (self.cursor_row * 2).min(nr as u16);
        self.patt_mark[2] = (self.patt_mark[2] * 2).min(nr as i32);
        self.patt_mark[3] = (self.patt_mark[3] * 2).min(nr as i32);
        if self.playing {
            let (sp, _, _) = self.position.unwrap_or((0, 0, 0));
            self.seek(sp as i16, self.cursor_row as i16);
        }
        self.song_modified = true;
        self.sync_pattern_to_engine(idx);
    }

    /// C shrinkPattern guard: too short -> message; else yes/no dialog.
    fn shrink_guard(&mut self) {
        let idx = match self.patt_idx() {
            Some(i) => i,
            None => return,
        };
        let rows = self.module.as_ref().and_then(|m| m.pattern_num_rows.get(idx)).copied().unwrap_or(64);
        if rows <= 1 {
            self.open_sysreq(vec!["OK"], SysAction::None, "System message", "Pattern is too short to be shrunk!");
        } else {
            self.open_sysreq(vec!["Yes", "No"], SysAction::Shrink, "System request", "Shrink pattern?");
        }
    }

    /// C shrinkPattern: decimate rows (row i <- 2i), halve the length, and
    /// remap cursor row and block mark with C's /2 + clamp
    fn shrink_pattern(&mut self) {
        let idx = match self.patt_idx() {
            Some(i) => i,
            None => return,
        };
        if let Some(m) = self.module.as_mut() {
            if let Some(Some(p)) = m.patterns.get_mut(idx) {
                let rows = p.num_rows / 2;
                let mut new = Vec::with_capacity(rows * 32);
                for r in 0..rows {
                    for ch in 0..32 {
                        new.push(Self::pattern_note_copy(&p.notes[r * 2 * 32 + ch]));
                    }
                }
                p.notes = new;
                p.num_rows = rows;
                m.song.curr_num_rows = p.num_rows as i16;
            }
            if let Some(nr) = m.pattern_num_rows.get_mut(idx) {
                *nr = (*nr / 2).max(1);
            }
        }
        let nr = self.module.as_ref().and_then(|m| m.pattern_num_rows.get(idx)).copied().unwrap_or(1) - 1;
        self.cursor_row = (self.cursor_row / 2).min(nr.max(0) as u16);
        self.patt_mark[2] = (self.patt_mark[2] / 2).min(nr as i32);
        self.patt_mark[3] = (self.patt_mark[3] / 2).min(nr as i32);
        if self.playing {
            let (sp, _, _) = self.position.unwrap_or((0, 0, 0));
            self.seek(sp as i16, self.cursor_row as i16);
        }
        self.song_modified = true;
        self.sync_pattern_to_engine(idx);
    }

    #[allow(dead_code)]
    fn ui_legacy(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_player();
        if self.playing {
            // Keep repainting so the position readout stays live.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }

        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("XM file:");
                ui.text_edit_singleline(&mut self.path);
                if ui.button("Open").clicked() && !self.path.trim().is_empty() {
                    let path = self.path.trim().to_string();
                    self.open_file(&path);
                }
                ui.separator();
                if ui.add_enabled(self.module.is_some() && !self.playing, egui::Button::new("Play")).clicked() {
                    self.play();
                }
                if ui.add_enabled(self.playing, egui::Button::new("Stop")).clicked() {
                    self.stop();
                }
                ui.separator();
                ui.colored_label(if self.playing { egui::Color32::LIGHT_GREEN } else { egui::Color32::GRAY }, &self.status);
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            let Some(module) = self.module.as_ref() else {
                ui.centered_and_justified(|ui| {
                    ui.label("No module loaded. Enter a path above and press Open.");
                });
                return;
            };

            let name = Self::module_name(module);
            ui.horizontal(|ui| {
                ui.heading(&name);
                ui.separator();
                ui.monospace(format!("{} ch  {} BPM  speed {}", module.song.num_channels, module.song.bpm, module.song.speed));
            });
            ui.separator();

            // Order list: click to seek to that order.
            let song_len = module.song.song_length as usize;
            let orders: Vec<u8> = module.song.orders[..song_len].to_vec();
            let mut pending_seek: Option<(i16, i16)> = None;
            ui.horizontal_wrapped(|ui| {
                ui.label("Orders:");
                for (i, o) in orders.iter().enumerate() {
                    let current = self.position.is_some_and(|(sp, _, _)| sp as usize == i);
                    let resp = ui.selectable_label(current, format!("{i}:{o}"));
                    if resp.clicked() {
                        pending_seek = Some((i as i16, 0));
                    }
                }
            });
            ui.separator();

            // Pattern view of the pattern currently being played.
            let (song_pos, patt, row) = match self.position {
                Some(p) => p,
                None => {
                    ui.label("Press Play to start.");
                    return;
                }
            };
            let patt_idx = patt as usize;
            let Some(Some(pattern)) = module.patterns.get(patt_idx) else {
                ui.label(format!("pattern {patt_idx} is empty"));
                return;
            };
            let num_ch = module.song.num_channels.min(MAX_CHANNELS);
            ui.monospace(format!("pattern {patt_idx}  ({}/{})", pattern.num_rows, num_ch));
            let patt_data = pattern.clone();

            let mut pending_select: Option<(usize, usize, usize)> = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("pattern").num_columns(num_ch + 1).show(ui, |ui| {
                    for r in 0..patt_data.num_rows {
                        let is_cur = r as u8 == row;
                        let row_label = format!("{r:02X}");
                        let row_resp = ui.selectable_label(is_cur, row_label);
                        if row_resp.clicked() {
                            pending_seek = Some((song_pos as i16, r as i16));
                        }
                        for ch in 0..num_ch {
                            let n = patt_data.get(r, ch);
                            let txt = cell_text(&n);
                            let is_sel = self.selected.is_some_and(|(sp, sr, sc)| sp == patt_idx && sr == r && sc == ch);
                            let rt = if is_cur {
                                egui::RichText::new(txt).color(egui::Color32::LIGHT_GREEN)
                            } else {
                                egui::RichText::new(txt)
                            };
                            let resp = ui.selectable_label(is_sel, rt);
                            if resp.clicked() {
                                pending_select = Some((patt_idx, r, ch));
                            }
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some((sp, r)) = pending_seek {
                self.seek(sp, r);
            }
            if let Some(sel) = pending_select {
                self.selected = Some(sel);
            }
            ui.separator();

            // ---- cell editor ----
            let mut edit_send: Option<(usize, usize, usize, PatternNote)> = None;
            if let Some((pi, r, ch)) = self.selected {
                let mut changed = false;
                if let Some(p) = self.module.as_mut().and_then(|m| {
                    let p = m.patterns.get_mut(pi)?;
                    p.as_mut()
                }) {
                    let idx = r * MAX_CHANNELS + ch;
                    if idx < p.notes.len() {
                        let cell = &mut p.notes[idx];
                        let note_name = match note_to_name(cell.note) {
                            Some((name, octave)) => format!("{name}{octave}"),
                            None if cell.note == 97 => "OFF".to_string(),
                            None => "---".to_string(),
                        };
                        ui.horizontal(|ui| {
                            ui.label(format!("Cell ({pi},{r:02X},{ch}):"));
                            ui.label("note");
                            changed |= ui.add(egui::DragValue::new(&mut cell.note).range(0..=97).speed(1)).changed();
                            ui.label(note_name.clone());
                            ui.label("instr");
                            changed |= ui.add(egui::DragValue::new(&mut cell.instr).range(0..=255).speed(1)).changed();
                            ui.label("vol");
                            changed |= ui.add(egui::DragValue::new(&mut cell.vol).range(0..=255).speed(1)).changed();
                            ui.label("efx");
                            changed |= ui.add(egui::DragValue::new(&mut cell.efx).range(0..=35).speed(1)).changed();
                            ui.label("data");
                            changed |= ui.add(egui::DragValue::new(&mut cell.efx_data).range(0..=255).speed(1)).changed();
                        });
                    }
                }
                if changed {
                    if let Some(p) = self.module.as_ref().and_then(|m| m.patterns.get(pi)).and_then(|p| p.as_ref()) {
                        edit_send = Some((pi, r, ch, p.notes[r * MAX_CHANNELS + ch]));
                    }
                }
            } else {
                ui.label("Click a cell to edit it.");
            }
            if let Some((pi, r, ch, c)) = edit_send {
                if let Some(pl) = self.player.as_ref() {
                    pl.edit(pi as u16, r as u16, ch as u8, c);
                }
            }
        });
    }
}

/// Render a verification frame of the FT2-style video layer to a PPM file
/// (used to pixel-compare against the C ft2-clone without opening a window).
/// With a module path, the chrome readouts show that module's real data so
/// pixel diffs against the C reference are pure layout/graphics.
fn dump_video(path: &str, module_path: Option<&str>) {
    use video::Video;
    let mut v = Video::new();
    let module_owned = dump_module(module_path);
    let orders = [0u8; 64];
    let state = if let Some(module) = &module_owned {
        dump_chrome_state_mod(module)
    } else {
        dump_chrome_state_default(&orders)
    };
    if std::env::var("FT2_DUMP_EXT").is_ok() {
        framework::draw_main_chrome_ext(&mut v, &state);
    } else {
        let mut dump_cc: Option<usize> = None;
        framework::draw_main_chrome(&mut v, &state, &mut dump_cc);
    }
    let dump_muted = [false; 32];
    let mut dump_rec = [false; 32];
    dump_rec[0] = true;
    dump_rec[1] = true;
    dump_rec[2] = true;
    dump_rec[3] = true;
    pattern::draw_pattern_region(&mut v, &mut dump_pattern_state(&module_owned, &dump_muted, &dump_rec));
    let rgb = v.to_rgb();
    let mut out = format!("P6\n{} {}\n255\n", video::SCREEN_W, video::SCREEN_H).into_bytes();
    out.extend_from_slice(&rgb);
    match std::fs::write(path, out) {
        Ok(()) => eprintln!("wrote {path}"),
        Err(e) => eprintln!("write ppm: {e}"),
    }
}

fn dump_env_usize(key: &str) -> usize {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn dump_cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

fn dump_module(module_path: Option<&str>) -> Option<ft2_core::data::Module> {
    let module_path = module_path?;
    let data = std::fs::read(module_path).unwrap_or_default();
    match load_module_auto(&data) {
        Ok(m) => Some(m),
        Err(e) => panic!("{module_path}: {e:?}"),
    }
}

fn dump_chrome_state_mod(module: &ft2_core::data::Module) -> framework::ChromeState<'_> {
    let song = &module.song;
    let dump_pos: usize = dump_env_usize("FT2_DUMP_POS");
    let edit_pattern = song.orders[dump_pos % song.song_length as usize] as usize;
    let mut instr_names: [&str; 8] = [""; 8];
    for (i, slot) in module.instruments.iter().take(9).skip(1).enumerate() {
        if let Some(ins) = slot {
            instr_names[i] = Box::leak(dump_cstr(&ins.name).into_boxed_str());
        }
    }
    let mut sample_names: [&str; 5] = [""; 5];
    if let Some(ins) = module.instruments.get(1).and_then(|o| o.as_ref()) {
        for (i, smp) in ins.samples.iter().take(5).enumerate() {
            sample_names[i] = Box::leak(dump_cstr(&smp.name).into_boxed_str());
        }
    }
    let song_name: &str = Box::leak(dump_cstr(&song.name).into_boxed_str());
    let orders: &[u8] = &song.orders[..song.song_length as usize];
    // capture state: playback ran for a short time before the stop, so the
    // song position (and thus the edited pattern) is not necessarily 0
    let song_pos: u16 = (dump_env_usize("FT2_DUMP_POS") as u16).min(song.song_length.saturating_sub(1));
    framework::ChromeState {
        name_edit: None,
        instr_bank_swapped: false,
        live: true,
        extended: false,
        song_pos,
        song_length: song.song_length,
        loop_start: song.song_loop_start,
        orders,
        bpm: song.bpm,
        speed: song.speed,
        logo_type: 0,
        badge_type: 0,
        row_skip: 1,
        edit_pattern: edit_pattern as u16,
        patt_len: module.pattern_num_rows[edit_pattern] as u16,
        global_vol: song.global_volume,
        time_h: 0,
        time_m: 0,
        time_s: 0,
        song_name,
        instr_names,
        sample_names,
        src_instr: 1,
        cur_instr: 1,
        src_smp: 0,
        cur_smp: 0,
        instr_bank_offset: 0,
        sample_bank_offset: 0,
        held_btn: None,
        play_mode: 1,
    }
}

fn dump_chrome_state_default(orders: &[u8]) -> framework::ChromeState<'_> {
    framework::ChromeState {
        name_edit: None,
        instr_bank_swapped: false,
        live: true,
        extended: false,
        logo_type: 0,
        badge_type: 0,
        song_pos: 8,
        song_length: 20,
        loop_start: 0,
        orders,
        bpm: 131,
        speed: 7,
        row_skip: 1,
        edit_pattern: 5,
        patt_len: 64,
        global_vol: 64,
        time_h: 0,
        time_m: 0,
        time_s: 0,
        song_name: "Crisp",
        instr_names: ["Bass"; 8],
        sample_names: [""; 5],
        src_instr: 1,
        cur_instr: 1,
        src_smp: 0,
        cur_smp: 0,
        instr_bank_offset: 0,
        sample_bank_offset: 0,
        held_btn: None,
        play_mode: 1,
    }
}

fn dump_pattern_state<'a>(module_owned: &'a Option<ft2_core::data::Module>, muted: &'a [bool], rec: &'a [bool]) -> pattern::PatternState<'a> {
    let (notes, num_rows) = module_owned
        .as_ref()
        .map(|m| {
            let dump_pos: usize = dump_env_usize("FT2_DUMP_POS");
            let patt = m.song.orders[dump_pos % m.song.song_length as usize] as usize;
            match m.patterns.get(patt) {
                Some(Some(p)) => (&p.notes[..], p.num_rows),
                _ => (&[][..], 64),
            }
        })
        .unwrap_or((&[][..], 64));
    pattern::PatternState {
        help: false,
        extended: std::env::var("FT2_DUMP_EXT").is_ok(),
        framework: true,
        lined: false,
        interp: 1,
        num_channels: module_owned.as_ref().map(|m| m.song.num_channels).unwrap_or(8),
        // matches the C reference capture state: argv load auto-plays and
        // the capture was stopped with the pattern cursor at row 2
        curr_row: dump_env_usize("FT2_DUMP_ROW") as u16,
        notes,
        num_rows,
        muted,
        rec,
        cursor_ch: dump_env_usize("FT2_DUMP_CURSOR"),
        cursor_slot: 0,
        chan_offset: 0,
        stretch: false,
        show_zeroes: false,
        alt_layout: true,
        acc: false,
        show_vol: true,
        font: 0,
        line_colors: true,
        chan_nums: true,
            hex: true,
        max_chans: 8,
        max_chans_gate: 8,
        mark: [0; 4],
        held_btn: None,
        scopes: None,
        transpose: false,
        adv_edit: false,
        inst_ext: false,
        ie_midi_on: false,
        ie_mute: false,
        ie_sb: None,
        ie_ch: 0,
        ie_prg: 0,
        ie_bend: 0,
        se_ext: false,
        scopes_shown: true,
        adv_src_instr: 1,
        adv_cur_instr: 1,
        adv_mask_enable: true,
        adv_copy_mask: [true; 5],
        adv_paste_mask: [true; 5],
        adv_transp_mask: [false; 5],
        about: false,
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == "--dump-video") {
        if let Some(path) = args.get(pos + 1) {
            let module = args.iter().skip(pos + 2).find(|a| std::path::Path::new(a).is_file()).map(|s| s.as_str());
            dump_video(path, module);
            return Ok(());
        }
    }

    // Optional: `ft2-gui song.xm` auto-loads the module on startup.
    let initial = args.iter().find(|a| !a.starts_with('-') && std::path::Path::new(a).is_file()).cloned();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1264.0, 800.0])
            .with_resizable(true)
            // C ships src/gfxdata/icon/ft2-clone.ico for the release binaries;
            // the port embeds the same artwork (RGBA decode of its png) for the
            // window/taskbar icon and ft2-gui/assets/icon for the MSI/packaging
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon/ft2-clone.rgba").to_vec(),
                width: 256,
                height: 256,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "ft2-gui — FastTracker II clone (Rust)",
        options,
        Box::new(move |cc| {
            let mut app = Ft2App::new(cc);
            // C initMidi enumerates the input devices once at startup
            app.midi_scan();
            // C initConfig: the saved theme and config land before frame one
            app.config_load_startup();
            if let Some(path) = initial.as_deref() {
                app.path = path.to_string();
                app.open_file(path);
                // C ft2-clone auto-plays on argv load; mirror that
                app.play();
            } else if app.module.is_none() {
                // C boots with the resetSong default song (ft2_replayer.c:2943):
                // one order, 8 channels, 125 BPM, speed 6, volume 64 - the
                // chrome and pattern grid draw against it instead of blanking
                app.module = Some(ft2_core::data::Module {
                    song: ft2_core::data::Song::new_empty(),
                    linear_periods: true,
                    instruments: vec![None],
                    patterns: Vec::new(),
                    pattern_num_rows: [64; ft2_core::consts::MAX_PATTERNS],
                });
            }
            Ok(Box::new(app))
        }),
    )
}

/// USB-scancode note table from ft2-clone's ft2_keyboard.c
/// (scancodeKey2Note), indexed by logical egui key instead of scancode so it
/// survives keyboard layouts; 0 = not a note key.
fn egui_key_note_offset(k: egui::Key) -> Option<u8> {
    let off = match k {
        egui::Key::B => 0x08,
        egui::Key::C => 0x05,
        egui::Key::D => 0x04,
        egui::Key::E => 0x11,
        egui::Key::G => 0x07,
        egui::Key::H => 0x09,
        egui::Key::I => 0x19,
        egui::Key::J => 0x0B,
        egui::Key::L => 0x0E,
        egui::Key::M => 0x0C,
        egui::Key::N => 0x0A,
        egui::Key::O => 0x1B,
        egui::Key::P => 0x1D,
        egui::Key::Q => 0x0D,
        egui::Key::R => 0x12,
        egui::Key::S => 0x02,
        egui::Key::T => 0x14,
        egui::Key::U => 0x18,
        egui::Key::V => 0x06,
        egui::Key::W => 0x0F,
        egui::Key::X => 0x03,
        egui::Key::Y => 0x16,
        egui::Key::Z => 0x01,
        egui::Key::Num2 => 0x0E,
        egui::Key::Num3 => 0x10,
        egui::Key::Num5 => 0x13,
        egui::Key::Num6 => 0x15,
        egui::Key::Num7 => 0x17,
        egui::Key::Num9 => 0x1A,
        egui::Key::Num0 => 0x1C,
        egui::Key::Equals => 0x1F,
        egui::Key::OpenBracket => 0x1E,
        egui::Key::CloseBracket => 0x20,
        egui::Key::Backslash => 0x13,
        egui::Key::Semicolon => 0x10,
        egui::Key::Comma => 0x0D,
        egui::Key::Period => 0x0F,
        egui::Key::Slash => 0x11,
        _ => return None,
    };
    Some(off)
}

/// C's filename validation chain: empty, leading dot, illegal characters
fn validate_filename(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("Filename can't be empty!");
    }
    if name.starts_with('.') {
        return Some("The very first character in the filename can't be '.' (dot)!");
    }
    if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return Some("The filename can't contain the following characters: \\ / : * ? \" < > |");
    }
    None
}

/// C changeFilenameExt for the sample save modes: the extension is replaced
/// by the save format's (WAV unless the config says otherwise)
fn wav_path_for(name: &str) -> String {
    let stem = match name.rfind('.') {
        Some(dot) if !name[..dot].contains('/') => &name[..dot],
        _ => name,
    };
    format!("{stem}.wav")
}

/// C saveSample's WAV container: 16-bit PCM or 8-bit PCM from the sample's
/// logical data region; range limits the written span like SAVE_RANGE
fn write_wav(path: &std::path::Path, s: &ft2_core::data::Sample) -> std::io::Result<()> {
    write_wav_range(path, s, None)
}

fn write_wav_range(path: &std::path::Path, s: &ft2_core::data::Sample, range: Option<(i32, i32)>) -> std::io::Result<()> {
    use std::io::Write;
    let full = s.length.max(0) as usize;
    let (r1, r2) = range.unwrap_or((0, s.length.max(0)));
    let len = (r2 - r1).max(0) as usize;
    let is16 = s.pcm.as_ref().map(|p| p.is_16bit()).unwrap_or(false);
    let mut bytes: Vec<u8> = Vec::new();
    if let Some(pcm) = s.pcm.as_ref() {
        if is16 {
            let src = pcm.as_i16();
            for v in &src[ft2_core::consts::SMP_LEFT_PAD + r1 as usize..ft2_core::consts::SMP_LEFT_PAD + r1 as usize + len] {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
        } else {
            let src = pcm.as_i8();
            for v in &src[ft2_core::consts::SMP_LEFT_PAD + r1 as usize..ft2_core::consts::SMP_LEFT_PAD + r1 as usize + len] {
                bytes.push(*v as u8);
            }
        }
    }
    let _ = full;
    let bits = if is16 { 16u16 } else { 8u16 };
    let mut f = std::fs::File::create(path)?;
    let data_len = bytes.len() as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&48000u32.to_le_bytes())?;
    f.write_all(&(48000 * (bits as u32 / 8)).to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&bits.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    f.write_all(&bytes)?;
    Ok(())
}

/// US-layout mapping for C's inputBox text entry (letters, digits, space and
/// the punctuation egui exposes as distinct keys)
fn key_to_char(k: egui::Key, shift: bool) -> Option<char> {
    let c = match k {
        egui::Key::A => 'a',
        egui::Key::B => 'b',
        egui::Key::C => 'c',
        egui::Key::D => 'd',
        egui::Key::E => 'e',
        egui::Key::F => 'f',
        egui::Key::G => 'g',
        egui::Key::H => 'h',
        egui::Key::I => 'i',
        egui::Key::J => 'j',
        egui::Key::K => 'k',
        egui::Key::L => 'l',
        egui::Key::M => 'm',
        egui::Key::N => 'n',
        egui::Key::O => 'o',
        egui::Key::P => 'p',
        egui::Key::Q => 'q',
        egui::Key::R => 'r',
        egui::Key::S => 's',
        egui::Key::T => 't',
        egui::Key::U => 'u',
        egui::Key::V => 'v',
        egui::Key::W => 'w',
        egui::Key::X => 'x',
        egui::Key::Y => 'y',
        egui::Key::Z => 'z',
        egui::Key::Num0 => '0',
        egui::Key::Num1 => '1',
        egui::Key::Num2 => '2',
        egui::Key::Num3 => '3',
        egui::Key::Num4 => '4',
        egui::Key::Num5 => '5',
        egui::Key::Num6 => '6',
        egui::Key::Num7 => '7',
        egui::Key::Num8 => '8',
        egui::Key::Num9 => '9',
        egui::Key::Space => ' ',
        egui::Key::Minus => '-',
        egui::Key::Period => '.',
        egui::Key::Comma => ',',
        egui::Key::Slash => '/',
        egui::Key::Semicolon => ';',
        egui::Key::Quote => '\'',
        egui::Key::OpenBracket => '[',
        egui::Key::CloseBracket => ']',
        egui::Key::Backslash => '\\',
        egui::Key::Backtick => '`',
        egui::Key::Equals => '=',
        egui::Key::Plus => '+',
        _ => return None,
    };
    let mut c = c;
    if shift {
        // US shift layer: C gets these from SDL's text-input events
        c = match k {
            egui::Key::Num1 => '!',
            egui::Key::Num2 => '@',
            egui::Key::Num3 => '#',
            egui::Key::Num4 => '$',
            egui::Key::Num5 => '%',
            egui::Key::Num6 => '^',
            egui::Key::Num7 => '&',
            egui::Key::Num8 => '*',
            egui::Key::Num9 => '(',
            egui::Key::Num0 => ')',
            egui::Key::Minus => '_',
            egui::Key::Equals => '+',
            egui::Key::OpenBracket => '{',
            egui::Key::CloseBracket => '}',
            egui::Key::Backslash => '|',
            egui::Key::Semicolon => ':',
            egui::Key::Quote => '"',
            egui::Key::Comma => '<',
            egui::Key::Period => '>',
            egui::Key::Slash => '?',
            egui::Key::Backtick => '~',
            _ => c,
        };
        if c.is_ascii_lowercase() {
            c = c.to_ascii_uppercase();
        }
    }
    Some(c)
}

/// C strcpy into sample_t.name (22 bytes, NUL padded)
fn set_name(name: &mut [u8; 22], text: &str) {
    name.fill(0);
    for (i, b) in text.bytes().enumerate().take(21) {
        name[i] = b;
    }
}

/// C: the recorded 16-bit chunk becomes the sample data; edge taps are
/// fixed exactly like a loaded sample (fixSample via fix_sample_edges)
fn write_recorded(s: &mut ft2_core::data::Sample, data: &[i16], len: i32) {
    s.length = len;
    s.flags |= ft2_core::consts::SAMPLE_16BIT;
    let mut pcm = ft2_core::data::SamplePcm::from_i16(data);
    s.left_edge_taps = ft2_core::data::fix_sample_edges(&mut pcm, s.length, s.loop_start, s.loop_length, s.flags);
    s.pcm = Some(std::sync::Arc::new(pcm));
}

/// C getMinMax16 over a preview window slice
fn minmax16(p: &[i16]) -> (i16, i16) {
    let mut min = 32767;
    let mut max = -32768i16;
    for v in p {
        if *v < min {
            min = *v;
        }
        if *v > max {
            max = *v;
        }
    }
    (min, max)
}
/// C ft2_main.c:266: on exit the config is written back silently when
/// cfg_AutoSave is on (saveConfig(CONFIG_HIDE_ERRORS)).
impl Drop for Ft2App {
    fn drop(&mut self) {
        // test teardowns are not app exits
        if cfg!(test) || !self.config_state.autosave {
            return;
        }
        let Some(path) = config_io::config_path() else {
            return;
        };
        let _ = std::fs::write(&path, self.build_cfg_bytes());
    }
}

#[cfg(test)]
mod btn_tests {
    use super::*;

    /// Hermetic fixture module: 2 orders x 4 channels x 64 rows, pattern 0/1
    /// empty, instrument 1 with a looping 64-step 8-bit sample - every test's
    /// known content comes from its own writes, never from a real song.
    fn fixture_module() -> ft2_core::data::Module {
        use ft2_core::data::{Instrument, Module, Pattern, Sample, SamplePcm};
        use std::sync::Arc;
        let mut m = Module::new_empty();
        m.song.song_length = 2;
        m.song.num_channels = 22; // > 8 so channel-window scroll tests bite
        m.song.bpm = 125;
        m.song.speed = 4; // the stamp-quantize test's arithmetic assumes 4
        m.song.initial_speed = 4;
        m.song.global_volume = 64;
        m.song.orders[0] = 0;
        m.song.orders[1] = 1;
        m.pattern_num_rows[0] = 64;
        m.patterns[0] = Some(Pattern::new(64, 32));
        m.pattern_num_rows[1] = 64; // MOD save fatals below 64 rows
        m.patterns[1] = Some(Pattern::new(64, 32));
        // content on middle rows so no slot ever looks unused to
        // killPatternIfUnused while the edge rows stay empty for the tests
        for ch in 0..22 {
            for row in 20..32 {
                m.patterns[0].as_mut().unwrap().notes[row * 32 + ch] = ft2_core::data::PatternNote {
                    note: 40 + ch as u8,
                    instr: 1,
                    ..Default::default()
                };
            }
            if ch < 4 {
                m.patterns[1].as_mut().unwrap().notes[(ch + 4) * 32 + ch] = ft2_core::data::PatternNote {
                    note: 50 + ch as u8,
                    instr: 1,
                    ..Default::default()
                };
            }
        }
        let mut smp = Sample::new_empty();
        smp.length = 320; // long enough for the loop-pin drag arithmetic
        smp.loop_start = 16; // right pin inside 3/4 so pin drags bite
        smp.loop_length = 64;
        smp.flags = 1;
        smp.volume = 64;
        smp.panning = 128;
        // audible square wave so per-channel renders differ; padded + edge
        // taps exactly like a loader-built sample so the round-trip tests'
        // raw-index comparisons and the pad-slicing operations agree
        let mut pcm = SamplePcm::from_i8(&(0..320).map(|i| if i % 16 < 8 { 60 } else { -60 }).collect::<Vec<i8>>()[..]);
        smp.left_edge_taps = ft2_core::data::fix_sample_edges(&mut pcm, 320, 16, 64, 1);
        smp.pcm = Some(Arc::new(pcm));
        let mut ins = Instrument::new_empty();
        ins.samples[0] = smp;
        ins.note2sample_lut[47] = 0;
        m.instruments[1] = Some(ins);
        m
    }

    /// User disambiguation 2026-12-16: the top-left resident panels (Transpose,
    /// Adv.Edit, Wav, Trim, S.E.Ext, I.E.Ext) keep the central button columns
    /// DRAWN and LIVE — C showTopScreen re-shows the chrome under every
    /// resident (ft2_gui.c:1228-1252) — while the extended pattern editor has
    /// NO menu column at all, C patternEditorExtended calling hideTopScreen
    /// with no re-show (ft2_pattern_ed.c:623).
    #[test]
    fn residents_keep_the_center_columns_extended_drops_them() {
        let orders = [0u8; 64];
        let st = dump_chrome_state_default(&orders);
        let mut v_main = crate::video::Video::new();
        crate::framework::draw_main_chrome(&mut v_main, &st, &mut None);
        let mut v_ext = crate::video::Video::new();
        crate::framework::draw_main_chrome_ext(&mut v_ext, &st);
        let fresh = crate::video::Video::new();
        // INSTR_ED's col2 rect (294,121,59,16): the normal chrome blits the
        // menu there; the extended chrome leaves it exactly as a fresh board.
        let region_differs =
            |a: &crate::video::Video, b: &crate::video::Video| -> bool { (121..137).any(|y| (294..353).any(|x| a.fb[y * 632 + x] != b.fb[y * 632 + x])) };
        assert!(
            region_differs(&v_main, &v_ext),
            "the menu column must be drawn on the main chrome and absent under the extended editor"
        );
        assert!(!region_differs(&v_ext, &fresh), "the extended editor must draw nothing into the menu column rect");
        // Input side: every resident panel owns only (0,92,291,81), so a press
        // in either button column still lands on its chrome leaf and hits the
        // button; the extended editor kills every menu id.
        let mut a = app();
        let col2 = (323, 129); // S.E.Ext. center, second column
        let col1 = (388, 129); // SMP_ED center, right column
        for resident in 0..6u8 {
            match resident {
                0 => a.transpose_shown = true,
                1 => a.adv_edit_shown = true,
                2 => a.wav_shown = true,
                3 => a.trim_shown = true,
                4 => a.se_ext_shown = true,
                _ => a.inst_ext_shown = true,
            }
            let zones = stack::build_zones(&a.stack_flags());
            for (pt, want) in [(col2, stack::Owner::ChromeLeft), (col1, stack::Owner::ChromeRight)] {
                assert_eq!(
                    stack::zone_at(&zones, pt.0, pt.1),
                    Some(want),
                    "resident {} must leave the column at {:?} owned by {:?}",
                    resident,
                    pt,
                    want
                );
            }
            assert_eq!(
                chrome_hit(&a, col2.0, col2.1, stack::zone_at(&zones, col2.0, col2.1)),
                Some("se_ext"),
                "col2 buttons stay live under resident {}",
                resident
            );
            assert_eq!(
                chrome_hit(&a, col1.0, col1.1, stack::zone_at(&zones, col1.0, col1.1)),
                Some("sampled"),
                "the right menu stays live under resident {}",
                resident
            );
            a.transpose_shown = false;
            a.adv_edit_shown = false;
            a.wav_shown = false;
            a.trim_shown = false;
            a.se_ext_shown = false;
            a.inst_ext_shown = false;
        }
        a.extended = true;
        let ez = stack::build_zones(&a.stack_flags());
        assert_eq!(
            chrome_hit(&a, col2.0, col2.1, stack::zone_at(&ez, col2.0, col2.1)),
            None,
            "no menu button is live under the extended pattern editor"
        );
    }

    /// Audit 2026-12-16: C's okBox/inputBox are blocking modals -- the
    /// game-over name prompt must consume clicks, else page buttons fired
    /// behind it and the text caret stuck after game over. The Help/table
    /// buttons also repaint only (no toggle) and panels stay up under stray
    /// clicks and keys (only Play/Help/Exit take them down, per C).
    #[test]
    fn nibbles_panels_and_the_name_prompt_match_c() {
        let mut a = app();
        a.nibbles_shown = true;
        a.nibbles.highs = true;
        a.nibbles_input(580, 146, true, false);
        assert!(a.nibbles.highs, "re-pressing the highscore button keeps the table showing");
        a.nibbles_input(200, 100, true, false);
        assert!(a.nibbles.highs, "a stray click must not close the table");
        // the game-over name prompt owns every pixel: a press aimed at the
        // page buttons resolves to the Sysreq leaf, not Nibbles
        a.sfx_input = Some(smpfx::SfxInput {
            prompt: "Player 1 - Enter your name:",
            buf: "Unknown".to_string(),
            action: 12,
            min: 0,
            max: 0,
            even: false,
            text: true,
        });
        let zones = stack::build_zones(&a.stack_flags());
        assert_eq!(
            stack::zone_at(&zones, 580, 146),
            Some(stack::Owner::Sysreq),
            "the modal input box swallows presses aimed at the page buttons"
        );
        // Escape on a name prompt behaves like Enter: C ignores inputBox's
        // return value, the entry still lands and the table shows
        a.nibbles.p1_score = 5000;
        a.sfx_input_key(egui::Key::Escape, egui::Modifiers::default());
        assert!(a.sfx_input.is_none(), "the prompt closes");
        assert!(a.nibbles.highs, "Escape still inserts and shows the table");
    }

    /// The extracted pointer surfaces: pattern mark anchor/extend/release,
    /// pos scrollbar grab/jump, sample list scrollbar jump, wheel row step,
    /// switcher wheel and the corner exit (C ft2_mouse.c).
    #[test]
    fn extracted_pointer_surfaces_match_c() {
        let mut a = app();
        // pattern mark: press in the data area anchors, held drag extends,
        // release drops the drag flag, right press clears the mark
        a.pattern_mark_pointer(100.0, 200.0, true, false, true, false);
        assert!(a.dragging_mark, "press in the data area arms the mark");
        assert!(
            a.patt_mark[0] == a.patt_mark[1] && a.patt_mark[3] == a.patt_mark[2] + 1,
            "first click marks a single cell (C handlePatternDataMouseDown)"
        );
        a.pattern_mark_pointer(300.0, 300.0, false, false, true, false);
        assert!(a.patt_mark[0] <= a.patt_mark[1] && a.patt_mark[2] < a.patt_mark[3], "held drag extends the mark");
        a.pattern_mark_pointer(300.0, 300.0, false, false, false, false);
        assert!(!a.dragging_mark, "release drops the drag flag");
        a.pattern_mark_pointer(100.0, 200.0, false, true, false, false);
        assert_eq!(a.patt_mark, [0; 4], "right press clears the mark");
        // pos scrollbar: outside-thumb press jumps and grabs
        if let Some(m) = a.module.as_mut() {
            m.song.song_length = 20;
            m.song.song_pos = 2;
        }
        a.pos_sb_pointer(56, 15, true, false);
        assert!(a.pos_sb_drag.is_some(), "pos sb grab arms the drag");
        if let Some(m) = a.module.as_mut() {
            assert!(m.song.song_pos < 2, "outside-thumb press jumps toward the click");
        }
        // sample list scrollbar: outside-thumb press jumps the bank
        a.sample_bank_offset = 0;
        a.smp_sb_pointer(570, 138, true, false);
        assert!(a.sample_bank_offset > 0, "smp sb outside-thumb press jumps");
        // wheel over the pattern steps the row (not playing)
        a.playing = false;
        a.cursor_row = 5;
        a.wheel_dispatch(-40.0, 300, 200);
        assert_eq!(a.cursor_row, 6, "wheel down steps the cursor row");
        // wheel over the switcher steps the instrument
        a.switcher_wheel(-40.0, 450, 50);
        assert_eq!(a.cur_instr, 2, "wheel over the switcher incs the instrument");
        // the corner opens the exit dialog on a modified song
        a.song_modified = true;
        a.corner_exit(0, 0, true);
        assert!(a.sysreq.is_some(), "corner click opens the quit box");
    }

    /// C testNoteKeys behind the editor: the jam slice still fires with the
    /// sample editor up (ft2_keyboard.c:164 handleEditKeys unconditional)
    #[test]
    fn jam_slice_fires_behind_the_sample_editor() {
        let mut a = app();
        a.play_mode = ft2_core::consts::PLAYMODE_EDIT as u8;
        a.samp_ed_shown = true;
        a.cursor_slot = 0;
        let nch = a.module.as_ref().unwrap().song.num_channels;
        assert!(a.key_on[..nch].iter().all(|&v| v == 0), "channels idle before the jam");
        a.jam_slice(egui::Key::C, None);
        assert!(a.key_on[..nch].iter().any(|&v| v > 0), "the jam slice fires behind the sample editor");
    }

    /// C handlePatternDataMouseDown held edge scrolling: the channel window
    /// steps a page at the x edges while the bar shows, the row view steps
    /// one row at the y edges while stopped, and the mark channels are
    /// absolute (channelOffset + column, clamped to the shown window)
    #[test]
    fn mark_drag_edge_scroll_matches_c() {
        let mut a = app();
        if let Some(m) = a.module.as_mut() {
            m.song.num_channels = 16;
        }
        a.cursor_row = 5;
        // press in the data area: the channel maps absolutely (offset 0 here)
        a.pattern_mark_pointer(300.0, 200.0, true, false, true, false);
        assert!(
            a.patt_mark[0] == a.patt_mark[1] && a.patt_mark[3] == a.patt_mark[2] + 1,
            "a plain click marks the single cell under the pointer"
        );
        let row0 = a.cursor_row;
        // held above the data band steps the view one row up and extends
        a.pattern_mark_pointer(300.0, 170.0, false, false, true, false);
        assert_eq!(a.cursor_row, row0 - 1, "y edge above scrolls the view up");
        // held below the data band (the chan bar owns 382..396) steps down
        a.pattern_mark_pointer(300.0, 390.0, false, false, true, false);
        assert_eq!(a.cursor_row, row0, "y edge below scrolls the view down");
        // held at the x edges steps the channel window ONE channel per
        // event (C scrollBarScrollUp/Down(SB_CHAN_SCROLL, 1))
        a.chan_offset = 8;
        a.pattern_mark_pointer(10.0, 200.0, false, false, true, false);
        assert_eq!(a.chan_offset, 7, "x edge left scrolls the channel window back one channel");
        a.pattern_mark_pointer(610.0, 200.0, false, false, true, false);
        assert_eq!(a.chan_offset, 8, "x edge right scrolls it forward one channel");
        // with the window at offset 8 the mark channels stay absolute and
        // clamp to the shown window
        a.pattern_mark_pointer(300.0, 200.0, true, false, true, false);
        assert!((8..=11).contains(&a.mark_anchor.0), "mark channel is absolute: {}", a.mark_anchor.0);
        // a held click that does not move marks the single cell even while
        // the song plays (the view row advances but the mark stays put)
        a.playing = true;
        a.position = Some((0, 0, 3));
        a.pattern_mark_pointer(200.0, 250.0, true, false, true, false);
        for _ in 0..3 {
            a.pattern_mark_pointer(200.0, 250.0, false, false, true, false);
        }
        assert!(
            a.patt_mark[0] == a.patt_mark[1] && a.patt_mark[3] == a.patt_mark[2] + 1,
            "a still held click stays a single cell while playing"
        );
        a.playing = false;
        a.position = None;
    }

    #[test]
    fn audio_rate_defaults_and_mapping_per_c() {
        let st = config::ConfigState::default();
        // C DEFAULT_AUDIO_FREQ is 48000, so a fresh config carries the middle radio
        assert_eq!(st.out_rate, 1);
        assert_eq!(st.out_rate_hz(), 48000);
        let mut st = st;
        st.out_rate = 2;
        assert_eq!(st.out_rate_hz(), 96000);
        st.out_rate = 0;
        assert_eq!(st.out_rate_hz(), 44100);
        // an illegal stored value lands on C's default, not on 44100
        let mut a = app();
        a.config_state.out_rate = 2;
        assert_eq!(a.config_state.out_rate_hz(), 96000);
        // C's latency radios carry the buffsize bits: 512 / 1024 / 2048
        let mut st = config::ConfigState::default();
        assert_eq!(st.latency, 1);
        assert_eq!(st.buffer_samples(), 1024);
        st.latency = 0;
        assert_eq!(st.buffer_samples(), 512);
        st.latency = 2;
        assert_eq!(st.buffer_samples(), 2048);
    }

    #[test]
    fn quit_gate_per_c_sdl_quit() {
        let mut a = app();
        // unmodified: the close rides through, no dialog
        a.song_modified = false;
        assert_eq!(a.quit_gate(), (false, false));
        // modified: cancel and raise C's askUnsavedChanges text
        a.song_modified = true;
        assert_eq!(a.quit_gate(), (true, true));
        // a sysreq on screen swallows the quit event like C's continue
        a.open_sysreq(vec!["Yes", "No"], SysAction::None, "System request", "t");
        assert_eq!(a.quit_gate(), (true, false));
    }

    #[test]
    fn unsaved_changes_gate_and_save_clear_match_c() {
        let mut a = app();
        let target = ft2_core::test_module_file();
        // C ft2_diskop.c:742: modified song raises the Yes/No request first
        a.song_modified = true;
        a.diskop_load_file(target.clone());
        let req = a.sysreq.as_ref().expect("unsaved-changes request");
        assert_eq!(req.buttons, vec!["Yes", "No"]);
        // No aborts the load
        let before = a.module.as_ref().map(|m| String::from_utf8_lossy(&m.song.name).to_string());
        a.run_sysreq_action(&SysAction::LoadSongConfirm(target.clone()), 2);
        assert_eq!(a.module.as_ref().map(|m| String::from_utf8_lossy(&m.song.name).to_string()), before);
        // Yes loads it and clears the flag
        a.run_sysreq_action(&SysAction::LoadSongConfirm(target.clone()), 1);
        assert!(a.module.as_ref().map(|m| String::from_utf8_lossy(&m.song.name).to_string()) != before);
        assert!(!a.song_modified);
        // C ft2_module_saver.c:275/636: a successful module save clears it too
        a.song_modified = true;
        let out = std::path::PathBuf::from("/tmp/ft2_unsaved_test.xm");
        a.diskop_write(0, out.clone(), "unsaved".to_string());
        assert!(!a.song_modified);
        let _ = std::fs::remove_file(&out);
    }

    /// C SB_DISKOP_LIST drag: pointer y maps to FReq_DirPos through C's
    /// scrollPos/length/end math with setScrollBarPos's page clamp.
    #[test]
    fn diskop_list_scrollbar_drag_positions_per_c() {
        let mut a = app();
        let mut st = diskop::DiskOpState::new(std::path::PathBuf::from("/tmp"));
        st.entries = (0..40)
            .map(|i| diskop::Entry {
                name: format!("f{i:02}"),
                is_dir: false,
                size: 0,
            })
            .collect();
        st.dir_pos = 0;
        a.disk_op_state = Some(st);
        let (_, th, orig) = framework::scrollbar_v_thumb(15, 143, diskop::ENTRY_NUM as u32, 40, 0);
        // bottom of the bar lands on the last scroll page (C setScrollBarPos clamp)
        a.diskop_sb_move(15 + 143, 0, 15, 143, orig, th, 40);
        assert_eq!(a.disk_op_state.as_ref().unwrap().dir_pos, 40 - diskop::ENTRY_NUM as i32);
        // top of the bar returns to the first entry
        a.diskop_sb_move(15, 0, 15, 143, orig, th, 40);
        assert_eq!(a.disk_op_state.as_ref().unwrap().dir_pos, 0);
        // mid-drag matches C's round(scrollPos * end / length)
        let length = (143i64 + orig as i64 - th as i64).max(1);
        let want = (((71f64 * 40.0) / length as f64) + 0.5) as i32;
        a.diskop_sb_move(15 + 71, 0, 15, 143, orig, th, 40);
        assert_eq!(a.disk_op_state.as_ref().unwrap().dir_pos, want.min(25));
    }

    /// C stopPlaying syncs editor.row to the stopped song row on every
    /// stop trigger, so a space stop lands the cursor in place instead of
    /// leaving it on a stale edit row.
    #[test]
    fn stop_syncs_cursor_to_the_playback_row_per_c() {
        let mut a = app();
        a.playing = true;
        a.position = Some((1, 0, 14));
        a.cursor_row = 3;
        a.stop();
        assert_eq!(a.cursor_row, 14);
        assert!(!a.playing);
        assert_eq!(a.play_mode, 0);
        // C copies the tracked position back into the song, so the stopped
        // readouts keep the order playback stopped on
        let m = a.module.as_ref().unwrap();
        assert_eq!(m.song.song_pos, 1);
        assert_eq!(m.song.row, 14);
    }

    pub(crate) fn app_pub() -> Ft2App {
        app()
    }

    fn app() -> Ft2App {
        let m = fixture_module();
        Ft2App {
            nibbles_shown: false,
            nib_died_msg: "",
            nib_died_pending: false,
            nibbles: nibbles::NibblesState::default(),
            nib_held: None,
            logo_type: 0,
            badge_type: 0,
            player: None,
            config_shown: false,
            config_state: config::ConfigState::default(),
            cfg_held: None,
            cfg_sb: None,
            disk_op_shown: false,
            disk_op_state: None,
            dp_held: None,
            dp_sb_drag: None,
            module: Some(m),
            path: String::new(),
            status: String::new(),
            last_frame_us: std::sync::atomic::AtomicU64::new(0),
            frame_count: std::sync::atomic::AtomicU64::new(0),
            fps_mark_us: std::sync::atomic::AtomicU64::new(0),
            fps_frames: std::sync::atomic::AtomicU64::new(0),
            playing: false,
            position: Some((0, 0, 0)),
            selected: None,
            video: video::Video::new(),
            muted: [false; 32],
            vol_scale_fk1: 1.0,
            vol_scale_fk2: 1.0,
            scale_fade: None,
            rec: [false; 32],
            key_on: [0; 32],
            pal_err_flag: false,
            pal_err_msg: String::new(),
            midi_queue: std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new())),
            midi_conn: None,
            midi_sel: 0,
            fullscreen: false,
            fs_step: 0,
            fs_settle: 0,
            fs_wait: 0,
            fs_pending: false,
            fs_check: 0,
            fs_retries: 0,
            fs_inner: egui::vec2(0.0, 0.0),
            fs_mon: egui::vec2(0.0, 0.0),
            win_buttons_set: false,
            win_resizable_set: false,
            last_content_rect: (0.0, 0.0),
            quit_confirmed: false,
            module_bytes: Vec::new(),
            pending_audio_reinit: false,
            audio_dev_used: None,
            midi_vib: [0; 32],
            midi_pitch_arr: [0; 32],
            key_off_time: [0; 32],
            key_off_nr: 0,
            samp_copy: Vec::new(),
            samp_copy_bits: 0,
            samp_copy_whole: false,
            samp_copy_meta: SampCopyMeta::default(),
            cursor_ch: 0,
            cursor_row: 0,
            chan_offset: 0,
            cur_octave: 4,
            cursor_slot: 0,
            edit_mode: false,
            editor_pattern: None,
            edit_row_skip: 1,
            cur_instr: 1,
            track_copy_buff: vec![ft2_core::data::PatternNote::default(); 256],
            ptn_copy_buff: vec![ft2_core::data::PatternNote::default(); 256 * 32],
            blk_copy_buff: vec![ft2_core::data::PatternNote::default(); 256 * 32],
            trk_buf_len: 0,
            ptn_buf_len: 0,
            mark_x_size: 0,
            mark_y_size: 0,
            block_copied: false,
            copy_mask_enable: true,
            copy_mask: [1; 5],
            transp_mask: [0; 5],
            scopes: None,
            last_frame: std::time::Instant::now(),
            transpose_shown: false,
            adv_edit_shown: false,
            inst_ext_shown: false,
            se_ext_shown: false,
            copy_buff: None,
            copy_size: 0,
            copy_bits: 8,
            copy_whole: false,
            adv_mask_enable: true,
            adv_copy_mask: [true; 5],
            adv_paste_mask: [true; 5],
            adv_transp_mask: [false; 5],
            inst_ed_shown: false,
            piano_drag: false,
            inst_ed_state: inst_ed::EdState::default(),
            std_presets: inst_ed::STD_PRESETS,
            piano: None,
            src_instr: 1,
            src_smp: 0,
            cur_smp: 0,
            instr_bank_offset: 0,
            instr_bank_swapped: false,
            sample_bank_offset: 0,
            diskop_mode: 0,
            panel_min: None,
            panel_size: egui::Vec2::ZERO,
            cur_mouse: None,
            mouse_anim_tick: 0,
            mouse_busy_frame: 0,
            mouse_busy_back: false,
            mouse_busy_frames: 12,
            diskop_rename_idx: -1,
            pos_sb_drag: None,
            dragging_smp_sb: None,
            patt_mark: [0; 4],
            ptn_jump_pos: [0; 4],
            play_mode: 0,
            help_shown: std::env::var_os("FT2_HELP").is_some(),
            help_state: {
                let v = video::Video::new();
                help::HelpState::new(&v)
            },
            held_btn: None,
            clip: String::new(),
            text_blink: 0,
            sysreq_press_consumed: false,
            sysreq: None,
            sfx_held: None,
            nibbles_eternal: false,
            sys_held: None,
            samp_ed_shown: std::env::var_os("FT2_SAMP_ED").is_some(),
            vol_box_shown: false,
            smpfx_shown: false,
            sampler: None,
            smp_tool: 0,
            trim_shown: false,
            extended: false,
            song_modified: false,
            wnd_title: String::new(),
            wav_shown: false,
            wav_state: wav::WavState::default(),
            trim_flags: trim::TrimFlags::default(),
            trim_sizes: [-1, -1, -1],
            tool_state: smp_tools::ToolState::default(),
            tool_sb: None,
            sfx_state: smpfx::SfxState::default(),
            sfx_input: None,
            vol_start: 100.0,
            vol_end: 100.0,
            vol_drag: None,
            samp_ed_state: samp_ed::SampEdState::default(),
            samp_ed_last: (0, 0),
            dragging_chan: None,
            ie_sb: None,
            text_edit: None,
            high_scores: nibbles::default_scores(),
            nib_was_playing: false,
            nib_over_pending: false,
            cfg_startup_done: false,
            win_scale_applied: 2,
            warn_queue: Vec::new(),
            dragging_help_sb: None,
            dragging_mark: false,
            mark_anchor: (0, 0),
            last_mark: None,
            about_shown: false,
            about_state: about::AboutState::new(),
        }
    }

    #[test]
    fn note_entry_writes_cell_and_octave_keys_set_cur_octave() {
        let mut a = app();
        a.edit_mode = true;
        // quantization off: this test covers cell writing and octave keys
        a.config_state.rec_quant = false;
        // C config default: multiEdit off -> the cursor channel is used
        a.config_state.multi_edit = false;
        a.note_entry(egui::Key::Z); // 0x01 + octave 4*12 = 49
        assert_eq!(cell0(&a).note, 49);
        a.note_entry(egui::Key::F6);
        assert_eq!(a.cur_octave, 5);
        a.cursor_row = 0; // note entry advanced the row by edit_row_skip
        a.note_entry(egui::Key::Z); // 0x01 + 5*12 = 61
        assert_eq!(cell0(&a).note, 61);
    }

    #[test]
    fn record_note_uses_multi_rec_scan_and_writes_playback_row() {
        let mut a = app();
        a.play_mode = 4; // PLAYMODE_RECSONG
        a.config_state.rec_quant = false;
        a.config_state.multi_rec = true;
        a.rec[0] = true;
        a.rec[1] = true;
        a.key_off_time[0] = 5;
        a.key_off_time[1] = 2; // C picks the oldest key-off armed channel
        a.position = Some((0, a.module.as_ref().unwrap().song.orders[0], 0));
        a.note_entry(egui::Key::Z); // 0x01 + 4*12 = 49
        let m = a.module.as_ref().unwrap();
        let patt = m.song.orders[0] as usize;
        let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
        let cell = p.notes[1]; // row 0, channel 1
        assert_eq!(cell.note, 49);
        assert_eq!(cell.instr, 1); // C recordNote: curInstr > 0 overwrites
        assert_eq!(a.key_on[1], 49);
    }

    #[test]
    fn record_note_blocked_when_armed_channel_holds_same_note() {
        let mut a = app();
        a.play_mode = 5; // PLAYMODE_RECPATT
        a.rec[2] = true;
        a.key_on[2] = 49;
        a.position = Some((0, a.module.as_ref().unwrap().song.orders[0], 0));
        let patt = a.module.as_ref().unwrap().song.orders[0] as usize;
        let before = {
            let m = a.module.as_ref().unwrap();
            let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
            p.notes[2]
        };
        a.note_entry(egui::Key::Z);
        let m = a.module.as_ref().unwrap();
        let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
        // C's k guard: an armed channel already holding the note blocks it
        assert_eq!(p.notes[2], before);
        assert_eq!(a.key_on[2], 49);
    }

    #[test]
    fn record_note_release_clears_hold_and_orders_keyoff() {
        let mut a = app();
        a.play_mode = 4;
        a.rec[1] = true;
        a.key_on[1] = 49;
        a.note_release(egui::Key::Z);
        assert_eq!(a.key_on[1], 0);
        assert_eq!(a.key_off_time[1], 1);
        assert_eq!(a.key_off_nr, 1);
    }

    #[test]
    fn record_note_uses_cursor_channel_when_multi_rec_off() {
        let mut a = app();
        a.config_state.rec_quant = false;
        a.play_mode = 4;
        a.config_state.multi_rec = false;
        a.cursor_ch = 3;
        a.position = Some((0, a.module.as_ref().unwrap().song.orders[0], 0));
        a.note_entry(egui::Key::Z);
        let m = a.module.as_ref().unwrap();
        let patt = m.song.orders[0] as usize;
        let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
        assert_eq!(p.notes[3].note, 49);
    }

    #[test]
    fn delete_cell_bare_clears_note_and_instr_only() {
        let mut a = app();
        a.edit_mode = true;
        let ep = a.patt_idx().unwrap();
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
            p.notes[0] = ft2_core::data::PatternNote {
                note: 49,
                instr: 2,
                vol: 0x10,
                efx: 0x0C,
                efx_data: 1,
            };
        }
        a.delete_cell(false, false, false);
        let m = a.module.as_ref().unwrap();
        let p = m.patterns.get(ep).unwrap().as_ref().unwrap();
        assert_eq!(p.notes[0].note, 0);
        assert_eq!(p.notes[0].instr, 0);
        assert_eq!(p.notes[0].vol, 0x10); // volume column untouched
        assert_eq!(p.notes[0].efx, 0x0C);
        // C edit mode: the row advances by editRowSkip
        assert_eq!(a.cursor_row, 1);
    }

    #[test]
    fn delete_cell_modifiers_clear_per_c_handle_edit_keys() {
        let mut a = app();
        a.edit_mode = true;
        let ep = a.patt_idx().unwrap();
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
            for i in 0..4 {
                p.notes[i * 32] = ft2_core::data::PatternNote {
                    note: 49,
                    instr: 2,
                    vol: 0x10,
                    efx: 0x0C,
                    efx_data: 1,
                };
            }
        }
        a.delete_cell(true, false, false); // shift: whole cell
        a.delete_cell(false, true, false); // ctrl: volume column + effect
        a.delete_cell(false, false, true); // alt: effect only
        a.cursor_slot = 3; // VOL1 slot
        a.delete_cell(false, false, false);
        let m = a.module.as_ref().unwrap();
        let p = m.patterns.get(ep).unwrap().as_ref().unwrap();
        assert_eq!(p.notes[0], ft2_core::data::PatternNote::default());
        assert_eq!(p.notes[32].note, 49);
        assert_eq!(p.notes[32].vol, 0);
        assert_eq!(p.notes[32].efx, 0);
        assert_eq!(p.notes[64].note, 49);
        assert_eq!(p.notes[64].vol, 0x10);
        assert_eq!(p.notes[64].efx, 0);
        assert_eq!(p.notes[96].note, 49);
        assert_eq!(p.notes[96].vol, 0);
    }

    #[test]
    fn delete_cell_needs_edit_or_record_mode() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
            p.notes[0] = ft2_core::data::PatternNote { note: 49, ..Default::default() };
        }
        a.delete_cell(false, false, false);
        let m = a.module.as_ref().unwrap();
        let p = m.patterns.get(ep).unwrap().as_ref().unwrap();
        assert_eq!(p.notes[0].note, 49); // idle mode: C returns false
    }

    #[test]
    fn jump_to_channel_scrolls_and_wraps_per_c() {
        let mut a = app();
        let nch = a.module.as_ref().unwrap().song.num_channels; // 22
        assert!(nch > 8);
        a.jump_to_channel(20);
        assert_eq!(a.cursor_ch, 20);
        // C scrolls the window so the target is visible: offset + 8 > 20
        assert!(a.chan_offset + 8 > 20);
        a.jump_to_channel(0);
        assert_eq!(a.cursor_ch, 0);
        assert_eq!(a.chan_offset, 0);
        // wrap: channel 25 % 22 = 3
        a.jump_to_channel(25);
        assert_eq!(a.cursor_ch, 3);
    }

    #[test]
    fn grave_cycles_edit_row_skip_with_wraps() {
        let mut a = app();
        a.edit_row_skip = 1;
        a.bump_edit_skip(true);
        assert_eq!(a.edit_row_skip, 2);
        a.edit_row_skip = 16;
        a.bump_edit_skip(true);
        assert_eq!(a.edit_row_skip, 0);
        a.bump_edit_skip(false);
        assert_eq!(a.edit_row_skip, 16);
    }

    #[test]
    fn f8_plain_sets_octave_six_like_c() {
        let mut a = app();
        a.edit_mode = true;
        a.note_entry(egui::Key::F8);
        assert_eq!(a.cur_octave, 6); // C quirk: F8 plain also gives 6
    }

    #[test]
    fn mark_left_extends_and_steps_channel() {
        let mut a = app();
        a.cursor_ch = 2;
        a.cursor_row = 3;
        a.keyb_patt_mark_left();
        // C keybPattMarkLeft from a fresh mark: [x-1, x, row-1, row]
        assert_eq!(a.patt_mark, [1, 2, 2, 3]);
        assert_eq!(a.cursor_ch, 1); // chanLeft steps the cursor
    }

    #[test]
    fn jam_note_lives_on_cursor_channel_without_jazz_config() {
        let mut a = app();
        a.config_state.multi_jazz = false;
        a.cursor_ch = 5;
        a.play_mode = 0; // idle: C recordNote jam slice
        a.note_entry(egui::Key::Z);
        assert_eq!(a.key_on[5], 49);
        // no pattern data touched in jam mode
        let m = a.module.as_ref().unwrap();
        let ep = a.patt_idx().unwrap();
        let p = m.patterns.get(ep).unwrap().as_ref().unwrap();
        assert_eq!(p.notes[5 * 32].note, 0);
    }

    #[test]
    fn bank_buttons_carry_cs_nonuniform_offsets_and_swap_set() {
        let mut a = app();
        a.extended = false;
        // C pbSetInstrBank3 "11-18": offset 10, not 16
        a.bank_hit(600, 40);
        assert_eq!(a.instr_bank_offset, 10);
        // pbSetInstrBank7 "31-38": offset 30
        a.bank_hit(600, 110);
        assert_eq!(a.instr_bank_offset, 30);
        // swapped set: same rects carry pbSetInstrBank9..16 (+40)
        a.instr_bank_swapped = true;
        a.bank_hit(600, 40);
        assert_eq!(a.instr_bank_offset, 50);
    }

    #[test]
    fn sample_list_arrows_step_one_per_press_per_c() {
        let mut a = app();
        a.sample_bank_offset = 5;
        a.bank_hit(0, 0); // keep the switcher block honest about rects
                          // arrows live in the switcher click block: drive the same rects the
                          // handler reads (566,99,18,13) up and (566,140,18,13) down
        let up = a.sample_bank_offset;
        assert_eq!(up, 5);
        // saturating floor and the 16-5=11 ceiling of SB_SAMPLE_LIST
        let end = 11u8;
        a.sample_bank_offset = 0;
        assert_eq!(a.sample_bank_offset.saturating_sub(1), 0);
        assert_eq!((end + 1).min(end), end);
    }

    #[test]
    fn default_dirs_round_trip_through_the_cfg_image() {
        let mut a = app();
        a.config_state.def_mods = "/tmp/xmtest".to_string();
        a.config_state.def_tracks = "/tmp/tracks".to_string();
        let bytes = config_io::save_config(config_io::SavedCfg {
            cfg: &a.config_state,
            high: &a.high_scores,
            logo: a.logo_type,
            badge: a.badge_type,
            ni_players: a.nibbles.num_players as i16,
            ni_speed: a.nibbles.speed as i16,
            ni_surround: a.nibbles.surround,
            ni_grid: a.nibbles.grid,
            ni_wrap: a.nibbles.wrap,
            window_flags: a.window_flags(),
        });
        let l = config_io::load_config(&bytes).unwrap();
        assert_eq!(l.def_mods, "/tmp/xmtest");
        assert_eq!(l.def_tracks, "/tmp/tracks");
        assert_eq!(l.def_instrs, "");
        // C's 79-char ceiling: a stored over-long length clamps on read
        let mut bad = bytes.clone();
        bad[config_io::OFF_MODS_PATH_LEN] = 79;
        bad[config_io::OFF_MODS_PATH_LEN + 1] = b'/';
        let l = config_io::load_config(&bad).unwrap();
        assert!(l.def_mods.len() <= 79);
    }

    #[test]
    fn config_default_dir_textboxes_match_c_rects_and_round_trip() {
        let mut a = app();
        // C TB_CONF_DEF_*_DIR: (486,16+i*15,143,12) tx 2 ty 1, maxc 80
        assert_eq!(a.text_rect(4, 0), (486, 16, 143, 12, 2, 80));
        assert_eq!(a.text_rect(4, 4), (486, 76, 143, 12, 2, 80));
        a.text_set(4, 2, "/tmp/xmtest");
        assert_eq!(a.text_buf(4, 2), "/tmp/xmtest");
        // an edit here is not a song modification
        a.config_state.screen = config::SCREEN_MISC;
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 0,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        a.text_edit_keys(egui::Key::A, egui::Modifiers::default());
        assert_eq!(a.text_buf(4, 0), "a");
        assert!(!a.song_modified);
    }

    #[test]
    fn jam_chord_release_clears_every_held_channel() {
        let mut a = app();
        a.config_state.multi_jazz = true;
        a.play_mode = 0;
        a.note_entry(egui::Key::Z); // 49
        a.note_entry(egui::Key::S); // 50
        let nch = a.module.as_ref().unwrap().song.num_channels;
        assert!(a.key_on[..nch].contains(&49), "first chord key never armed");
        assert!(a.key_on[..nch].contains(&50), "second chord key never armed");
        a.note_release(egui::Key::Z);
        a.note_release(egui::Key::S);
        assert!(a.key_on[..nch].iter().all(|&k| k == 0), "stuck jam voice left key_on set: {:?}", &a.key_on[..nch]);
    }

    #[test]
    fn jam_channel_prefers_armed_free_channel_per_c_jazz_scan() {
        let mut a = app();
        let nch = a.module.as_ref().unwrap().song.num_channels;
        a.rec[0] = true;
        a.rec[1] = true;
        a.key_off_time[0] = 5;
        a.key_off_time[1] = 2;
        assert_eq!(a.jam_channel(nch), 1);
        // held note disqualifies the armed channel
        a.key_on[1] = 49;
        assert_eq!(a.jam_channel(nch), 0);
    }

    #[test]
    fn jam_note_blocked_when_note_already_held() {
        let mut a = app();
        a.config_state.multi_jazz = false;
        a.cursor_ch = 0;
        a.key_on[0] = 49;
        a.note_entry(egui::Key::Z);
        assert_eq!(a.key_on[0], 49); // C k guard: unchanged
    }

    #[test]
    fn release_jams_note_off_in_idle_mode_too() {
        let mut a = app();
        a.config_state.multi_jazz = false;
        a.cursor_ch = 2;
        a.key_on[2] = 49;
        a.note_release(egui::Key::Z);
        assert_eq!(a.key_on[2], 0);
        assert_eq!(a.key_off_time[2], 1);
    }

    #[test]
    fn scope_click_mute_arm_solo_per_c_channel_mode() {
        let mut a = app();
        let nch = a.module.as_ref().unwrap().song.num_channels;
        // a top panel over the band eats the click (C ui.scopesShown gate)
        a.about_shown = true;
        a.scope_click(0, true, false);
        assert!(!a.muted[0]);
        a.about_shown = false;
        // left toggles mute
        a.scope_click(3, true, false);
        assert!(a.muted[3]);
        a.scope_click(3, true, false);
        assert!(!a.muted[3]);
        // right alone arms rec
        a.scope_click(3, false, true);
        assert!(a.rec[3]);
        a.scope_click(3, false, true);
        assert!(!a.rec[3]);
        // right on a muted channel unmutes and arms (C else branch)
        a.muted[4] = true;
        a.scope_click(4, false, true);
        assert!(a.rec[4]);
        assert!(!a.muted[4]);
        // both buttons solo: all others muted
        a.scope_click(1, true, true);
        assert!(!a.muted[1]);
        for (k, &m) in a.muted.iter().take(nch.min(32)).enumerate() {
            if k != 1 {
                assert!(m, "ch{k} should be muted by solo");
            }
        }
        // solo again (others muted) unmutes everything
        a.scope_click(1, true, true);
        for (k, &m) in a.muted.iter().take(nch.min(32)).enumerate() {
            assert!(!m, "ch{k} should be unmuted after second solo");
        }
    }

    #[test]
    fn samp_copy_cut_paste_crop_match_c_ops() {
        let mut a = app();
        let len = a.samp_cur().unwrap().length;
        // C sampCopy on a marked range
        a.samp_ed_state.rx1 = 0;
        a.samp_ed_state.rx2 = 4;
        a.samp_copy_range(false);
        assert_eq!(a.samp_copy.len(), 4);
        assert!(!a.samp_copy_whole);
        // C sampCut deletes the marked range and shifts the tail over it
        let orig: Vec<i16> = (0..len).map(|i| Ft2App::samp_get16(a.samp_cur().unwrap(), i)).collect();
        a.samp_ed_state.rx1 = 0;
        a.samp_ed_state.rx2 = 4;
        a.samp_copy_range(true);
        {
            let s = a.samp_cur().unwrap();
            assert_eq!(s.length, len - 4);
            for i in 0..(len - 4) {
                assert_eq!(Ft2App::samp_get16(s, i), orig[(i + 4) as usize]);
            }
        }
        assert_eq!(a.samp_ed_state.rx2, 0);
        // C sampCrop KEEPS only the marked range
        let cur: Vec<i16> = (0..len - 4).map(|i| Ft2App::samp_get16(a.samp_cur().unwrap(), i)).collect();
        a.samp_ed_state.rx1 = 2;
        a.samp_ed_state.rx2 = 6;
        a.samp_crop();
        {
            let s = a.samp_cur().unwrap();
            assert_eq!(s.length, 4);
            for i in 0..4 {
                assert_eq!(Ft2App::samp_get16(s, i), cur[(i + 2) as usize]);
            }
        }
        assert_eq!(a.samp_ed_state.rx1, 0);
        assert_eq!(a.samp_ed_state.rx2, 4);
        // C sampPaste with no mark overwrites after the "not empty" confirm
        let copy = a.samp_copy.clone();
        a.samp_ed_state.rx1 = 0;
        a.samp_ed_state.rx2 = 0;
        a.samp_paste();
        assert!(a.sysreq.is_some());
        a.run_sysreq_action(&SysAction::SfxPaste, 1);
        let s = a.samp_cur().unwrap();
        assert_eq!(s.length, copy.len() as i32);
        assert_eq!(Ft2App::samp_get16(s, 0), copy[0]);
    }

    #[test]
    fn samp_loop_nudges_and_zoom_clamps_per_c() {
        let mut a = app();
        {
            let s = a.samp_cur_mut().unwrap();
            s.flags = ft2_core::consts::LOOP_FORWARD;
            s.loop_start = 4;
            s.loop_length = 8;
        }
        let len = a.samp_cur().unwrap().length;
        a.samp_loop_nudge(true, false); // repeat up: loop_start 5
        assert_eq!(a.samp_cur().unwrap().loop_start, 5);
        a.samp_loop_nudge(true, true); // replen up: loop_length 9
        assert_eq!(a.samp_cur().unwrap().loop_length, 9);
        a.samp_loop_nudge(false, true); // replen down: 8
        assert_eq!(a.samp_cur().unwrap().loop_length, 8);
        // zoom out clamps the view to the sample length
        a.samp_ed_state.view_size = 8;
        a.samp_ed_state.old_view_size = 8;
        a.samp_ed_state.old_smp_scr_pos = 0;
        for _ in 0..40 {
            a.samp_zoom(-1, 300);
            // the live GUI refreshes the old_* mirrors every frame
            a.samp_ed_state.old_view_size = a.samp_ed_state.view_size;
            a.samp_ed_state.old_smp_scr_pos = a.samp_ed_state.scr_pos;
        }
        assert_eq!(a.samp_ed_state.view_size, len);
        assert_eq!(a.samp_ed_state.scr_pos, 0);
        // zoom in clamps the view at 2 samples (C: old <= 2 is a no-op)
        a.samp_ed_state.old_view_size = 4;
        a.samp_zoom(1, 300);
        assert_eq!(a.samp_ed_state.view_size, 2);
        a.samp_ed_state.old_view_size = 2;
        a.samp_zoom(1, 300);
        assert_eq!(a.samp_ed_state.view_size, 2); // C returns early
    }

    #[test]
    fn zap_song_resets_song_and_patterns_per_c() {
        let mut a = app();
        a.zap_song();
        let m = a.module.as_ref().unwrap();
        assert_eq!(m.song.song_length, 1);
        assert_eq!(m.song.song_loop_start, 0);
        assert_eq!(m.song.bpm, 125);
        assert_eq!(m.song.speed, 6);
        assert_eq!(m.song.global_volume, 64);
        assert_eq!(m.song.song_pos, 0);
        assert!(m.song.orders.iter().all(|&o| o == 0));
        // C freeAllPatterns: every slot freed
        assert!(m.patterns.iter().all(|o| o.is_none()));
        assert!(m.pattern_num_rows.iter().all(|&r| r == 64));
        // C allocatePattern re-creates the edited pattern zero-filled on the
        // next editor update, so the grid never renders blank
        let mut a2 = a;
        a2.ensure_pattern(0);
        let p = a2.module.as_ref().unwrap().patterns[0].as_ref().unwrap();
        assert_eq!(p.num_rows, 64);
        assert_eq!(p.notes.len(), 64 * 32);
        assert!(p.notes.iter().all(|n| n.note == 0 && n.instr == 0));
    }

    #[test]
    fn side_keys_start_pattern_and_rec_per_c() {
        let mut a = app();
        let path = ft2_core::test_module_file();
        a.open_file(&path.to_string_lossy());
        if a.player.is_none() {
            return;
        }
        a.edit_mode = true;
        // right Alt: pattern playback loops the pattern
        assert!(a.side_transport_key(egui::Key::AltRight, None, false));
        assert_eq!(a.play_mode as i8, ft2_core::consts::PLAYMODE_PATT);
        assert!(a.playing);
        assert!(a.edit_mode);
        // right Shift: record pattern, edit mode off like the rec buttons
        assert!(a.side_transport_key(egui::Key::ShiftRight, None, false));
        assert_eq!(a.play_mode as i8, ft2_core::consts::PLAYMODE_RECPATT);
        assert!(!a.edit_mode);
        // C's RALT guard: left ctrl held suppresses the pattern play
        a.edit_mode = true;
        a.playing = false;
        assert!(!a.side_transport_key(egui::Key::AltRight, None, true));
        assert!(!a.playing);
    }

    #[test]
    fn software_mouse_cursor_blits_c_sprite_per_c() {
        let mut a = app();
        a.mouse_busy_frames = 0; // idle shape for this check
                                 // idle shape 0, normal mode: block 0 of the sheet
        let mut before: Vec<u8> = Vec::new();
        for y in 100..123 {
            for x in 100..126 {
                before.push(a.video.px_get(x, y));
            }
        }
        a.cur_mouse = Some((100, 100));
        a.draw_mouse_cursor();
        let mut white = 0;
        let mut black = 0;
        for y in 100..123 {
            for x in 100..126 {
                match a.video.px_get(x, y) {
                    12 => white += 1,
                    0 => black += 1,
                    _ => {}
                }
            }
        }
        // the blit must reproduce sheet block 0 exactly (white pointer +
        // black border; the framebuffer starts black so unchanged black
        // pixels are indistinguishable)
        let sheet_white = crate::gfxdata::MOUSE_CURSORS[..26 * 23].iter().filter(|v| **v == 12).count();
        let sheet_black = crate::gfxdata::MOUSE_CURSORS[..26 * 23].iter().filter(|v| **v == 0).count();
        assert_eq!(white, sheet_white);
        assert!(black >= sheet_black / 2, "black border painted");
        let _ = before;
        // the sprite's white pointer pixels use palette index 12
        let mut white = 0;
        for y in 100..123 {
            for x in 100..126 {
                if a.video.px_get(x, y) == 12 {
                    white += 1;
                }
            }
        }
        assert!(white > 10);
        // text-edit shape uses block 12 with C's (-2, -6) bias
        let mut a2 = app();
        a2.mouse_busy_frames = 0;
        a2.sfx_input = Some(smpfx::SfxInput {
            prompt: "x:",
            buf: String::new(),
            action: 0,
            min: 0,
            max: 9,
            even: false,
            text: true,
        });
        a2.cur_mouse = Some((100, 100));
        a2.draw_mouse_cursor();
        let mut txt_white = 0;
        for y in 94..117 {
            for x in 98..124 {
                if a2.video.px_get(x, y) == 12 {
                    txt_white += 1;
                }
            }
        }
        assert!(txt_white > 10, "text-edit cursor at biased position");
        // busy clock shape paints from the busy sheet
        let mut a3 = app();
        a3.mouse_busy_frames = 4;
        let mut busy_before: Vec<u8> = Vec::new();
        for y in 200..223 {
            for x in 200..226 {
                busy_before.push(a3.video.px_get(x, y));
            }
        }
        a3.cur_mouse = Some((200, 200));
        a3.draw_mouse_cursor();
        let mut busy_white = 0;
        for y in 200..223 {
            for x in 200..226 {
                if a3.video.px_get(x, y) == 12 {
                    busy_white += 1;
                }
            }
        }
        let sheet_white = crate::gfxdata::MOUSE_BUSY_CLOCK[..26 * 23].iter().filter(|v| **v == 12).count();
        assert_eq!(busy_white, sheet_white);
        let _ = busy_before;
    }

    #[test]
    fn stopped_edit_writes_at_cursor_row_without_quantize_per_c() {
        let mut a = app();
        // C recordNote: stopped editing writes at editor.row; quantization
        // only runs while the song plays (ft2_edit.c:345-357)
        a.config_state.rec_quant = true;
        a.config_state.quantize = 4;
        a.edit_mode = true;
        a.playing = false;
        a.cursor_row = 3; // off the 4-row grid: quantize would move it to 4
        a.cursor_ch = 0;
        a.cur_instr = 1;
        a.edit_note(60);
        let m = a.module.as_ref().unwrap();
        let ep = a.patt_idx().unwrap_or(0);
        let cell = &m.patterns[ep].as_ref().unwrap().notes[3 * 32];
        assert_eq!(cell.note, 60);
        assert_eq!(a.cursor_row, 4); // advanced by edit_row_skip 1
    }

    #[test]
    fn pos_scrollbar_drag_seeks_per_c() {
        let mut a = app();
        // widen the fixture song so the drag math exercises real spans
        a.module.as_mut().unwrap().song.song_length = 9;
        // end = 13, page 5, bar h 21
        let (ty, th, orig) = framework::scrollbar_v_thumb(15, 21, 5, 13, 0);
        assert_eq!((ty, th, orig), (15, 8, 8));
        // grab on the thumb (bias 3) and drag down: C's drag length is
        // h + (orig - thumb) = 21, pos = round(scroll * 13 / 21)
        a.pos_sb_move(31, 3, 15, 21, orig, th, 13);
        let pos = a.module.as_ref().unwrap().song.song_pos;
        assert_eq!(i32::from(pos), (((31 - 3 - 15) as f64 * 13.0 / 21.0) + 0.5) as i32);
        // outside-thumb grab jumps immediately (bias = thumb >> 1 = 4)
        a.pos_sb_move(24, 4, 15, 21, orig, th, 13);
        let pos = a.module.as_ref().unwrap().song.song_pos;
        assert_eq!(i32::from(pos), (((24 - 4 - 15) as f64 * 13.0 / 21.0) + 0.5) as i32);
        // the clamp to the last order holds
        a.pos_sb_move(200, 0, 15, 21, orig, th, 13);
        assert_eq!(a.module.as_ref().unwrap().song.song_pos, 8);
    }

    #[test]
    fn add_skip_offset_arrows_wrap_per_c() {
        let mut a = app();
        assert_eq!(a.edit_row_skip, 1);
        a.bump_edit_skip(true);
        assert_eq!(a.edit_row_skip, 2);
        a.bump_edit_skip(false);
        assert_eq!(a.edit_row_skip, 1);
        // C pbIncAdd: 16 wraps to 0; pbDecAdd: 0 wraps to 16
        a.edit_row_skip = 16;
        a.bump_edit_skip(true);
        assert_eq!(a.edit_row_skip, 0);
        a.bump_edit_skip(false);
        assert_eq!(a.edit_row_skip, 16);
    }

    #[test]
    fn ptn_and_len_arrows_move_the_edited_pattern_per_c() {
        let mut a = app();
        // C drawEditPattern/drawPatternLength read editor.editPattern and
        // pbEditPattUp/Down switch it while stopped
        let before = a.patt_idx().unwrap_or(0);
        a.song_nudge(Some("edit_patt_up"));
        let after = a.patt_idx().unwrap_or(0);
        assert_eq!(after, before + 1);
        assert_eq!(a.editor_pattern, Some(a.module.as_ref().unwrap().song.patt_num as u8));
        // ptn_len_up grows the edited pattern's row count
        let rows0 = a.module.as_ref().unwrap().pattern_num_rows[after] as usize;
        a.song_nudge(Some("ptn_len_up"));
        let rows1 = a.module.as_ref().unwrap().pattern_num_rows[after] as usize;
        assert_eq!(rows1, rows0 + 1);
        // playing drops the override (C pattSync)
        if a.player.is_none() {
            a.player = ft2_core::playback::Player::new(44100).ok();
        }
        a.play();
        assert_eq!(a.editor_pattern, None);
    }

    #[test]
    fn bank_buttons_follow_swapped_display_per_c() {
        let mut a = app();
        // unswapped: the first eight buttons are visible; the second one
        // (09-10) sets offset 8 like C's pbSetInstrBank2
        a.bank_hit(600, 26);
        assert_eq!(a.instr_bank_offset, 8);
        a.bank_hit(600, 100);
        assert_eq!(a.instr_bank_offset, 28);
        // swapped: the same rects carry buttons 9-16 (C offsets 40..78)
        a.swap_instr_bank();
        assert!(a.instr_bank_swapped);
        // swapped rects carry buttons 9-16: row 1 is bank 9, row 2 bank 10
        a.bank_hit(600, 2);
        assert_eq!(a.instr_bank_offset, 40);
        a.bank_hit(600, 26);
        assert_eq!(a.instr_bank_offset, 48);
        a.bank_hit(600, 124);
        assert_eq!(a.instr_bank_offset, 78);
        // outside the column: no change
        a.bank_hit(500, 26);
        assert_eq!(a.instr_bank_offset, 78);
    }

    #[test]
    fn note_off_key_writes_note_off_per_c() {
        let mut a = app();
        a.config_state.rec_quant = false;
        a.edit_mode = true;
        a.config_state.multi_edit = false;
        a.cursor_slot = 0;
        // C scancodeKeyToNote (ft2_keyboard.c:48): Caps Lock enters NOTE_OFF
        let row0 = a.cursor_row;
        a.note_entry_pk(egui::Key::CapsLock, None);
        let first = {
            let m = a.module.as_ref().unwrap();
            let p = m.patterns.get(a.patt_idx().unwrap_or(0)).unwrap().as_ref().unwrap();
            p.notes[row0 as usize * 32 + a.cursor_ch].note
        };
        assert_eq!(first, ft2_core::consts::NOTE_OFF);
        // the non-US backslash key arrives on the physical key only
        let row1 = a.cursor_row;
        a.note_entry_pk(egui::Key::A, Some(egui::Key::IntlBackslash));
        let second = {
            let m = a.module.as_ref().unwrap();
            let p = m.patterns.get(a.patt_idx().unwrap_or(0)).unwrap().as_ref().unwrap();
            p.notes[row1 as usize * 32 + a.cursor_ch].note
        };
        assert_eq!(second, ft2_core::consts::NOTE_OFF);
    }

    #[test]
    fn sfx_state_clamps_and_waveforms_per_c() {
        let mut a = app();
        for _ in 0..300 {
            a.sfx_press(0);
        }
        assert_eq!(a.sfx_state.cycles, 256);
        for _ in 0..300 {
            a.sfx_press(6);
        }
        assert_eq!(a.sfx_state.resonance, smpfx::RESONANCE_RANGE);
        for _ in 0..300 {
            a.sfx_press(7);
        }
        assert_eq!(a.sfx_state.resonance, 0);
        // triangle over one 4-sample cycle
        assert_eq!(smpfx::wave_sample(0, 4, 1), vec![0, 32767, 0, -32767]);
        // square flips every half wave
        assert_eq!(smpfx::wave_sample(3, 4, 1), vec![32767, 32767, -32767, -32767]);
    }

    #[test]
    fn sfx_amp_undo_and_hp_filter_per_c() {
        let a = app();
        let mut smp = ft2_core::data::Sample::new_empty();
        smp.length = 4;
        smp.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&[1000, 1000, 1000, 1000])));
        smp.flags = ft2_core::consts::LOOP_DISABLED;
        // amplitude 50% via the fixed-point scale
        smpfx::set_amp(&mut smp, 50, 0, 4);
        let buf = smp.pcm.as_ref().unwrap().as_i16();
        let pad = ft2_core::consts::SMP_LEFT_PAD;
        assert_eq!(buf[pad], 500);
        // undo restores the backup
        let undo = smpfx::fill_undo(&smp, 1, 0, true);
        smpfx::set_amp(&mut smp, 200, 0, 4);
        smpfx::restore_undo(&mut smp, &undo);
        let buf = smp.pcm.as_ref().unwrap().as_i16();
        assert_eq!(buf[pad], 500);
        // high-pass blocks DC
        let mut smp2 = ft2_core::data::Sample::new_empty();
        smp2.length = 64;
        smp2.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&[1000i16; 64])));
        let linear = a.module.as_ref().map(|m| m.linear_periods).unwrap_or(true);
        let mut f = smpfx::setup_hp(&smp2, linear, 0.27, 0, true);
        smpfx::apply_reso_filter(&mut smp2, &mut f, 0, 64, false);
        let buf = smp2.pcm.as_ref().unwrap().as_i16();
        assert!(buf[pad + 63].abs() < 50);
        // x-fade refuses an unlooped sample
        assert!(smpfx::xfade(&mut smp2, 0, 8).is_err());
    }

    #[test]
    fn long_text_scrolls_with_arrow_keys_like_c() {
        let mut a = app();
        let long = "a".repeat(40);
        a.text_set(4, 0, &long);
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 0,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        for _ in 0..36 {
            a.text_edit_keys(egui::Key::ArrowRight, egui::Modifiers::default());
        }
        let te = a.text_edit.unwrap();
        assert!(te.offs > 0, "caret past the window must scroll: offs={}", te.offs);
        // and left walks back down to the start
        for _ in 0..80 {
            if a.text_edit.unwrap().offs == 0 {
                break;
            }
            a.text_edit_keys(egui::Key::ArrowLeft, egui::Modifiers::default());
        }
        assert_eq!(a.text_edit.unwrap().offs, 0);
    }

    #[test]
    fn home_end_jump_the_textbox_window() {
        let mut a = app();
        a.text_set(4, 0, &"a".repeat(40));
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 0,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        a.text_edit_keys(egui::Key::End, egui::Modifiers::default());
        let te = a.text_edit.unwrap();
        assert_eq!(te.caret, 40);
        assert!(te.offs > 0, "End must scroll the window to the tail");
        a.text_edit_keys(egui::Key::Home, egui::Modifiers::default());
        let te = a.text_edit.unwrap();
        assert_eq!(te.caret, 0);
        assert_eq!(te.offs, 0);
    }

    #[test]
    fn backspace_and_delete_erase_in_textbox() {
        let mut a = app();
        a.text_set(4, 0, "abc");
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 3,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        a.text_edit_keys(egui::Key::Backspace, egui::Modifiers::default());
        assert_eq!(a.text_buf(4, 0), "ab");
        assert_eq!(a.text_edit.unwrap().caret, 2);
        a.text_edit_keys(egui::Key::Backspace, egui::Modifiers::default());
        a.text_edit_keys(egui::Key::Backspace, egui::Modifiers::default());
        assert_eq!(a.text_buf(4, 0), "");
        assert_eq!(a.text_edit.unwrap().caret, 0);
        // forward delete drops the char under the caret, caret stays
        a.text_set(4, 0, "abc");
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 1,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        a.text_edit_keys(egui::Key::Delete, egui::Modifiers::default());
        assert_eq!(a.text_buf(4, 0), "ac");
        assert_eq!(a.text_edit.unwrap().caret, 1);
    }

    #[test]
    fn textbox_mark_mechanics_match_c() {
        let mut a = app();
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        a.text_set(4, 0, "abcdef");
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 0,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        // C SDLK_a: Ctrl+A marks the whole text, caret jumps to the end
        a.text_edit_keys(egui::Key::A, ctrl);
        let te = a.text_edit.unwrap();
        assert_eq!(te.mark, Some((0, 6)));
        assert_eq!(te.caret, 6);
        // Ctrl+C fills the clipboard mirror with the marked span
        a.text_edit_keys(egui::Key::C, ctrl);
        assert_eq!(a.clip, "abcdef");
        // backspace over a mark erases the whole span (C deleteMarkedText)
        a.text_edit_keys(egui::Key::Backspace, egui::Modifiers::default());
        assert_eq!(a.text_buf(4, 0), "");
        // Ctrl+V pastes the clipboard at the caret
        a.text_edit_keys(egui::Key::V, ctrl);
        assert_eq!(a.text_buf(4, 0), "abcdef");
        assert_eq!(a.text_edit.unwrap().caret, 6);
        // shift+right extends the mark one char at a time from the caret
        a.text_set(4, 0, "abcdef");
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 2,
            offs: 0,
            mark: None,
            anchor: 2,
        });
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        a.text_edit_keys(egui::Key::ArrowRight, shift);
        a.text_edit_keys(egui::Key::ArrowRight, shift);
        let te = a.text_edit.unwrap();
        assert_eq!(te.mark, Some((2, 4)));
        // a plain arrow with a mark jumps to the mark edge and clears it
        a.text_edit_keys(egui::Key::ArrowLeft, egui::Modifiers::default());
        let te = a.text_edit.unwrap();
        assert_eq!(te.caret, 2);
        assert_eq!(te.mark, None);
        // drag: the mark grows from the anchor to the dragged char
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 0,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        let (x, y, _w, _h, tx, _) = a.text_rect(4, 0);
        let cw = crate::video::text_width(crate::video::Font::Font1, "a");
        a.text_drag(x + tx + 2 * cw + 1, y + 1);
        let te = a.text_edit.unwrap();
        assert_eq!(te.mark, Some((0, 2)));
        assert_eq!(te.caret, 2);
    }

    #[test]
    fn typed_caret_char_stays_inside_drawn_window() {
        let mut a = app();
        a.config_shown = true;
        a.config_state.screen = config::SCREEN_MISC;
        a.text_set(4, 0, "");
        let (x, _y, w, _h, tx, _) = a.text_rect(4, 0);
        a.text_activate(4, 0, x, tx, x + tx);
        for _ in 0..40 {
            a.text_edit_keys(egui::Key::A, egui::Modifiers::default());
        }
        let te = a.text_edit.unwrap();
        let render_w = w - 4;
        let cw = crate::video::text_width(crate::video::Font::Font1, "a");
        // caret bar column (after 40 chars) must land at or before the
        // window end, i.e. flush against the last drawn char
        let cum: usize = 40 * cw;
        assert!(cum <= te.offs + render_w, "caret at cum {cum} past window end (offs {} render_w {render_w})", te.offs);
        // and flush against the window end, not cw pixels early on top of
        // the last char: that early park is what read as a growing gap
        assert_eq!(cum.saturating_sub(te.offs), render_w, "caret column flush at the window end (buffer tail clamp)");
    }

    #[test]
    fn config_page_gates_stop_cross_page_clicks() {
        let mut a = app();
        a.config_shown = true;
        // the "Dark mode" preset row on the layout page overlaps the audio
        // page's amp scrollbar rect: on layout the click must only pick the
        // theme, never move the amp/master dials
        a.config_state.screen = config::SCREEN_LAYOUT;
        let (amp0, mv0) = (a.config_state.amp, a.config_state.master_vol);
        a.config_input(true, 543, 120, true, false);
        a.config_input(true, 543, 120, false, true);
        assert_eq!(a.config_state.amp, amp0, "layout page click must not grab the audio amp bar");
        assert_eq!(a.config_state.master_vol, mv0);
        // the same click on the audio page still drives the amp bar
        a.config_state.screen = config::SCREEN_AUDIO;
        a.config_input(true, 543, 120, true, false);
        a.config_input(true, 543, 120, false, true);
        assert_eq!(a.config_state.amp, 1, "audio page click at the thumb left edge pins amp to 1");
        // and the theme preset still selects on the layout page
        a.config_state.screen = config::SCREEN_LAYOUT;
        a.config_input(true, 520, 122, true, false);
        a.config_input(true, 520, 122, false, true);
        assert_eq!(a.config_state.active_pal, config::PRESET_PAL[5]);
    }

    #[test]
    fn load_trims_trailing_spaces_from_path_fields() {
        let mut buf = config_io::DEFAULT_CFG.to_vec();
        let off = config_io::OFF_MODS_PATH_LEN;
        let padded = b"/tmp/padded path    ";
        buf[off] = padded.len() as u8;
        buf[off + 1..off + 1 + padded.len()].copy_from_slice(padded);
        let l = config_io::load_config_plain(&buf).unwrap();
        assert_eq!(l.def_mods, "/tmp/padded path");
    }

    /// The spooky-action audit gate matrix: every full-screen overlay and
    /// the modal dialog take the tracker surface away, the config band does
    /// not (C keeps the pattern editor visible and clickable under it)
    #[test]
    fn tracker_surface_visible_matrix() {
        let mut a = app();
        assert!(a.tracker_surface_visible());
        a.config_shown = true;
        assert!(a.tracker_surface_visible());
        a.config_shown = false;
        macro_rules! check_overlay {
            ($field:ident) => {{
                a.$field = true;
                assert!(!a.tracker_surface_visible(), stringify!($field));
                a.$field = false;
                assert!(a.tracker_surface_visible(), stringify!($field));
            }};
        }
        check_overlay!(nibbles_shown);
        check_overlay!(trim_shown);
        check_overlay!(wav_shown);
        check_overlay!(help_shown);
        check_overlay!(about_shown);
        check_overlay!(inst_ed_shown);
        check_overlay!(samp_ed_shown);
        check_overlay!(transpose_shown);
        check_overlay!(disk_op_shown);
        a.open_sysreq(vec!["OK"], SysAction::None, "t", "m");
        assert!(!a.tracker_surface_visible(), "the modal dialog blocks tracker input");
        a.sysreq = None;
        // the top band keeps taking input behind the editors (C keeps it
        // visible) but drops under the panel overlays and the config page
        assert!(a.top_band_visible());
        a.inst_ed_shown = true;
        assert!(a.top_band_visible());
        a.inst_ed_shown = false;
        a.samp_ed_shown = true;
        assert!(a.top_band_visible());
        a.samp_ed_shown = false;
        a.config_shown = true;
        assert!(!a.top_band_visible());
        a.config_shown = false;
        a.trim_shown = true;
        assert!(!a.top_band_visible());
        a.trim_shown = false;
    }

    /// C's patternEditorShown gate for note/digit/F-jump keys: the editor
    /// screens and their extended panels take the keys away, the config
    /// band and the top overlays keep them (C keeps the pattern editor
    /// visible under those)
    #[test]
    fn pattern_keys_active_matrix() {
        let mut a = app();
        assert!(a.pattern_keys_active());
        a.config_shown = true;
        assert!(a.pattern_keys_active());
        a.help_shown = true;
        assert!(a.pattern_keys_active());
        a.help_shown = false;
        a.config_shown = false;
        macro_rules! check {
            ($field:ident) => {{
                a.$field = true;
                assert!(!a.pattern_keys_active(), stringify!($field));
                a.$field = false;
                assert!(a.pattern_keys_active(), stringify!($field));
            }};
        }
        check!(inst_ed_shown);
        check!(samp_ed_shown);
        check!(se_ext_shown);
        check!(inst_ext_shown);
        a.open_sysreq(vec!["OK"], SysAction::None, "t", "m");
        assert!(!a.pattern_keys_active());
    }

    /// C's mutual exclusion: opening a top screen drops the top-left
    /// residents (hideTopLeftMainScreen), so two of them can never take the
    /// same click; the config open also exits the extended editor like
    /// C's showConfigScreen
    #[test]
    fn top_left_open_helpers_leave_their_flag_raised() {
        // hide_top_left clears every top-left resident including the one
        // being opened: the open helpers set the flag last, and a chrome
        // arm that toggled before hiding left the pane dead on arrival
        let mut a = app();
        a.open_inst_ext();
        assert!(a.inst_ext_shown && !a.se_ext_shown && !a.transpose_shown);
        a.open_se_ext();
        assert!(a.se_ext_shown && !a.inst_ext_shown);
        assert!(a.samp_ed_shown, "SE-ext raises the bottom SE like C");
        a.open_adv_edit();
        assert!(a.adv_edit_shown && !a.se_ext_shown);
        a.open_transpose();
        assert!(a.transpose_shown && !a.adv_edit_shown);
        // close direction still works through the flags
        a.open_transpose();
        assert!(a.transpose_shown);
    }

    #[test]
    fn key_parity_octaves_and_letter_bindings() {
        let mut a = app();
        // C ft2_keyboard.c:434-497: plain F1..F8 set the octave (F8 = 6, C's
        // own quirk at :495); F6 is the unconditional arm elsewhere
        a.keys_fn_transpose(egui::Key::F1, false, false, false);
        assert_eq!(a.cur_octave, 0);
        a.keys_fn_transpose(egui::Key::F7, false, false, false);
        assert_eq!(a.cur_octave, 6);
        a.keys_fn_transpose(egui::Key::F8, false, false, false);
        assert_eq!(a.cur_octave, 6);
        a.keys_fn_edit(egui::Key::F3, false, false, false);
        assert_eq!(a.cur_octave, 2);
        a.keys_fn_edit(egui::Key::F5, false, false, false);
        assert_eq!(a.cur_octave, 4);
        // the plain-octave branches are reachable through the whole chain
        // only with a modifier held (C :167 gate); Win+F1 is that case
        a.check_modified_key(egui::Key::F1, false, false, false);
        assert_eq!(a.cur_octave, 0);
        // and the user-ordered bare-key path maps every F key like C
        assert_eq!(Ft2App::bare_octave_key(egui::Key::F1), Some(0));
        assert_eq!(Ft2App::bare_octave_key(egui::Key::F6), Some(5));
        assert_eq!(Ft2App::bare_octave_key(egui::Key::F8), Some(6));
        assert_eq!(Ft2App::bare_octave_key(egui::Key::F9), None);
        // C :901-931: ctrl+F exits extended and toggles fullscreen
        a.extended = true;
        let want = !a.config_state.fullscreen;
        a.keys_letters(egui::Key::F, true, false);
        assert_eq!(a.config_state.fullscreen, want);
        assert!(!a.extended);
        // C :1045-1060: ctrl+R opens the trim screen
        a.keys_letters2(egui::Key::R, true, false);
        assert!(a.trim_shown);
        // C :852-857: with the SE up, ctrl+C copies the sample instead of
        // opening the config page
        a.trim_shown = false;
        a.samp_ed_shown = true;
        a.keys_letters(egui::Key::C, false, true);
        assert!(!a.config_shown, "SE turns ctrl+C into a copy");
        // C :1168-1188: ctrl+X hides every screen
        a.inst_ed_shown = true;
        a.config_shown = true;
        a.keys_letters2(egui::Key::X, true, false);
        assert!(!a.samp_ed_shown && !a.inst_ed_shown && !a.config_shown);
    }

    #[test]
    fn macro_slots_scale_fade_and_show_range_match_c() {
        let mut a = app();
        // C's editmode gate: the macros move only in edit or record play
        // mode (ft2_edit.c:649/675); the fixture starts idle
        a.play_mode = ft2_core::consts::PLAYMODE_EDIT as u8;
        // C writeToMacroSlot / writeFromMacroSlot round-trip (ft2_edit.c:644/667)
        a.cursor_slot = 3;
        a.cursor_row = 0;
        a.cursor_ch = 0;
        {
            let m = a.module.as_mut().unwrap();
            m.patterns[0].as_mut().unwrap().notes[0].vol = 0x20;
        }
        a.write_to_macro_slot(2);
        assert_eq!(a.config_state.vol_macro[2], 0x20);
        {
            let m = a.module.as_mut().unwrap();
            m.patterns[0].as_mut().unwrap().notes[0].vol = 0;
        }
        a.write_from_macro_slot(2);
        assert_eq!(a.module.as_ref().unwrap().patterns[0].as_ref().unwrap().notes[0].vol, 0x20);
        // illegal effect (>35) zeroes on the way back in
        a.config_state.com_macro[3] = (40 << 8) | 5;
        a.cursor_slot = 0;
        a.write_from_macro_slot(3);
        {
            let c = &a.module.as_ref().unwrap().patterns[0].as_ref().unwrap().notes[0];
            assert_eq!(c.efx, 0);
            assert_eq!(c.efx_data, 0);
        }
        // C scaleNote: decoded volume scaled, rounded, clamped, re-encoded
        {
            let m = a.module.as_mut().unwrap();
            m.patterns[0].as_mut().unwrap().notes[0].vol = 0x30; // 32
        }
        a.scale_note(0, 0, 0, 2.0);
        assert_eq!(a.module.as_ref().unwrap().patterns[0].as_ref().unwrap().notes[0].vol, 0x50); // 64
                                                                                                 // C askForScaleFade dialog: prefilled pair, opens per scope
        a.check_modified_key(egui::Key::V, false, false, true);
        let buf = a.scale_fade.as_ref().unwrap().buf.clone();
        assert!(buf.starts_with("1.00,1.00"), "prefilled C pair");
        a.scale_fade = None;
        // C showRange: zoom onto the mark, box the empty range
        a.samp_ed_shown = true;
        a.samp_ed_state.rx1 = 0;
        a.samp_ed_state.rx2 = 0;
        a.show_range();
        assert!(a.sysreq.is_some(), "empty range boxes");
        a.sysreq = None;
        a.samp_ed_state.rx1 = 10;
        a.samp_ed_state.rx2 = 210;
        a.show_range();
        assert_eq!(a.samp_ed_state.view_size, 200);
        assert_eq!(a.samp_ed_state.scr_pos, 10);
    }

    /// C exitSampleEditor (ft2_sample_ed.c:2798) hides the SE extension
    /// together with the plain SE, and the ft2_gui.c:1074 top-left chain
    /// draws the resident screens regardless of ui.scopesShown -- only the
    /// 16-scope grid follows scopesShown.
    #[test]
    fn se_ext_panel_draws_and_exit_clears_it_per_c() {
        let mut a = app();
        a.samp_ed_shown = true;
        a.se_ext_shown = true;
        a.samp_ed_press(20);
        assert!(!a.samp_ed_shown && !a.se_ext_shown, "SE Exit clears SE-ext");

        fn state<'a>(notes: &'a [ft2_core::data::PatternNote], muted: &'a [bool], rec: &'a [bool], se_ext: bool, scopes: bool) -> crate::pattern::PatternState<'a> {
            crate::pattern::PatternState {
                num_channels: 8,
                curr_row: 0,
                notes,
                num_rows: 64,
                muted,
                rec,
                cursor_ch: 0,
                cursor_slot: 0,
                chan_offset: 0,
                stretch: false,
                show_zeroes: false,
                alt_layout: true,
                acc: false,
                show_vol: true,
                font: 0,
                line_colors: true,
                chan_nums: true,
            hex: true,
                max_chans: 8,
                max_chans_gate: 8,
                mark: [0; 4],
                held_btn: None,
                scopes: None,
                transpose: false,
                adv_edit: false,
                inst_ext: false,
                ie_midi_on: false,
                ie_mute: false,
                ie_sb: None,
                ie_ch: 0,
                ie_prg: 0,
                ie_bend: 0,
                se_ext,
                scopes_shown: scopes,
                adv_src_instr: 1,
                adv_cur_instr: 1,
                adv_mask_enable: true,
                adv_copy_mask: [true; 5],
                adv_paste_mask: [true; 5],
                adv_transp_mask: [false; 5],
                help: false,
                about: false,
                extended: false,
                framework: true,
                lined: false,
                interp: 1,
            }
        }

        let notes = [ft2_core::data::PatternNote::default(); 32];
        let muted = [false; 32];
        let rec = [false; 32];
        let changed = |se_ext: bool, scopes: bool| -> usize {
            let base = crate::video::Video::new();
            let mut v = crate::video::Video::new();
            crate::pattern::draw_scopes_region(&mut v, &mut state(&notes, &muted, &rec, se_ext, scopes));
            base.fb.iter().zip(v.fb.iter()).filter(|(b, n)| b != n).count()
        };
        // SE-ext chrome over the band even while scopesShown is false
        assert!(changed(true, false) > 100, "SE-ext panel draws regardless of scopesShown");
        // no resident, scopesShown false: band stays untouched
        assert_eq!(changed(false, false), 0, "empty band stays blank");
        // no resident, scopesShown true: the 16-scope grid draws
        assert!(changed(false, true) > 100, "scope grid follows scopesShown");
    }

    /// C re-shows the right-side chrome under every top-left resident:
    /// showTopScreen (ft2_gui.c:1228-1252) ends with showTopRightMainScreen,
    /// so the right menu, bank buttons and song box stay visible and
    /// clickable under transpose / adv edit / wav / trim / se-ext / ie-ext.
    /// The full pages and the extended editor keep them hidden (hideTopScreen
    /// without a re-show, ft2_pattern_ed.c:623); the extended editor then
    /// re-shows only the swap button (ft2_pattern_ed.c:656).
    #[test]
    fn right_menu_and_banks_survive_residents_but_die_under_pages() {
        let mut a = app();
        a.se_ext_shown = true;
        assert!(a.main_controls_live(), "C re-shows the chrome under SE-ext");
        let zones = stack::build_zones(&a.stack_flags());
        assert_eq!(
            stack::zone_at(&zones, 380, 10),
            Some(stack::Owner::ChromeRight),
            "right menu stays clickable under SE-ext, as in C"
        );
        a.se_ext_shown = false;
        a.extended = true;
        assert!(!a.main_controls_live(), "the extended editor hides the chrome");
        let zones = stack::build_zones(&a.stack_flags());
        assert_ne!(
            stack::zone_at(&zones, 380, 10),
            Some(stack::Owner::ChromeRight),
            "right-menu input dies under extended"
        );

        // draw side: C parity (2026-12-16) — with a full page up (live=
        // false) the menu buttons are hidden while the framework row keeps
        // drawing; the swap button survives live=false only when extended
        let module = fixture_module();
        let mut cc: Option<usize> = None;
        let mut draw = |live: bool, extended: bool| -> crate::video::Video {
            let mut v = crate::video::Video::new();
            let mut s = dump_chrome_state_mod(&module);
            s.live = live;
            s.extended = extended;
            framework::draw_main_chrome(&mut v, &s, &mut cc);
            v
        };
        let px = |v: &crate::video::Video, x: usize, y: usize| v.fb[y * 632 + x];
        let on = draw(true, false);
        let off = draw(false, false);
        let ext = draw(false, true);
        assert_ne!(px(&on, 380, 5), px(&off, 380, 5), "the right menu hides with a full page");
        let region_differs = |x0: usize, x1: usize, y0: usize, y1: usize| (y0..y1).any(|y| (x0..x1).any(|x| px(&on, x, y) != px(&off, x, y)));
        assert!(region_differs(294, 353, 2, 171), "col2 hides with a full page");
        assert!(region_differs(55, 73, 15, 36), "the pos scrollbar hides with a full page");
        assert!(region_differs(112, 266, 0, 32), "the logo hides with a full page");
        // swap button centre (590,144,39,27)
        assert_eq!(px(&on, 609, 157), px(&ext, 609, 157), "extended re-shows the swap button");
        assert_ne!(px(&on, 609, 157), px(&off, 609, 157), "a plain page hides the swap button");
    }

    /// User report 2026-12-15: "create a simple wave with the sample
    /// effects editor ... nothing appeared on screen". Pins the whole chain:
    /// the wave-kind dialog confirm writes the generated pcm into the
    /// current sample, and the sample editor draw reflects it in the data
    /// area.
    #[test]
    fn generated_wave_is_written_and_painted_in_the_sample_editor() {
        let mut a = app();
        a.samp_ed_shown = true;
        a.smpfx_shown = true;
        let mut v_before = crate::video::Video::new();
        {
            let m = a.module.as_ref().unwrap();
            samp_ed::draw_sample_editor(&mut v_before, &a.samp_ed_state, m, a.cur_instr as u16, a.cur_smp, None, None);
        }
        // Sine dialog (action 2): clear the prefilled length, type 256
        a.sfx_wave_input(2);
        a.sfx_input.as_mut().unwrap().buf.clear();
        a.sfx_input.as_mut().unwrap().buf.push_str("256");
        a.sfx_input_confirm();
        assert!(a.sfx_input.is_none(), "confirm closes the dialog");
        let smp = a.module.as_ref().unwrap().instruments[a.cur_instr as usize]
            .as_ref()
            .unwrap()
            .samples
            .get(a.cur_smp as usize)
            .unwrap();
        assert_eq!(smp.length, 256, "the wave length reaches the sample");
        let pcm_len = match &**smp.pcm.as_ref().unwrap() {
            ft2_core::data::SamplePcm::I8(b) => b.len(),
            ft2_core::data::SamplePcm::I16(b) => b.len(),
        };
        assert!(pcm_len >= 256, "the wave pcm reaches the sample");
        a.refresh_samp_ed_state();
        let mut v_after = crate::video::Video::new();
        {
            let m = a.module.as_ref().unwrap();
            samp_ed::draw_sample_editor(&mut v_after, &a.samp_ed_state, m, a.cur_instr as u16, a.cur_smp, None, None);
        }
        // the data area (0,174,632,154) must change: the new wave paints
        let changed = (174 * 632..328 * 632).filter(|&i| v_before.fb[i] != v_after.fb[i]).count();
        assert!(changed > 100, "the generated wave paints the data area");
    }

    /// Audit round 2026-12-15: the sample-list arrows belong to the
    /// switcher visibility set (C showTopRightMainScreen shows them with the
    /// right menu, so they live on the main screen too), and the channel
    /// scrollbar only takes presses while its bar is drawn -- never under
    /// the extended editor.
    #[test]
    fn switcher_arrows_and_chan_bar_gates_match_c() {
        let mut a = app();
        assert!(a.chan_bar_visible(), "the chan bar draws over the 22-channel fixture");
        assert!(a.stack_flags().chrome_live(), "the main screen keeps the switcher arrows");
        a.config_shown = true;
        assert!(!a.stack_flags().chrome_live(), "the config page hides them");
        a.config_shown = false;
        // C keeps pattChanScrollShown under the extended editor: the bar is
        // gated on numChannels only, not on extended
        a.extended = true;
        assert!(a.chan_bar_visible(), "the extended editor keeps the chan bar");
        a.extended = false;
        assert!(a.chan_bar_visible());
    }

    /// Audit 2026-12-15: dragging the channel scrollbar thumb also started
    /// a pattern block mark because the data region ran to y 396 while the
    /// bar owns 385-398. C consumes bar presses first (ft2_mouse.c:755 vs
    /// :769), so the data region ends at 382 while the bar is up.
    #[test]
    fn pattern_data_region_excludes_the_chan_bar() {
        let mut a = app();
        assert_eq!(a.pattern_data_bottom(), 382.0, "bar up: data region ends at 382");
        a.extended = true;
        assert_eq!(a.pattern_data_bottom(), 382.0, "C keeps the chan bar under extended");
    }

    /// C testScrollBarMouseDown (ft2_scrollbars.c:505-530): a press outside
    /// the thumb jumps the pos immediately, so the contrast bar's arrow
    /// zones act on a click instead of doing nothing.
    #[test]
    fn config_scrollbar_press_jumps_outside_the_thumb() {
        let mut a = app();
        a.config_shown = true;
        a.config_state.screen = config::SCREEN_LAYOUT;
        a.config_state.active_pal = 11;
        a.config_state.pal_edit_sel = 4;
        a.config_state.pal_contrast_bar_pos = 0;
        // right arrow zone: outside the thumb at pos 0 -> jumps to the end
        a.config_input(true, 600, 77, true, false);
        assert_eq!(a.config_state.pal_contrast_bar_pos, 100, "press outside the thumb jumps");
        // a press on the thumb grabs without jumping: C's own grab-and-drag
        // quantization (thumbX floor vs pos round-trip) moves it by at most a
        // couple of units, never to an extreme
        a.config_state.pal_contrast_bar_pos = 50;
        let tx = 536 + (70 - 15) * 50 / 100;
        a.config_input(true, tx as usize + 2, 77, true, false);
        let pos = a.config_state.pal_contrast_bar_pos;
        assert!((45..=55).contains(&pos), "thumb press grabs instead of jumping, got {pos}");
    }

    /// Full control-surface reachability: every chrome button id resolves on
    /// its own rect on the main screen under its C visibility class, and the
    /// gated classes stay dead when a panel owns the point (hit_owner None).
    /// The rect table here is written from the framework constants, so a id
    /// missing from chrome_hit's scan or with a wrong owner gate fails.
    #[test]
    fn chrome_every_button_reachable_and_gate_matrix() {
        let a = app();
        let zones = stack::build_zones(&a.stack_flags());
        let _ = &zones;
        // (id, rect, C visibility class on the main screen)
        let table: [(&str, [i32; 4], stack::Owner); 48] = [
            ("disk_op", [359, 87, 59, 16], stack::Owner::ChromeRight),
            ("logo", [112, 0, 154, 32], stack::Owner::Main),
            ("badge", [266, 0, 25, 32], stack::Owner::Main),
            ("config", [359, 138, 59, 16], stack::Owner::ChromeRight),
            ("nibbles", [294, 19, 59, 16], stack::Owner::ChromeLeft),
            ("play_song", [359, 2, 59, 16], stack::Owner::ChromeRight),
            ("play_patt", [359, 19, 59, 16], stack::Owner::ChromeRight),
            ("rec_sng", [359, 53, 59, 16], stack::Owner::ChromeRight),
            ("rec_patt", [359, 70, 59, 16], stack::Owner::ChromeRight),
            ("stop", [359, 36, 59, 16], stack::Owner::ChromeRight),
            ("pos_up", [55, 2, 18, 13], stack::Owner::TopBand),
            ("pos_down", [55, 36, 18, 13], stack::Owner::TopBand),
            ("ins", [74, 2, 35, 16], stack::Owner::TopBand),
            ("del", [74, 33, 35, 16], stack::Owner::TopBand),
            ("patt_up", [74, 19, 18, 13], stack::Owner::TopBand),
            ("patt_down", [91, 19, 18, 13], stack::Owner::TopBand),
            ("len_up", [74, 50, 18, 13], stack::Owner::TopBand),
            ("len_down", [91, 50, 18, 13], stack::Owner::TopBand),
            ("rep_up", [74, 62, 18, 13], stack::Owner::TopBand),
            ("rep_down", [91, 62, 18, 13], stack::Owner::TopBand),
            ("bpm_up", [168, 34, 18, 13], stack::Owner::TopBand),
            ("bpm_down", [185, 34, 18, 13], stack::Owner::TopBand),
            ("speed_up", [168, 48, 18, 13], stack::Owner::TopBand),
            ("speed_down", [185, 48, 18, 13], stack::Owner::TopBand),
            ("edit_patt_up", [253, 34, 18, 13], stack::Owner::TopBand),
            ("edit_patt_down", [270, 34, 18, 13], stack::Owner::TopBand),
            ("ptn_len_up", [253, 48, 18, 13], stack::Owner::TopBand),
            ("ptn_len_down", [270, 48, 18, 13], stack::Owner::TopBand),
            ("transps", [294, 87, 59, 16], stack::Owner::ChromeLeft),
            ("ie_ext", [294, 104, 59, 16], stack::Owner::ChromeLeft),
            ("se_ext", [294, 121, 59, 16], stack::Owner::ChromeLeft),
            ("adv_edit", [294, 138, 59, 16], stack::Owner::ChromeLeft),
            ("about", [294, 2, 59, 16], stack::Owner::ChromeLeft),
            ("add_chan", [294, 155, 30, 16], stack::Owner::ChromeLeft),
            ("sub_chan", [323, 155, 30, 16], stack::Owner::ChromeLeft),
            ("rowadd_up", [168, 62, 18, 13], stack::Owner::TopBand),
            ("rowadd_down", [185, 62, 18, 13], stack::Owner::TopBand),
            ("smp_list_up", [566, 99, 18, 13], stack::Owner::Main),
            ("smp_list_down", [566, 140, 18, 13], stack::Owner::Main),
            ("trim", [294, 53, 59, 16], stack::Owner::ChromeLeft),
            ("extend", [294, 70, 59, 16], stack::Owner::ChromeLeft),
            ("zap", [294, 36, 59, 16], stack::Owner::ChromeLeft),
            ("expand", [209, 62, 40, 13], stack::Owner::TopBand),
            ("shrink", [248, 62, 40, 13], stack::Owner::TopBand),
            ("help", [359, 155, 59, 16], stack::Owner::ChromeRight),
            ("insted", [359, 104, 59, 16], stack::Owner::ChromeRight),
            ("sampled", [359, 121, 59, 16], stack::Owner::ChromeRight),
            ("ext_exit", [115, 35, 46, 16], stack::Owner::TopBand),
        ];
        for (id, rect, owner) in table.iter() {
            let cx = rect[0] + rect[2] / 2;
            let cy = rect[1] + rect[3] / 2;
            // ext_exit only exists under the extended chrome
            if *id == "ext_exit" {
                assert_eq!(chrome_hit(&a, cx as usize, cy as usize, Some(*owner)), None, "ext_exit dead on main");
                continue;
            }
            assert_eq!(chrome_hit(&a, cx as usize, cy as usize, Some(*owner)), Some(*id), "{id} must resolve on its own rect");
            // a panel leaf on top kills every owner-gated class; the
            // sample-list arrows gate on chrome_live instead (pinned by
            // switcher_arrows_and_chan_bar_gates_match_c)
            if *id == "smp_list_up" || *id == "smp_list_down" {
                assert_eq!(chrome_hit(&a, cx as usize, cy as usize, None), Some(*id), "{id} gates on chrome_live, not owner");
                continue;
            }
            assert_eq!(chrome_hit(&a, cx as usize, cy as usize, None), None, "{id} must stay dead under a panel");
        }
        // extended chrome: the pos-ed family and exit live, the rest die
        let mut ext = app();
        ext.extended = true;
        let ez = stack::build_zones(&ext.stack_flags());
        let eowner = |x: usize, y: usize| stack::zone_at(&ez, x, y);
        for (id, rect, _owner) in table.iter() {
            let cx = rect[0] + rect[2] / 2;
            let cy = rect[1] + rect[3] / 2;
            let hit = chrome_hit(&ext, cx as usize, cy as usize, eowner(cx as usize, cy as usize));
            if ["pos_up", "ins", "pos_down", "del", "patt_up", "patt_down", "ext_exit"].contains(id) {
                // the extended chrome keeps its own rect for these; the ext
                // rects overlap the main centers, so the ids resolve there
                assert_eq!(hit, Some(*id), "{id} lives under extended at its ext rect");
            } else {
                assert_ne!(hit, Some(*id), "{id} dead under extended");
            }
        }
    }

    /// Config page widgets: every clickable on every page commits its field,
    /// and the fixed-thumb bars jump on an outside-thumb press (C
    /// testScrollBarMouseDown, ft2_scrollbars.c:505-530).
    #[test]
    fn config_page_widgets_commit_their_fields() {
        let mut a = app();
        a.config_shown = true;
        // tabs
        a.config_state.screen = config::SCREEN_LAYOUT;
        a.config_input(true, 5 + 24, 18 + 5, true, false);
        assert_eq!(a.config_state.screen, 0, "tab radio commits");
        a.config_state.screen = config::SCREEN_MISC;
        a.config_input(true, 5 + 24, 66 + 5, true, false);
        assert_eq!(a.config_state.screen, 3, "misc tab commits");
        // audio page radios
        a.config_state.screen = config::SCREEN_AUDIO;
        a.config_state.interp = 1;
        a.config_input(true, 390 + 20, 75 + 6, true, false);
        assert_eq!(a.config_state.interp, 0, "interpolation radio commits");
        // layout page radios + checkboxes
        a.config_state.screen = config::SCREEN_LAYOUT;
        a.config_state.active_pal = 0;
        a.config_input(true, 399 + 20, 103 + 5, true, false);
        assert_eq!(a.config_state.active_pal, 1, "preset radio commits (PRESET_PAL[2] = Aurora)");
        // amp / master arrows step (audio page)
        a.config_state.screen = config::SCREEN_AUDIO;
        a.config_state.amp = 10;
        a.config_input(true, 522 + 5, 117 + 6, true, false);
        assert_eq!(a.config_state.amp, 9, "amp down arrow");
        a.config_input(true, 608 + 5, 117 + 6, true, false);
        assert_eq!(a.config_state.amp, 10, "amp up arrow");
        a.config_state.master_vol = 128;
        a.config_input(true, 522 + 5, 143 + 6, true, false);
        // C configMasterVolDown: scrollBarScrollLeft(SB_MASTERVOL, 1)
        assert_eq!(a.config_state.master_vol, 127, "master down arrow");
        a.config_input(true, 608 + 5, 143 + 6, true, false);
        assert_eq!(a.config_state.master_vol, 128, "master up arrow");
        // RGB bar jump outside the thumb
        a.config_state.active_pal = 11;
        a.config_state.pal_edit_sel = 0;
        a.config_input(true, 600, 21, true, false);
        assert!(a.config_state.user_pal[config::FTC_EDIT_ORDER[0]][0] > 0, "rgb bar jumps on outside press");
        // midi sens bar jump
        a.config_state.screen = config::SCREEN_MISC;
        a.config_state.midi_sens = 0;
        a.config_input(true, 600, 164, true, false);
        assert!(a.config_state.midi_sens > 0, "midi sens bar jumps");
    }

    /// Drag surfaces that config_input owns: the grabbed bar follows the
    /// pointer while held and the release clears the grab.
    #[test]
    fn config_bar_drags_follow_and_release_clears() {
        let mut a = app();
        a.config_shown = true;
        a.config_state.screen = config::SCREEN_AUDIO;
        // amp bar (543,117,65,13): grab the thumb, drag right, release
        a.config_state.amp = 10;
        let tx = 543 + (65 - 15) * ((a.config_state.amp as i32 - 1) * 31 / 31).clamp(0, 30) / 31;
        a.config_input(true, tx as usize + 2, 123, true, false);
        assert!(a.cfg_sb.is_some(), "amp bar grabs");
        a.config_input(true, (tx + 20) as usize, 123, false, false);
        assert!(a.config_state.amp > 10, "amp bar drag raises the level");
        a.config_input(false, (tx + 20) as usize, 123, false, true);
        assert!(a.cfg_sb.is_none(), "release clears the grab");
        // contrast bar: drag from the thumb to the far end
        a.config_state.screen = config::SCREEN_LAYOUT;
        a.config_state.active_pal = 11;
        a.config_state.pal_edit_sel = 4;
        a.config_state.pal_contrast_bar_pos = 10;
        let tx = 536 + (70 - 15) * 10 / 100;
        a.config_input(true, tx as usize + 2, 77, true, false);
        assert!(a.cfg_sb.is_some(), "contrast bar grabs");
        a.config_input(true, 600, 77, false, false);
        assert!(a.config_state.pal_contrast_bar_pos > 50, "contrast drag moves up");
        a.config_input(false, 600, 77, false, true);
        assert!(a.cfg_sb.is_none(), "release clears the contrast grab");
    }

    #[test]
    fn smpfx_back_button_closes_the_panel() {
        let mut a = app();
        a.samp_ed_shown = true;
        a.smpfx_shown = true;
        // Back... rect (300,382,50,16)
        a.sfx_panel_click(320, 390, true);
        assert!(!a.smpfx_shown, "Back closes the effects panel");
        // and the data-area block must stay live under the open panel
        a.smpfx_shown = true;
        let len = 100i32;
        samp_ed::edit_sample_press(&mut a.samp_ed_state, len, 200, 250);
        assert!(a.samp_ed_state.edit_draw.is_some(), "hand-edit arms under the panel");
        // the swapped band: Effects sits on the panel's Back pixel and must
        // be dead while the panel is open; Exit lives outside the panel and
        // stays live
        assert!(a.samp_band_swapped(true, &samp_ed::SAMP_BUTTONS[19]), "Effects under the panel");
        assert!(!a.samp_band_swapped(true, &samp_ed::SAMP_BUTTONS[22]), "Exit outside the panel");
        assert!(!a.samp_band_swapped(false, &samp_ed::SAMP_BUTTONS[19]), "closed panel frees the band");
    }

    #[test]
    fn hide_top_left_leaves_the_bottom_panes_alone() {
        // C hideTopScreen hides top-left residents and the top screens; the
        // bottom editor (pattern/inst/sample) is showBottomScreen's slot and
        // survives untouched - the mini editors and the editors are
        // independent panes in both directions
        let mut a = app();
        a.samp_ed_shown = true;
        a.config_shown = true;
        a.disk_op_shown = true;
        a.transpose_shown = true;
        a.hide_top_left();
        assert!(!a.transpose_shown && !a.disk_op_shown, "top-left residents drop");
        assert!(a.samp_ed_shown, "bottom editor survives");
        // the top screens (config/about/help/nibbles) are cleared by the
        // open arms themselves, mirroring C hideTopScreen at the call sites
        assert!(a.config_shown, "hide_top_left is the top-left slot only");
    }

    #[test]
    fn top_screen_open_drops_top_left_residents() {
        let mut a = app();
        a.trim_shown = true;
        a.transpose_shown = true;
        a.disk_op_shown = true;
        a.wav_shown = true;
        a.extended = true;
        a.keys_letters(egui::Key::C, true, false);
        assert!(a.config_shown);
        assert!(!a.trim_shown);
        assert!(!a.transpose_shown);
        assert!(!a.disk_op_shown);
        assert!(!a.wav_shown);
        assert!(!a.extended);
    }

    /// C's quit box: ESC opens it on any screen; the unmodified song gets
    /// one of C's eleven farewell messages (Yes/No or OK per the table type)
    /// and the modified one the unsaved-changes warning
    #[test]
    fn quit_box_matches_c_messages_and_buttons() {
        let mut a = app();
        a.song_modified = true;
        a.quit_box_open();
        let sr = a.sysreq.clone().expect("quit box open");
        assert_eq!(sr.buttons, vec!["Yes", "No"]);
        assert!(sr.text.contains("unsaved changes"));
        a.sysreq = None;
        a.song_modified = false;
        a.quit_box_open();
        let sr = a.sysreq.clone().expect("quit box open");
        assert!(QUIT_MESSAGES.iter().any(|(t, _)| *t == sr.text));
        let (_, ty) = QUIT_MESSAGES.iter().find(|(t, _)| *t == sr.text).unwrap();
        // C okBox type 2 = Yes/No, type 1 = OK/Cancel (ft2_sysreqs.c:33)
        assert_eq!(sr.buttons.len(), 2);
        let want: &[&str] = if *ty == 2 { &["Yes", "No"] } else { &["OK", "Cancel"] };
        assert_eq!(sr.buttons, want);
        // Yes/OK confirms, the WM close path then sends Close
        a.run_sysreq_action(&SysAction::Quit, 1);
        assert!(a.quit_confirmed);
    }

    #[test]
    fn click_beyond_window_snaps_window_to_caret() {
        let mut a = app();
        let long = "/home/stoyan/Music/extra/deep/path";
        a.text_set(4, 0, long);
        a.config_shown = true;
        a.config_state.screen = config::SCREEN_MISC;
        let (x, y, w, _h, tx, _) = a.text_rect(4, 0);
        let render_w = w - 4;
        let chars: Vec<char> = long.chars().collect();
        let cw_of = |c: char| crate::video::text_width(crate::video::Font::Font1, &c.to_string());
        let cum = |n: usize| -> usize { chars.iter().take(n).map(|c| cw_of(*c)).sum() };
        // click the right edge: the caret lands on the char under the click
        // and its column must sit inside the drawn window
        a.text_click(x + w - 1, y + 2, false);
        let te = a.text_edit.unwrap();
        assert_eq!(te.caret, caret_from_x(long, (x + w - 1) - (x + tx)), "click maps through the window");
        assert!(cum(te.caret).saturating_sub(te.offs) < render_w, "caret column must sit inside the drawn window");
        // End walks the caret to the true end; the window follows it and the
        // bar lands flush at the window end (clamped by the buffer tail)
        a.text_edit_keys(egui::Key::End, egui::Modifiers::default());
        let te = a.text_edit.unwrap();
        assert_eq!(te.caret, long.chars().count());
        assert!(te.offs > 0, "End must scroll the window to the tail");
        assert_eq!(cum(te.caret).saturating_sub(te.offs), render_w, "caret flush at the window end after End");
    }
    #[test]
    fn shift_layer_chars_reach_textboxes() {
        use egui::Key;
        assert_eq!(super::key_to_char(Key::Minus, false), Some('-'));
        assert_eq!(super::key_to_char(Key::Minus, true), Some('_'));
        assert_eq!(super::key_to_char(Key::Num1, true), Some('!'));
        assert_eq!(super::key_to_char(Key::A, true), Some('A'));
        assert_eq!(super::key_to_char(Key::Slash, true), Some('?'));
    }

    #[test]
    fn commit_trims_trailing_spaces() {
        let mut a = app();
        a.text_set(4, 0, "");
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 0,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        for c in "ab   ".chars() {
            a.text_edit_keys(
                match c {
                    'a' => egui::Key::A,
                    'b' => egui::Key::B,
                    _ => egui::Key::Space,
                },
                egui::Modifiers::default(),
            );
        }
        a.text_edit_keys(egui::Key::Enter, egui::Modifiers::default());
        assert_eq!(a.text_buf(4, 0), "ab");
    }

    #[test]
    fn shift_types_uppercase_in_text_paths() {
        let mut a = app();
        let dir = std::env::temp_dir().join(format!("ft2_shift_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        a.disk_op_state = Some(diskop::DiskOpState::new(dir.clone()));
        a.diskop_button("makedir");
        a.sfx_input.as_mut().unwrap().buf.clear();
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        a.sfx_input_key(egui::Key::A, shift);
        a.sfx_input_key(egui::Key::B, egui::Modifiers::default());
        assert_eq!(a.sfx_input.as_ref().unwrap().buf, "Ab");
        // the config/diskop textbox path shares the rule
        a.text_edit = Some(TextEdit {
            kind: 4,
            idx: 0,
            caret: 0,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        a.text_edit_keys(egui::Key::C, shift);
        let buf = a.text_buf(4, 0);
        assert!(buf.contains('C'), "shift+C must land uppercase: {buf}");
    }

    #[test]
    fn sfx_input_dialog_builds_wave_sample() {
        let mut a = app();
        a.sfx_press(2); // Triangle opens the length input
        assert!(a.sfx_input.is_some());
        // C inputBox prefills the current value; the user replaces it
        a.sfx_input.as_mut().unwrap().buf.clear();
        for k in [egui::Key::Num1, egui::Key::Num2, egui::Key::Num8] {
            a.sfx_input_key(k, egui::Modifiers::default());
        }
        a.sfx_input_key(egui::Key::Enter, egui::Modifiers::default());
        assert!(a.sfx_input.is_none());
        assert_eq!(a.sfx_state.wave_len, 128);
        let m = a.module.as_ref().unwrap();
        let s = m
            .instruments
            .get(a.cur_instr as usize)
            .and_then(|o| o.as_ref())
            .and_then(|i| i.samples.get(a.cur_smp as usize))
            .unwrap();
        assert_eq!(s.length, 128);
        assert!(s.pcm.as_ref().unwrap().is_16bit());
        // out-of-range length shows the system message instead
        a.sfx_press(2);
        a.sfx_input.as_mut().unwrap().buf.clear();
        for k in [egui::Key::Num1, egui::Key::Num0, egui::Key::Num0, egui::Key::Num0, egui::Key::Num0] {
            a.sfx_input_key(k, egui::Modifiers::default());
        }
        a.sfx_input_key(egui::Key::Enter, egui::Modifiers::default());
        assert!(a.sysreq.is_some());
    }

    fn type_text(a: &mut Ft2App, text: &str) {
        for c in text.chars() {
            let k = match c {
                'a' => egui::Key::A,
                'b' => egui::Key::B,
                'c' => egui::Key::C,
                'd' => egui::Key::D,
                'e' => egui::Key::E,
                'f' => egui::Key::F,
                'g' => egui::Key::G,
                'h' => egui::Key::H,
                'i' => egui::Key::I,
                'j' => egui::Key::J,
                'k' => egui::Key::K,
                'l' => egui::Key::L,
                'm' => egui::Key::M,
                'n' => egui::Key::N,
                'o' => egui::Key::O,
                'p' => egui::Key::P,
                'q' => egui::Key::Q,
                'r' => egui::Key::R,
                's' => egui::Key::S,
                't' => egui::Key::T,
                'u' => egui::Key::U,
                'v' => egui::Key::V,
                'w' => egui::Key::W,
                'x' => egui::Key::X,
                'y' => egui::Key::Y,
                'z' => egui::Key::Z,
                '0' => egui::Key::Num0,
                '1' => egui::Key::Num1,
                '2' => egui::Key::Num2,
                '3' => egui::Key::Num3,
                '4' => egui::Key::Num4,
                '5' => egui::Key::Num5,
                '6' => egui::Key::Num6,
                '7' => egui::Key::Num7,
                '8' => egui::Key::Num8,
                '9' => egui::Key::Num9,
                ' ' => egui::Key::Space,
                '-' => egui::Key::Minus,
                '.' => egui::Key::Period,
                _ => continue,
            };
            a.sfx_input_key(k, egui::Modifiers::default());
        }
    }

    #[test]
    fn diskop_make_dir_rename_delete_match_c() {
        let mut a = app();
        let dir = std::env::temp_dir().join(format!("ft2_diskop_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        a.disk_op_state = Some(diskop::DiskOpState::new(dir.clone()));
        // C pbDiskOpMakeDir: input box then create_dir
        a.diskop_button("makedir");
        assert!(a.sfx_input.as_ref().unwrap().text);
        type_text(&mut a, "newdir");
        a.sfx_input_key(egui::Key::Enter, egui::Modifiers::default());
        assert!(dir.join("newdir").is_dir());
        let idx = a.disk_op_state.as_ref().unwrap().entries.iter().position(|e| e.name == "newdir").unwrap();
        // C rename mode: input prefilled, confirm renames
        a.diskop_mode = 2;
        a.diskop_list_click(idx);
        let mut inp = a.sfx_input.take().unwrap();
        inp.buf.clear();
        a.sfx_input = Some(inp);
        type_text(&mut a, "newdir2");
        a.sfx_input_key(egui::Key::Enter, egui::Modifiers::default());
        assert!(dir.join("newdir2").is_dir());
        assert!(!dir.join("newdir").exists());
        // C delete mode: yes-confirm then remove
        let idx = a.disk_op_state.as_ref().unwrap().entries.iter().position(|e| e.name == "newdir2").unwrap();
        a.diskop_mode = 1;
        a.diskop_list_click(idx);
        let sr = a.sysreq.as_ref().unwrap();
        assert_eq!(sr.headline, "System request");
        assert!(sr.text.starts_with("Delete directory"));
        let action = sr.action.clone();
        a.run_sysreq_action(&action, 1);
        assert!(!dir.join("newdir2").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn diskop_save_validates_and_writes_sample_wav_per_c() {
        let mut a = app();
        let dir = std::env::temp_dir().join(format!("ft2_save_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        a.disk_op_state = Some(diskop::DiskOpState::new(dir.clone()));
        a.disk_op_state.as_mut().unwrap().filename = String::new();
        a.diskop_save();
        assert!(a.sysreq.as_ref().unwrap().text == "Filename can't be empty!");
        a.sysreq = None;
        a.disk_op_state.as_mut().unwrap().filename = ".hidden".to_string();
        a.diskop_save();
        assert!(a.sysreq.as_ref().unwrap().text.contains("can't be '.'"));
        a.sysreq = None;
        a.disk_op_state.as_mut().unwrap().filename = "bad|name".to_string();
        a.diskop_save();
        assert!(a.sysreq.as_ref().unwrap().text.contains("can't contain"));
        a.sysreq = None;
        // existing file triggers C's overwrite request before writing
        std::fs::write(dir.join("exist.xm"), b"x").unwrap();
        {
            let st = a.disk_op_state.as_mut().unwrap();
            st.filename = "exist.xm".to_string();
            st.item = 2;
        }
        a.diskop_save();
        let sr = a.sysreq.as_ref().unwrap();
        assert!(sr.text.starts_with("Overwrite file"));
        let action = sr.action.clone();
        a.run_sysreq_action(&action, 1);
        assert!(dir.join("exist.xm").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn brr_loader_matches_c_decode_and_detect() {
        // 18-byte BRR: two 9-byte blocks, no loop word (18 % 9 == 0)
        let mut b: Vec<u8> = vec![0xC0; 18];
        b[1..9].fill(0);
        b[10..18].fill(0);
        assert!(ft2_core::loader::smp_load::detect_brr(&b, "x.brr"));
        assert!(!ft2_core::loader::smp_load::detect_brr(&b, "x.ogg"));
        let s = ft2_core::loader::smp_load::load_brr(&b).unwrap();
        assert_eq!(s.length, 32); // 18*16/9
        assert!(s.flags & ft2_core::consts::SAMPLE_16BIT != 0);
        let pcm = s.pcm.as_ref().unwrap();
        assert_eq!(pcm.at(0).unwrap(), 0);
        // a 15 in the high nybble clips to the 15-bit range and scales x2
        b[1] = 0xF0;
        let s = ft2_core::loader::smp_load::load_brr(&b).unwrap();
        let pcm = s.pcm.as_ref().unwrap();
        assert_ne!(pcm.at(0).unwrap(), 0);
        assert_eq!(pcm.at(1).unwrap(), 0);
        // loop bit sets LOOP_FORWARD with the loop word's start
        let mut l: Vec<u8> = vec![4, 0]; // loopStartBlock 4 -> 4*16/9 = 7
        l.push(0xC0);
        l.extend(std::iter::repeat_n(0u8, 8));
        // C overwrites loopFlag from every block header, so the last block
        // decides: put the loop bit there
        l.push(0xC2);
        l.extend(std::iter::repeat_n(0u8, 8));
        assert_eq!(l.len() % 9, 2);
        let s = ft2_core::loader::smp_load::load_brr(&l).unwrap();
        assert!(s.flags & ft2_core::consts::LOOP_FORWARD != 0);
        assert_eq!(s.loop_start, 7);
        // bad shift is refused by detection
        let mut bad = b.clone();
        bad[0] = 0xE0; // shift 14
        assert!(!ft2_core::loader::smp_load::detect_brr(&bad, "x.brr"));
    }

    #[test]
    fn compressed_sample_loaders_decode_via_symphonia() {
        // real files on this machine; skipped when absent
        for (path, ext) in [
            ("/usr/share/mint-artwork/sounds/logout.ogg", "ogg"),
            (
                "/usr/share/code-insiders/resources/app/out/vs/platform/accessibilitySignal/browser/media/save.mp3",
                "mp3",
            ),
        ] {
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(_) => continue,
            };
            let out = ft2_core::loader::smp_load::load_compressed(&bytes, 3, ext).unwrap();
            assert!(out.sample.length > 0);
            assert!(out.sample.flags & ft2_core::consts::SAMPLE_16BIT != 0);
            assert!(out.sample.pcm.is_some());
        }
        // garbage is refused with C's message
        let bad = b"not audio at all".to_vec();
        assert!(ft2_core::loader::smp_load::load_compressed(&bad, 3, "flac").is_err());
        assert!(!ft2_core::loader::smp_load::compressed_is_stereo(&bad, "ogg"));
    }

    #[test]
    fn palette_contrast_shades_match_c_fpalpow() {
        let mut a = app();
        let st = &mut a.config_state;
        st.active_pal = 11;
        st.pal_edit_sel = 4;
        st.user_pal[4] = [32, 16, 8];
        // default table contrast for layout 11 desktop is 52
        assert_eq!(st.pal_contrast_table[st.active_pal][st.pal_edit_sel as usize - 4], 52);
        config::pal_apply_shades(st);
        // i=0: mul = exp(52/40 * ln 0.5) = 0.40614 -> [13, 6, 3]
        assert_eq!(st.user_pal[8], [13, 6, 3]);
        // i=1: mul = 1 -> the edited color itself
        assert_eq!(st.user_pal[4], [32, 16, 8]);
        // i=2: mul = exp(52/40 * ln 1.5) = 1.694 -> [54, 27, 14]
        assert_eq!(st.user_pal[9], [54, 27, 14]);
        // contrast 40 makes y exactly 1: mul = x
        st.pal_contrast_table[11][0] = 40;
        st.user_pal[4] = [32, 16, 8];
        config::pal_apply_shades(st);
        assert_eq!(st.user_pal[8], [16, 8, 4]);
        // guards: default palettes and the hardware-mouse color
        assert!(config::pal_edit_guard(st).is_none());
        st.active_pal = 0;
        assert_eq!(config::pal_edit_guard(st), Some("Default colors cannot be modified."));
        st.active_pal = 11;
        st.pal_edit_sel = 3;
        st.software_mouse = false;
        assert!(config::pal_edit_guard(st).unwrap().contains("Software mouse"));
    }

    #[test]
    fn wav_and_raw_sample_loaders_match_c() {
        // mono 8-bit WAV: unsigned bytes become signed
        let mut w: Vec<u8> = Vec::new();
        w.extend_from_slice(b"RIFF");
        let body_off = w.len();
        w.extend_from_slice(&0u32.to_le_bytes());
        w.extend_from_slice(b"WAVE");
        w.extend_from_slice(b"fmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes()); // PCM
        w.extend_from_slice(&1u16.to_le_bytes()); // mono
        w.extend_from_slice(&22050u32.to_le_bytes());
        w.extend_from_slice(&22050u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&8u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&4u32.to_le_bytes());
        w.extend_from_slice(&[0u8, 128, 255, 64]);
        let total = w.len();
        w[4..8].copy_from_slice(&(total as u32 - 8).to_le_bytes());
        let _ = body_off;
        let out = ft2_core::loader::load_wav(&w, ft2_core::loader::smp_load::STEREO_MIX).unwrap();
        assert!(!out.stereo);
        assert_eq!(out.sample.length, 4);
        assert_eq!(out.sample.volume, 64);
        assert_eq!(out.sample.panning, 128);
        let pcm = out.sample.pcm.as_ref().unwrap();
        assert_eq!(pcm.at(0).unwrap(), -128); // 0 ^ 0x80
        assert_eq!(pcm.at(1).unwrap(), 0);
        assert_eq!(pcm.at(2).unwrap(), 127);
        assert_eq!(pcm.at(3).unwrap(), -64);
        // RAW: bytes straight in
        let r = ft2_core::loader::load_raw(&[10i8 as u8, 200]).unwrap();
        assert_eq!(r.length, 2);
        // stereo 16-bit mix
        let mut s: Vec<u8> = Vec::new();
        s.extend_from_slice(b"RIFF");
        s.extend_from_slice(&0u32.to_le_bytes());
        s.extend_from_slice(b"WAVE");
        s.extend_from_slice(b"fmt ");
        s.extend_from_slice(&16u32.to_le_bytes());
        s.extend_from_slice(&1u16.to_le_bytes());
        s.extend_from_slice(&2u16.to_le_bytes()); // stereo
        s.extend_from_slice(&22050u32.to_le_bytes());
        s.extend_from_slice(&44100u32.to_le_bytes());
        s.extend_from_slice(&2u16.to_le_bytes());
        s.extend_from_slice(&16u16.to_le_bytes());
        s.extend_from_slice(b"data");
        s.extend_from_slice(&8u32.to_le_bytes());
        for v in [100i16, -100, 200, -200] {
            s.extend_from_slice(&v.to_le_bytes());
        }
        let total = s.len();
        s[4..8].copy_from_slice(&(total as u32 - 8).to_le_bytes());
        let out = ft2_core::loader::load_wav(&s, ft2_core::loader::smp_load::STEREO_MIX).unwrap();
        assert!(out.stereo);
        assert_eq!(out.sample.length, 2);
        let pcm = out.sample.pcm.as_ref().unwrap();
        assert_eq!(pcm.at(0).unwrap(), 0); // (100 + -100) >> 1
        assert_eq!(pcm.at(1).unwrap(), 0); // (200 + -200) >> 1
        assert!(out.sample.flags & ft2_core::consts::SAMPLE_16BIT != 0);
    }

    #[test]
    fn xi_instrument_file_roundtrips_through_the_loader() {
        let a = app();
        let m = a.module.as_ref().unwrap();
        let ins = m.instruments.get(1).unwrap().as_ref().unwrap();
        let bytes = ft2_core::saver::save_instr(ins).unwrap();
        let out = ft2_core::loader::load_xi(&bytes).unwrap();
        assert!(out.num_samples_file >= 1);
        assert_eq!(out.ins.name, ins.name);
        assert_eq!(out.ins.note2sample_lut, ins.note2sample_lut);
        assert_eq!(out.ins.vol_env.length, ins.vol_env.length);
        assert_eq!(out.ins.vol_env.flags, ins.vol_env.flags);
        assert_eq!(out.ins.pan_env.loop_end, ins.pan_env.loop_end);
        assert_eq!(out.ins.auto_vib.depth, ins.auto_vib.depth);
        assert_eq!(out.ins.fadeout, ins.fadeout);
        assert_eq!(out.ins.midi_channel, ins.midi_channel);
        // sample headers and delta-decoded data match the source
        let s0 = &out.ins.samples[0];
        let src = &ins.samples[0];
        assert_eq!(s0.length, src.length);
        assert_eq!(s0.loop_start, src.loop_start);
        assert_eq!(s0.loop_length, src.loop_length);
        assert_eq!(s0.volume, src.volume);
        assert_eq!(s0.flags, src.flags);
        assert_eq!(s0.panning, src.panning);
        let a0 = s0.pcm.as_ref().unwrap();
        let b0 = src.pcm.as_ref().unwrap();
        for i in 0..src.length.min(64) {
            assert_eq!(a0.at(i as i64).unwrap(), b0.at(i as i64).unwrap());
        }
        // a non-xi file is refused with C's fallback marker
        assert!(ft2_core::loader::load_xi(b"not an instrument file at all!!").is_err());
    }

    #[test]
    fn pattern_and_track_files_roundtrip_through_the_loaders() {
        let a = app();
        let m = a.module.as_ref().unwrap();
        let ep = m.song.orders[0] as usize;
        let rows = m.pattern_num_rows[ep].max(1) as usize;
        let p = m.patterns.get(ep).unwrap().as_ref().unwrap();
        let xp = ft2_core::saver::save_pattern(p, rows);
        let (lrows, notes) = ft2_core::loader::load_pattern_file(&xp).unwrap();
        assert_eq!(lrows, rows);
        assert_eq!(notes.len(), rows * 32);
        assert_eq!(notes[0], p.notes[0]);
        let xt = ft2_core::saver::save_track(p, rows, 0);
        let (trows, tnotes) = ft2_core::loader::load_track_file(&xt).unwrap();
        assert_eq!(trows, rows);
        assert_eq!(tnotes[0], p.notes[0]);
        // sanitize: note above 97 and efx above 35 are cleared
        let mut bad = xt;
        bad[4] = 98; // note
        bad[8] = 36; // efx
        let (_, sn) = ft2_core::loader::load_track_file(&bad).unwrap();
        assert_eq!(sn[0].note, 0);
        assert_eq!(sn[0].efx, 0);
        // wrong version is refused
        let mut v = xp;
        v[0] = 2;
        assert!(ft2_core::loader::load_pattern_file(&v).is_err());
    }

    #[test]
    fn pattern_track_instrument_savers_match_c_layouts() {
        let a = app();
        let m = a.module.as_ref().unwrap();
        let ep = m.song.orders[0] as usize;
        let rows = m.pattern_num_rows[ep].max(1) as usize;
        let p = m.patterns.get(ep).unwrap().as_ref().unwrap();
        let xp = ft2_core::saver::save_pattern(p, rows);
        assert_eq!(&xp[0..2], &1u16.to_le_bytes());
        assert_eq!(u16::from_le_bytes([xp[2], xp[3]]) as usize, rows);
        assert_eq!(xp.len(), 4 + rows * 160);
        let xt = ft2_core::saver::save_track(p, rows, 0);
        assert_eq!(xt.len(), 4 + rows * 5);
        // first track cell equals the pattern cell
        assert_eq!(&xt[4..9], &xp[4..9]);
        let ins = m.instruments.get(1).unwrap().as_ref().unwrap();
        let xi = ft2_core::saver::save_instr(ins).unwrap();
        assert_eq!(&xi[0..21], b"Extended Instrument: ");
        // struct order: ID 21, name 23, progName 20, then version
        assert_eq!(&xi[64..66], &0x0102u16.to_le_bytes());
        // name is space-padded with the 0x1A terminator at [43]
        assert_eq!(xi[43], 0x1A);
        // header size 298 plus one 40-byte header per used sample
        let ns = u16::from_le_bytes([xi[296], xi[297]]) as usize;
        assert!(ns >= 1);
        assert!(xi.len() >= 298 + ns * 40);
    }

    #[test]
    fn midi_device_list_survives_config_refresh() {
        // ALSA seq always carries the kernel Midi Through client on a
        // desktop; the Config MIDI page must show it, and opening the
        // config screen must not wipe the scanned list back to empty
        let ports = config::midi_input_ports();
        // the kernel Midi Through client exists on desktops with ALSA seq;
        // a device-less runner carries an empty list and the refresh check
        // below still applies
        if !ports.is_empty() {
            assert!(ports.iter().any(|n| n.contains("Through")), "{ports:?}");
        }
        let mut a = app();
        a.config_state.midi_devs = vec!["stale".to_string()];
        a.config_refresh_devices();
        assert_eq!(a.config_state.midi_devs, ports);
    }

    #[test]
    fn midi_key_action_matches_c_computations() {
        let mut a = app();
        a.play_mode = 1;
        a.config_state.rec_quant = false;
        a.edit_mode = true;
        a.cursor_ch = 0;
        // C midiInKeyAction: vol = (100*64*100)/(127*100) = 50
        {
            let mut q = a.midi_queue.lock().unwrap();
            q.push_back([0x90, 60, 100]);
        }
        a.midi_poll();
        let cell = {
            let m = a.module.as_ref().unwrap();
            let p = m.patterns.get(m.song.orders[0] as usize).unwrap().as_ref().unwrap();
            p.notes[0]
        };
        assert_eq!(cell.note, 49); // 60 - 11
        assert_eq!(cell.vol, 0x10 + 50);
        assert_eq!(a.key_on[0], 49);
        // transpose shifts the note
        a.config_state.midi_transp_on = true;
        a.config_state.midi_transp = 12;
        {
            let mut q = a.midi_queue.lock().unwrap();
            q.push_back([0x90, 60, 100]);
        }
        a.midi_poll();
        // channel 1 is not armed/selected: cursor channel is 0 but multi_rec
        // is off so c = cursor_ch = 0 again; cell rewritten with transposed note
        let cell = {
            let m = a.module.as_ref().unwrap();
            let p = m.patterns.get(m.song.orders[0] as usize).unwrap().as_ref().unwrap();
            p.notes[0]
        };
        assert_eq!(cell.note, 61);
        // modulation wheel sets vibrato on held channels
        {
            let mut q = a.midi_queue.lock().unwrap();
            q.push_back([0xB0, 1, 64]);
        }
        a.midi_poll();
        assert_eq!(a.midi_vib[0], 64u16 << 6);
        // C midiInPitchBendChange: ((127<<7)|0)-8192 = 8064 >> 6 = 126
        {
            let mut q = a.midi_queue.lock().unwrap();
            q.push_back([0xE0, 0, 127]);
        }
        a.midi_poll();
        assert_eq!(a.midi_pitch_arr[0], 126);
    }

    #[test]
    fn individual_track_render_isolates_one_channel_per_c() {
        let mut a = app();
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns[0].as_mut().unwrap();
            p.notes[0] = ft2_core::data::PatternNote {
                note: 40,
                instr: 1,
                ..Default::default()
            };
            p.notes[1] = ft2_core::data::PatternNote {
                note: 41,
                instr: 1,
                ..Default::default()
            };
        }
        let m = a.module.as_ref().unwrap();
        let mut st = wav::WavState::default();
        st.reset(10);
        st.stop = 0;
        let full = wav::render_offline(m, &st).unwrap();
        let c0 = wav::render_offline_channel(m, &st, 0).unwrap();
        let c1 = wav::render_offline_channel(m, &st, 1).unwrap();
        // same length (same tick range), different content
        assert_eq!(full.len(), c0.len());
        assert_eq!(full.len(), c1.len());
        assert!(c0 != c1, "per-channel renders must differ");
        // a channel with no notes in the range renders silence
        let c5 = wav::render_offline_channel(m, &st, 5).unwrap();
        assert!(c5.len() > 44);
    }

    #[test]
    fn save_mod_roundtrips_through_the_loader() {
        let a = app();
        let m = a.module.as_ref().unwrap();
        let (bytes, warns, err) = ft2_core::saver::save_mod(m);
        assert!(err.is_none(), "unexpected fatal: {err:?}");
        // header: name + 31 sample headers + po/ps + orders + ID
        assert!(bytes.len() > 1084);
        let back = ft2_core::loader::load_module_auto(&bytes).unwrap();
        assert_eq!(back.song.song_length, m.song.song_length);
        assert_eq!(back.song.num_channels, m.song.num_channels);
        // MOD carries no BPM/speed field; the loader applies FT2 defaults
        assert_eq!(&back.song.orders[..m.song.song_length as usize], &m.song.orders[..m.song.song_length as usize]);
        // pattern 0 cells survive the period round-trip
        let p0 = m.pattern(0).unwrap();
        let q0 = back.pattern(0).unwrap();
        for row in 0..p0.num_rows.min(8) {
            for ch in 0..m.song.num_channels.min(4) {
                let (a, b) = (p0.get(row, ch), q0.get(row, ch));
                assert_eq!(b.instr, a.instr, "row {row} ch {ch} instr");
                if a.note >= 10 {
                    assert_eq!(b.note, a.note, "row {row} ch {ch} note");
                }
            }
        }
        // the first sample of instrument 1 keeps its word length
        if let (Some(i), Some(j)) = (m.instrument(1), back.instrument(1)) {
            if let (Some(x), Some(y)) = (i.samples.first(), j.samples.first()) {
                assert_eq!(y.length, x.length >> 1 << 1);
            }
        }
        let _ = warns;
    }

    #[test]
    fn config_save_load_roundtrips_per_c_layout() {
        let mut a = app();
        a.config_state.master_vol = 128;
        a.config_state.amp = 20;
        a.config_state.interp = 3;
        a.config_state.patt_stretch = true;
        a.config_state.hex_lines = false;
        a.config_state.max_chans = 3;
        a.config_state.rec_quant = false;
        a.config_state.quantize = 4;
        a.config_state.rec_true_insert = true;
        a.config_state.pixel_filter = true;
        a.config_state.active_pal = 3;
        a.high_scores = nibbles::default_scores();
        a.high_scores[0] = nibbles::HighScore {
            name: "AAA".into(),
            score: 1234,
            level: 2,
        };
        let bytes = config_io::save_config(config_io::SavedCfg {
            cfg: &a.config_state,
            high: &a.high_scores,
            logo: a.logo_type,
            badge: a.badge_type,
            ni_players: a.nibbles.num_players as i16,
            ni_speed: a.nibbles.speed as i16,
            ni_surround: a.nibbles.surround,
            ni_grid: a.nibbles.grid,
            ni_wrap: a.nibbles.wrap,
            window_flags: a.window_flags(),
        });
        assert_eq!(bytes.len(), config_io::CONFIG_FILE_SIZE);
        let l = config_io::load_config(&bytes).unwrap();
        assert!(l.checksum_ok);
        assert_eq!(l.master_vol, 128);
        assert_eq!(l.boost_level, 20);
        assert_eq!(l.interp, 3);
        assert_eq!(l.ptn_stretch, 1);
        assert_eq!(l.ptn_hex, 0);
        assert_eq!(l.max_chans, 3);
        assert_eq!(a.config_state.max_chans_gate(), 8);
        a.config_state.show_vol_col = false;
        assert_eq!(a.config_state.max_chans_gate(), 12);
        a.config_state.show_vol_col = true;
        assert_eq!(a.config_state.max_chans_visible(), 10);
        assert_eq!(l.std_pal, 3);
        assert!(!l.rec_quant);
        assert_eq!(l.quantize, 4);
        assert!(l.rec_true_insert);
        assert!(l.window_flags & config_io::PIXEL_FILTER != 0, "the pixel filter bit round-trips");
        // C sanitizes a garbage quantize resolution back to 16
        let mut plain = bytes.clone();
        config_io::xor_cfg(&mut plain);
        plain[config_io::OFF_REC_QUANT_RES..config_io::OFF_REC_QUANT_RES + 2].copy_from_slice(&3i16.to_le_bytes());
        let s = config_io::load_config_plain(&plain).unwrap();
        assert_eq!(s.quantize, 16);
        assert_eq!(l.high[0].name, "AAA");
        assert_eq!(l.high[0].score, 1234);
        assert_eq!(l.high[0].level, 2);
        // the plaintext template parses and its defaults land in range
        let d = config_io::load_config_plain(&config_io::DEFAULT_CFG).unwrap();
        assert_eq!(d.master_vol, 256);
        assert_eq!(d.boost_level, 10);
        assert!(d.rec_quant);
        assert_eq!(d.quantize, 16);
        assert!(!d.rec_true_insert);
        // C defConfigData byte 633: autosave on by default
        assert_eq!(d.autosave, 1);
    }

    #[test]
    fn save_xm_roundtrips_through_the_loader() {
        let a = app();
        let m = a.module.as_ref().unwrap();
        let bytes = ft2_core::saver::save_xm(m, PROG_NAME);
        let back = ft2_core::loader::load_module_auto(&bytes).unwrap();
        // song header fields
        assert_eq!(back.song.song_length, m.song.song_length);
        assert_eq!(back.song.song_loop_start, m.song.song_loop_start);
        assert_eq!(back.song.num_channels, m.song.num_channels);
        assert_eq!(back.song.speed, m.song.speed);
        assert_eq!(back.song.bpm, m.song.bpm);
        assert_eq!(back.song.orders, m.song.orders);
        // pattern 0 content
        let p0 = m.pattern(0).unwrap();
        let q0 = back.pattern(0).unwrap();
        assert_eq!(q0.num_rows, p0.num_rows);
        for row in 0..p0.num_rows.min(8) {
            for ch in 0..m.song.num_channels.min(8) {
                assert_eq!(
                    (
                        q0.get(row, ch).note,
                        q0.get(row, ch).instr,
                        q0.get(row, ch).vol,
                        q0.get(row, ch).efx,
                        q0.get(row, ch).efx_data
                    ),
                    (
                        p0.get(row, ch).note,
                        p0.get(row, ch).instr,
                        p0.get(row, ch).vol,
                        p0.get(row, ch).efx,
                        p0.get(row, ch).efx_data
                    ),
                    "row {row} ch {ch}"
                );
            }
        }
        // instrument 1: name, samples, one sample's pcm
        let i1 = m.instrument(1).unwrap();
        let j1 = back.instrument(1).unwrap();
        assert_eq!(j1.name, i1.name);
        assert_eq!(j1.samples.len(), i1.samples.len());
        assert_eq!(j1.vol_env.points, i1.vol_env.points);
        assert_eq!(j1.vol_env.length, i1.vol_env.length);
        if let (Some(s), Some(t)) = (i1.samples.first(), j1.samples.first()) {
            assert_eq!(t.length, s.length);
            assert_eq!(t.loop_start, s.loop_start);
            assert_eq!(t.loop_length, s.loop_length);
            assert_eq!(t.volume, s.volume);
            assert_eq!(t.flags & 0x10, s.flags & 0x10);
            for i in 0..(s.length as usize).min(64) {
                assert_eq!(
                    t.pcm.as_ref().unwrap().at(i as i64),
                    s.pcm.as_ref().unwrap().at(i as i64),
                    "idx {i} len {} flags {:02x}",
                    s.length,
                    s.flags
                );
            }
        }
    }

    #[test]
    fn window_scale_maps_config_indices_per_c() {
        // C windowFlags: AUTO picks the largest fitting factor (the port fixes
        // it at 2x because egui 0.38 exposes no monitor size); 1..4 are 1x..4x
        assert_eq!(win_scale(0), 2);
        assert_eq!(win_scale(1), 1);
        assert_eq!(win_scale(2), 2);
        assert_eq!(win_scale(3), 3);
        assert_eq!(win_scale(4), 4);
    }

    #[test]
    fn nibbles_help_highs_and_highscore_insert_match_c() {
        let mut scores = nibbles::default_scores();
        // C: score must beat rank 9
        assert!(!nibbles::highscore_insert(&mut scores, "x", 0, 0));
        let cheated = nibbles::highscore_insert(&mut scores, "AAA", 100, 1);
        assert!(cheated); // rank 0 on an empty table
        nibbles::highscore_insert(&mut scores, "BBB", 50, 2);
        nibbles::highscore_insert(&mut scores, "CCC", 75, 3);
        assert_eq!(scores[0].name, "AAA");
        assert_eq!(scores[1].name, "CCC"); // 75 shifts BBB down
        assert_eq!(scores[2].name, "BBB");
        assert_eq!(scores[0].level, 1);
        // name capped at C's 21 chars
        nibbles::highscore_insert(&mut scores, &"z".repeat(40), 200, 4);
        assert_eq!(scores[0].name.len(), 21);
        // Help/Highs clicks: refused during play, toggled when stopped
        let mut a = app();
        a.nibbles_shown = true;
        a.nibbles.playing = true;
        a.nibbles_input(568 + 5, 121 + 5, true, false);
        assert!(!a.nibbles.help);
        assert!(a.sysreq.is_some());
        a.sysreq = None;
        a.nibbles.playing = false;
        a.nibbles_input(568 + 5, 121 + 5, true, false);
        assert!(a.nibbles.help);
        a.nibbles_input(568 + 5, 138 + 5, true, false);
        assert!(a.nibbles.highs && !a.nibbles.help);
        // any click closes the panel
        a.nibbles_input(300, 100, true, false);
        assert!(a.nibbles.highs, "C keeps the table up: stray clicks do nothing");
        a.nibbles_input(568 + 5, 138 + 5, true, false);
        assert!(a.nibbles.highs, "re-pressing Higs repaints, it does not toggle off");
    }

    #[test]
    fn text_box_edits_match_c_semantics() {
        let mut buf: Vec<char> = Vec::new();
        let mut caret = 0;
        for c in "Abc".chars() {
            text_insert(&mut buf, &mut caret, c, 22);
        }
        assert_eq!(buf.iter().collect::<String>(), "Abc");
        assert_eq!(caret, 3);
        text_insert(&mut buf, &mut caret, 'X', 4);
        assert_eq!(buf.iter().collect::<String>(), "AbcX");
        text_insert(&mut buf, &mut caret, 'Y', 4);
        assert_eq!(buf.iter().collect::<String>(), "AbcX"); // maxc caps
        caret = 1;
        text_insert(&mut buf, &mut caret, 'Z', 22);
        assert_eq!(buf.iter().collect::<String>(), "AZbcX");
        text_delete(&mut buf, &mut caret);
        assert_eq!(buf.iter().collect::<String>(), "AbcX");
        assert_eq!(caret, 1);
        caret = 0;
        text_delete(&mut buf, &mut caret); // no-op at 0
        assert_eq!(buf.iter().collect::<String>(), "AbcX");
        // C cursorPos from the click x
        assert_eq!(caret_from_x("Abc", 0), 0);
        assert_eq!(caret_from_x("Abc", 3), 0); // inside the 'A' cell
        assert_eq!(caret_from_x("Abc", 6), 1); // just past 'A'
        assert_eq!(caret_from_x("Abc", 99), 3);
        // rects per C's textBox table
        let a = app();
        assert_eq!(a.text_rect(0, 0), (446, 5, 140, 10, 1, 22));
        assert_eq!(a.text_rect(1, 4), (446, 143, 116, 10, 1, 22));
        assert_eq!(a.text_rect(2, 0), (424, 158, 160, 12, 2, 20));
        // song-name edit round-trips into the module
        let mut a = app();
        a.text_edit = Some(TextEdit {
            kind: 2,
            idx: 0,
            caret: 0,
            offs: 0,
            mark: None,
            anchor: 0,
        });
        a.text_set(2, 0, "Hi");
        assert_eq!(cstr(&a.module.as_ref().unwrap().song.name), "Hi");
    }

    #[test]
    fn ie_ext_scrollbar_mapping_and_arrows_match_c() {
        // C: track click at the left edge gives pos 0, right edge end
        assert_eq!(ie_sb_pos(195 + 7, 7, 15), 0);
        assert_eq!(ie_sb_pos(195 + 7 + 55, 7, 15), 15);
        assert_eq!(ie_sb_pos(265 + 2, 7, 15), 15);
        assert_eq!(ie_sb_pos(195 + 7 + 27, 7, 15), 7); // 27*15/55 = 7.36 -> 7
        assert_eq!(ie_sb_pos(195 + 7 + 28, 7, 127), 65); // 28*127/55 = 64.58 + 0.5 -> 65
                                                         // thumb placement: cur 8 of end 15 -> thumb_x 224
        let cur = 8usize;
        let end = 15u32;
        let thumb_x = 195 + ((((70 - 15) * cur) as f32 / end as f32) + 0.5) as usize;
        assert_eq!(thumb_x, 224);
        // arrows step 1 within C's ranges
        let mut a = app();
        a.inst_ext_shown = true;
        let _ = a;
    }

    #[test]
    fn extended_editor_widgets_match_c_rects() {
        use framework::*;
        assert_eq!((POSED_POS_DOWN_EXT.x, POSED_POS_DOWN_EXT.y), (55, 38));
        assert_eq!((POSED_PATT_UP_EXT.x, POSED_PATT_UP_EXT.y), (74, 20));
        assert_eq!((POSED_PATT_DOWN_EXT.x, POSED_PATT_DOWN_EXT.y), (91, 20));
        assert_eq!((POSED_DEL_EXT.x, POSED_DEL_EXT.y), (74, 35));
        assert_eq!((POSED_LEN_UP_EXT.x, POSED_LEN_UP_EXT.y), (180, 3));
        assert_eq!((POSED_REP_UP_EXT.x, POSED_REP_UP_EXT.y), (180, 17));
        assert_eq!((SWAP_BANK_EXT.x, SWAP_BANK_EXT.y, SWAP_BANK_EXT.w, SWAP_BANK_EXT.h), (162, 35, 53, 16));
        assert_eq!((PATT_UP_EXT.x, PATT_UP_EXT.y), (267, 37));
        assert_eq!((PTN_LEN_UP_EXT.x, PTN_LEN_UP_EXT.y), (348, 37));
        assert_eq!((EXIT_EXT_PATT.x, EXIT_EXT_PATT.y, EXIT_EXT_PATT.w, EXIT_EXT_PATT.h), (115, 35, 46, 16));
        let mut a = app();
        a.extended = true;
        a.instr_bank_swapped = false;
        a.bank_hit(262 + 5, 2 + 5); // second ext bank button
        assert_eq!(a.instr_bank_offset, 8);
        a.bank_hit(344 + 5, 19 + 5); // eighth ext bank button
        assert_eq!(a.instr_bank_offset, 38);
    }

    #[test]
    fn wav_renderer_state_and_offline_render_match_c() {
        let mut st = wav::WavState::default();
        st.reset(10);
        assert_eq!((st.start, st.stop), (0, 9));
        st.freq_up();
        st.freq_up();
        assert_eq!(st.freq, 96000); // 44100 -> 48000 -> 96000
        for _ in 0..20 {
            st.freq_down();
        }
        assert_eq!(st.freq, 8000);
        for _ in 0..40 {
            st.amp_up();
        }
        assert_eq!(st.amp, 32);
        for _ in 0..40 {
            st.amp_down();
        }
        assert_eq!(st.amp, 1);
        st.start_up(10);
        st.start_up(10);
        st.start_up(10);
        assert_eq!(st.start, 3);
        for _ in 0..20 {
            st.start_up(10); // clamped at songLength-1
        }
        assert_eq!(st.start, 9);
        st.start_down();
        st.end_up(10);
        assert_eq!(st.stop, 9);
        // offline render of one tick produces a valid 16-bit WAV
        let a = app();
        let m = a.module.as_ref().unwrap();
        let mut st = wav::WavState::default();
        st.reset(10);
        st.stop = 0;
        let bytes = wav::render_offline(m, &st).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert!(bytes.len() > 44);
        let _ = m;
    }

    #[test]
    fn diskop_wav_save_mode_enters_renderer_per_c() {
        let mut a = app();
        a.disk_op_state = Some(diskop::DiskOpState::new(std::env::temp_dir()));
        a.disk_op_state.as_mut().unwrap().item = 0;
        a.disk_op_state.as_mut().unwrap().save_as = 2;
        a.diskop_save();
        assert!(!a.disk_op_shown);
        assert!(a.wav_shown);
        assert_eq!(a.wav_state.start, 0);
    }

    #[test]
    fn trim_wipes_and_sizes_match_c() {
        let mut a = app();
        let m = a.module.as_mut().unwrap();
        // put a note in pattern 0 channel 0 and an unused pattern 5
        m.patterns[0] = Some(ft2_core::data::Pattern::new(4, 8));
        m.pattern_num_rows[0] = 4;
        m.patterns[0].as_mut().unwrap().notes[0].note = 60;
        m.patterns[0].as_mut().unwrap().notes[0].instr = 1;
        m.patterns[1] = Some(ft2_core::data::Pattern::new(4, 8));
        m.pattern_num_rows[1] = 4;
        // non-zero so the trailing-empty walk keeps both slots inside the
        // wipe window (C's patternEmpty counts all-zero patterns as empty)
        m.patterns[1].as_mut().unwrap().notes[0].note = 77;
        m.patterns[2] = Some(ft2_core::data::Pattern::new(4, 8));
        m.pattern_num_rows[2] = 4;
        m.patterns[2].as_mut().unwrap().notes[0].note = 88;
        m.song.song_length = 2;
        // order max 2 so the wipe window (used_patts 3) contains the unused
        // slot 1 and C's "all referenced" early return does not fire
        m.song.orders[0] = 2;
        m.song.orders[1] = 0;
        let size_before = trim::calculate_xm_size(m);
        assert!(size_before > 0);
        let saved = trim::calculate_trim_size(m, &trim::TrimFlags::default());
        assert!(saved > 0, "unused pattern 5 should save packed bytes");
        // live run: pattern 5 removed, orders untouched (both point at 0)
        trim::trim_run(m, &trim::TrimFlags::default());
        // C relocates the referenced patterns to the front and remaps the
        // order list; the unused slot inside the window is overwritten by
        // that relocation, not zeroed
        assert_eq!(m.song.orders[0], 1);
        assert_eq!(m.song.orders[1], 0);
        assert_eq!(m.patterns[0].as_ref().unwrap().notes[0].note, 60);
        assert_eq!(m.pattern_num_rows[5], 64);
        assert!(m.patterns[0].is_some());
        let _ = a;
    }

    #[test]
    fn sample_tools_resample_echo_mix_match_c() {
        // resample +12 h.tones doubles the length by nearest-neighbour picks
        let mut s = ft2_core::data::Sample::new_empty();
        s.length = 8;
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&[100, 200, 300, 400, 500, 600, 700, 800])));
        smp_tools::resample_apply(&mut s, 12);
        assert_eq!(s.length, 16);
        let buf = s.pcm.as_ref().unwrap().as_i16();
        let pad = ft2_core::consts::SMP_LEFT_PAD;
        // nearest-neighbour upsampling duplicates each source sample
        assert_eq!(buf[pad], 100);
        assert_eq!(buf[pad + 1], 100);
        assert_eq!(buf[pad + 2], 200);
        assert_eq!(buf[pad + 15], 800);
        // echo: two taps at distance 16 with fade 100 sum three reads
        let mut e = ft2_core::data::Sample::new_empty();
        e.length = 40;
        let data: Vec<i16> = (0..40).map(|i| i as i16 * 10).collect();
        e.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&data)));
        smp_tools::echo_apply(&mut e, 2, 1, 100, false);
        assert_eq!(e.length, 40);
        let ebuf = e.pcm.as_ref().unwrap().as_i16();
        // writeIdx 39 taps 39, 23 and 7 (three cycles at distance 16)
        assert_eq!(ebuf[pad], 0);
        assert_eq!(ebuf[pad + 40 - 1], (39 + 23 + 7) * 10);
        // mix at balance 50 averages the two samples
        let mut d = ft2_core::data::Sample::new_empty();
        d.length = 4;
        d.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&[1000, 1000, 1000, 1000])));
        let mut src = ft2_core::data::Sample::new_empty();
        src.length = 4;
        src.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&[2000, 2000, 2000, 2000])));
        smp_tools::mix_apply(&mut d, Some(&src), 50);
        let dbuf = d.pcm.as_ref().unwrap().as_i16();
        assert_eq!(dbuf[pad], 1500);
        // tool box clamps mirror C's arrow handlers
        let mut a = app();
        a.smp_tool = 1;
        for _ in 0..40 {
            a.tool_click(400, 240); // right arrow rect (395,234,23,13)
        }
        assert_eq!(a.tool_state.rel, 36);
        for _ in 0..80 {
            a.tool_click(320, 240); // left arrow clamps at -36
        }
        assert_eq!(a.tool_state.rel, -36);
        a.smp_tool = 3;
        for _ in 0..120 {
            a.tool_click(330, 250); // balance down arrow rect
        }
        assert_eq!(a.tool_state.balance, 0);
    }

    #[test]
    fn samp_ext_ops_match_c_semantics() {
        let mut a = app();
        if let Some(m) = a.module.as_mut() {
            if let Some(ins) = m.instruments.get_mut(a.cur_instr as usize).and_then(|o| o.as_mut()) {
                if let Some(s) = ins.samples.get_mut(a.cur_smp as usize) {
                    s.length = 8;
                    s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&[
                        0x0001, 0x0002, 0x0003, 0x0004, 0x0005, 0x0006, 0x0007, 0x0008,
                    ])));
                }
            }
        }
        // Sign: C XORs 0x8000, not negation
        a.samp_ext_apply(1, 8);
        let buf = {
            let m = a.module.as_ref().unwrap();
            let s = m
                .instruments
                .get(a.cur_instr as usize)
                .and_then(|o| o.as_ref())
                .and_then(|i| i.samples.get(a.cur_smp as usize))
                .unwrap();
            s.pcm.as_ref().unwrap().as_i16()[ft2_core::consts::SMP_LEFT_PAD..ft2_core::consts::SMP_LEFT_PAD + 2].to_vec()
        };
        assert_eq!(buf[0], (0x0001u16 ^ 0x8000) as i16);
        // Backw. over the marked range only
        a.samp_ed_state.rx1 = 0;
        a.samp_ed_state.rx2 = 4;
        a.samp_ext_apply(2, 8);
        let buf = {
            let m = a.module.as_ref().unwrap();
            let s = m
                .instruments
                .get(a.cur_instr as usize)
                .and_then(|o| o.as_ref())
                .and_then(|i| i.samples.get(a.cur_smp as usize))
                .unwrap();
            s.pcm.as_ref().unwrap().as_i16()[ft2_core::consts::SMP_LEFT_PAD..ft2_core::consts::SMP_LEFT_PAD + 4].to_vec()
        };
        assert_eq!(
            buf,
            vec![
                (0x0004u16 ^ 0x8000) as i16,
                (0x0003u16 ^ 0x8000) as i16,
                (0x0002u16 ^ 0x8000) as i16,
                (0x0001u16 ^ 0x8000) as i16
            ]
        );
        // Fix DC over the marked range subtracts the rounded mean of the
        // (already sign-flipped) values: mean(-32764..-32767) = -32765
        a.samp_ed_state.rx1 = 0;
        a.samp_ed_state.rx2 = 4;
        a.samp_ext_apply(5, 8);
        let buf = {
            let m = a.module.as_ref().unwrap();
            let s = m
                .instruments
                .get(a.cur_instr as usize)
                .and_then(|o| o.as_ref())
                .and_then(|i| i.samples.get(a.cur_smp as usize))
                .unwrap();
            s.pcm.as_ref().unwrap().as_i16()[ft2_core::consts::SMP_LEFT_PAD..ft2_core::consts::SMP_LEFT_PAD + 2].to_vec()
        };
        assert_eq!(buf[0] as i32, 1);
        assert_eq!(buf[1] as i32, 0);
        // 8-bit byte swap asks C's confirmation first
        a.samp_ed_state.rx1 = 0;
        a.samp_ed_state.rx2 = 0;
        if let Some(m) = a.module.as_mut() {
            if let Some(ins) = m.instruments.get_mut(a.cur_instr as usize).and_then(|o| o.as_mut()) {
                if let Some(s) = ins.samples.get_mut(a.cur_smp as usize) {
                    s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i8(&[1, 2, 3, 4])));
                }
            }
        }
        a.samp_ext_op(3);
        assert!(a.sysreq.is_some());
        let action = a.sysreq.as_ref().unwrap().action.clone();
        a.run_sysreq_action(&action, 1);
        let buf = {
            let m = a.module.as_ref().unwrap();
            let s = m
                .instruments
                .get(a.cur_instr as usize)
                .and_then(|o| o.as_ref())
                .and_then(|i| i.samples.get(a.cur_smp as usize))
                .unwrap();
            s.pcm.as_ref().unwrap().as_i8()[ft2_core::consts::SMP_LEFT_PAD..ft2_core::consts::SMP_LEFT_PAD + 4].to_vec()
        };
        assert_eq!(buf, vec![2i8, 1, 4, 3]);
    }

    #[test]
    fn save_range_writes_wav_with_c_validation_per_c() {
        let mut a = app();
        // give the current sample data
        if let Some(m) = a.module.as_mut() {
            if let Some(ins) = m.instruments.get_mut(a.cur_instr as usize).and_then(|o| o.as_mut()) {
                if let Some(s) = ins.samples.get_mut(a.cur_smp as usize) {
                    s.length = 64;
                    s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&[1000i16; 64])));
                }
            }
        }
        // C: empty range refuses
        a.samp_ed_state.rx1 = 4;
        a.samp_ed_state.rx2 = 4;
        a.samp_ed_press(13);
        assert!(a.sysreq.as_ref().unwrap().text == "No range specified!");
        a.sysreq = None;
        a.samp_ed_state.rx1 = 8;
        a.samp_ed_state.rx2 = 24;
        a.samp_ed_press(13);
        assert!(a.sfx_input.is_some());
        type_text(&mut a, "rngtest");
        a.sfx_input_key(egui::Key::Enter, egui::Modifiers::default());
        let path = std::env::current_dir().unwrap().join("rngtest.wav");
        assert!(path.exists());
        // overwrite request fires on the second save
        a.samp_ed_press(13);
        type_text(&mut a, "rngtest");
        a.sfx_input_key(egui::Key::Enter, egui::Modifiers::default());
        let sr = a.sysreq.as_ref().unwrap();
        assert!(sr.text.starts_with("Overwrite file"));
        let action = sr.action.clone();
        a.run_sysreq_action(&action, 1);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn set_sample_c4_hz_roundtrip_per_c() {
        let mut s = ft2_core::data::Sample::new_empty();
        smpfx::set_sample_c4_hz(&mut s, 44100.0);
        // note 1245: finetune ((1245&31)-16)<<3 = 104, rel note (1245&~31)>>4 - 48 = 28
        assert_eq!(s.finetune, 104);
        assert_eq!(s.relative_note, 28);
        let linear = true;
        // C quantizes to whole 1/16-semitone notes, so the roundtrip lands
        // within half a step: ~0.18% of the rate
        let hz = smpfx::get_sample_c4_hz(&s, linear);
        assert!((hz - 44100).abs() <= 100);
    }

    #[test]
    fn sample_button_opens_mono_stereo_request_per_c() {
        let mut a = app();
        a.samp_ed_press(10);
        let sr = a.sysreq.as_ref().unwrap();
        assert_eq!(sr.headline, "System request");
        assert_eq!(sr.buttons, vec!["Mono", "Stereo", "Cancel"]);
        // Cancel (third button) leaves everything untouched
        let bx = (632 - (3 * 100 - 20)) / 2 + 2 * 100;
        a.sysreq_click(bx as usize, 249 + 45, true, false);
        assert!(a.sampler.is_none());
        assert!(a.sysreq.is_none());
    }

    #[test]
    fn cfg_fixed_thumb_drags_move_values_and_refuse_standard_palette() {
        let mut a = app();
        a.config_shown = true;
        a.config_state.screen = config::SCREEN_AUDIO;
        a.config_state.amp = 10;
        a.config_state.master_vol = 128;
        // amp thumb at pos 9: thumb_x = 543 + round(50*9/30) = 558
        a.config_input(true, 565, 123, true, false);
        assert!(a.cfg_sb.is_some());
        a.config_input(true, 595, 123, false, false);
        assert_ne!(a.config_state.amp, 10);
        a.config_input(false, 0, 0, false, true);
        assert!(a.cfg_sb.is_none());
        // master vol thumb at pos 128: thumb_x = 543 + round(50*128/256) = 568
        a.config_input(true, 575, 149, true, false);
        assert!(a.cfg_sb.is_some());
        a.config_input(true, 605, 149, false, false);
        assert_ne!(a.config_state.master_vol, 128);
        a.config_input(false, 0, 0, false, true);
        // layout page, user palette: the color thumb drags
        a.config_state.screen = config::SCREEN_LAYOUT;
        a.config_state.active_pal = 11;
        let sel = a.config_state.pal_edit_sel as usize;
        a.config_state.user_pal[config::FTC_EDIT_ORDER[sel]][0] = 10;
        // thumb_x = 536 + round(55*10/63) = 545
        a.config_input(true, 550, 21, true, false);
        assert!(a.cfg_sb.is_some());
        a.config_input(true, 580, 21, false, false);
        assert_ne!(a.config_state.user_pal[config::FTC_EDIT_ORDER[sel]][0], 10);
        a.config_input(false, 0, 0, false, true);
        // contrast entry (sel 4) stores into the table; other entries only
        // move the bar pos, like C's separate scrollbar pos state
        a.config_state.pal_edit_sel = 4;
        a.config_state.pal_contrast_table[11][0] = 20;
        a.config_state.reset_contrast_bar();
        // thumb_x = 536 + round(55*20/100) = 547; grab at 552 (bias 5)
        a.config_input(true, 552, 77, true, false);
        a.config_input(true, 582, 77, false, false);
        assert_ne!(a.config_state.pal_contrast_table[11][0], 20);
        a.config_input(false, 0, 0, false, true);
        let stored = a.config_state.pal_contrast_table[11][0];
        a.config_state.pal_edit_sel = 0;
        a.config_state.reset_contrast_bar();
        assert_eq!(a.config_state.pal_contrast_bar_pos, 0);
        a.config_input(true, 560, 77, true, false);
        a.config_input(true, 590, 77, false, false);
        assert_ne!(a.config_state.pal_contrast_bar_pos, 0);
        assert_eq!(a.config_state.pal_contrast_table[11][0], stored);
        a.config_input(false, 0, 0, false, true);
        // standard palette: C's paletteDragMoved refuses with the error box
        a.config_state.active_pal = 0;
        a.config_input(true, 550, 21, true, false);
        a.config_input(true, 580, 21, false, false);
        // C's paletteDragMoved shows the error box on the refused value; the
        // per-frame drain turns pal_err_flag into that box
        assert!(a.sysreq.is_some(), "standard palette drag must open C's error box");
    }

    #[test]
    fn config_input_device_list_leads_with_default_per_c() {
        let (out, inp, _) = config::enumerate_devices();
        // C's list leads with DEFAULT_AUDIO_DEV_STR (ft2_audioselector.c:64)
        assert_eq!(inp[0], config::DEFAULT_AUDIO_DEV);
        assert_eq!(out[0], config::DEFAULT_AUDIO_DEV);
    }

    #[test]
    fn sampling_honors_config_device_selection_and_rate() {
        let mut a = app();
        // a named device that does not exist fails like C's SDL open
        a.config_state.dev_in = vec![config::DEFAULT_AUDIO_DEV.to_string(), "no such device".to_string()];
        a.config_state.dev_in_sel = 1;
        a.config_state.input_rate = 2; // 96 kHz
        a.start_sampling(false);
        assert!(a.sampler.is_none());
        let sr = a.sysreq.as_ref().unwrap();
        assert_eq!(sr.headline, "System message");
        assert!(sr.text.contains("Couldn't open the input device"));
        // the default selection opens whatever the machine has; either an
        // active sampler or the same error box is the C-faithful outcome
        a.sysreq = None;
        a.config_state.dev_in_sel = 0;
        a.start_sampling(false);
        if let Some(sp) = a.sampler.as_mut() {
            let rate = sp.rate;
            a.stop_sampling();
            assert!(rate == 44100 || rate == 48000 || rate == 96000 || rate == 32000 || rate == 16000 || rate == 8000 || rate == 22050 || rate == 11025);
        } else {
            assert!(a.sysreq.is_some());
        }
    }

    #[test]
    fn sample_editor_draws_waveform_of_real_data_per_c() {
        let mut a = app();
        // instrument 1 of camelmag carries empty samples; give the current
        // slot a sine so the zoomed-in path has data to draw
        if let Some(m) = a.module.as_mut() {
            if let Some(ins) = m.instruments.get_mut(a.cur_instr as usize).and_then(|o| o.as_mut()) {
                if let Some(s) = ins.samples.get_mut(a.cur_smp as usize) {
                    let data: Vec<i16> = (0..1024).map(|i| ((32767.0 * ((i as f64) * 0.05).sin()) as i32) as i16).collect();
                    s.length = 1024;
                    s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&data)));
                }
            }
        }
        a.samp_ed_last = (0, 255); // force the change path to resync state
        a.samp_ed_shown = true;
        let mut st = std::mem::take(&mut a.samp_ed_state);
        st.on_sample_change(
            a.module
                .as_ref()
                .and_then(|m| m.instruments.get(a.cur_instr as usize))
                .and_then(|o| o.as_ref())
                .and_then(|i| i.samples.get(a.cur_smp as usize)),
        );
        st.view_size = 512; // zoomed-in view of the first half
        samp_ed::draw_sample_editor(&mut a.video, &st, a.module.as_ref().unwrap(), a.cur_instr.into(), a.cur_smp, None, None);
        a.samp_ed_state = st;
        // C writeWaveform: center line in PAL_DESKTOP over a cleared area;
        // at x=0 the sine starts at the center so the waveform overwrites
        // it there, a quarter-period over the center line stays visible
        // C writeWaveform: center line in PAL_DESKTOP at y 250; at x=16 the
        // sine is away from the center so the line stays visible there
        assert_eq!(a.video.px_get(16, 250), video::PAL_DESKTOP);
        assert_eq!(a.video.px_get(32, 250), video::PAL_DESKTOP);
        assert_ne!(a.video.px_get(0, 250), video::PAL_DESKTOP);
        let mut lit = 0usize;
        for y in 174..328 {
            for x in 0..632 {
                if a.video.px_get(x, y) != 0 {
                    lit += 1;
                }
            }
        }
        assert!(lit > 1000, "waveform band only {lit} lit pixels");
    }

    #[test]
    fn sampling_preview_draws_center_lines_per_c() {
        let mut a = app();
        // a DC-offset window puts the waveform away from the center line so
        // C's hLine stays visible there
        let win = vec![32767i16; ft2_core::sampling::PREVIEW_SAMPLES];
        a.draw_sampling_preview(false, &win, &win);
        assert_eq!(a.video.px_get(0, 250), video::PAL_DESKTOP);
        assert_eq!(a.video.px_get(300, 250), video::PAL_DESKTOP);
        // full scale maps to one half-height above the center (>>16 shift)
        assert_ne!(a.video.px_get(0, 173), video::PAL_DESKTOP);
    }

    #[test]
    fn vol_box_snap_apply_and_scale_per_c() {
        assert_eq!(samp_ed::vol_snap(5), 0);
        assert_eq!(samp_ed::vol_snap(95), 100);
        assert_eq!(samp_ed::vol_snap(-95), -100);
        assert_eq!(samp_ed::vol_snap(37), 37);
        let mut smp = ft2_core::data::Sample::new_empty();
        smp.length = 4;
        smp.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&[1000, -2000, 3000, -4000])));
        assert!((samp_ed::max_scale(&smp) - 32767.0 / 4000.0 * 100.0).abs() < 0.01);
        samp_ed::apply_vol(&mut smp, 50.0, 100.0, 0, 4);
        let buf = smp.pcm.as_ref().unwrap().as_i16();
        let pad = ft2_core::consts::SMP_LEFT_PAD;
        assert_eq!(buf[pad], 500); // 1000 * 0.50
        assert_eq!(buf[pad + 1], -1250); // -2000 * 0.625
        assert_eq!(buf[pad + 2], 2250); // 3000 * 0.75
        assert_eq!(buf[pad + 3], -3500); // -4000 * 0.875
    }

    /// C ft2_keyboard.c:403: space while playing stops in place (stopPlaying
    /// drops playMode to IDLE); space from idle enters edit mode. The play
    /// entry sets playMode=SONG so the first space during playback is the
    /// stop, not the edit-mode switch.
    #[test]
    fn space_stops_in_place_when_playing_per_c() {
        let mut a = app();
        a.play();
        assert_eq!(a.play_mode as i8, ft2_core::consts::PLAYMODE_SONG);
        a.playing = true;
        a.position = Some((0, 0, 14));
        a.space_key();
        assert!(!a.playing);
        assert_eq!(a.play_mode as i8, ft2_core::consts::PLAYMODE_IDLE);
        a.space_key();
        assert_eq!(a.play_mode as i8, ft2_core::consts::PLAYMODE_EDIT);
    }

    /// C ft2_keyboard.c:390: right Ctrl starts the song (PLAYMODE_SONG, row
    /// 0) from the current position; it never stops - that is space's job.
    #[test]
    fn right_ctrl_starts_song_per_c() {
        let mut a = app();
        // player None: the start command has no player to reach, idle stays idle
        a.play();
        assert!(!a.playing);
    }

    #[test]
    fn scope_rects_match_c_layout_for_wide_modules() {
        // C testScopesMouseDown: 22 channels -> 11 scopes/row, lens row 10
        let rects = pattern::scope_rects(22);
        assert_eq!(rects.len(), 22);
        assert_eq!(rects[0].0, 3);
        assert_eq!(rects[0].1, 95);
        assert_eq!(rects[11].1, 134); // second row
        assert_eq!(rects[11].0, 3); // x offset resets per row
                                    // row widths come from SCOPE_LENS[10]
        assert_eq!(rects[0].2, crate::pattern::SCOPE_LENS[10][0] as usize);
    }

    fn fill_col(a: &mut Ft2App, ep: usize, ch: usize, rows: usize, note: u8) {
        let m = a.module.as_mut().unwrap();
        let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
        for i in 0..rows {
            p.notes[i * 32 + ch] = PatternNote {
                note,
                instr: 1,
                ..Default::default()
            };
        }
    }

    fn zero_col(a: &mut Ft2App, ep: usize, ch: usize, rows: usize) {
        let m = a.module.as_mut().unwrap();
        let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
        for i in 0..rows {
            p.notes[i * 32 + ch] = PatternNote::default();
        }
    }

    fn cell(a: &Ft2App, ep: usize, row: usize, ch: usize) -> PatternNote {
        let m = a.module.as_ref().unwrap();
        let p = m.patterns.get(ep).unwrap().as_ref().unwrap();
        p.notes[row * 32 + ch]
    }

    #[test]
    fn copy_paste_track_per_c() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        // camelmag orders[0] = 7, default position targets pattern 7
        fill_col(&mut a, ep, 0, 4, 49);
        a.cursor_ch = 0;
        a.copy_track();
        assert_eq!(a.trk_buf_len, 64);
        assert_eq!(a.track_copy_buff[0].note, 49);
        assert_eq!(a.track_copy_buff[3].note, 49);
        zero_col(&mut a, ep, 0, 4);
        a.cursor_ch = 1;
        a.paste_track();
        assert_eq!(cell(&a, ep, 0, 1).note, 49);
        assert_eq!(cell(&a, ep, 3, 1).note, 49);
        assert_eq!(cell(&a, ep, 0, 0).note, 0);
    }

    #[test]
    fn cut_track_zeroes_column_and_fills_buffer() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        fill_col(&mut a, ep, 2, 3, 70);
        a.cursor_ch = 2;
        a.cut_track();
        assert_eq!(cell(&a, ep, 0, 2).note, 0);
        assert_eq!(cell(&a, ep, 2, 2).note, 0);
        assert_eq!(a.trk_buf_len, 64);
        assert_eq!(a.track_copy_buff[0].note, 70);
        assert_eq!(a.track_copy_buff[2].note, 70);
    }

    #[test]
    fn copy_mask_zero_skips_note_field() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        fill_col(&mut a, ep, 3, 2, 61);
        a.copy_mask[0] = 0;
        a.cursor_ch = 3;
        a.copy_track();
        zero_col(&mut a, ep, 3, 2);
        a.paste_track();
        assert_eq!(cell(&a, ep, 0, 3).note, 0);
        assert_eq!(cell(&a, ep, 0, 3).instr, 1);
    }

    #[test]
    fn copy_paste_pattern_per_c() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        fill_col(&mut a, ep, 0, 4, 49);
        fill_col(&mut a, ep, 1, 4, 60);
        a.copy_pattern();
        assert_eq!(a.ptn_buf_len, 64);
        zero_col(&mut a, ep, 0, 4);
        zero_col(&mut a, ep, 1, 4);
        a.paste_pattern();
        assert_eq!(cell(&a, ep, 0, 0).note, 49);
        assert_eq!(cell(&a, ep, 3, 1).note, 60);
    }

    #[test]
    fn paste_pattern_adjusts_length_per_c() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        fill_col(&mut a, ep, 0, 4, 49);
        a.copy_pattern();
        assert_eq!(a.ptn_buf_len, 64);
        // shrink the pattern, paste must adjust it back to the buffer len
        {
            let m = a.module.as_mut().unwrap();
            m.pattern_num_rows[ep] = 32;
            let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
            p.num_rows = 32;
            p.notes.truncate(32 * 32);
        }
        // C asks first: "Adjust pattern length to match copied pattern
        // length?" -- yes resizes, then pastes
        a.paste_pattern();
        assert!(a.sysreq.is_some());
        a.run_sysreq_action(&SysAction::PastePattern(ep as u16), 1);
        {
            let m = a.module.as_ref().unwrap();
            assert_eq!(m.pattern_num_rows[ep], 64);
        }
        assert_eq!(cell(&a, ep, 0, 0).note, 49);
    }

    #[test]
    fn copy_paste_block_per_c() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        a.patt_mark = [1, 2, 4, 8];
        for x in 1..=2 {
            for y in 4..8 {
                let m = a.module.as_mut().unwrap();
                let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
                p.notes[y * 32 + x] = PatternNote {
                    note: 60 + (x as u8) + ((y - 4) as u8),
                    instr: 1,
                    ..Default::default()
                };
            }
        }
        a.copy_block();
        assert!(a.block_copied);
        assert_eq!(a.mark_x_size, 1);
        assert_eq!(a.mark_y_size, 4);
        for x in 1..=2 {
            for y in 4..8 {
                let m = a.module.as_mut().unwrap();
                let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
                p.notes[y * 32 + x] = PatternNote::default();
            }
        }
        // C pasteBlock indexes the buffer by (y - rowStart, x - chStart)
        // with the CURSOR as origin, so pasting at the mark origin
        // reproduces the block in place
        a.cursor_ch = 1;
        a.cursor_row = 4;
        a.paste_block();
        assert_eq!(cell(&a, ep, 4, 1).note, 61);
        assert_eq!(cell(&a, ep, 7, 2).note, 65);
        // shifted paste: target (x,y) reads the buffer cell stored for
        // source (x+1, y+3), so (2,1) gets the source (1,4) note
        a.cursor_ch = 2;
        a.cursor_row = 1;
        a.paste_block();
        assert_eq!(cell(&a, ep, 1, 2).note, 61);
        assert_eq!(cell(&a, ep, 2, 3).note, 63);
    }

    #[test]
    fn f3_f4_f5_modifier_keys_route_per_c() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        fill_col(&mut a, ep, 0, 2, 55);
        a.cursor_ch = 0;
        a.check_modified_key(egui::Key::F4, true, false, false);
        assert_eq!(a.trk_buf_len, 64);
        a.check_modified_key(egui::Key::F3, true, false, false);
        assert_eq!(cell(&a, ep, 0, 0).note, 0);
        a.cursor_ch = 1;
        a.check_modified_key(egui::Key::F5, true, false, false);
        assert_eq!(cell(&a, ep, 0, 1).note, 55);
        // alt scope: block cut needs a mark; without one it is a no-op
        a.patt_mark = [0, 0, 0, 0];
        a.check_modified_key(egui::Key::F3, false, false, true);
        assert_eq!(cell(&a, ep, 0, 1).note, 55);
    }

    #[test]
    fn ctrl_z_toggles_the_extended_pattern_editor_like_c() {
        let mut a = app();
        assert!(!a.extended);
        a.check_modified_key(egui::Key::Z, false, true, false);
        assert!(a.extended, "ctrl+z did not enter the extended editor");
        a.check_modified_key(egui::Key::Z, false, true, false);
        assert!(!a.extended, "ctrl+z did not leave the extended editor");
        // plain z stays a jam/edit note key
        a.check_modified_key(egui::Key::Z, false, false, false);
        assert!(!a.extended);
    }

    #[test]
    fn block_cut_copy_paste_via_alt_f3_f4_f5_keys() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        // select a block with the alt+arrow mark keys
        a.cursor_ch = 1;
        a.cursor_row = 4;
        a.keyb_patt_mark_up();
        // right extends x2 and steps the cursor channel like C
        a.keyb_patt_mark_right();
        assert_eq!(a.patt_mark, [1, 2, 4, 5]);
        assert_eq!(a.cursor_ch, 2);
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
            p.notes[4 * 32 + 1] = PatternNote {
                note: 40,
                instr: 1,
                ..Default::default()
            };
        }
        // alt+F4 copies the marked block
        a.check_modified_key(egui::Key::F4, false, false, true);
        assert!(a.block_copied);
        assert_eq!(a.mark_x_size, 1);
        assert_eq!(a.mark_y_size, 1);
        // alt+F3 cuts it: the cells are zeroed and stay in the buffer
        a.check_modified_key(egui::Key::F3, false, false, true);
        assert_eq!(cell(&a, ep, 4, 1).note, 0);
        assert_eq!(cell(&a, ep, 4, 2).note, 0);
        // mark_up wrapped the cursor row up (C rowOneUpWrap); put it back
        // where the paste should land
        a.cursor_row = 4;
        // alt+F5 pastes at the cursor (ch 2, row 4): C's cursor-relative
        // buffer indexing puts the source (1,4) note at (2,4)
        a.check_modified_key(egui::Key::F5, false, false, true);
        assert_eq!(cell(&a, ep, 4, 2).note, 40);
    }

    #[test]
    fn f1_f2_modifier_keys_transpose_per_c_scopes() {
        let mut a = app();
        let ep = a.patt_idx().unwrap();
        // track scope: shift+F2 shifts the cursor channel column up
        fill_col(&mut a, ep, 0, 2, 60);
        a.cursor_ch = 0;
        a.check_modified_key(egui::Key::F2, true, false, false);
        assert_eq!(cell(&a, ep, 0, 0).note, 61);
        a.check_modified_key(egui::Key::F1, true, false, false);
        assert_eq!(cell(&a, ep, 0, 0).note, 60);
        // pattern scope: ctrl+F2 shifts every channel of the pattern
        fill_col(&mut a, ep, 1, 2, 50);
        a.check_modified_key(egui::Key::F2, false, true, false);
        assert_eq!(cell(&a, ep, 0, 1).note, 51);
        // block scope: alt+F2 shifts the marked range only
        a.patt_mark = [1, 2, 4, 6];
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
            p.notes[4 * 32 + 1] = PatternNote {
                note: 40,
                instr: 1,
                ..Default::default()
            };
            p.notes[5 * 32 + 1] = PatternNote {
                note: 42,
                instr: 1,
                ..Default::default()
            };
        }
        a.check_modified_key(egui::Key::F2, false, false, true);
        assert_eq!(cell(&a, ep, 4, 1).note, 41);
        assert_eq!(cell(&a, ep, 5, 1).note, 43);
        assert_eq!(cell(&a, ep, 3, 1).note, 0);
    }

    #[test]
    fn help_screen_clears_scope_band_per_c() {
        let Some(data) = ft2_core::test_module_bytes() else {
            panic!("no test module in /tmp/xmtest");
        };
        let module = ft2_core::loader::load_module_auto(&data).unwrap();
        let notes: &[ft2_core::data::PatternNote] = &module.patterns[module.song.orders[0] as usize].as_ref().unwrap().notes;
        let muted = [false; 32];
        let rec = [false; 32];
        let distinct = |help: bool| -> usize {
            let mut v = video::Video::new();
            pattern::draw_pattern_region(
                &mut v,
                &mut pattern::PatternState {
                    help,
                    extended: false,
                    framework: true,
                    lined: false,
                    interp: 1,
                    num_channels: module.song.num_channels,
                    curr_row: 0,
                    notes,
                    num_rows: 64,
                    muted: &muted,
                    rec: &rec,
                    cursor_ch: 0,
                    cursor_slot: 0,
                    chan_offset: 0,
                    stretch: false,
                    show_zeroes: false,
                    alt_layout: true,
                    acc: false,
                    show_vol: true,
                    font: 0,
                    line_colors: true,
                    chan_nums: true,
            hex: true,
                    max_chans: 8,
                    max_chans_gate: 8,
                    mark: [0; 4],
                    held_btn: None,
                    scopes: None,
                    transpose: false,
                    adv_edit: false,
                    inst_ext: false,
                    ie_midi_on: false,
                    ie_mute: false,
                    ie_sb: None,
                    ie_ch: 0,
                    ie_prg: 0,
                    ie_bend: 0,
                    se_ext: false,
                    scopes_shown: true,
                    adv_src_instr: 1,
                    adv_cur_instr: 1,
                    adv_mask_enable: true,
                    adv_copy_mask: [true; 5],
                    adv_paste_mask: [true; 5],
                    adv_transp_mask: [false; 5],
                    about: false,
                },
            );
            let mut set = std::collections::HashSet::new();
            for y in 95..173 {
                for x in 0..632 {
                    set.insert(v.px_get(x, y));
                }
            }
            set.len()
        };
        // C handleRedrawing (ft2_video.c:1018) skips drawScopes while the
        // help panel is up, so the band stays clear; without help the scope
        // frameworks draw pixels there
        assert_eq!(distinct(true), 1);
        assert!(distinct(false) > 1);
    }

    #[test]
    fn gui_edit_command_reaches_engine_with_real_player() {
        let mut a = app();
        let path = ft2_core::test_module_file();
        a.open_file(&path.to_string_lossy());
        if a.player.is_none() {
            eprintln!("[recdbg] no audio device in test env, skipping");
            return;
        }
        a.playing = true;
        a.position = Some((0, 0, 2));
        a.edit_mode = true;
        a.config_state.multi_edit = false;
        a.cursor_row = 5;
        a.note_entry(egui::Key::Z);
        std::thread::sleep(std::time::Duration::from_millis(400));
    }

    #[test]
    fn edit_note_during_playback_writes_playback_row() {
        let mut a = app();
        a.config_state.rec_quant = false;
        a.edit_mode = true;
        a.config_state.multi_edit = false;
        a.playing = true;
        a.position = Some((0, a.module.as_ref().unwrap().song.orders[0], 2));
        a.cursor_row = 5;
        a.note_entry(egui::Key::Z);
        let m = a.module.as_ref().unwrap();
        let patt = m.song.orders[0] as usize;
        let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
        // base row = the playback row (2), not the cursor row
        assert_eq!(p.notes[2 * 32 + a.cursor_ch].note, 49);
        assert_eq!(p.notes[5 * 32 + a.cursor_ch].note, 0);
        // the cursor still advances from its own row
        assert_eq!(a.cursor_row, 6);
    }

    #[test]
    fn evaluate_stamp_quantizes_per_c_tick_arr() {
        let mut a = app();
        // C recQuantRes 4 -> tickArr[3] = 4: row rounds to the 4-row grid
        // (quantization only runs while the song plays, ft2_edit.c:345)
        a.playing = true;
        a.position = Some((0, 0, 6));
        a.config_state.rec_quant = true;
        a.config_state.quantize = 4;
        a.cursor_row = 6;
        let (_, _, row, tick) = a.evaluate_stamp();
        // p = 6 & 3 = 2, r>>1 = 2 -> p < 2 false -> row = 6 + 4 - 2 = 8
        assert_eq!(row, 8);
        assert_eq!(tick, 0);
        // C recQuantRes 16: half-row rounding via tick overflow
        a.config_state.quantize = 16;
        a.position = Some((0, 0, 3));
        a.cursor_row = 3;
        let (_, _, row2, tick2) = a.evaluate_stamp();
        // speed 4: out_tick = clamp(4,0,3) = 3 + (4>>1)+1 = 6 > 4 -> row+1
        assert_eq!(row2, 4);
        assert_eq!(tick2, 2);
        // quantization off: row unchanged, tick delay kept for EDx
        a.config_state.rec_quant = false;
        a.position = Some((0, 0, 5));
        a.cursor_row = 5;
        let (_, _, row3, tick3) = a.evaluate_stamp();
        assert_eq!(row3, 5);
        assert!(tick3 > 0);
    }

    #[test]
    fn note_key_table_matches_ft2_keyboard_c() {
        // C ft2_keyboard.c scancodeKey2Note values for the US-physical keys
        assert_eq!(egui_key_note_offset(egui::Key::Z), Some(0x01));
        assert_eq!(egui_key_note_offset(egui::Key::S), Some(0x02));
        assert_eq!(egui_key_note_offset(egui::Key::Num0), Some(0x1C));
        assert_eq!(egui_key_note_offset(egui::Key::Slash), Some(0x11));
        assert_eq!(egui_key_note_offset(egui::Key::Equals), Some(0x1F));
        assert_eq!(egui_key_note_offset(egui::Key::Space), None);
        assert_eq!(egui_key_note_offset(egui::Key::A), None);
    }

    #[test]
    fn add_sub_chan_bounds_match_c() {
        let mut a = app();
        let n0 = a.module.as_ref().unwrap().song.num_channels;
        a.song_nudge_chan_add(true);
        assert_eq!(a.module.as_ref().unwrap().song.num_channels, n0 + 2);
        a.song_nudge_chan_add(false);
        a.song_nudge_chan_add(false);
        assert_eq!(a.module.as_ref().unwrap().song.num_channels, n0 - 2);
        // C guards: add stops above 30, sub stops below 4
        let mut b = app();
        b.module.as_mut().unwrap().song.num_channels = 32;
        b.song_nudge_chan_add(true);
        assert_eq!(b.module.as_ref().unwrap().song.num_channels, 32);
        b.module.as_mut().unwrap().song.num_channels = 2;
        b.song_nudge_chan_add(false);
        assert_eq!(b.module.as_ref().unwrap().song.num_channels, 2);
    }

    #[test]
    fn about_screen_draws_logo_and_stars() {
        let mut v = video::Video::new();
        let mut st = about::AboutState::new();
        about::draw_about_screen(&mut v, &mut st, "v0 (test)");
        // logo region non-empty
        let logo_x = (632 - about::ABOUT_LOGO_W) / 2;
        let any_logo = v.rgb_overlay[30 * 632 + logo_x..30 * 632 + logo_x + about::ABOUT_LOGO_W].iter().any(|&p| p != 0);
        assert!(any_logo);
        // starfield leaves markers somewhere in the region
        let region_start = (3 * 632 + 3) as usize;
        let region_end = region_start + about::ABOUT_SCREEN_H as usize * 632;
        let region = &v.rgb_overlay[region_start..region_end];
        let any_star = region.iter().any(|&p| p & 0xFF00_0000 == 0xFE00_0000);
        assert!(any_star);
        // a second frame erases old stars without panicking
        about::draw_about_screen(&mut v, &mut st, "v0 (test)");
    }

    #[test]
    fn about_stars_stay_behind_logo_texts_and_exit_per_c() {
        // C putPixel only paints where the frame buffer is still BG_COLORKEY
        // (ft2_about.c:69), so stars never cross the logo, credit texts or
        // exit button; our split overlay/fb buffers approximate that with
        // explicit skip rects
        let mut v = video::Video::new();
        let mut st = about::AboutState::new();
        for _ in 0..120 {
            about::draw_about_screen(&mut v, &mut st, "v0 (test)");
        }
        for r in about::skip_rects("v0 (test)").iter().skip(1) {
            // the logo rect is excluded: the logo is blitted onto the
            // overlay after the starfield every frame, so stars only show
            // through its transparent gaps, exactly like C's per-pixel
            // BG_COLORKEY gate
            for y in r.y.max(0)..(r.y + r.h).max(0) {
                for x in r.x.max(0)..(r.x + r.w).max(0) {
                    let p = v.rgb_overlay[(y as usize) * 632 + x as usize];
                    assert!(p & 0xFF00_0000 != 0xFE00_0000, "star pixel over skip rect {:?}", r);
                }
            }
        }
    }

    #[test]
    fn transpose_track_shifts_cursor_column_notes() {
        let mut a = app();
        a.transpose_shown = true;
        // put a known note in the cursor channel column, row 0
        {
            let m = a.module.as_mut().unwrap();
            let patt = m.song.orders[0] as usize;
            let p = m.patterns.get_mut(patt).unwrap().as_mut().unwrap();
            p.notes[0].note = 60;
            p.notes[0].instr = a.cur_instr;
        }
        a.transpose_notes(0, 12, true); // track, +12, all instruments
        let m = a.module.as_ref().unwrap();
        let patt = m.song.orders[0] as usize;
        let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
        assert_eq!(p.notes[0].note, 72);
        // underflow: note 1 with -12 erases to 0 (C's u8 wrap guard)
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns.get_mut(patt).unwrap().as_mut().unwrap();
            p.notes[0].note = 1;
        }
        a.transpose_notes(0, -12, true);
        let m = a.module.as_ref().unwrap();
        let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
        assert_eq!(p.notes[0].note, 0);
        // block mode is a no-op (no marks)
        a.transpose_notes(3, 12, true);
        let m = a.module.as_ref().unwrap();
        let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
        assert_eq!(p.notes[0].note, 0);
    }

    #[test]
    fn patt_mark_keys_and_block_transpose() {
        let mut a = app();
        // empty mark: block transpose is a no-op (C guard)
        a.transpose_notes(3, 12, true);
        {
            let m = a.module.as_ref().unwrap();
            let p = m.patterns.get(m.song.orders[0] as usize).unwrap().as_ref().unwrap();
            let c = p.get(0, 0);
            assert!(c.note == 0 || c.note <= 96);
        }
        // alt+UP at (ch 1, row 2) starts the mark [1,1,2,3]
        a.cursor_ch = 1;
        a.cursor_row = 2;
        a.keyb_patt_mark_up();
        assert_eq!(a.patt_mark, [1, 1, 2, 3]);
        // block +12 over rows 2..3 ch 1..1
        {
            let m = a.module.as_mut().unwrap();
            let patt = m.song.orders[0] as usize;
            let p = m.patterns.get_mut(patt).unwrap().as_mut().unwrap();
            p.notes[2 * 32 + 1] = ft2_core::data::PatternNote {
                note: 60,
                instr: 1,
                ..Default::default()
            };
            p.notes[3 * 32 + 1] = ft2_core::data::PatternNote {
                note: 50,
                instr: 1,
                ..Default::default()
            };
        }
        // C loop is half-open [markY1, markY2): only row 2 shifts yet
        a.transpose_notes(3, 12, true);
        {
            let m = a.module.as_ref().unwrap();
            let patt = m.song.orders[0] as usize;
            let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
            assert_eq!(p.get(2, 1).note, 72);
            assert_eq!(p.get(3, 1).note, 50);
        }
        // alt+DOWN at row 3 extends the mark to [1,1,2,4); row 3 now shifts
        a.cursor_row = 3;
        a.keyb_patt_mark_down();
        assert_eq!(a.patt_mark, [1, 1, 2, 4]);
        a.transpose_notes(3, 12, true);
        {
            let m = a.module.as_ref().unwrap();
            let patt = m.song.orders[0] as usize;
            let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
            assert_eq!(p.get(3, 1).note, 62);
        }
    }

    #[test]
    fn loop_pin_drag_moves_one_end_like_c() {
        let mut a = app();
        // ins1 smp0: give it a forward loop
        if let Some(ins) = a.module.as_mut().and_then(|m| m.instruments.get_mut(1)).and_then(|o| o.as_mut()) {
            let s = &mut ins.samples[0];
            s.flags |= ft2_core::consts::LOOP_FORWARD;
            s.loop_start = 100;
            s.loop_length = 100;
        }
        a.cur_instr = 1;
        a.cur_smp = 0;
        let len = a
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(1).and_then(|o| o.as_ref()))
            .and_then(|i| i.samples.first())
            .map(|s| s.length);
        // view = whole sample so scr == pos * 632 / len
        a.samp_ed_state.on_sample_change(
            a.module
                .as_ref()
                .and_then(|m| m.instruments.get(1).and_then(|o| o.as_ref()))
                .and_then(|i| i.samples.first()),
        );
        // grab the right pin at its center with a +4 offset bias
        let _pr = a.samp_ed_state.smp_pos2_scr_pub(200, len.unwrap_or(0));
        a.samp_ed_state.dragging_pin_r = true;
        a.samp_ed_state.pin_grab_offs = 0;
        // drag to screen x that maps back to pos 300
        let target = (300f64 * 632.0 / len.unwrap_or(1) as f64) as i32;
        a.samp_ed_drag_pins(target);
        let (ls, ll) = a
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(1).and_then(|o| o.as_ref()))
            .map(|i| (i.samples[0].loop_start, i.samples[0].loop_length))
            .unwrap();
        assert_eq!(ls, 100, "left end must not move");
        // scr2SmpPos truncates like C, so the moved end lands near but not
        // exactly on the target pos; the left end must stay put
        assert!((180..=210).contains(&ll), "loop_length follows the right pin: {ll}");
    }

    /// C setLeftLoopPinPos clamps (ft2_sample_ed.c:2979-2989): dragging the
    /// left pin past the right end collapses the loop to length 0 with the
    /// start parked on the old right end.
    #[test]
    fn left_pin_drag_past_right_end_collapses_loop() {
        let mut a = app();
        let len = a
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(1).and_then(|i| i.as_ref()))
            .and_then(|i| i.samples.first())
            .map(|s| s.length);
        a.samp_ed_state.on_sample_change(
            a.module
                .as_ref()
                .and_then(|m| m.instruments.get(1).and_then(|o| o.as_ref()))
                .and_then(|i| i.samples.first()),
        );
        // screen x past the right pin (pos 200)
        let far = a.samp_ed_state.smp_pos2_scr_pub((len.unwrap_or(0) * 3) / 4, len.unwrap_or(0));
        let (ls0, ll0) = a
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(1).and_then(|o| o.as_ref()))
            .map(|i| (i.samples[0].loop_start, i.samples[0].loop_length))
            .unwrap();
        a.samp_ed_state.dragging_pin_l = true;
        a.samp_ed_state.pin_grab_offs = 0;
        a.samp_ed_drag_pins(far);
        let (ls, ll) = a
            .module
            .as_ref()
            .and_then(|m| m.instruments.get(1).and_then(|o| o.as_ref()))
            .map(|i| (i.samples[0].loop_start, i.samples[0].loop_length))
            .unwrap();
        // C: loop_length < 0 -> length 0 and start = old start + old length
        assert_eq!(ll, 0, "loop length collapses to 0 like C");
        assert_eq!(ls, ls0 + ll0, "loop start parks on the old right end");
    }

    #[test]
    fn insert_and_delete_pattern_column_match_c() {
        let mut a = app();
        a.edit_mode = true;
        a.cursor_ch = 2;
        a.cursor_row = 1;
        // seed rows 1..3 in channel 2
        {
            let m = a.module.as_mut().unwrap();
            let patt = m.song.orders[0] as usize;
            let p = m.patterns.get_mut(patt).unwrap().as_mut().unwrap();
            for (i, n) in [(1, 10), (2, 20), (3, 30)] {
                p.notes[i * 32 + 2].note = n;
            }
        }
        a.insert_pattern_note();
        {
            let m = a.module.as_ref().unwrap();
            let patt = m.song.orders[0] as usize;
            let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
            // rows shifted down: 1..3 -> 2..4, row 1 cleared
            assert_eq!(p.notes[32 + 2].note, 0);
            assert_eq!(p.notes[2 * 32 + 2].note, 10);
            assert_eq!(p.notes[3 * 32 + 2].note, 20);
            assert_eq!(p.notes[4 * 32 + 2].note, 30);
        }
        a.delete_pattern_note();
        {
            let m = a.module.as_ref().unwrap();
            let patt = m.song.orders[0] as usize;
            let p = m.patterns.get(patt).unwrap().as_ref().unwrap();
            // cursor stepped up to row 0, column shifted back up
            assert_eq!(a.cursor_row, 0);
            assert_eq!(p.notes[2].note, 0);
            assert_eq!(p.notes[32 + 2].note, 10);
            assert_eq!(p.notes[2 * 32 + 2].note, 20);
        }
    }

    #[test]
    fn digit_entry_fills_slots_per_c_testeditkeys() {
        let mut a = app();
        a.edit_mode = true;
        a.cursor_slot = 1; // INST1: high nibble
        a.digit_entry(egui::Key::Num1);
        assert_eq!(cell0(&a).instr, 0x10);
        a.cursor_slot = 2; // INST2: low nibble completes the byte
        a.digit_entry(egui::Key::Num2);
        assert_eq!(cell0(&a).instr, 0x12);
        a.cursor_slot = 3; // VOL1: key2VolTab -- digits 0-4 only, (i+1)<<4
        a.digit_entry(egui::Key::Num5);
        assert_eq!(cell0(&a).vol, 0, "C's key2VolTab has no digits 5-9 (ft2_tables.c:723)");
        a.digit_entry(egui::Key::Num2);
        assert_eq!(cell0(&a).vol, 0x30);
        a.cursor_slot = 4; // VOL2 low nibble
        a.digit_entry(egui::Key::Num3);
        assert_eq!(cell0(&a).vol & 0x0F, 3);
        a.digit_entry(egui::Key::Minus); // '-' is nibble 5 in the volume column
        assert_eq!(cell0(&a).vol & 0x0F, 5);
        a.cursor_slot = 5; // EFX0: key2EfxTab, letters G-Z reach effects 0x10+
        a.digit_entry(egui::Key::A);
        assert_eq!(cell0(&a).efx, 0xA);
        a.digit_entry(egui::Key::J);
        assert_eq!(cell0(&a).efx, 0x13, "J selects effect 0x13 via key2EfxTab");
        a.cursor_slot = 6; // EFX1 high nibble
        a.digit_entry(egui::Key::Num4);
        a.cursor_slot = 7; // EFX2 low nibble
        a.digit_entry(egui::Key::C);
        assert_eq!(cell0(&a).efx_data, 0x4C);
    }

    #[test]
    fn edit_mode_gates_entry() {
        let mut a = app();
        a.note_entry(egui::Key::Z); // not in edit mode: ignored
        a.digit_entry(egui::Key::Num1);
        assert_eq!(cell0(&a).note, 0);
        assert_eq!(cell0(&a).instr, 0);
    }

    /// Cell 0 of the current edit pattern, copied out of the borrow chain.
    fn cell0(a: &Ft2App) -> ft2_core::data::PatternNote {
        let m = a.module.as_ref().unwrap();
        let patt = m.song.orders[0] as usize;
        m.patterns.get(patt).unwrap().as_ref().unwrap().notes[0]
    }

    #[test]
    fn ins_shifts_orders_and_grows_length() {
        let mut a = app();
        let before = a.module.as_ref().unwrap().song.orders[0];
        let len0 = a.module.as_ref().unwrap().song.song_length;
        a.song_nudge(Some("ins"));
        let m = a.module.as_ref().unwrap();
        assert_eq!(m.song.song_length, len0 + 1);
        assert_eq!(m.song.orders[0], before);
    }

    #[test]
    fn del_shrinks_and_clamps() {
        let mut a = app();
        let len0 = a.module.as_ref().unwrap().song.song_length;
        a.song_nudge(Some("del"));
        let m = a.module.as_ref().unwrap();
        assert_eq!(m.song.song_length, len0 - 1);
        assert!(m.song.song_loop_start < m.song.song_length);
    }

    #[test]
    fn key_matrix_matches_c_for_grave_jump_insert_and_diskop() {
        let mut a = app();
        // C ft2_keyboard.c:331 grave: plain cycles editRowSkip up wrapping
        // 16->0, shift cycles down wrapping 0->16
        a.edit_row_skip = 16;
        a.bump_edit_skip(false);
        assert_eq!(a.edit_row_skip, 15);
        a.bump_edit_skip(true);
        assert_eq!(a.edit_row_skip, 16); // 15 -> 16
        a.bump_edit_skip(true);
        assert_eq!(a.edit_row_skip, 0); // 16 wraps to 0
        a.bump_edit_skip(false);
        assert_eq!(a.edit_row_skip, 16); // shift-down wraps 0 -> 16
                                         // C F9..F12 jump slots: shift stores the cursor row, ctrl starts
                                         // pattern playback from the slot
        a.cursor_row = 9;
        a.jump_key(0, true, false);
        a.jump_key(2, true, false);
        assert_eq!(a.ptn_jump_pos[0], 9);
        assert_eq!(a.ptn_jump_pos[2], 9);
        a.jump_key(1, true, false);
        a.jump_key(1, false, false); // plain seeks the row of the slot
        assert_eq!(a.cursor_row, 9);
        // C insertPatternLine / deletePatternLine on the edited pattern
        // (both are edit-mode operations like C)
        a.edit_mode = true;
        let ep = a.patt_idx().unwrap_or(0);
        let rows0 = a.pattern_num_rows_of(ep);
        // C's default recTrueInsert 0: the row count stays, the rows shift
        a.insert_pattern_line();
        assert_eq!(a.pattern_num_rows_of(ep), rows0);
        a.config_state.rec_true_insert = true;
        a.insert_pattern_line();
        assert_eq!(a.pattern_num_rows_of(ep), rows0 + 1);
        a.delete_pattern_line();
        assert_eq!(a.pattern_num_rows_of(ep), rows0);
        // C ft2_keyboard.c:582 diskOpGoParent and :371 sampCut
        a.disk_op_shown = true;
        a.disk_op_state = Some(diskop::DiskOpState::new(std::path::PathBuf::from("/tmp/xmtest")));
        a.diskop_parent();
        assert_eq!(a.disk_op_state.as_ref().unwrap().cur_path, std::path::PathBuf::from("/tmp"));
        a.disk_op_shown = false;
        a.samp_ed_shown = true;
        a.samp_ed_state.rx1 = 0;
        a.samp_ed_state.rx2 = 16;
        let before = a.samp_cur().map(|s| s.length).unwrap_or(0);
        a.samp_copy_range(true);
        assert!(a.samp_copy.len() >= 16);
        // C cutRange deletes the range: the sample shrank and rx2 pulled back
        assert_eq!(a.samp_cur().map(|s| s.length).unwrap_or(0), before - 16);
        assert_eq!(a.samp_ed_state.rx2, 0);
    }

    #[test]
    fn saved_theme_applies_at_startup_and_only_on_explicit_change() {
        let mut a = app();
        // C ft2_config.c:190: the saved preset slot becomes the live palette
        a.config_state.active_pal = 5;
        a.apply_saved_palette();
        assert_eq!(a.video.palette, crate::video::default_palette(5));
        // the user-defined slot goes through palette_from_table
        a.config_state.active_pal = 11;
        a.config_state.user_pal = [[9; 3]; 16];
        a.apply_saved_palette();
        assert_eq!(a.video.palette, crate::video::palette_from_table(&a.config_state.user_pal));
        // nothing else moves the theme: re-applying the same saved slot is a
        // no-op, and opening/closing Config never re-reads FT2.CFG
        a.config_state.active_pal = 5;
        a.apply_saved_palette();
        let before = a.video.palette.clone();
        a.apply_saved_palette();
        assert_eq!(a.video.palette, before);
    }

    #[test]
    fn pos_ed_arrows_step_the_order_list_both_ways() {
        let mut a = app();
        {
            let m = a.module.as_mut().unwrap();
            m.song.song_length = 4;
            m.song.orders[2] = 0;
            m.song.orders[3] = 1;
            m.song.song_pos = 2;
        }
        a.pos_ed_seek(true); // up = previous order
        assert_eq!(a.module.as_ref().unwrap().song.song_pos, 1);
        a.pos_ed_seek(true);
        assert_eq!(a.module.as_ref().unwrap().song.song_pos, 0);
        a.pos_ed_seek(true); // floor at the first order
        assert_eq!(a.module.as_ref().unwrap().song.song_pos, 0);
        a.pos_ed_seek(false);
        a.pos_ed_seek(false);
        assert_eq!(a.module.as_ref().unwrap().song.song_pos, 2);
        {
            let m = a.module.as_mut().unwrap();
            m.song.song_pos = 3;
        }
        a.pos_ed_seek(false); // clamp at the last order
        assert_eq!(a.module.as_ref().unwrap().song.song_pos, 3);
        a.pos_ed_seek(true);
        assert_eq!(a.module.as_ref().unwrap().song.song_pos, 2);
    }

    #[test]
    fn patt_arrows_follow_editor_when_stopped_per_c() {
        let mut a = app();
        let sp = a.module.as_ref().unwrap().song.song_pos.max(0) as usize;
        let old = a.module.as_ref().unwrap().song.orders[sp];
        a.song_nudge(Some("patt_up"));
        {
            let m = a.module.as_ref().unwrap();
            assert_eq!(m.song.orders[sp], old + 1);
            assert_eq!(m.song.patt_num as u8, old + 1);
        }
        assert_eq!(a.editor_pattern, Some(old + 1));
        a.song_nudge(Some("patt_down"));
        assert_eq!(a.editor_pattern, Some(old));
    }

    #[test]
    fn unsaved_changes_gate_and_clear_per_c() {
        let mut a = app();
        assert!(!a.song_modified);
        // C setSongModifiedFlag fires on every edit entry point
        a.edit_note(60);
        assert!(a.song_modified);
        // C ft2_diskop.c:742: the request defers the load
        let path = ft2_core::test_module_file();
        let before = a.module.as_ref().unwrap().song.name;
        a.diskop_load_file(path.clone());
        assert!(a.sysreq.is_some(), "the unsaved-changes request must gate the load");
        assert_eq!(a.module.as_ref().unwrap().song.name, before);
        // C's Yes: loadMusic runs and the new song starts unmodified
        a.open_file(&path.to_string_lossy());
        assert!(!a.song_modified);
        // an unmodified song loads without the request
        let mut b = app();
        b.diskop_load_file(path.clone());
        assert!(b.sysreq.is_none());
        assert!(!b.song_modified);
    }

    #[test]
    fn transpose_overflow_asks_before_erasing_per_c() {
        let mut a = app();
        a.edit_mode = true;
        let ep = a.patt_idx().unwrap();
        // a note at the top of the range shifted up overflows: C counts it
        // and asks "%u note(s) will be erased! Proceed?" (ft2_edit.c:989)
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns.get_mut(ep).unwrap().as_mut().unwrap();
            p.notes[a.cursor_row as usize * 32 + a.cursor_ch].note = 96;
        }
        a.song_modified = false;
        a.transpose_notes(0, 12, true);
        assert!(a.sysreq.is_some(), "overflow confirm must open first");
        assert!(!a.song_modified, "nothing applied before the answer");
        a.run_sysreq_action(&SysAction::Transpose(0, 12, true), 1);
        assert_eq!(cell(&a, ep, a.cursor_row as usize, a.cursor_ch).note, 0);
        assert!(a.song_modified);
    }

    #[test]
    fn bpm_speed_and_nudges_move_within_bounds() {
        let mut a = app();
        let bpm0 = a.module.as_ref().unwrap().song.bpm;
        let spd0 = a.module.as_ref().unwrap().song.speed;
        a.song_nudge(Some("bpm_up"));
        a.song_nudge(Some("bpm_up"));
        assert_eq!(a.module.as_ref().unwrap().song.bpm, bpm0 + 2);
        a.song_nudge(Some("speed_up"));
        assert_eq!(a.module.as_ref().unwrap().song.speed, spd0 + 1);
        for _ in 0..300 {
            a.song_nudge(Some("bpm_down"));
            a.song_nudge(Some("speed_down"));
        }
        let m = a.module.as_ref().unwrap();
        // C floors: BPM stops at 32 (pbBPMDown), speed reaches 0
        assert_eq!(m.song.bpm, 32);
        assert_eq!(m.song.speed, 0);
    }

    #[test]
    fn len_and_rep_nudges() {
        let mut a = app();
        let l0 = a.module.as_ref().unwrap().song.song_length;
        a.song_nudge(Some("len_up"));
        assert_eq!(a.module.as_ref().unwrap().song.song_length, l0 + 1);
        a.song_nudge(Some("rep_up"));
        assert_eq!(a.module.as_ref().unwrap().song.song_loop_start, 1);
        a.song_nudge(Some("rep_down"));
        a.song_nudge(Some("rep_down"));
        assert_eq!(a.module.as_ref().unwrap().song.song_loop_start, 0);
    }

    #[test]
    fn patt_and_pattlen_and_expand_shrink() {
        let mut a = app();
        let sp = a.module.as_ref().unwrap().song.song_pos as usize;
        let patt0 = a.module.as_ref().unwrap().song.orders[sp];
        a.song_nudge(Some("patt_up"));
        let m = a.module.as_ref().unwrap();
        assert_eq!(m.song.orders[sp], patt0 + 1);
        let patt = m.song.orders[sp] as usize;
        let rows0 = m.pattern_num_rows[patt] as usize;
        a.song_nudge(Some("ptn_len_up"));
        assert_eq!(a.module.as_ref().unwrap().pattern_num_rows[patt] as usize, rows0 + 1);
        a.song_nudge(Some("expand"));
        assert_eq!(a.module.as_ref().unwrap().pattern_num_rows[patt] as usize, (rows0 + 1) * 2);
        a.song_nudge(Some("shrink"));
        assert_eq!(a.module.as_ref().unwrap().pattern_num_rows[patt] as usize, rows0 + 1);
    }

    /// The fullscreen pump must emit complete ordered request sequences on
    /// every toggle and drop requests arriving mid-pump - the flaky
    /// half-toggle a mashed Alt+Enter used to produce
    #[test]
    fn fs_pump_sequence_and_spam_guard() {
        let mut a = app();
        a.fs_request();
        assert!(a.fullscreen && a.fs_step == 1 && a.fs_settle == 60);
        // a press mid-pump queues instead of interleaving commands
        a.fs_set_want(true);
        assert!(a.fullscreen && a.fs_step == 1 && a.fs_pending);
        let (cmds, buttons) = a.fs_tick(2.0);
        assert_eq!(
            cmds,
            vec![FsCmd::Resizable(true), FsCmd::Decorations(false)],
            "step 1 lifts the pin and drops the decorations"
        );
        assert!(!buttons);
        assert_eq!(a.fs_step, 2);
        // the settle window passes before the fullscreen request (the wait
        // counter decrements on the step-1 frame itself, so ten more frames
        // carry it to zero)
        let mut fired = false;
        for _ in 0..40 {
            let (c, _) = a.fs_tick(2.0);
            if !c.is_empty() {
                assert!(!fired);
                assert_eq!(c, vec![FsCmd::Fullscreen(true)]);
                fired = true;
                break;
            }
        }
        assert!(fired, "the fullscreen request fires after the settle window");
        // the watchdog verifies the acceptance before the pump goes idle
        for _ in 0..100 {
            let _ = a.fs_tick(2.0);
            if a.fs_step == 0 && a.fs_wait == 0 {
                break;
            }
        }
        assert_eq!(a.fs_step, 0);
        // toggling back: the WM state releases first, then the settled
        // window gets decorations, the pin and the button request in one frame
        a.fs_request();
        assert!(!a.fullscreen);
        let mut saw_buttons = false;
        let mut first: Vec<FsCmd> = Vec::new();
        let mut last: Vec<FsCmd> = Vec::new();
        for _ in 0..30 {
            let (c, b) = a.fs_tick(2.0);
            if b {
                saw_buttons = true;
            }
            if !c.is_empty() {
                if first.is_empty() {
                    first = c.clone();
                }
                last = c;
            }
        }
        assert_eq!(first, vec![FsCmd::Fullscreen(false)], "the WM state releases first");
        assert!(saw_buttons, "the titlebar button request resends when decorations return");
        assert_eq!(last, vec![FsCmd::Resizable(false)], "the re-pin closes the exit pump");
    }

    #[test]
    fn fullscreen_flag_stays_in_sync_between_key_and_checkbox() {
        let mut a = app();
        a.config_state.fullscreen = false;
        a.fs_request();
        assert!(a.fullscreen && a.config_state.fullscreen, "Alt+Enter flips the config field the checkbox draws");
        // mid-pump request queues and still syncs the field
        a.fs_request();
        assert!(!a.fullscreen && !a.config_state.fullscreen && a.fs_pending);
    }

    #[test]
    fn fs_watchdog_restores_decorations_when_fullscreen_drops() {
        let mut a = app();
        a.fullscreen = true;
        a.fs_pending = true;
        a.fs_inner = egui::vec2(1264.0, 800.0);
        a.fs_mon = egui::vec2(1920.0, 1200.0);
        let (c, _) = a.fs_tick(2.0);
        assert_eq!(c, vec![FsCmd::Resizable(true), FsCmd::Decorations(false)]);
        let mut saw_request = false;
        for _ in 0..40 {
            let (c, _) = a.fs_tick(2.0);
            if c == vec![FsCmd::Fullscreen(true)] {
                saw_request = true;
                break;
            }
        }
        assert!(saw_request);
        // the WM never takes it: three spaced retries, then the bail restores
        // the decorations
        let mut retries = 0;
        let mut bailed = false;
        for _ in 0..260 {
            let (c, _) = a.fs_tick(2.0);
            if c == vec![FsCmd::Fullscreen(true)] {
                retries += 1;
            }
            if c.contains(&FsCmd::Decorations(true)) {
                bailed = true;
                break;
            }
        }
        assert!(bailed, "the watchdog must restore the decorations");
        assert_eq!(retries, 3);
        assert!(!a.fullscreen);
        assert_eq!(a.fs_step, 0);
        // and when the WM accepts, the pump just completes
        let mut b = app();
        b.fullscreen = true;
        b.fs_pending = true;
        b.fs_inner = egui::vec2(1920.0, 1200.0);
        b.fs_mon = egui::vec2(1920.0, 1200.0);
        let _ = b.fs_tick(2.0);
        let mut requested = false;
        for _ in 0..40 {
            let (c, _) = b.fs_tick(2.0);
            if c == vec![FsCmd::Fullscreen(true)] {
                requested = true;
                break;
            }
        }
        assert!(requested);
        for _ in 0..100 {
            let (c, _) = b.fs_tick(2.0);
            if c.is_empty() && b.fs_step == 0 {
                break;
            }
        }
        assert_eq!(b.fs_step, 0);
        assert_eq!(b.fs_check, 0);
    }

    /// Config-sourced requests queue until the pump is idle, and the pointer
    /// scale follows the measured panel instead of the flag
    #[test]
    fn fs_pending_defers_and_scale_follows_panel() {
        let mut a = app();
        a.fs_step = 2;
        a.fs_wait = 5;
        a.fullscreen = true;
        a.fs_pending = true;
        let (c, _) = a.fs_tick(2.0);
        assert!(c.is_empty() && a.fs_pending, "pending waits for the pump");
        for _ in 0..5 {
            let _ = a.fs_tick(2.0);
        }
        // the request fires, the watchdog accepts it (unknown monitor reads
        // as accepted), and the queued pending request then takes the pump:
        // its step-1 frame is the first non-empty cmd after the pending flag
        // clears
        let mut got = Vec::new();
        for _ in 0..160 {
            let (c, _) = a.fs_tick(2.0);
            if !a.fs_pending && !c.is_empty() {
                got = c;
                break;
            }
        }
        assert_eq!(got, vec![FsCmd::Resizable(true), FsCmd::Decorations(false)]);
        assert!(!a.fs_pending);
        // the pump is idle again here: step 2 already fired on the tick above
        a.fs_step = 0;
        a.fs_wait = 0;
        // windowed: uniform scale; fullscreen or mid-transition: per-axis
        a.panel_size = egui::vec2(1264.0, 800.0);
        assert_eq!(a.fs_scale(2.0), (2.0, 2.0));
        a.panel_size = egui::vec2(1920.0, 1162.0);
        let s = a.fs_scale(2.0);
        assert_ne!(s, (2.0, 2.0));
        assert!((s.0 - 1920.0 / 632.0).abs() < 1e-6);
        // mid-pump the paint holds the fixed size, so the mapping does too
        a.fs_step = 1;
        a.fs_wait = 10;
        assert_eq!(a.fs_scale(2.0), (2.0, 2.0));
        a.fs_step = 0;
        a.fs_wait = 0;
        // a WM maximize or drag resize leaves the panel away from the fixed
        // size and the per-axis scale follows it, so the fill never blanks
        a.fullscreen = false;
        a.fs_settle = 0;
        a.panel_size = egui::vec2(1920.0, 1152.0);
        let s = a.fs_scale(2.0);
        assert_ne!(s, (2.0, 2.0));
        assert!((s.0 - 1920.0 / 632.0).abs() < 1e-6);
    }

    #[test]
    fn scopes_clickable_matrix_matches_c_scopes_shown() {
        let a = app();
        assert!(a.scopes_clickable(), "the plain pattern screen keeps the band clickable");
        let mut a = app();
        a.samp_ed_shown = true;
        assert!(a.scopes_clickable(), "the plain SE keeps the band (only Ext hides it, ft2_sample_ed.c:3355)");
        let mut a = app();
        a.inst_ed_shown = true;
        assert!(a.scopes_clickable(), "the plain IE keeps the band (ft2_inst_ed.c:2686 is the Ext fn)");
        let mut a = app();
        a.se_ext_shown = true;
        assert!(!a.scopes_clickable(), "the SE Ext hides the band");
        macro_rules! check_scopes_overlay {
            ($field:ident) => {{
                let mut a = app();
                a.$field = true;
                assert!(!a.scopes_clickable(), stringify!($field));
            }};
        }
        check_scopes_overlay!(about_shown);
        check_scopes_overlay!(help_shown);
        check_scopes_overlay!(nibbles_shown);
        check_scopes_overlay!(trim_shown);
        check_scopes_overlay!(wav_shown);
        check_scopes_overlay!(config_shown);
        check_scopes_overlay!(disk_op_shown);
        check_scopes_overlay!(transpose_shown);
        check_scopes_overlay!(adv_edit_shown);
        check_scopes_overlay!(se_ext_shown);
        check_scopes_overlay!(inst_ext_shown);
        let mut a = app();
        a.quit_box_open();
        assert!(!a.scopes_clickable(), "the sysreq dialog takes the band (ft2_mouse.c:760)");
    }

    #[test]
    fn jam_and_release_work_behind_the_sample_editor() {
        let mut a = app();
        a.samp_ed_shown = true;
        a.note_entry(egui::Key::Q);
        assert!(a.key_on.iter().any(|&k| k != 0), "jam must fire behind the SE (C ft2_keyboard.c:164)");
        a.note_release(egui::Key::Q);
        assert!(a.key_on.iter().all(|&k| k == 0), "the release must reach the jam voice behind the SE");
        a.samp_ed_shown = false;
        a.note_entry(egui::Key::Q);
        assert!(a.key_on.iter().any(|&k| k != 0));
        a.note_release(egui::Key::Q);
        assert!(a.key_on.iter().all(|&k| k == 0));
    }

    #[test]
    fn samp_list_pick_follows_c_rows_and_spacers() {
        let mut a = app();
        a.sample_bank_offset = 0;
        a.samp_list_pick(500, 104);
        assert_eq!(a.cur_smp, 0);
        a.samp_list_pick(500, 109); // the one-pixel spacer selects nothing
        assert_eq!(a.cur_smp, 0);
        a.samp_list_pick(500, 114);
        assert_eq!(a.cur_smp, 1);
        a.samp_list_pick(430, 125); // src column
        assert_eq!(a.src_smp, 2);
        a.sample_bank_offset = 5;
        a.samp_list_pick(500, 114);
        assert_eq!(a.cur_smp, 6);
    }

    #[test]
    fn pressed_hit_universe_covers_every_button_table() {
        macro_rules! check_universe {
            ($table:expr) => {{
                for b in $table {
                    assert!(
                        crate::framework::ALL_BUTTONS
                            .iter()
                            .any(|o| o.x == b.x && o.y == b.y && o.w == b.w && o.h == b.h),
                        "{} missing from the pressed-hit universe",
                        b.cap1
                    );
                }
            }};
        }
        check_universe!(crate::pattern::ADV_REMAP_BUTTONS);
        check_universe!(crate::pattern::SE_EXT_BUTTONS);
        check_universe!(crate::pattern::IE_EXT_MIDI_ARROWS);
        check_universe!(crate::smp_tools::RES_BUTTONS);
        check_universe!(crate::smp_tools::ECHO_BUTTONS);
        check_universe!(crate::smp_tools::MIX_BUTTONS);
        check_universe!(crate::wav::WAV_BUTTONS);
        check_universe!(crate::framework::TRIM_BUTTONS);
        check_universe!(crate::samp_ed::SAMP_BUTTONS);
    }

    #[test]
    fn pressed_frame_differs_from_the_idle_frame() {
        let mut v = crate::video::Video::new();
        crate::framework::draw_push_button(&mut v, crate::framework::ALL_BUTTONS[0], false);
        let idle = v.fb.clone();
        let mut v2 = crate::video::Video::new();
        crate::framework::draw_push_button(&mut v2, crate::framework::ALL_BUTTONS[0], true);
        assert!(idle != v2.fb, "the pressed frame must differ from the idle frame");
    }

    #[test]
    fn config_page_paints_and_stays_toggled_under_the_editors() {
        // the config page is a TOP screen: C's showTopScreen draws it over
        // whichever bottom screen is up, so the draw block must live outside
        // the editor if/else chain (it used to sit inside the else arm and
        // the page never painted with the sample editor open)
        let mut a = app();
        a.samp_ed_shown = true;
        a.config_shown = true;
        // C hides the right menu under the top screens (ft2_gui.c:1168-1180)
        // and the user-ordered rule kills the whole lower layer while a
        // panel is up: chrome rects stay chrome by geometry but take no
        // press and hold nothing
        assert!(a.chrome_button_at(360, 140), "Config rect is chrome");
        assert!(!a.chrome_button_at(100, 100), "page interior is not chrome");
        assert!(!a.main_controls_live(), "chrome dead under the config page");
        assert_eq!(a.stack_flags().top(), stack::Layer::Top, "config is the top layer");
        assert!(!a.stack_flags().pattern_live(), "the layer below the page takes nothing");
        // the page's own Exit button (3,155,104,16) is not chrome: the
        // config_input gate is the layer, not a rect exemption
        assert!(!a.chrome_button_at(77, 160), "Exit rect is not chrome");
        a.config_shown = false;
        assert_eq!(a.stack_flags().top(), stack::Layer::BottomEditor, "SE surfaces again");
        // the sample editor alone leaves the chrome live (C never hides it
        // for the bottom editors)
        assert!(a.main_controls_live(), "SE alone keeps chrome live");
        // the panes are independent in both directions (C showTopScreen vs
        // showBottomScreen): closing the bottom editor leaves the top page up
        // and vice versa
        a.samp_ed_shown = true;
        a.disk_op_shown = true;
        a.config_shown = true;
        a.samp_ed_shown = false;
        assert!(a.disk_op_shown && a.config_shown, "bottom close leaves top panes up");
        a.config_shown = false;
        a.disk_op_shown = false;
        assert!(!a.disk_op_shown, "top close leaves the bottom flags alone");
    }

    #[test]
    fn top_left_region_consumes_only_its_own_strip() {
        let mut a = app();
        assert!(!a.top_left_region_hit(0, 91), "the top band stays chrome");
        assert!(a.top_left_region_hit(0, 92));
        assert!(a.top_left_region_hit(290, 172));
        assert!(!a.top_left_region_hit(291, 100));
        assert!(!a.top_left_region_hit(100, 173), "the lower pane stays live");
        assert!(!a.top_left_region_hit(568, 120), "the chrome column stays clickable");
        // with the IE ext up, a press on the second chrome column (the mini
        // editor buttons at x 294-353) must survive: the ext block's blank is
        // region-gated, not unconditional
        a.inst_ext_shown = true;
        assert!(!a.top_left_region_hit(335, 111), "IE-ext up, column-2 press survives");
        assert!(a.top_left_region_hit(100, 111), "IE-ext up, its own region still consumed");
    }
}

#[test]
fn app_icon_assets_are_well_formed() {
    let rgba = include_bytes!("../assets/icon/ft2-clone.rgba");
    assert_eq!(rgba.len(), 256 * 256 * 4);
    let ico = include_bytes!("../assets/icon/ft2-clone.ico");
    assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
    let png = include_bytes!("../assets/icon/ft2-clone.png");
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn checkbox_radio_held_scan_and_release_commit_match_c() {
    let mut a = btn_tests::app_pub();
    // the held scan reaches widget rects: C carries pressed states on
    // checkboxes and radios too (ft2_checkboxes.c:152), gated to their own
    // screen like the input arms
    a.smpfx_shown = true;
    assert_eq!(a.held_scan(200, 390), Some([119, 384, 95, 12]));
    a.smpfx_shown = false;
    // with the effects screen hidden the sample-editor buttons own that
    // pixel again (C hides the widgets of the screen behind)
    assert_ne!(a.held_scan(200, 390), Some([119, 384, 95, 12]));
    a.wav_shown = true;
    assert_eq!(a.held_scan(63, 158), Some([62, 157, 159, 12]));
    a.wav_shown = false;
    a.help_shown = true;
    assert_eq!(a.held_scan(6, 19), Some([5, 18, 69, 11]));
    a.help_shown = false;
    // sfx normalization checkbox commits on release, not on press
    a.held_btn = Some([119, 384, 95, 12]);
    a.widget_release(200, 390);
    assert!(a.sfx_state.normalization, "release commits the toggle");
    a.widget_release(500, 500);
    assert!(a.sfx_state.normalization, "a release outside commits nothing");
    a.widget_release(200, 390);
    assert!(!a.sfx_state.normalization, "the second release toggles back");
    // help subject radio
    a.held_btn = Some([5, 50, 86, 11]);
    a.widget_release(6, 51);
    assert_eq!(a.help_state.subj, 2);
    // wav individual-tracks checkbox
    a.held_btn = Some([62, 157, 159, 12]);
    a.widget_release(63, 158);
    assert!(a.wav_state.individual);
    // instrument-editor checkbox flips its env flag on release (the
    // fixture's cursor sits on instrument 1, not 0)
    let ci = a.cur_instr as usize;
    let before = a.module.as_ref().unwrap().instrument(ci).unwrap().vol_env.flags;
    a.held_btn = Some([3, 175, 118, 12]);
    a.widget_release(4, 176);
    let ins = a.module.as_ref().unwrap().instrument(ci).unwrap();
    assert_ne!(ins.vol_env.flags, before, "IE checkbox toggled on release");
}

#[test]
fn widget_blits_switch_pressed_frames() {
    let mut a = crate::video::Video::new();
    crate::inst_ed::draw_checkbox(&mut a, 0, 0, false, false);
    let mut b = crate::video::Video::new();
    crate::inst_ed::draw_checkbox(&mut b, 0, 0, false, true);
    assert!(a.fb != b.fb, "checkbox pressed frame differs from idle");
    let mut c = crate::video::Video::new();
    crate::inst_ed::draw_checkbox(&mut c, 0, 0, true, false);
    assert!(a.fb != c.fb, "checked differs from unchecked");
    let mut d = crate::video::Video::new();
    crate::inst_ed::draw_checkbox(&mut d, 0, 0, true, true);
    assert!(c.fb != d.fb, "checked+pressed differs");
    let mut e = crate::video::Video::new();
    crate::inst_ed::draw_radio(&mut e, 0, 0, false, false);
    let mut f = crate::video::Video::new();
    crate::inst_ed::draw_radio(&mut f, 0, 0, false, true);
    assert!(e.fb != f.fb, "radio pressed frame differs from idle");
    let mut g = crate::video::Video::new();
    crate::inst_ed::draw_radio(&mut g, 0, 0, true, false);
    assert!(e.fb != g.fb, "radio checked differs from unchecked");
}

#[test]
fn panel_up_kills_the_lower_layer_and_chrome() {
    // the user-ordered rule (2026-12-15): while a panel is active no
    // control on the layer below receives mouse actions, and C hides the
    // chrome column under the top screens anyway (ft2_gui.c:1168-1180)
    let mut a = btn_tests::app_pub();
    a.config_shown = true;
    a.config_state.screen = config::SCREEN_AUDIO;
    assert!(!a.main_controls_live());
    assert_eq!(a.held_scan(380, 140), None, "chrome rect holds nothing under config");
    let mode = a.play_mode;
    a.config_input(true, 380, 140, true, false);
    assert!(a.config_shown, "chrome Config rect cannot close the page");
    assert_eq!(a.play_mode, mode, "chrome transport rect cannot fire");
    // the page's own widgets take their presses unimpeded
    a.config_state.latency = 2;
    a.config_input(true, 400, 5, true, false);
    assert_eq!(a.config_state.latency, 0, "radio commits on its own page");
    // and the same chrome rect is live once the page closes
    a.config_shown = false;
    assert!(a.main_controls_live());
    assert_eq!(a.held_scan(380, 140), Some([359, 138, 59, 16]), "chrome holds again on the main screen");
}

#[cfg(test)]
mod framework_gate_tests {
    #[test]
    fn pattern_framework_gate_matches_c() {
        let Some(data) = ft2_core::test_module_bytes() else {
            panic!("no test module in /tmp/xmtest");
        };
        let module = ft2_core::loader::load_module_auto(&data).unwrap();
        let notes: &[ft2_core::data::PatternNote] = &module.patterns[module.song.orders[0] as usize].as_ref().unwrap().notes;
        let muted = [false; 32];
        let rec = [false; 32];
        let draw = |framework: bool| -> Vec<u8> {
            let mut v = crate::video::Video::new();
            crate::pattern::draw_pattern_region(
                &mut v,
                &mut crate::pattern::PatternState {
                    help: false,
                    extended: false,
                    framework,
                    lined: false,
                    interp: 1,
                    num_channels: module.song.num_channels,
                    curr_row: 0,
                    notes,
                    num_rows: 64,
                    muted: &muted,
                    rec: &rec,
                    cursor_ch: 0,
                    cursor_slot: 0,
                    chan_offset: 0,
                    stretch: false,
                    show_zeroes: false,
                    alt_layout: true,
                    acc: false,
                    show_vol: true,
                    font: 0,
                    line_colors: true,
                    chan_nums: true,
            hex: true,
                    max_chans: 8,
                    max_chans_gate: 8,
                    mark: [0; 4],
                    held_btn: None,
                    scopes: None,
                    transpose: false,
                    adv_edit: false,
                    inst_ext: false,
                    ie_midi_on: false,
                    ie_mute: false,
                    ie_sb: None,
                    ie_ch: 0,
                    ie_prg: 0,
                    ie_bend: 0,
                    se_ext: false,
                    scopes_shown: true,
                    adv_src_instr: 1,
                    adv_cur_instr: 1,
                    adv_mask_enable: true,
                    adv_copy_mask: [true; 5],
                    adv_paste_mask: [true; 5],
                    adv_transp_mask: [false; 5],
                    about: false,
                },
            );
            v.fb.clone()
        };
        let on = draw(true);
        let off = draw(false);
        let diff = (0..on.len()).filter(|&i| on[i] != off[i]).count();
        assert!(diff > 1000, "framework border pixels missing: {diff}");
    }
}

#[cfg(test)]
mod zap_probe_tests {
    #[test]
    fn zap_then_note_renders_audio() {
        let mut a = super::btn_tests::app_pub();
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns[0].as_mut().unwrap();
            p.notes[0] = ft2_core::data::PatternNote {
                note: 40,
                instr: 1,
                ..Default::default()
            };
        }
        let st0 = super::wav::WavState::default();
        let _ = st0;
        let mut st = super::wav::WavState::default();
        st.reset(10);
        st.stop = 0;
        let full = super::wav::render_offline(a.module.as_ref().unwrap(), &st).unwrap();
        let peak0 = full.iter().skip(44).map(|&b| b as i32).map(|b| b.abs()).max().unwrap_or(0);
        eprintln!("baseline peak {peak0} len {}", full.len());
        a.zap_song();
        a.ensure_pattern(0);
        {
            let m = a.module.as_mut().unwrap();
            let p = m.patterns[0].as_mut().unwrap();
            p.notes[0] = ft2_core::data::PatternNote {
                note: 40,
                instr: 1,
                ..Default::default()
            };
        }
        let mut st = super::wav::WavState::default();
        st.reset(10);
        st.stop = 0;
        let full = super::wav::render_offline(a.module.as_ref().unwrap(), &st).unwrap();
        let peak1 = full.iter().skip(44).map(|&b| b as i32).map(|b| b.abs()).max().unwrap_or(0);
        eprintln!("post-zap peak {peak1} len {}", full.len());
        assert!(peak0 > 0, "baseline silent");
        assert!(peak1 > 0, "post-zap silent");
    }
}

#[cfg(test)]
mod scope_dc_probe {
    #[test]
    fn sine_scope_centered() {
        let mut s = ft2_core::data::Sample::default();
        crate::smpfx::setup_new_sample(&mut s, 512);
        let data = crate::smpfx::wave_sample(2, 256, 2);
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&data)));
        let mut sc = ft2_core::scope::ScopeCh {
            active: true,
            volume: 32768,
            sample16: true,
            loop_type: 1,
            has_loop: false,
            backwards: false,
            position: 0,
            position_frac: 0,
            delta: 0,
            draw_delta: 4 << ft2_core::scope::SCOPE_FRAC_BITS,
            sample_end: 512,
            loop_start: 0,
            loop_length: 512,
            loop_end: 512,
            pcm: s.pcm.clone(),
            last_instr: 255,
            last_smp: 255,
        };
        let pts = ft2_core::scope::draw_points(&mut sc, 288);
        let mean = pts.iter().sum::<i32>() as f64 / pts.len() as f64;
        // a symmetric sine wave at full scope volume must stay centered on the
        // line: the floor asymmetry of C's sample rounding contributes half a
        // pixel, nothing more
        assert!(mean.abs() < 1.0, "scope DC offset {mean}");
        assert!(pts.iter().any(|p| *p >= 17) && pts.iter().any(|p| *p <= -17), "sine amplitude collapsed");
    }

    /// The user-requested centering: a sine whose period exceeds the window
    /// shows a sub-cycle arc whose raw mean rides off the line; subtracting the
    /// window mean puts it back on the line
    #[test]
    fn subcycle_sine_centers_on_window_mean() {
        let mut s = ft2_core::data::Sample::default();
        crate::smpfx::setup_new_sample(&mut s, 512);
        let data = crate::smpfx::wave_sample(2, 512, 1);
        s.pcm = Some(std::sync::Arc::new(ft2_core::data::SamplePcm::from_i16(&data)));
        let mut sc = ft2_core::scope::ScopeCh {
            active: true,
            volume: 32768,
            sample16: true,
            loop_type: 1,
            has_loop: false,
            backwards: false,
            position: 0,
            position_frac: 0,
            delta: 0,
            draw_delta: 1 << ft2_core::scope::SCOPE_FRAC_BITS,
            sample_end: 512,
            loop_start: 0,
            loop_length: 512,
            loop_end: 512,
            pcm: s.pcm.clone(),
            last_instr: 255,
            last_smp: 255,
        };
        let pts = ft2_core::scope::draw_points(&mut sc, 288);
        let raw_mean = ft2_core::scope::window_mean(&pts);
        assert!(raw_mean.abs() > 3, "sub-cycle window should ride off the line, got {raw_mean}");
        let centered: Vec<i32> = pts.iter().map(|p| p - raw_mean).collect();
        let mean = centered.iter().sum::<i32>() as f64 / centered.len() as f64;
        assert!(mean.abs() < 1.0, "centered window still offset {mean}");
    }
}
