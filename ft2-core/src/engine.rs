//! The engine: owns the module, channels, voices, mix buffers and all audio /
//! replayer timing state. The replayer and mixer are implemented as `impl
//! Engine` blocks in their own modules.

use crate::consts::*;
use crate::data::{Channel, Module};
use crate::mixer::voice::Voice;
use crate::tables::{calc_log_table, calc_panning_table};

const FT2_MIX_FRAC_SCALE: f64 = 65536.0;
const FT2_MID_C_RATE: f64 = 8363.0;
const FT2_MID_C_AMIGA_PERIOD: f64 = 1712.0;

/// Maximum samples mixed per render call (generous headroom for audio
/// callback buffers).
const MAX_RENDER_SAMPLES: usize = 16384;

pub struct Engine {
    // --- module + playback state ---
    pub module: Module,
    pub channels: Vec<Channel>,
    pub voices: Vec<Voice>,

    // --- playback control ---
    pub play_mode: i8,
    pub song_playing: bool,
    pub music_paused: bool,
    /// C pauseAudio(): the playback device is frozen (live sampling)
    pub device_paused: bool,
    /// The GUI bank-selected sample pinned for the next play_tone voice:
    /// the user expects the small-bank pick to sound, C maps via the LUT
    pub tone_sample_override: Option<u8>,
    /// Set when song playback reaches the end (loop start) during WAV render.
    pub wav_reached_end: bool,
    /// Bxx position-jump overflowed the order list.
    pub bxx_overflow: bool,
    /// Stop de-click: samples left of the fade applied when the song stops
    /// (render_stereo consume loop scales the wire down, then kills voices).
    pub(crate) stop_fade: u32,
    /// True from stop_playing until the next start: the post-fade wire is
    /// clamped to silence so no stray write can resurrect audio after the
    /// voices are dead (the stop-click burst)
    pub(crate) stop_silent: bool,
    /// Total samples of the stop de-click fade (~100 ms at 48 kHz): long enough
    /// that whatever still rings at fade end is scaled down inside the ramp
    /// instead of being hard-killed mid-wave (the audible stop click).
    pub(crate) stop_fade_total: u32,

    // --- audio config ---
    pub audio_freq: u32,
    pub interpolation: u8,
    pub volume_ramping: bool,
    pub precise_bpm: bool,
    pub(crate) boost_level: u8,
    pub(crate) master_vol: u16,
    pub(crate) bit_depth_32: bool,
    pub(crate) f_audio_normalize_mul: f32,

    // --- replayer-derived vars (calc_replayer_vars) ---
    pub(crate) frequency_mul_factor: u32,
    /// ft2-clone scope thread state (scopes/ft2_scopes.c), shared with the GUI.
    pub scopes: crate::scope::SharedScopes,
    /// Shared C song.playbackSeconds mirror for the status-bar clock
    pub(crate) secs: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Per-channel envelope tick mirror (instrument editor live line)
    pub env_mirrors: crate::scope::SharedEnv,
    /// Per-channel piano snapshot mirrored to the GUI (C chSyncData).
    pub piano_notes: crate::scope::SharedPiano,
    pub(crate) d_scope_delta_mul: f64,
    pub(crate) d_scope_draw_delta_mul: f64,
    pub(crate) frequency_div_factor: u32,
    pub(crate) delta_mul: f64,
    pub(crate) log_tab: Vec<u32>,
    pub(crate) song_tick_duration_56fp: Vec<u64>,

    // --- tick timing ---
    pub(crate) tick_sample_counter: i32,
    pub(crate) tick_sample_counter_frac: u64,
    pub(crate) samples_per_tick_int: u32,
    pub(crate) samples_per_tick_frac: u64,
    pub(crate) samples_per_tick_int_tab: Vec<u32>,
    pub(crate) samples_per_tick_frac_tab: Vec<u64>,
    pub(crate) quick_vol_ramp_samples: u32,
    pub(crate) f_quick_vol_ramp_samples_mul: f32,
    pub(crate) f_samples_per_tick_int_mul: f32,

    // --- buffers ---
    pub(crate) mix_buffer_l: Vec<f32>,
    pub(crate) mix_buffer_r: Vec<f32>,
    pub(crate) panning_table: Vec<f32>,
}

static TL_FILE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);
static OUT_FILE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);
/// FT2_OUTDUMP standing probe: records the post-fade engine samples from the
/// stop command onward so engine-vs-wire divergences can be told apart.
static OUT_ARM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// samples still to dump after the fade ends (catches post-fade writes)
static OUT_POST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CT_FILE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

