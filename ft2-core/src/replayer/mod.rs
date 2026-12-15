//! FT2 replayer: song position, channel note/effect processing, per-tick
//! volume/pan/auto-vibrato/envelope updates.
//!
//! Implemented as `impl Engine` methods so they can reach the module (song +
//! instruments + patterns) and the channel array through disjoint field
//! borrows. FT2 quirks/bugs are preserved where the original flags them.

mod effects;

use crate::consts::*;
use crate::data::{Channel, Envelope, Instrument, PatternNote, Sample};
use crate::engine::Engine;
use crate::tables::{AMIGA_PERIOD_LUT, LINEAR_PERIOD_LUT};

/// C getPianoKey (ft2_replayer.c:506): note index 0..95 for a channel
/// period, -1 outside the piano edge (Amiga branch binary-searches the LUT).
pub fn get_piano_key(period: i32, finetune: i8, relative_note: i8, linear: bool) -> i32 {
    if linear {
        let period = (period >> 2) + ((finetune >> 3) as i32);
        (((10 * 12 * 16) - period) >> 4) - relative_note as i32
    } else {
        if period > AMIGA_PERIOD_LUT[0] as i32 {
            return -1;
        }
        let ft = ((finetune >> 3) as i32) + 16;
        let mut hi_period = 10 * 12 * 16;
        let mut lo_period = 0i32;
        for _ in 0..7 {
            let tmp_period = (((lo_period + hi_period) >> 1) & !15) + ft;
            let mut look_up = tmp_period - 16;
            if look_up < 0 {
                look_up = 0;
            }
            if period >= AMIGA_PERIOD_LUT[look_up as usize] as i32 {
                hi_period = (tmp_period - ft) & !15;
            } else {
                lo_period = (tmp_period - ft) & !15;
            }
        }
        (lo_period >> 4) - relative_note as i32
    }
}

