//! Real-time playback via cpal.
//!
//! Threading model: the [`Engine`] lives entirely on the audio thread (inside
//! the cpal callback) so it never crosses a thread boundary. The main thread
//! talks to it through an `mpsc` channel of [`Command`]s, which the callback
//! drains at the top of each invocation. The engine is created/loaded on the
//! audio thread in response to a `Load` command.

use crate::consts::PLAYMODE_SONG;
use crate::engine::Engine;
use crate::loader::load_module_auto;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender, TryRecvError};
use std::sync::Arc;

/// Render in chunks no larger than this (the engine caps a single call anyway).
const CHUNK: usize = 4096;

/// Control commands sent from the main thread to the audio thread.
#[derive(Debug)]
pub enum Command {
    /// Load an XM from raw bytes (loaded on the audio thread).
    Load(Vec<u8>),
    /// Start playback.
    Play { mode: i8, row: i16 },
    /// Stop playback (engine keeps the loaded module).
    Stop,
    /// Jump to a song position / row.
    Seek { song_pos: i16, row: i16 },
    /// C song.row write from the pattern-jump keys (F9..F12, Page/Home/End
    /// while playing): move the play row without resetting the tick.
    SetSongRow { row: u16 },
    /// C smpEdStop (ft2_sample_ed.c:3690): kill all active voices.
    StopVoices,
    /// C pauseAudio/resumeAudio (ft2_sampling.c): freeze the playback
    /// device while live sampling records; position and voices stay put.
    Pause { on: bool },
    /// C zapSong (ft2_pattern_ed.c:2598): reset the engine's song copy.
    ZapSong,
    /// C playSample/playRange (ft2_replayer.c:3115/3166): sample editor
    /// preview of one sample at an offset/length.
    PlaySample { ch: u8, ins: u8, smp: u8, note: u8, offset: i32, length: i32 },
    /// C setChannelMute (scopes/ft2_scopes.c:65): channel_off + zeroed
    /// effect/volume state so a muted channel goes silent immediately.
    SetMute { ch: u8, off: bool },
    /// C midiInControlChange / midiInPitchBendChange: live channel vibrato
    /// depth and pitch values pushed from the GUI MIDI handler
    MidiChans { vib: [u16; 32], pitch: [i16; 32] },
    /// C recordNote key-off path (ft2_edit.c:490): release one channel's
    /// voice without touching the pattern.
    KeyOff { ch: u8 },
    /// Overwrite one pattern cell (GUI editor).
    Edit { patt: u16, row: u16, ch: u8, cell: crate::data::PatternNote },
    /// C playTone from the GUI keyboard record/jam path (ft2_replayer.c:3056).
    PlayTone { ch: u8, ins: u8, note: u8, vol: i8 },
    /// GUI song-level edits (pos editor nudges, BPM/speed, orders).
    SongEdits {
        orders: Vec<u8>,
        song_length: u16,
        song_loop_start: u16,
        bpm: u16,
        speed: u16,
        initial_speed: u16,
        num_channels: usize,
    },
    /// GUI pattern edits (length nudges, expand/shrink): whole-pattern replace.
    PatternEdit {
        patt: u16,
        num_rows: i16,
        notes: Vec<crate::data::PatternNote>,
    },
    /// GUI instrument edits: whole-instrument replace on the audio thread.
    SyncInstr { idx: u8, ins: Box<crate::data::Instrument> },
    /// Advance the scope state by one GUI frame's elapsed time (64 Hz scope
    /// thread equivalent).
    ScopeAdvance { dt_ms: u32 },
    /// Config screen values (C config struct -> engine setters).
    Config {
        interp: u8,
        amp: u8,
        master_vol: u16,
        bit_depth32: bool,
        vol_ramp: bool,
        precise_bpm: bool,
    },
    /// Ask the playback loop to wind down.
    Quit,
}

/// FT2_RECDBG wall-clock helper (epoch ms) for the play/stop latency probe.
fn recdbg(msg: &str) {
    if std::env::var_os("FT2_RECDBG").is_some() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
        eprintln!("[recdbg] {msg} t={t}");
    }
}