impl Engine {
    /// Create an engine at the given output sample rate (empty module).
    pub fn new(audio_freq: u32) -> Self {
        let mut engine = Self {
            module: Module::new_empty(),
            channels: (0..MAX_CHANNELS).map(|_| Channel::new()).collect(),
            voices: (0..(MAX_CHANNELS * 2)).map(|_| Voice::new()).collect(),
            play_mode: PLAYMODE_IDLE,
            song_playing: false,
            music_paused: false,
            device_paused: false,
            tone_sample_override: None,
            wav_reached_end: false,
            bxx_overflow: false,
            stop_fade: 0,
            stop_silent: false,
            stop_fade_total: 4800,
            audio_freq,
            interpolation: INTERPOLATION_SINC8, // ft2-clone default (sinc, 8 point)
            volume_ramping: true,
            precise_bpm: false,
            boost_level: 10, // ft2-clone default (config.boostLevel)
            master_vol: 256,
            bit_depth_32: true,
            f_audio_normalize_mul: 1.0,
            frequency_mul_factor: 0,
            scopes: std::sync::Arc::new(std::sync::Mutex::new(crate::scope::Scopes::new(8))),
            piano_notes: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            env_mirrors: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            secs: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            d_scope_delta_mul: 0.0,
            d_scope_draw_delta_mul: 0.0,
            frequency_div_factor: 0,
            delta_mul: 1.0,
            log_tab: Vec::new(),
            song_tick_duration_56fp: vec![0; (MAX_BPM - MIN_BPM + 1) as usize],
            tick_sample_counter: 0,
            tick_sample_counter_frac: 0,
            samples_per_tick_int: 0,
            samples_per_tick_frac: 0,
            samples_per_tick_int_tab: vec![0; (MAX_BPM - MIN_BPM + 1) as usize],
            samples_per_tick_frac_tab: vec![0; (MAX_BPM - MIN_BPM + 1) as usize],
            quick_vol_ramp_samples: 0,
            f_quick_vol_ramp_samples_mul: 0.0,
            f_samples_per_tick_int_mul: 0.0,
            mix_buffer_l: vec![0.0; MAX_RENDER_SAMPLES],
            mix_buffer_r: vec![0.0; MAX_RENDER_SAMPLES],
            panning_table: Vec::new(),
        };

        engine.init_replayer_tables(audio_freq);
        engine
    }

    /// Post-literal init: log/panning tables, replayer misc + vars, audio
    /// amp (cpal device stream is float32: C's float-stream branch uses the
    /// multiplier without the 16-bit 32768 factor) and mixer bpm.
    fn init_replayer_tables(&mut self, audio_freq: u32) {
        self.log_tab = calc_log_table();
        self.panning_table = calc_panning_table();
        self.calc_misc_replayer_vars();
        self.set_audio_amp(self.boost_level, self.master_vol, true);
        self.calc_replayer_vars(FT2_REF_AUDIO_RATE, audio_freq as i32);
        self.set_mixer_bpm(self.module.song.bpm);
    }

    /// Load a module (replaces the current one) and reset playback state.
    /// Hand the GUI-visible scope buffer to the engine (called on load).
    pub fn attach_secs(&mut self, secs: std::sync::Arc<std::sync::atomic::AtomicU32>) {
        self.secs = secs;
    }

    pub fn attach_scopes(&mut self, scopes: crate::scope::SharedScopes) {
        self.scopes = scopes;
    }

    pub fn attach_piano(&mut self, piano: crate::scope::SharedPiano) {
        self.piano_notes = piano;
    }

    pub fn attach_env(&mut self, env: crate::scope::SharedEnv) {
        self.env_mirrors = env;
    }

    /// C ft2_audio.c:828-850: push per-channel (instr, piano note) after each
    /// tick; the note gate is songPlaying && CF_UPDATE_PERIOD && !keyOff.
    fn update_piano_snapshot(&self) {
        let shared = self.piano_notes.clone();
        let env_shared = self.env_mirrors.clone();
        let mut v = match shared.lock() {
            Ok(v) => v,
            Err(_) => return,
        };
        let mut ev = env_shared.lock().ok();
        if let Some(ev) = ev.as_deref_mut() {
            ev.clear();
        }
        v.clear();
        let linear = self.module.linear_periods;
        for ch in self.channels.iter().take(self.module.song.num_channels) {
            let mut note = 255u8;
            if self.song_playing && (ch.tmp_status & CF_UPDATE_PERIOD) != 0 && !ch.key_off {
                let n = crate::replayer::get_piano_key(ch.final_period as i32, ch.finetune, ch.relative_note, linear);
                if (0..=95).contains(&n) {
                    note = n as u8;
                }
            }
            v.push((ch.instr_num, note));
            if let Some(ev) = ev.as_deref_mut() {
                ev.push((ch.instr_num, ch.vol_env_tick, ch.pan_env_tick));
            }
        }
    }

    /// Advance the scope state by elapsed seconds at ft2-clone's 64 Hz scope
    /// thread rate (C updateScopes driven by hpc_SetDurationInHz(SCOPE_HZ)).
    pub fn scope_advance_elapsed(&mut self, dt: f64) {
        if let Ok(mut sc) = self.scopes.lock() {
            sc.acc += dt;
            let step = 1.0 / crate::scope::SCOPE_HZ;
            while sc.acc >= step {
                sc.acc -= step;
                for i in 0..sc.ch.len() {
                    crate::scope::advance_one(&mut sc.ch[i]);
                }
            }
        }
    }