impl Engine {
    /// Select the active period table (linear XM vs Amiga).
    #[inline]
    pub fn period_lut(&self) -> &'static [u16; 1936] {
        if self.module.linear_periods {
            &LINEAR_PERIOD_LUT
        } else {
            &AMIGA_PERIOD_LUT
        }
    }

    // ------------------------------------------------------------------
    // period → mixer delta
    // ------------------------------------------------------------------

    /// FT2 delta (16.16 fixed point at the reference FT2 rate).
    pub fn period2ft2_delta(&self, period: u32) -> i32 {
        let period = period & 0xFFFF;
        if period == 0 {
            return 0; // a period of 0 results in 0Hz in FT2
        }

        if self.module.linear_periods {
            // FT2 period overflow quirk mask
            let inv_period = ((12 * 192 * 4) - period) & 0xFFFF;
            let quotient = inv_period / (12 * 16 * 4);
            let remainder = inv_period % (12 * 16 * 4);
            let shift_value = (14 - quotient) & 31;

            let mut ft2_delta = ((self.log_tab[remainder as usize] as u64 * self.frequency_mul_factor as u64) >> 24) as u32;
            ft2_delta >>= shift_value;
            ft2_delta as i32
        } else {
            (self.frequency_div_factor / period) as i32
        }
    }

    /// Mixer delta (fixed-point samples-per-step at the current audio rate).
    pub fn period2voice_delta(&self, period: u32) -> u64 {
        let ft2_delta = self.period2ft2_delta(period);
        ((ft2_delta as f64 * self.delta_mul) + 0.5) as i64 as u64
    }

    // ------------------------------------------------------------------
    // replayer state resets
    // ------------------------------------------------------------------

    pub fn reset_replayer_state(&mut self) {
        self.module.song.patt_del_time = 0;
        self.module.song.patt_del_time2 = 0;
        self.module.song.pos_jump_flag = false;
        self.module.song.p_break_pos = 0;
        self.module.song.p_break_flag = false;

        let num_channels = self.module.song.num_channels;
        for ch in self.channels.iter_mut().take(num_channels) {
            ch.pattern_loop_start_row = 0;
            ch.pattern_loop_counter = 0;
        }

        if self.song_playing {
            self.module.song.global_volume = 64;
            for ch in self.channels.iter_mut().take(num_channels) {
                ch.status |= CS_UPDATE_VOL;
            }
        }
    }

    pub fn reset_channels(&mut self) {
        for ch in self.channels.iter_mut().take(MAX_CHANNELS) {
            ch.reset(false);
        }
    }

    // ------------------------------------------------------------------
    // note / instrument triggering
    // ------------------------------------------------------------------

    pub fn reset_volumes(&mut self, ch_idx: usize) {
        let ch = &mut self.channels[ch_idx];
        ch.real_vol = ch.old_vol;
        ch.out_vol = ch.old_vol;
        ch.out_pan = ch.old_pan;
        ch.status |= CS_UPDATE_VOL | CS_UPDATE_PAN | CS_USE_QUICK_VOLRAMP;
    }

    pub fn trigger_instrument(&mut self, ch_idx: usize) {
        let ch = &mut self.channels[ch_idx];

        // reset vibrato pos (unless E7x set the "keep" bit)
        if ch.vib_trem_ctrl & 0x04 == 0 {
            ch.vibrato_pos = 0;
        }
        // safely reset tremolo position (FT2 lockup bug workaround)
        if ch.vib_trem_ctrl & 0x40 == 0 {
            ch.tremolo_pos = 0;
        }

        ch.note_retrig_counter = 0;
        ch.tremor_pos = 0;
        ch.key_off = false;

        let instr_num = ch.instr_num as usize;
        if let Some(ins) = self.module.instrument(instr_num) {
            // reset volume envelope
            if ins.vol_env.enabled() {
                ch.vol_env_tick = 65535; // increased to 0 on envelope handling
                ch.vol_env_pos = 0;
            }
            // reset panning envelope
            if ins.pan_env.enabled() {
                ch.pan_env_tick = 65535;
                ch.pan_env_pos = 0;
            }
            // reset fadeout
            ch.fadeout_speed = ins.fadeout;
            // final fadeout range is 0..32768 (not 0..65536 as the doc says)
            ch.fadeout_vol = 32768;
            // reset auto-vibrato
            if ins.auto_vib.depth > 0 {
                ch.auto_vib_pos = 0;
                if ins.auto_vib.sweep > 0 {
                    ch.auto_vib_amp = 0;
                    ch.auto_vib_sweep = ((ins.auto_vib.depth as u16) << 8) / ins.auto_vib.sweep as u16;
                } else {
                    ch.auto_vib_amp = (ins.auto_vib.depth as u16) << 8;
                    ch.auto_vib_sweep = 0;
                }
            }
        }
    }

    pub fn key_off(&mut self, ch_idx: usize) {
        if std::env::var_os("FT2_RECDBG").is_some() {
            eprintln!("[recdbg] key_off ch={ch_idx}");
        }
        {
            let ch = &mut self.channels[ch_idx];
            // C keyOff (ft2_replayer.c:415): flag the channel, clamp the
            // volume envelope tick when the envelope runs, zero the volumes
            // when it does not. The tick-0 caller then runs resetVolumes,
            // which restores outVol from oldVol, so a plain instrument keeps
            // sounding through a note-off exactly like the original clone:
            // the cut only ever comes from the envelope sustain release or
            // the fadeout-on-key-off branch.
            ch.key_off = true;
        }
        let instr_num = self.channels[ch_idx].instr_num as usize;
        let ins = match self.module.instrument(instr_num) {
            Some(i) => i,
            None => return,
        };

        {
            let ch = &mut self.channels[ch_idx];
            if ins.vol_env.enabled() {
                let pos = ch.vol_env_pos as usize;
                if pos < 12 {
                    let tick = ch.vol_env_tick;
                    if tick >= ins.vol_env.points[pos].0 as u16 {
                        ch.vol_env_tick = (ins.vol_env.points[pos].0 - 1) as u16;
                    }
                }
            } else {
                ch.real_vol = 0;
                ch.out_vol = 0;
                ch.status |= CS_UPDATE_VOL | CS_USE_QUICK_VOLRAMP;
            }

            // C keyOff's pan clamp keys on the pan envelope flags (the
            // "FT2 logic bug!" line at ft2_replayer.c:434)
            if !ins.pan_env.enabled() {
                let pos = ch.pan_env_pos as usize;
                if pos < 12 {
                    let tick = ch.pan_env_tick;
                    if tick >= ins.pan_env.points[pos].0 as u16 {
                        ch.pan_env_tick = (ins.pan_env.points[pos].0 - 1) as u16;
                    }
                }
            }
        }
    }

    pub fn trigger_note(&mut self, ch_idx: usize, note: u8, efx: u8, efx_data: u8) {
        if note == NOTE_OFF {
            self.key_off(ch_idx);
            return;
        }
        // same lift as play_tone: a triggered voice is a legitimate write
        self.stop_silent = false;

        // From effect Rxy (retrig) we didn't check the note yet.
        let mut note = note;
        if note == 0 {
            note = self.channels[ch_idx].note_num;
            if note == 0 {
                return;
            }
        }

        self.channels[ch_idx].note_num = note;

        let instr_num = self.channels[ch_idx].instr_num as usize;
        let ins: &Instrument = match self.module.instrument(instr_num) {
            Some(i) => i,
            None => match self.module.instrument(0) {
                Some(i) => i,
                None => return,
            },
        };

        let mute = ins.mute;
        // non-FT2 sanity check
        let mut note = note.min(96);
        // the jam path pins the bank-selected sample (GUI cur_smp): the user
        // expects the small-bank pick to sound; C maps through the LUT
        let smp_num = match self.tone_sample_override {
            Some(s) => (s as usize).min(ins.samples.len().saturating_sub(1)),
            None => (ins.note2sample_lut[(note - 1) as usize] & 0xF) as usize,
        };
        let s = &ins.samples[smp_num];

        let relative_note = s.relative_note;
        let sample_volume = s.volume;
        let sample_panning = s.panning;
        let sample_finetune = s.finetune;

        let lut = self.period_lut();
        let ch = &mut self.channels[ch_idx];
        ch.mute = mute;
        ch.smp_num = smp_num as u8;
        ch.relative_note = relative_note;

        // `note += relativeNote` with u8 wrap; unsigned >= 120 check returns.
        note = note.wrapping_add(relative_note as u8);
        if note >= 10 * 12 {
            return;
        }

        ch.old_vol = sample_volume;
        ch.old_pan = sample_panning;

        // E5x (Set Finetune) overrides the sample finetune
        if efx == 0xE && (efx_data & 0xF0) == 0x50 {
            ch.finetune = (((efx_data & 0x0F) * 16).wrapping_sub(128)) as i8;
        } else {
            ch.finetune = sample_finetune;
        }

        Self::trigger_set_period(ch, note, lut);

        ch.status |= CF_UPDATE_PERIOD | CS_UPDATE_VOL | CS_UPDATE_PAN | CS_TRIGGER_VOICE | CS_USE_QUICK_VOLRAMP;

        Self::trigger_set_sample_offset(ch, efx, efx_data);
    }

    /// note + finetune -> out_period/real_period via the period LUT
    /// (C's note_index < 1936 guard).
    fn trigger_set_period(ch: &mut Channel, note: u8, lut: &[u16]) {
        if note != 0 {
            let finetune_offset = (((ch.finetune >> 3) as i32) + 16) as usize;
            let note_index = (note as usize - 1) * 16 + finetune_offset;
            if note_index < 1936 {
                ch.out_period = lut[note_index];
                ch.real_period = ch.out_period;
            }
        }
    }

    /// 9xx (Set Sample Offset); anything else restarts at 0.
    fn trigger_set_sample_offset(ch: &mut Channel, efx: u8, efx_data: u8) {
        if efx == 9 {
            if efx_data > 0 {
                ch.sample_offset = efx_data;
            }
            ch.smp_start_pos = (ch.sample_offset as i32) << 8;
        } else {
            ch.smp_start_pos = 0;
        }
    }

    // ------------------------------------------------------------------
    // per-tick volume / pan / auto-vibrato / envelope update
    // ------------------------------------------------------------------

    /// C playTone (ft2_replayer.c:3056), jam variant (vol = -1 -> sample
    /// volume, midiVibDepth/midiPitch = 0): set the channel note state and
    /// trigger a live voice outside the pattern data. Used by the GUI
    /// keyboard record/jam path (recordNote).
    pub fn play_tone(&mut self, ch_num: u8, ins_num: u8, note: u8, vol: i8, smp: Option<u8>) {
        let ch_idx = ch_num as usize;
        if ch_idx >= self.channels.len() {
            return;
        }
        // a fresh voice is a legitimate write: lift the post-stop silence
        // clamp so idle jamming rings like C's, whose mixer callback runs
        // whether or not the song plays
        self.stop_silent = false;
        // C: instr[insNum] with instr[0] == NULL; the Rust instruments vec
        // mirrors that 1-based layout (index 0 is a placeholder)
        let ins = match self.module.instruments.get(ins_num as usize).and_then(|o| o.as_ref()) {
            Some(ins) => ins,
            None => return,
        };
        // FT2 bugfix guard: only play notes that map to a usable sample
        if !Self::playtone_note_ok(ins, note) {
            return;
        }
        {
            let ch = &mut self.channels[ch_idx];
            if ins_num != 0 && note != crate::consts::NOTE_OFF {
                ch.copy_of_instr_and_note = (ch.copy_of_instr_and_note & 0x00FF) | ((ins_num as u16) << 8);
                ch.instr_num = ins_num;
            }
            ch.copy_of_instr_and_note = (ch.copy_of_instr_and_note & 0xFF00) | (note as u16);
            ch.efx = 0;
            ch.efx_data = 0;
        }
        self.tone_sample_override = smp;
        self.trigger_note(ch_idx, note, 0, 0);
        self.tone_sample_override = None;
        if note != crate::consts::NOTE_OFF {
            self.reset_volumes(ch_idx);
            self.trigger_instrument(ch_idx);
        }
        // C playTone: vol -1 = use the sample's volume (jam case), otherwise
        // the jammed velocity drives the channel volumes directly
        if vol != -1 {
            let ch = &mut self.channels[ch_idx];
            ch.real_vol = vol as u8;
            ch.out_vol = vol as u8;
            ch.old_vol = vol as u8;
        }
        self.clear_jam_midi(ch_idx);
        self.update_vol_pan_auto_vib(ch_idx);
    }

    /// FT2 bugfix guard: only play notes that map to a usable sample
    fn playtone_note_ok(ins: &Instrument, note: u8) -> bool {
        if note != crate::consts::NOTE_OFF {
            if note == 0 || note > 96 {
                return false;
            }
            let smp = ins.note2sample_lut[(note - 1) as usize] & 0xF;
            match ins.samples.get(smp as usize) {
                Some(s) => {
                    let final_note = note as i16 + s.relative_note as i16;
                    if s.pcm.is_none() || s.length <= 0 || final_note <= 0 || final_note >= 120 {
                        return false;
                    }
                }
                None => return false,
            }
        }
        true
    }

    /// Jam paths clear the MIDI vibrato/bend state (C playTone tail).
    fn clear_jam_midi(&mut self, ch_idx: usize) {
        let ch = &mut self.channels[ch_idx];
        ch.midi_vib_depth = 0;
        ch.midi_pitch = 0;
    }

    /// C playSample / playRange (ft2_replayer.c:3115/3166), the sample
    /// editor preview path: the selected sample is installed in the reserved
    /// instrument slot 130, the channel is pointed at it and triggered at
    /// the given offset/length (length 0 = whole sample).
    pub fn play_sample(&mut self, ch_num: u8, ins_num: u8, smp_num: u8, note: u8, offset: i32, length: i32) {
        let ch_idx = ch_num as usize;
        if ch_idx >= self.channels.len() {
            return;
        }
        let (mut play_smp, vol, mut play_ins) = {
            let ins = match self.module.instruments.get(ins_num as usize).and_then(|o| o.as_ref()) {
                Some(ins) => ins,
                None => return,
            };
            let s = match ins.samples.get(smp_num as usize) {
                Some(s) => s,
                None => return,
            };
            (s.clone(), s.volume, ins.clone())
        };
        if note != crate::consts::NOTE_OFF && (note == 0 || note > 96) {
            return;
        }
        // reserved sampling-playback slot (C instr[130])
        let slot = 130usize;
        if self.module.instruments.len() <= slot {
            self.module.instruments.resize(slot + 1, None);
        }
        if offset != 0 || length != 0 {
            // C playRange: play a sub-range, loop disabled
            Self::playrange_apply(&mut play_smp, offset, length);
        }
        play_ins.samples = vec![play_smp];
        self.module.instruments[slot] = Some(play_ins);
        {
            let ch = &mut self.channels[ch_idx];
            ch.instr_num = 130;
            ch.copy_of_instr_and_note = (130u16 << 8) | note as u16;
            ch.efx = 0;
            ch.efx_data = 0;
            ch.smp_start_pos = offset;
        }
        self.trigger_note(ch_idx, note, 0, 0);
        if note != crate::consts::NOTE_OFF {
            self.reset_volumes(ch_idx);
            self.trigger_instrument(ch_idx);
            let ch = &mut self.channels[ch_idx];
            ch.real_vol = vol;
            ch.out_vol = vol;
            ch.old_vol = vol;
        }
        self.clear_jam_midi(ch_idx);
        self.update_vol_pan_auto_vib(ch_idx);
    }

    /// C playRange: play a sub-range, loop disabled
    fn playrange_apply(play_smp: &mut Sample, offset: i32, length: i32) {
        play_smp.length = offset + length;
        play_smp.loop_start = 0;
        play_smp.loop_length = 0;
        play_smp.flags &= !(crate::consts::LOOP_FORWARD | crate::consts::LOOP_PINGPONG);
    }

    pub fn update_vol_pan_auto_vib(&mut self, ch_idx: usize) {
        let instr_num = self.channels[ch_idx].instr_num as usize;
        // Copy the instrument data we need so the module borrow ends here; the
        // envelope helpers below take &mut self.
        let (vol_env, pan_env, auto_vib_depth, auto_vib_rate, auto_vib_type) = match self.module.instrument(instr_num) {
            Some(ins) => (ins.vol_env.clone(), ins.pan_env.clone(), ins.auto_vib.depth, ins.auto_vib.rate, ins.auto_vib.typ),
            None => return,
        };

        // --- fadeout on key off ---
        self.channel_fadeout(ch_idx);

        let mute = self.channels[ch_idx].mute;
        let global_volume = self.module.song.global_volume;

        // --- volume ---
        self.channel_volume(ch_idx, &vol_env, global_volume, mute);

        // --- panning envelope ---
        self.channels[ch_idx].final_pan = self.channel_pan(ch_idx, &pan_env);

        // --- auto vibrato ---
        self.channel_auto_vib(ch_idx, auto_vib_depth, auto_vib_rate, auto_vib_type);
    }

    /// Fadeout on key off: C's wrap-subtract with the speed-over-volume stop.
    fn channel_fadeout(&mut self, ch_idx: usize) {
        let ch = &mut self.channels[ch_idx];
        if ch.key_off {
            if (ch.fadeout_speed as u32) > (ch.fadeout_vol as u32) {
                ch.fadeout_vol = 0;
                ch.fadeout_speed = 0;
            } else {
                ch.fadeout_vol = ch.fadeout_vol.wrapping_sub(ch.fadeout_speed);
            }
            ch.status |= CS_UPDATE_VOL;
        }
    }

    /// volume = globalVol * outVol * fadeoutVol * envVal
    fn channel_volume(&mut self, ch_idx: usize, vol_env: &Envelope, global_volume: u16, mute: bool) {
        if !mute {
            let mut env_val: i32 = 0;
            let use_env = vol_env.enabled();

            if use_env {
                env_val = self.vol_env_step(ch_idx, vol_env);
            }

            let vol = (global_volume as i32) * (self.channels[ch_idx].out_vol as i32) * (self.channels[ch_idx].fadeout_vol as i32);
            let mut f_vol = (vol as f32) * (1.0 / (64.0 * 64.0 * 32768.0));
            if use_env {
                // FT2 shifts envVal >>8 then scales; we keep full precision:
                let f_env_val = ((env_val as f32) * (1.0 / (64.0 * 256.0))).min(1.0);
                f_vol *= f_env_val;
            }
            if f_vol > 1.0 {
                f_vol = 1.0;
            }

            self.channels[ch_idx].f_final_vol = f_vol;
            if use_env {
                self.channels[ch_idx].status |= CS_UPDATE_VOL;
            }
        } else {
            self.channels[ch_idx].f_final_vol = 0.0;
        }
    }

    /// Panning envelope: C's mirrored pan_mul, center-offset env value and
    /// int8 add.
    fn channel_pan(&mut self, ch_idx: usize, pan_env: &Envelope) -> u8 {
        if pan_env.enabled() {
            let mut env_val = self.pan_env_step(ch_idx, pan_env);
            let ch = &self.channels[ch_idx];
            let out_pan = ch.out_pan;

            let mut pan_mul = (out_pan as i32) - 128;
            if pan_mul >= 0 {
                pan_mul = -pan_mul;
            }
            pan_mul += 128;
            pan_mul <<= 3;

            env_val -= 32 * 256; // center pan env value
            let pan_add = ((env_val * pan_mul) >> 16) as i8;
            let fp = (out_pan as i32 + pan_add as i32) as u8;
            self.channels[ch_idx].status |= CS_UPDATE_PAN;
            fp
        } else {
            self.channels[ch_idx].out_pan
        }
    }

    /// Auto vibrato sweep/amplitude, position, shape table and the int16
    /// period addition with C's unsigned 32000 gate.
    fn channel_auto_vib(&mut self, ch_idx: usize, auto_vib_depth: u8, auto_vib_rate: u8, auto_vib_type: u8) {
        let midi_vib_depth = self.channels[ch_idx].midi_vib_depth;

        if midi_vib_depth > 0 || auto_vib_depth > 0 {
            let mut auto_vib_amp = self.auto_vib_amp(ch_idx, auto_vib_depth);

            auto_vib_amp = auto_vib_amp.wrapping_add(midi_vib_depth);
            {
                let ch = &mut self.channels[ch_idx];
                ch.auto_vib_pos = ch.auto_vib_pos.wrapping_add(auto_vib_rate);
            }

            let auto_vib_pos = self.channels[ch_idx].auto_vib_pos;
            let auto_vib_val = self.autovib_wave(auto_vib_pos, auto_vib_type);

            // C computes the addition as int16_t arithmetic: the amplitude is
            // cast through int16_t (amps above 32767, i.e. depth > 128, become
            // negative), the product is shifted, wrapped back to int16_t, and
            // then sign-extended into the u16 period sum.
            let auto_vib_val: i16 = ((auto_vib_val as i32 * (auto_vib_amp as i16) as i32) >> (6 + 8)) as i16;
            let mut tmp_period = (self.channels[ch_idx].out_period as i32) + auto_vib_val as i32;
            // C: uint16_t tmpPeriod = outPeriod + autoVibVal; then an unsigned
            // >= 32000 check, so a negative sum wraps huge and also lands on 0.
            if !(0..32000).contains(&tmp_period) {
                tmp_period = 0;
            }
            // MIDI pitch bend omitted (no MIDI in phase 1)
            let ch = &mut self.channels[ch_idx];
            ch.final_period = tmp_period as u16;
            ch.status |= CF_UPDATE_PERIOD;
        } else {
            let ch = &mut self.channels[ch_idx];
            ch.final_period = ch.out_period;
        }
    }

    /// Auto-vib sweep ramp while the key is on, clamped to the depth.
    fn auto_vib_amp(&mut self, ch_idx: usize, auto_vib_depth: u8) -> u16 {
        let mut auto_vib_amp;
        {
            let ch = &mut self.channels[ch_idx];
            if ch.auto_vib_sweep > 0 {
                auto_vib_amp = ch.auto_vib_sweep;
                if !ch.key_off {
                    auto_vib_amp = auto_vib_amp.wrapping_add(ch.auto_vib_amp);
                    if (auto_vib_amp >> 8) > auto_vib_depth as u16 {
                        auto_vib_amp = (auto_vib_depth as u16) << 8;
                        ch.auto_vib_sweep = 0;
                    }
                    ch.auto_vib_amp = auto_vib_amp;
                }
            } else {
                auto_vib_amp = ch.auto_vib_amp;
            }
        }
        auto_vib_amp
    }

    /// The auto-vib wave shape: square, ramp up, ramp down or sine table.
    fn autovib_wave(&self, auto_vib_pos: u8, auto_vib_type: u8) -> i16 {
        match auto_vib_type {
            1 => {
                // square
                if auto_vib_pos > 127 {
                    64
                } else {
                    -64
                }
            }
            2 => {
                // ramp up
                ((((auto_vib_pos as i32 >> 1) + 64) & 127) - 64) as i16
            }
            3 => {
                // ramp down
                (((-(auto_vib_pos as i32 >> 1) + 64) & 127) - 64) as i16
            }
            _ => crate::tables::AUTOVIB_SINE_TAB[auto_vib_pos as usize] as i16,
        }
    }

    /// Advance the volume envelope one tick; returns the envelope value (0..64
    /// scaled by 256, i.e. 0..16384). Mirrors the C volume-envelope block.
    fn vol_env_step(&mut self, ch_idx: usize, env: &Envelope) -> i32 {
        let ch = &mut self.channels[ch_idx];
        let mut env_did_interpolate = false;
        let mut env_val: i32 = 0;

        ch.vol_env_tick = ch.vol_env_tick.wrapping_add(1);

        let pos = ch.vol_env_pos as usize;
        if pos < 12 && ch.vol_env_tick == env.points[pos].0 as u16 {
            ch.vol_env_value = (((env.points[pos].1 as i8) as i32) << 8) as i16;

            let mut env_pos = pos + 1;
            if env.looping() {
                env_pos -= 1;
                if env_pos == env.loop_end as usize && (!env.sustain_on() || env_pos != env.sustain as usize || !ch.key_off) {
                    env_pos = env.loop_start as usize;
                    ch.vol_env_tick = env.points[env_pos].0 as u16;
                    ch.vol_env_value = (((env.points[env_pos].1 as i8) as i32) << 8) as i16;
                }
                env_pos += 1;
            }

            if env_pos < env.length as usize {
                let hold = env.sustain_on() && !ch.key_off && env_pos - 1 == env.sustain as usize;
                if hold {
                    env_pos -= 1;
                    ch.vol_env_delta = 0;
                }

                if !hold {
                    ch.vol_env_pos = env_pos as u8;
                    let x0 = env.points[env_pos - 1].0;
                    let x1 = env.points[env_pos].0;
                    let x_diff = x1.wrapping_sub(x0);
                    if x_diff > 0 {
                        let y0 = env.points[env_pos - 1].1;
                        let y1 = env.points[env_pos].1;
                        let y_diff = (y1 as i8).wrapping_sub(y0 as i8);
                        ch.vol_env_delta = (y_diff as i16).wrapping_mul(256) / x_diff;
                        env_val = ch.vol_env_value as i32;
                        env_did_interpolate = true;
                    } else {
                        ch.vol_env_delta = 0;
                    }
                }
            } else {
                ch.vol_env_delta = 0;
            }
        }

        if !env_did_interpolate {
            Self::env_finalize(&mut ch.vol_env_value, &mut ch.vol_env_delta, &mut env_val);
        }

        env_val
    }

    /// Advance the panning envelope one tick; returns the pan env value
    /// (0..64 scaled by 256).
    fn pan_env_step(&mut self, ch_idx: usize, env: &Envelope) -> i32 {
        let ch = &mut self.channels[ch_idx];
        let mut env_did_interpolate = false;
        let mut env_val: i32 = 0;

        ch.pan_env_tick = ch.pan_env_tick.wrapping_add(1);

        let pos = ch.pan_env_pos as usize;
        if pos < 12 && ch.pan_env_tick == env.points[pos].0 as u16 {
            ch.pan_env_value = (((env.points[pos].1 as i8) as i32) << 8) as i16;

            let mut env_pos = pos + 1;
            if env.looping() {
                env_pos -= 1;
                if env_pos == env.loop_end as usize && (!env.sustain_on() || env_pos != env.sustain as usize || !ch.key_off) {
                    env_pos = env.loop_start as usize;
                    ch.pan_env_tick = env.points[env_pos].0 as u16;
                    ch.pan_env_value = (((env.points[env_pos].1 as i8) as i32) << 8) as i16;
                }
                env_pos += 1;
            }

            if env_pos < env.length as usize {
                let hold = env.sustain_on() && !ch.key_off && env_pos - 1 == env.sustain as usize;
                if hold {
                    env_pos -= 1;
                    ch.pan_env_delta = 0;
                }

                if !hold {
                    ch.pan_env_pos = env_pos as u8;
                    let x0 = env.points[env_pos - 1].0;
                    let x1 = env.points[env_pos].0;
                    let x_diff = x1.wrapping_sub(x0);
                    if x_diff > 0 {
                        let y0 = env.points[env_pos - 1].1;
                        let y1 = env.points[env_pos].1;
                        let y_diff = (y1 as i8).wrapping_sub(y0 as i8);
                        ch.pan_env_delta = (y_diff as i16).wrapping_mul(256) / x_diff;
                        env_val = ch.pan_env_value as i32;
                        env_did_interpolate = true;
                    } else {
                        ch.pan_env_delta = 0;
                    }
                }
            } else {
                ch.pan_env_delta = 0;
            }
        }

        if !env_did_interpolate {
            Self::env_finalize(&mut ch.pan_env_value, &mut ch.pan_env_delta, &mut env_val);
        }

        env_val
    }

    /// Envelope fall-back integration: value += delta, then C's unsigned
    /// upper-byte clamp (160 unsigned is -64 signed).
    fn env_finalize(value: &mut i16, delta: &mut i16, env_val: &mut i32) {
        *value = value.wrapping_add(*delta);
        *env_val = *value as i32;

        // FT2 tests the upper byte (unsigned!)
        let env_hi_byte = ((*env_val >> 8) & 0xFF) as u8;
        if env_hi_byte > 64 {
            if env_hi_byte <= 160 {
                // 160 unsigned is -64 signed
                *env_val = 64 * 256;
            } else {
                *env_val = 0;
            }
            *delta = 0;
        }
    }

    // ------------------------------------------------------------------
    // portamento / note helpers
    // ------------------------------------------------------------------

    fn prepare_portamento(&mut self, ch_idx: usize, p: &crate::data::PatternNote, inst: u8) {
        if p.note > 0 {
            if p.note == NOTE_OFF {
                self.key_off(ch_idx);
            } else {
                let relative_note = self.channels[ch_idx].relative_note as i32;
                let finetune_offset = ((self.channels[ch_idx].finetune >> 3) as i32) + 16;
                let note = ((p.note as i32 - 1) + relative_note) * 16 + finetune_offset;
                if note >= 0 && (note as usize) < MAX_NOTES {
                    let target = self.period_lut()[note as usize];
                    let ch = &mut self.channels[ch_idx];
                    ch.portamento_target_period = target;
                    if ch.portamento_target_period == ch.real_period {
                        ch.portamento_direction = 0;
                    } else if ch.portamento_target_period > ch.real_period {
                        ch.portamento_direction = 1;
                    } else {
                        ch.portamento_direction = 2;
                    }
                }
            }
        }

        if inst > 0 {
            self.reset_volumes(ch_idx);
            if p.note != NOTE_OFF {
                self.trigger_instrument(ch_idx);
            }
        }
    }

    /// Convert a period to the nearest note's period with a semitone offset
    /// (used by arpeggio and semitone portamento). Binary search, mirrors C.
    fn period2note_period(&self, period: u16, output_note_offset: u8, ch_idx: usize) -> u16 {
        let finetune = ((self.channels[ch_idx].finetune >> 3) as i32) + 16;
        let lut = self.period_lut();

        // FT2 bug: hi limit is 8*12*16 (notes above B-7 misbehave).
        let mut hi_period: i32 = 8 * 12 * 16;
        let mut lo_period: i32 = 0;

        for _ in 0..8 {
            let tmp_period = (((lo_period + hi_period) >> 1) & !15) + finetune;
            let mut look_up = tmp_period - 8;
            if look_up < 0 {
                look_up = 0;
            }
            if (period as i32) >= lut[look_up as usize] as i32 {
                hi_period = (tmp_period - finetune) & !15;
            } else {
                lo_period = (tmp_period - finetune) & !15;
            }
        }

        let mut tmp_period = lo_period + finetune + ((output_note_offset as i32) << 4);
        // FT2 bug: clamp to (8*12*16+16)-1
        if tmp_period >= (8 * 12 * 16 + 15) - 1 {
            tmp_period = (8 * 12 * 16 + 16) - 1;
        }
        lut[tmp_period as usize]
    }

    // ------------------------------------------------------------------
    // row note dispatch
    // ------------------------------------------------------------------

    pub fn get_new_note(&mut self, ch_idx: usize, p: &crate::data::PatternNote) {
        self.get_new_note_row_head(ch_idx, p);

        if self.channels[ch_idx].channel_off {
            // muted: only handle certain effects
            self.handle_more_effects_tick_zero(ch_idx);
            return;
        }

        let mut inst = p.instr;
        if inst > 0 {
            if inst <= MAX_INST as u8 {
                self.channels[ch_idx].instr_num = inst;
            } else {
                inst = 0;
            }
        }

        // note delay (ED1..EDF): defer the note
        if p.efx == 0x0E && p.efx_data >= 0xD1 && p.efx_data <= 0xDF {
            return;
        }

        // only handle effects here while no E90 (retrigger note w/ param zero)
        if (p.efx != 0x0E || p.efx_data != 0x90) && self.get_new_note_zero_efx(ch_idx, p, inst) {
            return;
        }

        if p.note == NOTE_OFF {
            self.key_off(ch_idx);
        } else {
            self.trigger_note(ch_idx, p.note, p.efx, p.efx_data);
        }

        if inst > 0 {
            self.reset_volumes(ch_idx);
            if p.note != NOTE_OFF {
                self.trigger_instrument(ch_idx);
            }
        }

        self.handle_effects_tick_zero(ch_idx);
    }

    /// Row head: vol-column latch, arpeggio/vibrato period restore and the
    /// efx/instr/note latch for the next row.
    fn get_new_note_row_head(&mut self, ch_idx: usize, p: &crate::data::PatternNote) {
        let ch = &mut self.channels[ch_idx];
        ch.vol_column_vol = p.vol;

        if ch.efx == 0 {
            if ch.efx_data > 0 {
                // arpeggio running: set period back
                ch.out_period = ch.real_period;
                ch.status |= CF_UPDATE_PERIOD;
            }
        } else if (ch.efx == 4 || ch.efx == 6) && (p.efx != 4 && p.efx != 6) {
            // vibrato on previous row ends at this row: set period back
            ch.out_period = ch.real_period;
            ch.status |= CF_UPDATE_PERIOD;
        }

        ch.efx = p.efx;
        ch.efx_data = p.efx_data;
        ch.copy_of_instr_and_note = ((p.instr as u16) << 8) | p.note as u16;
    }

    /// The E90-gated zero-effect chain (gxx vol-column portamento, 3xx/5xx,
    /// K00 key-off, instrument-only row); true when the row was consumed.
    fn get_new_note_zero_efx(&mut self, ch_idx: usize, p: &crate::data::PatternNote, inst: u8) -> bool {
        if (self.channels[ch_idx].vol_column_vol & 0xF0) == 0xF0 {
            // gxx (portamento + volume slide vol-column)
            let param = self.channels[ch_idx].vol_column_vol & 0x0F;
            if param > 0 {
                self.channels[ch_idx].portamento_speed = ((param as u16) << 4) * 4;
            }
            self.prepare_portamento(ch_idx, p, inst);
            self.handle_effects_tick_zero(ch_idx);
            return true;
        }

        if p.efx == 3 || p.efx == 5 {
            // 3xx or 5xx (portamento)
            if p.efx != 5 && p.efx_data != 0 {
                self.channels[ch_idx].portamento_speed = (p.efx_data as u16) * 4;
            }
            self.prepare_portamento(ch_idx, p, inst);
            self.handle_effects_tick_zero(ch_idx);
            return true;
        }

        if p.efx == 0x14 && p.efx_data == 0 {
            // K00 (KeyOff)
            self.key_off(ch_idx);
            if inst > 0 {
                self.reset_volumes(ch_idx);
            }
            self.handle_effects_tick_zero(ch_idx);
            return true;
        }

        if p.note == 0 {
            if inst > 0 {
                self.reset_volumes(ch_idx);
                self.trigger_instrument(ch_idx);
            }
            self.handle_effects_tick_zero(ch_idx);
            return true;
        }

        false
    }

    // ------------------------------------------------------------------
    // main tick
    // ------------------------------------------------------------------

    pub fn tick_replayer(&mut self) {
        let num_channels = self.module.song.num_channels;

        if !self.song_playing {
            for i in 0..num_channels {
                self.update_vol_pan_auto_vib(i);
            }
            return;
        }

        // playback seconds counter
        let bpm = self.module.song.bpm;
        if (MIN_BPM as u16..=MAX_BPM as u16).contains(&bpm) {
            let idx = (bpm - MIN_BPM as u16) as usize;
            self.module.song.playback_seconds_frac56fp = self.module.song.playback_seconds_frac56fp.wrapping_add(self.song_tick_duration_56fp[idx]);
            if self.module.song.playback_seconds_frac56fp >= (1u64 << 56) {
                self.module.song.playback_seconds_frac56fp &= (1u64 << 56) - 1;
                let mut seconds = self.module.song.playback_seconds;
                seconds = seconds.wrapping_add(1);
                if seconds >= (99 * 60 * 60) + 60 {
                    seconds = 0;
                }
                self.module.song.playback_seconds = seconds;
            }
        }

        // tick countdown
        let mut tick_zero = false;
        self.module.song.tick = self.module.song.tick.wrapping_sub(1);
        if self.module.song.tick == 0 {
            self.module.song.tick = self.module.song.speed;
            tick_zero = true;
        }

        let read_new_note = tick_zero && self.module.song.patt_del_time2 == 0;

        if read_new_note {
            let row = self.module.song.row as usize;
            let patt_num = self.module.song.patt_num as usize;
            // snapshot this row's notes so the module borrow ends before we call
            // &mut-self helpers per channel
            let row_notes: Vec<PatternNote> = (0..num_channels)
                .map(|i| match self.module.pattern(patt_num) {
                    Some(pt) if row < pt.num_rows => pt.get(row, i),
                    _ => PatternNote::default(),
                })
                .collect();

            for (i, &p) in row_notes.iter().enumerate().take(num_channels) {
                self.get_new_note(i, &p);
                self.update_vol_pan_auto_vib(i);
            }
        } else {
            for i in 0..num_channels {
                self.handle_effects_tick_non_zero(i);
                self.update_vol_pan_auto_vib(i);
            }
        }

        self.get_next_pos();
    }

    fn get_next_pos(&mut self) {
        if self.module.song.tick != 1 {
            return;
        }

        self.module.song.row += 1;

        if self.module.song.patt_del_time > 0 {
            self.module.song.patt_del_time2 = self.module.song.patt_del_time;
            self.module.song.patt_del_time = 0;
        }

        if self.module.song.patt_del_time2 > 0 {
            self.module.song.patt_del_time2 -= 1;
            if self.module.song.patt_del_time2 > 0 {
                self.module.song.row -= 1;
            }
        }

        if self.module.song.p_break_flag {
            self.module.song.p_break_flag = false;
            self.module.song.row = self.module.song.p_break_pos as i16;
        }

        if self.module.song.row >= self.module.song.curr_num_rows || self.module.song.pos_jump_flag {
            self.module.song.row = self.module.song.p_break_pos as i16;
            self.module.song.p_break_pos = 0;
            self.module.song.pos_jump_flag = false;

            if self.play_mode != PLAYMODE_PATT && self.play_mode != PLAYMODE_RECPATT {
                self.advance_song_pos();

                let pos = (self.module.song.song_pos as usize) & 0xFF;
                self.module.song.patt_num = self.module.song.orders[pos] as i16;
                let patt = (self.module.song.patt_num as usize) & 0xFF;
                self.module.song.curr_num_rows = self.module.pattern_num_rows[patt];
            }

            // FT2 pattern-loop bug: clamp row to 0 if it overflowed the pattern
            if self.module.song.row >= self.module.song.curr_num_rows {
                self.module.song.row = 0;
            }
        }
    }

    /// Song-pos advance at pattern end: bxx overflow wraps to 0, the song
    /// end wraps to loop_start (with the WAV end flag).
    fn advance_song_pos(&mut self) {
        if self.bxx_overflow {
            if std::env::var_os("FT2_RECDBG").is_some() {
                eprintln!("[recdbg] bxx overflow advance: song_pos 0 (was {})", self.module.song.song_pos);
            }
            self.module.song.song_pos = 0;
            self.bxx_overflow = false;
        } else {
            self.module.song.song_pos += 1;
            if self.module.song.song_pos >= self.module.song.song_length as i16 {
                self.wav_reached_end = true;
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] song end wrap to loop_start={}", self.module.song.song_loop_start);
                }
                self.module.song.song_pos = self.module.song.song_loop_start as i16;
            }
        }
    }
}