/// Handles a real-time output stream driving the engine.
pub struct Player {
    /// Held only to keep the stream alive (dropping it stops playback).
    #[allow(dead_code)]
    stream: cpal::Stream,
    cmd_tx: Sender<Command>,
    frames_rendered: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
    /// Packed playback position (song_pos << 16 | patt_num << 8 | row),
    /// refreshed by the audio callback; 0 when nothing is loaded.
    pos: Arc<AtomicU32>,
    /// GUI-visible song tick mirror (C song.tick), refreshed by the audio
    /// callback; used by the keyboard record path for EDx note-delay.
    tick: Arc<AtomicU32>,
    /// live song.speed published by the audio callback (C song.speed is
    /// mutated by the speed effects, so the GUI mirror must follow it)
    speed: Arc<AtomicU32>,
    /// live song.bpm published by the audio callback (C setSyncedReplayerVars
    /// copies the replayer BPM into the editor display every tick)
    bpm: Arc<AtomicU32>,
    /// GUI-visible scope buffer (shared with the engine on the audio thread).
    scopes: crate::scope::SharedScopes,
    /// Shared playback-seconds mirror (C song.playbackSeconds) for the clock
    secs: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// GUI-visible envelope tick mirror
    env: crate::scope::SharedEnv,
    /// GUI-visible per-channel piano snapshot (instr, note).
    piano: crate::scope::SharedPiano,
}

impl Player {
    /// Open the default output device and start a (paused-until-play) stream
    /// at the configured rate: C's setNewAudioSettings opens SDL at
    /// config.audioFreq, and the port keeps the request when the device range
    /// carries it, falling back to the device default the way C's
    /// lastWorkingAudioFreq fallback does when a rate will not open.
    pub fn new(desired_rate: u32) -> Result<Self, String> {
        Self::new_buf(desired_rate, 1024)
    }

    /// Same as `new` but pins the cpal callback buffer to `buffer_samples`:
    /// C's latency radios (RB_GROUP_CONFIG_SOUND_BUFF_SIZE) pick 512/1024/
    /// 2048 through the specialFlags buffsize bits and setNewAudioSettings.
    pub fn new_buf(desired_rate: u32, buffer_samples: u32) -> Result<Self, String> {
        Self::new_dev(desired_rate, buffer_samples, None)
    }

    /// Opens the device whose description name is `device_name` (C's
    /// setNewAudioSettings opens audio.currOutputDevice by SDL device name;
    /// None or an unknown name falls back to the system default like C's
    /// DEFAULT_AUDIO_DEV_STR).
    pub fn new_dev(desired_rate: u32, buffer_samples: u32, device_name: Option<&str>) -> Result<Self, String> {
        let host = cpal::default_host();
        let want: Option<&str> = device_name.filter(|n| !n.is_empty() && *n != " ");
        let device = want
            .and_then(|n| {
                host.devices()
                    .ok()?
                    .into_iter()
                    .find(|d| d.description().map(|s| s.name() == n).unwrap_or(false))
            })
            .or_else(|| host.default_output_device())
            .ok_or_else(|| "no default output device found".to_string())?;
        let supported = device.default_output_config().map_err(|e| format!("default output config: {e}"))?;
        let (stream_config, freq, channels) = Self::cpal_stream_config(&device, &supported, desired_rate, buffer_samples);

        let (cmd_tx, cmd_rx) = channel::<Command>();
        let shared = shared_audio_state();

        let error_callback = audio_error_callback(shared.running.clone());

        // State owned by the audio thread (moved into the callback).
        let mut audio = audio_thread(&shared, cmd_rx, channels, freq);
        let data_callback = move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
            // stall probe: an audio callback longer than 50 ms starves the
            // device buffer and shows up as start/stop lag on the wire
            let t_cb = std::time::Instant::now();
            audio.drain_commands();
            audio.render(data);
            if std::env::var_os("FT2_RECDBG").is_some() && t_cb.elapsed().as_millis() > 50 {
                eprintln!("[recdbg] slow audio callback {}ms", t_cb.elapsed().as_millis());
            }
        };

        let stream = device
            .build_output_stream::<f32, _, _>(stream_config, data_callback, error_callback, None)
            .map_err(|e| format!("build output stream: {e}"))?;

        stream.play().map_err(|e| format!("start stream: {e}"))?;