    pub fn load_module(&mut self, module: Module) {
        // scope buffer follows the loaded module's channel count
        if let Ok(mut sc) = self.scopes.lock() {
            sc.ch.clear();
            sc.ch.extend((0..32).map(|_| crate::scope::ScopeCh::default()));
            sc.num_channels = module.song.num_channels;
            sc.acc = 0.0;
        }
        self.module = module;
        self.play_mode = PLAYMODE_IDLE;
        self.song_playing = false;
        self.music_paused = false;
        self.wav_reached_end = false;
        self.bxx_overflow = false;
        self.reset_channels();
        self.stop_voices();
        self.set_mixer_bpm(self.module.song.bpm);
        self.module.song.tick = 1;
        self.module.song.song_pos = 0;
        self.module.song.patt_num = self.module.song.orders[0] as i16;
        let patt = (self.module.song.patt_num as usize) & 0xFF;
        self.module.song.curr_num_rows = self.module.pattern_num_rows[patt];
        self.tick_sample_counter = 0;
        self.tick_sample_counter_frac = 0;
    }

    // ------------------------------------------------------------------
    // config setters
    // ------------------------------------------------------------------

    pub fn set_audio_amp(&mut self, amp: u8, master_vol: u16, bit_depth_32: bool) {
        let amp = (amp as i32).clamp(1, 32);
        let master_vol = (master_vol as i32).clamp(0, 256);
        let mut f_amp = (amp * master_vol) as f32 / (32.0 * 256.0);
        if !bit_depth_32 {
            f_amp *= 32768.0;
        }
        self.f_audio_normalize_mul = f_amp;
        self.boost_level = amp as u8;
        self.master_vol = master_vol as u16;
        self.bit_depth_32 = bit_depth_32;
    }

    pub fn set_interpolation(&mut self, interpolation: u8) {
        self.interpolation = interpolation;
    }

    pub fn set_volume_ramping(&mut self, on: bool) {
        self.volume_ramping = on;
    }

    /// Reference FT2 rate for WAV rendering (up to 48kHz). Live mode uses
    /// FT2_REF_AUDIO_RATE (44100).
    pub fn set_reference_freq(&mut self, reference_ft2_audio_freq: i32, audio_freq: i32) {
        self.calc_replayer_vars(reference_ft2_audio_freq, audio_freq);
        self.set_mixer_bpm(self.module.song.bpm);
    }

    // ------------------------------------------------------------------
    // derived-variable computation
    // ------------------------------------------------------------------

    pub fn calc_misc_replayer_vars(&mut self) {
        // logTab[i] = round(16777216 * exp2(i / 768))
        for (i, t) in self.log_tab.iter_mut().enumerate() {
            *t = (16777216.0 * (2.0f64).powf(i as f64 * (1.0 / 768.0))).round() as u32;
        }
    }

    pub fn calc_replayer_vars(&mut self, reference_ft2_audio_freq: i32, audio_freq: i32) {
        assert!(audio_freq > 0);

        let mut reference_ft2_audio_freq = reference_ft2_audio_freq;
        if reference_ft2_audio_freq > 48000 {
            reference_ft2_audio_freq = 48000;
        }
        let d_ref_freq = reference_ft2_audio_freq as f64;
        let audio_freq_f = audio_freq as f64;

        self.frequency_mul_factor = (256.0 * FT2_MIX_FRAC_SCALE / d_ref_freq * FT2_MID_C_RATE).round() as u32;
        self.frequency_div_factor = (FT2_MIX_FRAC_SCALE * FT2_MID_C_AMIGA_PERIOD / d_ref_freq * FT2_MID_C_RATE).round() as u32;
        self.delta_mul = ((MIXER_FRAC_SCALE as f64 / FT2_MIX_FRAC_SCALE) * d_ref_freq) / audio_freq_f;
        // scope deltas (ft2_replayer.c:465-466): SCOPE_FRAC_SCALE is 2^32
        // while FT2_MIX_FRAC_SCALE is 65536, so the ratio scales the reference
        // frequency up before dividing by SCOPE_HZ / (FT2_MID_C_RATE/2)
        let scope_frac_over_mix = 4294967296.0f64 / FT2_MIX_FRAC_SCALE;
        self.d_scope_delta_mul = (scope_frac_over_mix * d_ref_freq) / 64.0;
        self.d_scope_draw_delta_mul = (scope_frac_over_mix * d_ref_freq) / (FT2_MID_C_RATE / 2.0);

        let d_quick_vol_ramp_samples = reference_ft2_audio_freq as f64 / (reference_ft2_audio_freq / 200) as f64;
        self.quick_vol_ramp_samples = (audio_freq_f / d_quick_vol_ramp_samples).round() as u32;
        self.f_quick_vol_ramp_samples_mul = 1.0 / self.quick_vol_ramp_samples as f32;

        for bpm in MIN_BPM..=MAX_BPM {
            let d_ft2_bpm_hz = if self.precise_bpm {
                bpm as f64 / 2.5
            } else {
                let ref_f = reference_ft2_audio_freq as i64;
                let ft2_samples_per_tick = ((ref_f << 1) + (ref_f >> 1)) / bpm as i64;
                reference_ft2_audio_freq as f64 / ft2_samples_per_tick as f64
            };

            // ft2-clone builds with -ffast-math, which re-associates the
            // division chain audioFreq / (refFreq / spt) into
            // (audioFreq * spt) / refFreq; the double results differ in the
            // last bits and shift the per-tick fractional accumulation
            // crossings, so mirror the re-associated form here.
            let d_samples_per_tick = if self.precise_bpm {
                audio_freq_f / d_ft2_bpm_hz
            } else {
                let ref_f = reference_ft2_audio_freq as i64;
                let ft2_spt = ((ref_f << 1) + (ref_f >> 1)) / bpm as i64;
                (audio_freq_f * ft2_spt as f64) / ref_f as f64
            };
            let d_spt_int = d_samples_per_tick.floor();
            let d_spt_frac = d_samples_per_tick - d_spt_int;

            let i = (bpm - MIN_BPM) as usize;
            self.samples_per_tick_int_tab[i] = d_spt_int as u32;
            self.samples_per_tick_frac_tab[i] = (d_spt_frac * BPM_FRAC_SCALE as f64) as u64;
            self.song_tick_duration_56fp[i] = ((1.0 / d_ft2_bpm_hz) * (1u64 << 56) as f64).round() as u64;
        }
    }

    pub fn set_mixer_bpm(&mut self, bpm: u16) {
        if bpm < MIN_BPM as u16 || bpm > MAX_BPM as u16 {
            return;
        }
        let i = (bpm - MIN_BPM as u16) as usize;
        self.samples_per_tick_int = self.samples_per_tick_int_tab[i];
        self.samples_per_tick_frac = self.samples_per_tick_frac_tab[i];
        self.f_samples_per_tick_int_mul = 1.0 / self.samples_per_tick_int as f32;
    }

    // ------------------------------------------------------------------
    // transport
    // ------------------------------------------------------------------

    pub fn start_playing(&mut self, mode: i8, row: i16) {
        // a play pressed during a stop fade cancels it and kills the ringing
        self.stop_fade = 0;
        self.stop_silent = false;
        self.stop_voices();
        if mode == PLAYMODE_PATT || mode == PLAYMODE_RECPATT {
            self.set_song_pos(-1, row, true);
        } else {
            self.set_song_pos(self.module.song.song_pos, row, true);
        }
        self.play_mode = mode;
        self.song_playing = true;
        self.reset_replayer_state();

        if self.module.song.speed == 0 {
            self.module.song.speed = self.module.song.initial_speed;
        }
        self.tick_sample_counter = 0;
        self.tick_sample_counter_frac = 0;
    }