        Ok(Self {
            stream,
            cmd_tx,
            frames_rendered: shared.frames,
            running: shared.running,
            pos: shared.pos,
            tick: shared.tick,
            speed: shared.speed,
            bpm: shared.bpm,
            scopes: shared.scopes,
            secs: shared.secs,
            env: shared.env,
            piano: shared.piano,
        })
    }

    /// C setupAudio's device probe: prefer the requested rate when the device
    /// supports it; C setupAudio feeds SDL a fixed-size buffer (configAudioBufSize,
    /// the latency radio's 512/1024/2048); PulseAudio's default config
    /// pre-buffers around two seconds, which delays every play/stop
    /// transition at the device, so pin C's size instead of asking
    fn cpal_stream_config(
        device: &cpal::Device,
        supported: &cpal::SupportedStreamConfig,
        desired_rate: u32,
        buffer_samples: u32,
    ) -> (cpal::StreamConfig, u32, usize) {
        let freq = match device.supported_output_configs() {
            Ok(configs) => {
                let mut configs = configs;
                if configs.any(|c| (c.min_sample_rate()..=c.max_sample_rate()).contains(&desired_rate)) {
                    desired_rate
                } else {
                    supported.sample_rate()
                }
            }
            Err(_) => desired_rate,
        };
        let channels = supported.channels() as usize; // u16 -> usize
        let mut stream_config = supported.config();
        stream_config.buffer_size = cpal::BufferSize::Fixed(buffer_samples);
        stream_config.sample_rate = freq; // cpal::SampleRate is a u32 alias
        (stream_config, freq, channels)
    }

    pub fn load(&self, xm_bytes: Vec<u8>) {
        let _ = self.cmd_tx.send(Command::Load(xm_bytes));
    }

    pub fn play(&self) {
        let _ = self.cmd_tx.send(Command::Play { mode: PLAYMODE_SONG, row: 0 });
    }

    /// Start playback in an explicit play mode (song / pattern / ...).
    pub fn play_mode(&self, mode: i8, row: i16) {
        let _ = self.cmd_tx.send(Command::Play { mode, row });
    }

    /// Stop playback; the loaded module stays loaded.
    pub fn stop(&self) {
        let _ = self.cmd_tx.send(Command::Stop);
    }

    /// C pauseAudio()/resumeAudio(): freeze or resume the playback device
    pub fn pause(&self, on: bool) {
        let _ = self.cmd_tx.send(Command::Pause { on });
    }

    /// Advance the scope state by one GUI frame (C's 64 Hz scope thread).
    pub fn scope_advance(&self, dt_secs: f64) {
        let _ = self.cmd_tx.send(Command::ScopeAdvance {
            dt_ms: (dt_secs * 1000.0) as u32,
        });
    }

    /// The shared scope buffer for GUI drawing.
    pub fn scopes(&self) -> crate::scope::SharedScopes {
        self.scopes.clone()
    }

    /// GUI mirrors its selected instrument/sample into the scope state so the
    /// audio thread can run C's trigger-time curSmpChannel match.
    /// C drawPlaybackTime source: song.playbackSeconds (frozen while stopped)
    pub fn playback_seconds(&self) -> u32 {
        self.secs.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn env(&self) -> crate::scope::SharedEnv {
        self.env.clone()
    }

    pub fn set_mute(&self, ch: u8, off: bool) {
        let _ = self.cmd_tx.send(Command::SetMute { ch, off });
    }

    /// C midiInControlChange / midiInPitchBendChange channel sync
    pub fn midi_chans(&self, vib: [u16; 32], pitch: [i16; 32]) {
        let _ = self.cmd_tx.send(Command::MidiChans { vib, pitch });
    }

    /// C keyOffTab release path: cut one channel's live voice (ft2_replayer.c:415)
    pub fn key_off(&self, ch: u8) {
        let _ = self.cmd_tx.send(Command::KeyOff { ch });
    }

    pub fn set_gui_selection(&self, instr: u8, smp: u8) {
        if let Ok(mut sc) = self.scopes.lock() {
            sc.gui_cur_instr = instr;
            sc.gui_cur_smp = smp;
        }
    }

    /// Per-channel piano snapshot (instr, note) shared with the GUI.
    pub fn piano(&self) -> crate::scope::SharedPiano {
        self.piano.clone()
    }

    /// Jump the playback head to a song position / row.
    pub fn seek(&self, song_pos: i16, row: i16) {
        let _ = self.cmd_tx.send(Command::Seek { song_pos, row });
    }

    /// Overwrite one pattern cell on the audio thread (GUI editor).
    pub fn edit(&self, patt: u16, row: u16, ch: u8, cell: crate::data::PatternNote) {
        let _ = self.cmd_tx.send(Command::Edit { patt, row, ch, cell });
    }

    /// Replace one instrument on the audio thread (GUI instrument editor).
    pub fn sync_instr(&self, idx: u8, ins: &crate::data::Instrument) {
        let _ = self.cmd_tx.send(Command::SyncInstr { idx, ins: Box::new(ins.clone()) });
    }

    /// Push GUI song-level edits (pos editor nudges, BPM/speed) to the audio thread.
    pub fn song_edits(&self, m: &crate::data::Module) {
        let _ = self.cmd_tx.send(Command::SongEdits {
            orders: m.song.orders.to_vec(),
            song_length: m.song.song_length,
            song_loop_start: m.song.song_loop_start,
            bpm: m.song.bpm,
            speed: m.song.speed,
            initial_speed: m.song.initial_speed,
            num_channels: m.song.num_channels,
        });
    }

    /// Replace one pattern on the audio thread (length nudges, expand/shrink).
    /// Push config-screen values to the engine on the audio thread.
    pub fn config_apply(&self, interp: u8, amp: u8, master_vol: u16, bit_depth32: bool, vol_ramp: bool, precise_bpm: bool) {
        let _ = self.cmd_tx.send(Command::Config {
            interp,
            amp,
            master_vol,
            bit_depth32,
            vol_ramp,
            precise_bpm,
        });
    }

    pub fn pattern_edit(&self, patt: u16, num_rows: i16, notes: Vec<crate::data::PatternNote>) {
        let _ = self.cmd_tx.send(Command::PatternEdit { patt, num_rows, notes });
    }

    /// Current position as (song_pos, pattern, row), or None when idle.
    /// Live song.speed as the audio callback last published it (0 = nothing
    /// published yet); the GUI mirrors it so song-edit pushes never stomp a
    /// running speed effect with a stale module copy
    pub fn live_speed(&self) -> u16 {
        self.speed.load(Ordering::Relaxed) as u16
    }

    /// Live song.bpm as the replayer last ran it (C setSyncedReplayerVars
    /// ft2_replayer.c:3475 keeps editor.BPM in step with the live song)
    pub fn live_bpm(&self) -> u16 {
        self.bpm.load(Ordering::Relaxed) as u16
    }

    pub fn position(&self) -> Option<(u16, u8, u8)> {
        let p = self.pos.load(Ordering::Relaxed);
        if p == 0 {
            return None;
        }
        Some(((p >> 16) as u16, ((p >> 8) & 0xFF) as u8, (p & 0xFF) as u8))
    }

    /// Current song tick (C song.tick), mirrored from the audio callback.
    pub fn tick(&self) -> u16 {
        self.tick.load(Ordering::Relaxed) as u16
    }

    /// C song.row write (pattern-jump keys while playing): move the row
    /// without resetting the tick.
    pub fn set_song_row(&self, row: u16) {
        let _ = self.cmd_tx.send(Command::SetSongRow { row });
    }

    /// C smpEdStop: kill all active voices (sample editor Stop button).
    pub fn stop_voices(&self) {
        let _ = self.cmd_tx.send(Command::StopVoices);
    }

    /// C zapSong: reset the engine's song copy (the GUI display copy is
    /// zapped separately in Ft2App::zap_song).
    pub fn zap_song(&self) {
        let _ = self.cmd_tx.send(Command::ZapSong);
    }

    /// C playSample/playRange: preview a sample on a channel.
    pub fn play_sample(&self, ch: u8, ins: u8, smp: u8, note: u8, offset: i32, length: i32) {
        let _ = self.cmd_tx.send(Command::PlaySample {
            ch,
            ins,
            smp,
            note,
            offset,
            length,
        });
    }

    /// C playTone (jam variant): trigger a live voice on a channel from the
    /// GUI keyboard record path.
    pub fn play_tone(&self, ch: u8, ins: u8, note: u8, vol: i8) {
        let _ = self.cmd_tx.send(Command::PlayTone { ch, ins, note, vol });
    }

    pub fn quit(&self) {
        let _ = self.cmd_tx.send(Command::Quit);
    }

    /// Total frames rendered by the audio callback so far.
    pub fn frames_rendered(&self) -> u64 {
        self.frames_rendered.load(Ordering::Relaxed)
    }

    /// False once an audio error occurred or the callback was told to quit.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }
}
/// The audio thread's private state: everything the cpal callback owns.
struct AudioThread {
    cmd_rx: std::sync::mpsc::Receiver<Command>,
    run_data: Arc<AtomicBool>,
    engine: Option<Engine>,
    freq: u32,
    cb_scopes: crate::scope::SharedScopes,
    p_secs: Arc<AtomicU32>,
    cb_piano: crate::scope::SharedPiano,
    cb_env: crate::scope::SharedEnv,
    fr: Arc<AtomicU64>,
    pos_c: Arc<AtomicU32>,
    tick_c: Arc<AtomicU32>,
    speed_c: Arc<AtomicU32>,
    bpm_c: Arc<AtomicU32>,
    channels: usize,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    last_sp: bool,
}