    pub fn stop_playing(&mut self) {
        self.play_mode = PLAYMODE_IDLE;
        self.song_playing = false;
        // de-click: C's stopPlaying releases the voices (NOTE_OFF tails or the
        // killNotesOnStopPlay lock) instead of cutting the wire mid-wave;
        // the port rings the remaining sound through a short fade and kills
        // the voices in render_stereo when it ends
        self.stop_fade = self.stop_fade_total;
        self.stop_silent = true;
        if std::env::var_os("FT2_OUTDUMP").is_some() {
            OUT_ARM.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if std::env::var_os("FT2_RECDBG").is_some() {
            let ringing = self.voices.iter().filter(|v| v.active).count();
            eprintln!("[recdbg] stop_playing armed fade {} ringing-ish voices {}", self.stop_fade, ringing);
            eprintln!("[recdbg] mix head {:?}", &self.mix_buffer_l[..4]);
        }
        // C stopPlaying keeps the song where playback stopped: songPos/row/
        // pattNum come from the editor's tracked position (the engine's own
        // song state IS that position), and only tick and the global volume
        // reset - never a rewind to the first order
        self.module.song.tick = 1;
        self.module.song.global_volume = 64;
    }

    /// C zapSong + resetMusic (ft2_pattern_ed.c:2598): reset the song to
    /// one empty order at C's defaults and free every pattern.
    pub fn zap_song(&mut self) {
        {
            let s = &mut self.module.song;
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
        }
        // C freeAllPatterns: every pattern slot goes away
        self.module.patterns = vec![None; self.module.patterns.len()];
        self.module.pattern_num_rows = [64; crate::consts::MAX_PATTERNS];
        let patt = self.module.song.patt_num as usize;
        self.module.song.curr_num_rows = self.module.pattern_num_rows.get(patt).copied().unwrap_or(64);
        // C resetMusic: tick 1, voices stopped, position 0/0 without tick reset
        self.module.song.tick = 1;
        self.stop_voices();
        self.set_song_pos(0, 0, false);
        self.set_mixer_bpm(self.module.song.bpm);
    }

    pub fn stop_voices(&mut self) {
        for i in 0..MAX_CHANNELS {
            self.channels[i].reset(false);
            self.voices[i] = Voice::new();
            self.voices[MAX_CHANNELS + i] = Voice::new();
        }
    }

    pub fn set_song_pos(&mut self, song_pos: i16, row: i16, reset_tick: bool) {
        if song_pos > -1 {
            self.module.song.song_pos = song_pos;
            if self.module.song.song_length > 0 && self.module.song.song_pos >= self.module.song.song_length as i16 {
                self.module.song.song_pos = self.module.song.song_length as i16 - 1;
            }
            self.module.song.patt_num = self.module.song.orders[(self.module.song.song_pos as usize) & 0xFF] as i16;
            let patt = (self.module.song.patt_num as usize) & 0xFF;
            self.module.song.curr_num_rows = self.module.pattern_num_rows[patt];
        }
        if row > -1 {
            self.module.song.row = row;
            if self.module.song.row >= self.module.song.curr_num_rows {
                self.module.song.row = self.module.song.curr_num_rows - 1;
            }
        }
        if reset_tick {
            self.module.song.tick = 1;
        }
    }

    // ------------------------------------------------------------------
    // rendering
    // ------------------------------------------------------------------

    /// Render `num_samples` stereo samples into the output buffers using the
    /// tick-driven replayer + mixer (the audio-callback equivalent). Output is
    /// normalized float in -1.0..1.0.
    pub fn render_stereo(&mut self, out_l: &mut [f32], out_r: &mut [f32]) {
        // C pauseAudio(): the playback device is frozen while sampling, so
        // the replayer and voices do not advance and the wire stays silent
        if self.device_paused {
            for s in out_l.iter_mut() {
                *s = 0.0;
            }
            for s in out_r.iter_mut() {
                *s = 0.0;
            }
            return;
        }
        self.idle_voice_sweep();
        let n = out_l.len().min(out_r.len()).min(MAX_RENDER_SAMPLES);

        // ft2-clone's audio callback chunking: SDL delivers output in fixed
        // chunks (setupAudio's configAudioBufSize, default 1024 samples),
        // each callback zeroes its mix range, splits ticks at the callback
        // boundary, and consumes the mix buffer at callback end. Mirroring
        // this matters because per-chunk position arithmetic (loop wraps,
        // fractional carries) is not associative across chunk boundaries.
        let cb_size = 1024usize;
        let mut out_pos = 0usize;
        while out_pos < n {
            let cb = cb_size.min(n - out_pos);

            // zero the mix range
            for i in 0..cb {
                self.mix_buffer_l[i] = 0.0;
                self.mix_buffer_r[i] = 0.0;
            }

            let mut buffer_position = 0usize;
            let mut samples_left = cb;
            while samples_left > 0 {
                self.tick_boundary();

                let mut samples_to_mix = samples_left;
                if self.tick_sample_counter > 0 && samples_to_mix > self.tick_sample_counter as usize {
                    samples_to_mix = self.tick_sample_counter as usize;
                }

                self.calltrace_record(n, samples_to_mix);
                self.ticklen_record(samples_to_mix);
                self.do_channel_mixing(buffer_position, samples_to_mix);
                buffer_position += samples_to_mix;
                self.tick_sample_counter -= samples_to_mix as i32;
                samples_left -= samples_to_mix;
            }

            self.mix_dump(cb);
            self.consume_chunk(out_l, out_r, out_pos, cb);

            if std::env::var_os("FT2_RECDBG").is_some() && self.stop_fade != self.stop_fade_total {
                eprintln!("[recdbg] fade after chunk stop_fade={}", self.stop_fade);
            }
            out_pos += cb;
        } // while out_pos < n
    }

    pub fn reset_ramp_volumes(&mut self) {
        let num_channels = self.module.song.num_channels;
        for v in self.voices.iter_mut().take(num_channels) {
            v.f_curr_volume_l = v.f_target_volume_l;
            v.f_curr_volume_r = v.f_target_volume_r;
            v.volume_ramp_length = 0;
        }
    }

    /// FT2_RECDBG: sweep for idle jam voices that never received a
    /// key-off - a stuck chord note shows up here as a channel still
    /// sounding while the song sits idle
    fn idle_voice_sweep(&self) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static CHUNKS: AtomicU64 = AtomicU64::new(0);
        if std::env::var_os("FT2_RECDBG").is_some() && CHUNKS.fetch_add(1, Ordering::Relaxed).is_multiple_of(64) {
            for (i, ch) in self.channels.iter().enumerate() {
                if !self.song_playing && !ch.key_off && ch.note_num != 0 {
                    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
                    eprintln!("[recdbg] idle voice alive ch={i} note={} t={t}", ch.note_num);
                }
            }
        }
    }

    /// The replayer tick boundary: counter, ramp reset, tick + voice + piano
    /// advance, seconds publish and the fractional BPM carry.
    fn tick_boundary(&mut self) {
        if self.tick_sample_counter <= 0 {
            // new replayer tick
            if !self.music_paused {
                if self.volume_ramping {
                    self.reset_ramp_volumes();
                }
                self.tick_replayer();
                self.update_voices();
                self.update_piano_snapshot();
                self.secs.store(self.module.song.playback_seconds, std::sync::atomic::Ordering::Relaxed);
            }

            self.tick_sample_counter = self.samples_per_tick_int as i32;
            self.tick_sample_counter_frac += self.samples_per_tick_frac;
            if self.tick_sample_counter_frac >= BPM_FRAC_SCALE {
                self.tick_sample_counter_frac &= BPM_FRAC_MASK;
                self.tick_sample_counter += 1;
            }
        }
    }

    /// FT2_CALLTRACE: one-shot open plus the per-mix-range record row.
    fn calltrace_record(&self, n: usize, samples_to_mix: usize) {
        if std::env::var_os("FT2_CALLTRACE").is_some() {
            use std::io::Write;
            static CT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !CT.swap(true, std::sync::atomic::Ordering::Relaxed) {
                if let Ok(path) = std::env::var("FT2_CALLTRACE") {
                    if let Ok(f) = std::fs::File::create(path) {
                        crate::mtx_lock(&CT_FILE).replace(f);
                    }
                }
            }
            if let Some(f) = crate::mtx_lock(&CT_FILE).as_mut() {
                let rec = [
                    n as u32,
                    samples_to_mix as u32,
                    self.tick_sample_counter as u32,
                    self.samples_per_tick_int,
                    self.tick_sample_counter_frac as u32,
                    (self.tick_sample_counter_frac >> 32) as u32,
                ];
                for v in rec {
                    let _ = f.write_all(&v.to_le_bytes());
                }
            }
        }
    }

    /// FT2_TICKLEN: one-shot open plus the per-range length record.
    fn ticklen_record(&self, samples_to_mix: usize) {
        if std::env::var_os("FT2_TICKLEN").is_some() {
            use std::io::Write;
            static TL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !TL.swap(true, std::sync::atomic::Ordering::Relaxed) {
                if let Ok(path) = std::env::var("FT2_TICKLEN") {
                    if let Ok(f) = std::fs::File::create(path) {
                        crate::mtx_lock(&TL_FILE).replace(f);
                    }
                }
            }
            if let Some(f) = crate::mtx_lock(&TL_FILE).as_mut() {
                let _ = f.write_all(&(samples_to_mix as u32).to_le_bytes());
            }
        }
    }

    /// parity debug: dump pre-normalization mix floats (interleaved L/R),
    /// mirrors the FT2_MIX_DUMP instrumentation in ft2-clone's audioCallback
    fn mix_dump(&self, cb: usize) {
        static DUMPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        if std::env::var_os("FT2_MIX_DUMP").is_some() {
            use std::io::Write;
            let limit = 48000u64 * 4;
            let dumped = DUMPED.load(std::sync::atomic::Ordering::Relaxed);
            if dumped < limit {
                let mut cnt = cb as u64;
                if dumped + cnt > limit {
                    cnt = limit - dumped;
                }
                let mut bytes = Vec::with_capacity(cnt as usize * 8);
                for i in 0..cnt as usize {
                    bytes.extend_from_slice(&self.mix_buffer_l[i].to_le_bytes());
                    bytes.extend_from_slice(&self.mix_buffer_r[i].to_le_bytes());
                }
                if let Ok(path) = std::env::var("FT2_MIX_DUMP") {
                    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
                        let _ = f.write_all(&bytes[..(cnt as usize) * 8]);
                        DUMPED.store(dumped + cnt, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
        }
    }

    /// consume this callback's mix buffer (ft2-clone clears on read): fade,
    /// optional FT2_OUTDUMP tap, silence gate, normalize and clamp
    fn consume_chunk(&mut self, out_l: &mut [f32], out_r: &mut [f32], out_pos: usize, cb: usize) {
        let mul = self.f_audio_normalize_mul;
        for i in 0..cb {
            let mut l = (self.mix_buffer_l[i] * mul).clamp(-1.0, 1.0);
            let mut r = (self.mix_buffer_r[i] * mul).clamp(-1.0, 1.0);
            self.stop_fade_step(&mut l, &mut r, out_l.len());
            self.outdump_tap(l, r);
            if self.stop_fade == 0 && !self.song_playing && self.stop_silent {
                l = 0.0;
                r = 0.0;
            }
            out_l[out_pos + i] = l;
            out_r[out_pos + i] = r;
            self.mix_buffer_l[i] = 0.0;
            self.mix_buffer_r[i] = 0.0;
        }
    }

    /// The stop fade: exponential release like C's note-off tail, full at
    /// the stop, ~-34 dB when the fade ends and the voices die, so the wire
    /// never jumps loud -> digital zero; kills the voices at zero.
    fn stop_fade_step(&mut self, l: &mut f32, r: &mut f32, frames: usize) {
        if self.stop_fade == 0 {
            return;
        }
        if std::env::var_os("FT2_RECDBG").is_some() && self.stop_fade == self.stop_fade_total {
            eprintln!("[recdbg] fade call cb frames={frames}");
            eprintln!(
                "[recdbg] fade consume start mix0={} v0act={} v0volL={} mul={}",
                self.mix_buffer_l[0], self.voices[0].active, self.voices[0].f_curr_volume_l, self.f_audio_normalize_mul
            );
        }
        // exp release times (1-t) so the curve lands on exact zero: the
        // voice kill afterwards then starts from silence
        let t = 1.0 - self.stop_fade as f32 / self.stop_fade_total as f32;
        let f = (-4.0 * t).exp() * (1.0 - t);
        *l *= f;
        *r *= f;
        self.stop_fade -= 1;
        if self.stop_fade == 0 {
            self.stop_voices();
            OUT_POST.store(4800, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// FT2_OUTDUMP: wire the post-fade floats while the arm counters run
    fn outdump_tap(&self, l: f32, r: f32) {
        if OUT_ARM.load(std::sync::atomic::Ordering::Relaxed) && self.stop_fade > 0
            || (OUT_ARM.load(std::sync::atomic::Ordering::Relaxed) && OUT_POST.load(std::sync::atomic::Ordering::Relaxed) > 0)
        {
            if let Ok(path) = std::env::var("FT2_OUTDUMP") {
                use std::io::Write;
                let mut g = crate::mtx_lock(&OUT_FILE);
                if g.is_none() {
                    *g = std::fs::File::create(path).ok();
                }
                if let Some(f) = g.as_mut() {
                    let _ = f.write_all(&l.to_le_bytes());
                    let _ = f.write_all(&r.to_le_bytes());
                    if self.stop_fade == 0 {
                        if OUT_POST.load(std::sync::atomic::Ordering::Relaxed) == 4780 {
                            let act: Vec<usize> = self.voices.iter().enumerate().filter(|(_, v)| v.active).map(|(i, _)| i).collect();
                            let st: Vec<usize> = (0..self.channels.len()).filter(|&i| self.channels[i].status != 0).collect();
                            eprintln!(
                                "[recdbg] post-kill state voices={act:?} chstatus={st:?} playing={} tickcnt={}",
                                self.song_playing, self.tick_sample_counter
                            );
                        }
                        let n = OUT_POST.load(std::sync::atomic::Ordering::Relaxed);
                        if n > 0 {
                            OUT_POST.store(n - 1, std::sync::atomic::Ordering::Relaxed);
                        } else {
                            OUT_ARM.store(false, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }

    /// Current playback position info (for UI / status).
    pub fn position(&self) -> (u16, u8, u8) {
        (self.module.song.song_pos as u16, self.module.song.patt_num as u8, self.module.song.row as u8)
    }
}
#[cfg(test)]
mod entered_cell_playback_tests {
    use super::*;
    use crate::data::{Pattern, PatternNote};

    fn loaded() -> Engine {
        let Some(data) = crate::test_module_bytes() else {
            return Engine::new(48000); // corpus optional
        };
        let m = crate::loader::load_module_auto(&data).unwrap();
        let mut e = Engine::new(48000);
        e.load_module(m);
        e
    }

    #[test]
    fn entered_cells_sound_on_the_next_row_pass() {
        let mut e = loaded();
        e.module.patterns[0] = Some(Pattern {
            num_rows: 4,
            notes: vec![PatternNote::default(); 4 * 32],
        });
        e.module.pattern_num_rows[0] = 4;
        e.module.song.song_length = 1;
        e.module.song.orders[0] = 0;
        e.module.song.patt_num = 0;
        e.start_playing(crate::consts::PLAYMODE_SONG, 0);
        // first call reads row 0 at the tick wrap
        e.tick_replayer();
        // mid-row writes exactly like the GUI record/edit paths push them
        {
            let p = e.module.patterns[0].as_mut().unwrap();
            p.notes[0] = PatternNote {
                note: 49,
                instr: 1,
                ..Default::default()
            };
            p.notes[1] = PatternNote {
                note: 60,
                instr: 1,
                efx: 0x0E,
                efx_data: 0xD2,
                ..Default::default()
            };
        }
        let speed = e.module.song.speed;
        let mut pass = 0;
        let mut plain_at = None;
        let mut delay_at = None;
        for _t in 0..(speed * 4 * 3) {
            e.tick_replayer();
            if e.module.song.tick == speed && e.module.song.row == 0 {
                pass += 1;
            }
            if pass == 2 && e.module.song.row == 0 {
                // trigger shows up as CS_TRIGGER_VOICE on the channel; the
                // voice itself only activates during rendering
                if plain_at.is_none() && e.channels[0].status & crate::consts::CS_TRIGGER_VOICE != 0 {
                    plain_at = Some(e.module.song.tick);
                }
                // skip the read tick: the flag there can be stale from
                // earlier passes (status only clears during rendering)
                if delay_at.is_none() && e.module.song.tick != speed && e.channels[1].status & crate::consts::CS_TRIGGER_VOICE != 0 {
                    delay_at = Some(e.module.song.tick);
                }
            }
        }
        assert!(plain_at.is_some(), "plain entered cell never triggered on the next pass");
        // EDx param 2 fires mid-row a couple of ticks after the row read;
        // the exact tick depends on flag lifetime, so assert it fired
        assert!(delay_at.is_some(), "EDx entered cell never triggered");
        assert!(delay_at.unwrap() < speed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C zapSong keeps the replayer playable: a note entered after a zap must
    /// render audio, not silence with a live-looking scope. The module is an
    /// inline fixture, not the /tmp/xmtest corpus: CI runners carry no corpus.
    #[test]
    fn audio_survives_zap() {
        let mut e = Engine::new(44100);
        e.load_module(zap_fixture_module());
        e.set_reference_freq(44100, 44100);
        e.start_playing(0, 0);
        let peak0 = render_peak(&mut e);
        e.zap_song();
        // the GUI's post-zap note entry lands here through its pattern sync
        e.module.patterns[0] = Some(crate::data::Pattern {
            num_rows: 64,
            notes: vec![zap_note(); 64 * crate::consts::MAX_CHANNELS],
        });
        e.module.pattern_num_rows[0] = 64;
        e.start_playing(0, 0);
        let peak1 = render_peak(&mut e);
        // the jam path: play_tone triggers a voice directly without a pattern
        e.start_playing(0, 0);
        e.play_tone(0, 1, 40, -1, None);
        let peak2 = render_peak(&mut e);
        eprintln!("peak0 {peak0} peak1 {peak1} peak2 {peak2}");
        assert!(peak0 > 0.0, "baseline silent");
        assert!(peak1 > 0.0, "post-zap silent");
        assert!(peak2 > 0.0, "post-zap jam silent");
    }

    /// The jam path pins the bank-selected sample: the voice uses the
    /// override slot instead of the instrument's LUT mapping, so picking a
    /// row in the small bank changes what the keyboard sounds.
    #[test]
    fn tone_sample_override_pins_the_bank_pick() {
        let mut e = Engine::new(48000);
        let ins = crate::data::Instrument {
            samples: vec![
                crate::data::Sample {
                    length: 320,
                    pcm: Some(std::sync::Arc::new(crate::data::SamplePcm::I16(vec![0i16; 320]))),
                    ..Default::default()
                },
                crate::data::Sample {
                    length: 640,
                    pcm: Some(std::sync::Arc::new(crate::data::SamplePcm::I16(vec![0i16; 640]))),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        e.module.instruments[1] = Some(ins);
        e.play_tone(0, 1, 40, -1, None);
        assert_eq!(e.channels[0].smp_num, 0, "without the override the LUT maps");
        e.play_tone(0, 1, 40, -1, Some(1));
        assert_eq!(e.channels[0].smp_num, 1, "the bank pick must sound");
    }

    /// The inline zap fixture: one 320-sample square-ish sample on instr 1,
    /// note 40 resolving to slot 0.
    fn zap_fixture_module() -> crate::data::Module {
        use crate::data::{Instrument, Module, Pattern, Sample, SamplePcm};
        use std::sync::Arc;
        let mut module = Module::new_empty();
        module.song.song_length = 1;
        module.song.orders[0] = 0;
        module.pattern_num_rows[0] = 64;
        let mut pat = Pattern::new(64, 32);
        pat.notes[0] = zap_note();
        module.patterns[0] = Some(pat);
        let mut smp = Sample::new_empty();
        smp.length = 320;
        smp.volume = 64;
        smp.panning = 128;
        let mut pcm = SamplePcm::from_i8(&(0..320).map(|i| if i % 16 < 8 { 60 } else { -60 }).collect::<Vec<i8>>()[..]);
        smp.left_edge_taps = crate::data::fix_sample_edges(&mut pcm, 320, 16, 64, 1);
        smp.pcm = Some(Arc::new(pcm));
        let mut ins = Instrument::new_empty();
        ins.samples[0] = smp;
        ins.note2sample_lut[39] = 0; // note 40 resolves to slot 0
        module.instruments[1] = Some(ins);
        module
    }

    fn zap_note() -> crate::data::PatternNote {
        crate::data::PatternNote {
            note: 40,
            instr: 1,
            vol: 64,
            efx: 0,
            efx_data: 0,
        }
    }

    /// Render two seconds and return the peak absolute sample.
    fn render_peak(e: &mut Engine) -> f32 {
        let mut l = vec![0.0f32; 44100 * 2];
        let mut r = vec![0.0f32; 44100 * 2];
        e.render_stereo(&mut l, &mut r);
        l.iter().chain(r.iter()).fold(0.0f32, |m, v| m.max(v.abs()))
    }

    /// Jam chords leave silence behind: two voices on two channels, both
    /// keyed off, then the wire goes dead - and a channel whose instrument
    /// slot went missing (a pattern wrote instr 0 over a jam voice) still
    /// cuts on key-off instead of ringing forever.
    #[test]
    fn jam_chord_releases_leave_silence() {
        use crate::data::{Instrument, Module, Sample, SamplePcm};
        use std::sync::Arc;
        let mut module = Module::new_empty();
        module.song.song_length = 1;
        module.song.orders[0] = 0;
        module.pattern_num_rows[0] = 64;
        let mut smp = Sample::new_empty();
        smp.length = 320;
        smp.volume = 64;
        smp.panning = 128;
        let mut pcm = SamplePcm::from_i8(&(0..320).map(|i| if i % 16 < 8 { 60 } else { -60 }).collect::<Vec<i8>>()[..]);
        smp.left_edge_taps = crate::data::fix_sample_edges(&mut pcm, 320, 16, 64, 1);
        smp.pcm = Some(Arc::new(pcm));
        let mut ins = Instrument::new_empty();
        ins.samples[0] = smp;
        ins.note2sample_lut[39] = 0; // note 40 resolves to slot 0
        module.instruments[1] = Some(ins);
        let mut e = Engine::new(44100);
        e.load_module(module);
        e.set_reference_freq(44100, 44100);
        let mut l = vec![0.0f32; 4410];
        let mut r = vec![0.0f32; 4410];
        // the chord: two keys held on two channels
        e.play_tone(1, 1, 61, -1, None);
        e.play_tone(2, 1, 66, -1, None);
        e.render_stereo(&mut l, &mut r);
        let peak = l.iter().chain(r.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.0, "chord rendered silent");
        // both keys up
        e.play_tone(1, 1, crate::consts::NOTE_OFF, -1, None);
        e.play_tone(2, 1, crate::consts::NOTE_OFF, -1, None);
        for _ in 0..4 {
            e.render_stereo(&mut l, &mut r);
        }
        let tail = l.iter().chain(r.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
        assert_eq!(tail, 0.0, "chord voices kept ringing after key-off");
        // the stuck-note hole: a missing instrument slot must not protect
        // the voice from its key-off
        e.play_tone(3, 1, 64, -1, None);
        e.render_stereo(&mut l, &mut r);
        e.channels[3].instr_num = 0;
        e.play_tone(3, 1, crate::consts::NOTE_OFF, -1, None);
        for _ in 0..4 {
            e.render_stereo(&mut l, &mut r);
        }
        let tail2 = l.iter().chain(r.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
        assert_eq!(tail2, 0.0, "voice with a missing instrument slot kept ringing");
    }
}