impl AudioThread {
    /// 1) drain control commands until the channel is empty or disconnected
    fn drain_commands(&mut self) {
        loop {
            match self.cmd_rx.try_recv() {
                Ok(cmd) => self.handle_cmd(cmd),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.run_data.store(false, Ordering::Relaxed);
                    break;
                }
            }
        }
    }

    fn handle_cmd(&mut self, cmd: Command) {
        match cmd {
            Command::Load(bytes) => self.cmd_load(bytes),
            Command::Play { mode, row } => self.cmd_play(mode, row),
            Command::MidiChans { vib, pitch } => self.cmd_midi_chans(vib, pitch),
            Command::KeyOff { ch } => {
                if let Some(e) = self.engine.as_mut() {
                    e.key_off(ch as usize);
                }
            }
            Command::SetMute { ch, off } => self.cmd_set_mute(ch, off),
            Command::SongEdits { .. } => self.cmd_song_edits(&cmd),
            Command::PatternEdit { patt, num_rows, notes } => self.cmd_pattern_edit(patt, num_rows, notes),
            Command::SyncInstr { idx, ins } => self.cmd_sync_instr(idx, ins),
            Command::Config {
                interp,
                amp,
                master_vol,
                bit_depth32,
                vol_ramp,
                precise_bpm,
            } => self.cmd_config(interp, amp, master_vol, bit_depth32, vol_ramp, precise_bpm),
            Command::Edit { patt, row, ch, cell } => self.cmd_edit(patt, row, ch, cell),
            _ => {
                if matches!(
                    cmd,
                    Command::Stop | Command::Seek { .. } | Command::SetSongRow { .. } | Command::StopVoices | Command::Pause { .. } | Command::ZapSong
                ) {
                    self.cmd_transport(cmd);
                } else {
                    self.cmd_engine_simple(cmd);
                }
            }
        }
    }

    /// Transport commands: stop, seek, song row, voice kill, pause, zap.
    fn cmd_transport(&mut self, cmd: Command) {
        match cmd {
            Command::Stop => {
                recdbg("recv Stop");
                if let Some(e) = self.engine.as_mut() {
                    e.stop_playing();
                }
            }
            Command::Seek { song_pos, row } => {
                if let Some(e) = self.engine.as_mut() {
                    e.set_song_pos(song_pos, row, true);
                    // C setNewSongPos FT2 fix (ft2_replayer.c:3271): a seek
                    // while the song sits stopped at speed 0 restarts the
                    // initial speed
                    if e.module.song.speed == 0 {
                        e.module.song.speed = e.module.song.initial_speed;
                    }
                }
            }
            Command::SetSongRow { row } => {
                if let Some(e) = self.engine.as_mut() {
                    e.module.song.row = row as i16;
                }
            }
            Command::StopVoices => {
                if let Some(e) = self.engine.as_mut() {
                    e.stop_voices();
                }
            }
            Command::Pause { on } => {
                if let Some(e) = self.engine.as_mut() {
                    if on {
                        // C pauseAudio purges the voices on every pause
                        // call, nested ones included
                        e.stop_voices();
                    }
                    e.device_paused = on;
                }
            }
            Command::ZapSong => {
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] ZapSong received");
                }
                if let Some(e) = self.engine.as_mut() {
                    e.zap_song();
                }
            }
            _ => {}
        }
    }

    fn cmd_load(&mut self, bytes: Vec<u8>) {
        match load_module_auto(&bytes) {
            Ok(module) => {
                let freq = self.freq;
                let eng = self.engine.get_or_insert_with(|| Engine::new(freq));
                eng.attach_scopes(self.cb_scopes.clone());
                eng.attach_secs(self.p_secs.clone());
                eng.attach_piano(self.cb_piano.clone());
                eng.attach_env(self.cb_env.clone());
                eng.load_module(module);
            }
            Err(err) => eprintln!("XM load error: {err}"),
        }
    }

    fn cmd_play(&mut self, mode: i8, row: i16) {
        recdbg("recv Play");
        if let Some(e) = self.engine.as_mut() {
            e.start_playing(mode, row);
        }
    }

    /// Voice/scope commands: sample preview, jam tone, scope advance, quit.
    fn cmd_engine_simple(&mut self, cmd: Command) {
        match cmd {
            Command::PlaySample {
                ch,
                ins,
                smp,
                note,
                offset,
                length,
            } => {
                if let Some(e) = self.engine.as_mut() {
                    e.play_sample(ch, ins, smp, note, offset, length);
                }
            }
            Command::PlayTone { ch, ins, note, vol } => self.cmd_play_tone(ch, ins, note, vol),
            Command::ScopeAdvance { dt_ms } => {
                if let Some(e) = self.engine.as_mut() {
                    e.scope_advance_elapsed(dt_ms as f64 / 1000.0);
                }
            }
            Command::Quit => self.run_data.store(false, Ordering::Relaxed),
            _ => {}
        }
    }

    fn cmd_play_tone(&mut self, ch: u8, ins: u8, note: u8, vol: i8) {
        if let Some(e) = self.engine.as_mut() {
            e.play_tone(ch, ins, note, vol);
        }
    }

    fn cmd_midi_chans(&mut self, vib: [u16; 32], pitch: [i16; 32]) {
        if let Some(e) = self.engine.as_mut() {
            for k in 0..32 {
                if let Some(ch) = e.channels.get_mut(k) {
                    ch.midi_vib_depth = vib[k];
                    ch.midi_pitch = pitch[k];
                }
            }
        }
    }

    fn cmd_set_mute(&mut self, ch: u8, off: bool) {
        if let Some(e) = self.engine.as_mut() {
            if let Some(c) = e.channels.get_mut(ch as usize) {
                c.channel_off = off;
                if off {
                    // C setChannelMute: silence immediately
                    c.efx = 0;
                    c.efx_data = 0;
                    c.real_vol = 0;
                    c.out_vol = 0;
                    c.old_vol = 0;
                }
            }
        }
    }

    fn cmd_song_edits(&mut self, cmd: &Command) {
        if let Command::SongEdits {
            orders,
            song_length,
            song_loop_start,
            bpm,
            speed,
            initial_speed,
            num_channels,
        } = cmd
        {
            if let Some(e) = self.engine.as_mut() {
                if let Ok(o) = orders.as_slice().try_into() {
                    e.module.song.orders = o;
                }
                e.module.song.song_length = *song_length;
                e.module.song.song_loop_start = *song_loop_start;
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] recv SongEdits loop_start={song_loop_start} len={song_length}");
                }
                e.module.song.bpm = *bpm;
                e.module.song.speed = *speed;
                e.module.song.initial_speed = *initial_speed;
                e.module.song.num_channels = *num_channels;
                e.set_mixer_bpm(*bpm);
            }
        }
    }

    fn cmd_pattern_edit(&mut self, patt: u16, num_rows: i16, notes: Vec<crate::data::PatternNote>) {
        if let Some(e) = self.engine.as_mut() {
            let idx = patt as usize;
            if let Some(slot) = e.module.patterns.get_mut(idx) {
                // a freed slot (post-Zap) is re-allocated
                // zero-filled here, mirroring C's
                // allocatePattern on the replayer side
                match slot {
                    Some(p) => {
                        p.num_rows = num_rows as usize;
                        p.notes = notes;
                    }
                    None => {
                        *slot = Some(crate::data::Pattern {
                            num_rows: num_rows as usize,
                            notes,
                        });
                    }
                }
            }
            if idx < e.module.pattern_num_rows.len() {
                e.module.pattern_num_rows[idx] = num_rows;
            }
        }
    }

    fn cmd_sync_instr(&mut self, idx: u8, ins: Box<crate::data::Instrument>) {
        if let Some(e) = self.engine.as_mut() {
            if (idx as usize) < e.module.instruments.len() {
                e.module.instruments[idx as usize] = Some(*ins);
            }
        }
    }

    fn cmd_config(&mut self, interp: u8, amp: u8, master_vol: u16, bit_depth32: bool, vol_ramp: bool, precise_bpm: bool) {
        if let Some(e) = self.engine.as_mut() {
            e.set_interpolation(interp);
            // float device stream: C's float-scaling branch
            let _ = bit_depth32;
            e.set_audio_amp(amp, master_vol, true);
            e.set_volume_ramping(vol_ramp);
            e.precise_bpm = precise_bpm;
        }
    }

    fn cmd_edit(&mut self, patt: u16, row: u16, ch: u8, cell: crate::data::PatternNote) {
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!("[recdbg] recv Edit patt={patt} row={row} ch={ch}");
        }
        if let Some(e) = self.engine.as_mut() {
            match e.module.patterns.get_mut(patt as usize) {
                Some(Some(p)) => {
                    let idx = (row as usize) * crate::consts::MAX_CHANNELS + ch as usize;
                    if idx < p.notes.len() {
                        p.notes[idx] = cell;
                        if std::env::var_os("FT2_RECDBG").is_some() {
                            eprintln!("[recdbg] engine edit patt={patt} row={row} ch={ch} note={}", cell.note);
                        }
                    } else if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] engine edit idx OOB patt={patt} idx={idx} len={}", p.notes.len());
                    }
                }
                Some(None) => {
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] engine slot {patt} None");
                    }
                }
                None => {
                    if std::env::var_os("FT2_RECDBG").is_some() {
                        eprintln!("[recdbg] engine patterns OOB patt={patt} len={}", e.module.patterns.len());
                    }
                }
            }
        } else if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!("[recdbg] engine None at Edit");
        }
    }

    /// Step 2 renders into the (interleaved) output buffer and step 3 maps
    /// the stereo scratch onto the device channel layout.
    fn render(&mut self, data: &mut [f32]) {
        let channels = self.channels;
        let frames = data.len() / channels.max(1);
        let mut played = false;

        if let Some(e) = self.engine.as_mut() {
            if self.scratch_l.len() < frames {
                self.scratch_l.resize(frames, 0.0);
                self.scratch_r.resize(frames, 0.0);
            }
            let mut pos = 0usize;
            while pos < frames {
                let n = (frames - pos).min(CHUNK);
                e.render_stereo(&mut self.scratch_l[pos..pos + n], &mut self.scratch_r[pos..pos + n]);
                pos += n;
            }
            played = true;
            self.fr.fetch_add(frames as u64, Ordering::Relaxed);
            let (sp, pn, row) = e.position();
            self.pos_c.store(((sp as u32) << 16) | ((pn as u32) << 8) | (row as u32), Ordering::Relaxed);
            self.tick_c.store(e.module.song.tick as u32, Ordering::Relaxed);
            self.speed_c.store(e.module.song.speed as u32, Ordering::Relaxed);
            self.bpm_c.store(e.module.song.bpm as u32, Ordering::Relaxed);
        }
        if let Some(e) = self.engine.as_ref() {
            if e.song_playing != self.last_sp {
                recdbg(&format!("engine song_playing -> {}", e.song_playing));
                self.last_sp = e.song_playing;
            }
        }

        if played {
            map_channels(data, &self.scratch_l, &self.scratch_r, channels, frames);
        } else {
            for s in data.iter_mut() {
                *s = 0.0;
            }
        }
    }
}

/// The state shared between the GUI thread and the audio callback.
struct SharedAudioState {
    running: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    pos: Arc<AtomicU32>,
    tick: Arc<AtomicU32>,
    speed: Arc<AtomicU32>,
    bpm: Arc<AtomicU32>,
    scopes: crate::scope::SharedScopes,
    secs: Arc<std::sync::atomic::AtomicU32>,
    piano: crate::scope::SharedPiano,
    env: crate::scope::SharedEnv,
}

fn shared_audio_state() -> SharedAudioState {
    SharedAudioState {
        running: Arc::new(AtomicBool::new(true)),
        frames: Arc::new(AtomicU64::new(0)),
        pos: Arc::new(AtomicU32::new(0)),
        tick: Arc::new(AtomicU32::new(0)),
        speed: Arc::new(AtomicU32::new(0)),
        bpm: Arc::new(AtomicU32::new(0)),
        scopes: std::sync::Arc::new(std::sync::Mutex::new(crate::scope::Scopes::new(8))),
        secs: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
        piano: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        env: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
    }
}

/// State owned by the audio thread (moved into the callback).
fn audio_thread(shared: &SharedAudioState, cmd_rx: std::sync::mpsc::Receiver<Command>, channels: usize, freq: u32) -> AudioThread {
    AudioThread {
        cmd_rx,
        run_data: shared.running.clone(),
        engine: None,
        freq,
        cb_scopes: shared.scopes.clone(),
        p_secs: shared.secs.clone(),
        cb_piano: shared.piano.clone(),
        cb_env: shared.env.clone(),
        fr: shared.frames.clone(),
        pos_c: shared.pos.clone(),
        tick_c: shared.tick.clone(),
        speed_c: shared.speed.clone(),
        bpm_c: shared.bpm.clone(),
        channels,
        scratch_l: Vec::new(),
        scratch_r: Vec::new(),
        last_sp: false,
    }
}

fn audio_error_callback(run_err: Arc<AtomicBool>) -> impl Fn(cpal::Error) {
    move |e: cpal::Error| {
        eprintln!("audio stream error: {e}");
        run_err.store(false, Ordering::Relaxed);
    }
}

/// Map the stereo scratch onto the device channel layout (mono sums, >2ch
/// places the pair at the front of the frame).
fn map_channels(data: &mut [f32], scratch_l: &[f32], scratch_r: &[f32], channels: usize, frames: usize) {
    match channels {
        0 => {}
        1 => {
            for i in 0..frames {
                data[i] = (scratch_l[i] + scratch_r[i]) * 0.5;
            }
        }
        2 => {
            for i in 0..frames {
                data[2 * i] = scratch_l[i];
                data[2 * i + 1] = scratch_r[i];
            }
        }
        _ => {
            for s in data.iter_mut() {
                *s = 0.0;
            }
            for i in 0..frames {
                data[channels * i] = scratch_l[i];
                if channels > 1 {
                    data[channels * i + 1] = scratch_r[i];
                }
            }
        }
    }
}

#[cfg(test)]
mod edit_cmd_tests {
    use super::*;

    #[test]
    fn edit_command_reaches_the_engine_handler() {
        let Ok(player) = Player::new(48000) else {
            eprintln!("[recdbg] no audio device, skipping");
            return;
        };
        let Some(data) = crate::test_module_bytes() else {
            eprintln!("[recdbg] no test module, skipping");
            return;
        };
        player.load(data);
        std::thread::sleep(std::time::Duration::from_millis(400));
        player.play_mode(crate::consts::PLAYMODE_SONG, 0);
        std::thread::sleep(std::time::Duration::from_millis(300));
        // zap frees every engine pattern slot; the GUI re-creates it on the
        // next frame (allocatePattern) and pushes it back - edits must land
        // after that roundtrip
        player.zap_song();
        std::thread::sleep(std::time::Duration::from_millis(100));
        player.pattern_edit(0, 64, vec![crate::data::PatternNote::default(); 64 * crate::consts::MAX_CHANNELS]);
        std::thread::sleep(std::time::Duration::from_millis(100));
        player.edit(
            0,
            5,
            0,
            crate::data::PatternNote {
                note: 60,
                instr: 1,
                ..Default::default()
            },
        );
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
}
