//! XM effect handlers (tick-zero, non-tick-zero, extended E-effects, and the
//! volume-column effects). Transcribed from ft2-clone's `ft2_replayer.c`;
//! FT2 quirks/bugs are preserved where the original flags them.

use crate::consts::*;
use crate::engine::Engine;
use crate::tables::{ARPEGGIO_TAB, VIBRATO_TAB};

impl Engine {
    // ==================================================================
    // tick-zero dispatch
    // ==================================================================

    pub(crate) fn handle_effects_tick_zero(&mut self, ch_idx: usize) {
        // volume column effects (tick zero)
        let vol_col = self.channels[ch_idx].vol_column_vol;
        // C handleEffects_TickZero ft2_replayer.c:1304: the vol-column
        // handlers rewrite a copy (newVolCol) that the Rxy check below reads
        let new_vol_col = self.vol_column_tick_zero(ch_idx, vol_col);

        // normal effects
        let param = self.channels[ch_idx].efx_data;
        let efx = self.channels[ch_idx].efx;
        if efx == 0 && param == 0 {
            return; // no effect
        }

        match efx {
            8 => self.efx_set_pan(ch_idx, param),
            12 => self.efx_set_vol(ch_idx, param),
            27 => self.efx_multi_note_retrig(ch_idx, param, new_vol_col),
            33 => self.efx_extra_fine_pitch_slide(ch_idx, param),
            _ => {}
        }

        self.handle_more_effects_tick_zero(ch_idx);
    }

    pub(crate) fn handle_more_effects_tick_zero(&mut self, ch_idx: usize) {
        // called even if the channel is muted
        let efx = self.channels[ch_idx].efx;
        if efx > 35 {
            return;
        }
        let param = self.channels[ch_idx].efx_data;
        match efx {
            11 => self.efx_position_jump(ch_idx, param),     // B
            13 => self.efx_pattern_break(ch_idx, param),     // D
            14 => self.efx_e_tick_zero(ch_idx, param),       // E
            15 => self.efx_set_speed(ch_idx, param),         // F
            16 => self.efx_set_global_volume(ch_idx, param), // G
            21 => self.efx_set_envelope_pos(ch_idx, param),  // L
            _ => {}
        }
    }

    fn efx_e_tick_zero(&mut self, ch_idx: usize, param: u8) {
        let sub = param >> 4;
        let p = param & 0x0F;
        let channel_off = self.channels[ch_idx].channel_off;

        if channel_off {
            // muted: only pattern loop + delay
            if sub == 0x6 {
                self.efx_pattern_loop(ch_idx, p);
            } else if sub == 0xE {
                self.efx_pattern_delay(ch_idx, p);
            }
            return;
        }

        match sub {
            1 => self.efx_fine_pitch_slide_up(ch_idx, p),
            2 => self.efx_fine_pitch_slide_down(ch_idx, p),
            3 => self.efx_set_portamento_ctrl(ch_idx, p),
            4 => self.efx_set_vibrato_ctrl(ch_idx, p),
            6 => self.efx_pattern_loop(ch_idx, p),
            7 => self.efx_set_tremolo_ctrl(ch_idx, p),
            0xA => self.efx_fine_vol_slide_up(ch_idx, p),
            0xB => self.efx_fine_vol_slide_down(ch_idx, p),
            0xC => self.efx_note_cut0(ch_idx, p),
            0xE => self.efx_pattern_delay(ch_idx, p),
            _ => {}
        }
    }

    // ==================================================================
    // non-tick-zero dispatch
    // ==================================================================

    pub(crate) fn handle_effects_tick_non_zero(&mut self, ch_idx: usize) {
        if self.channels[ch_idx].channel_off {
            return; // muted
        }

        let vol_col = self.channels[ch_idx].vol_column_vol;
        self.vol_column_tick_non_zero(ch_idx, vol_col);

        let efx = self.channels[ch_idx].efx;
        let param = self.channels[ch_idx].efx_data;
        if (efx == 0 && param == 0) || efx > 35 {
            return; // no effect
        }

        match efx {
            0 => self.efx_arpeggio(ch_idx, param),
            1 => self.efx_pitch_slide_up(ch_idx, param),
            2 => self.efx_pitch_slide_down(ch_idx, param),
            3 => self.efx_portamento(ch_idx),
            4 => self.efx_vibrato(ch_idx, param),
            5 => {
                self.efx_portamento(ch_idx);
                self.efx_vol_slide(ch_idx, param);
            }
            6 => {
                self.do_vibrato(ch_idx);
                self.efx_vol_slide(ch_idx, param);
            }
            7 => self.efx_tremolo(ch_idx, param),
            10 => self.efx_vol_slide(ch_idx, param),        // A
            14 => self.efx_e_tick_non_zero(ch_idx, param),  // E
            17 => self.efx_global_vol_slide(ch_idx, param), // H
            20 => self.efx_key_off_cmd(ch_idx, param),      // K
            25 => self.efx_panning_slide(ch_idx, param),    // P
            27 => self.efx_do_multi_note_retrig(ch_idx),    // R
            29 => self.efx_tremor(ch_idx, param),           // T
            _ => {}
        }
    }

    fn efx_e_tick_non_zero(&mut self, ch_idx: usize, param: u8) {
        let sub = param >> 4;
        let p = param & 0x0F;
        match sub {
            9 => self.efx_retrig_note(ch_idx, p),
            0xC => self.efx_note_cut(ch_idx, p),
            0xD => self.efx_note_delay(ch_idx, p),
            _ => {}
        }
    }

    // ==================================================================
    // pitch effects
    // ==================================================================

    fn do_vibrato(&mut self, ch_idx: usize) {
        let mut tmp_vib = ((self.channels[ch_idx].vibrato_pos >> 2) & 0x1F) as usize;
        let vib_trem_ctrl = self.channels[ch_idx].vib_trem_ctrl;
        let vibrato_pos = self.channels[ch_idx].vibrato_pos;

        match vib_trem_ctrl & 3 {
            0 => tmp_vib = VIBRATO_TAB[tmp_vib] as usize, // sine
            1 => {
                // ramp
                let mut v = (tmp_vib as i32) << 3;
                if (vibrato_pos as i8) < 0 {
                    v = !v;
                }
                tmp_vib = (v & 0xFF) as usize;
            }
            _ => tmp_vib = 255, // square
        }

        let vibrato_depth = self.channels[ch_idx].vibrato_depth;
        // logical shift (unsigned), not arithmetic
        let tmp_vib = ((tmp_vib as u32 * vibrato_depth as u32) >> 5) as u16;

        let ch = &mut self.channels[ch_idx];
        if (ch.vibrato_pos as i8) < 0 {
            ch.out_period = ch.real_period.wrapping_sub(tmp_vib);
        } else {
            ch.out_period = ch.real_period.wrapping_add(tmp_vib);
        }
        ch.status |= CF_UPDATE_PERIOD;
        ch.vibrato_pos = ch.vibrato_pos.wrapping_add(ch.vibrato_speed);
    }

    fn efx_vibrato(&mut self, ch_idx: usize, param: u8) {
        if param > 0 {
            let vibrato_depth = param & 0x0F;
            if vibrato_depth > 0 {
                self.channels[ch_idx].vibrato_depth = vibrato_depth;
            }
            let vibrato_speed = (param & 0xF0) >> 2;
            if vibrato_speed > 0 {
                self.channels[ch_idx].vibrato_speed = vibrato_speed;
            }
        }
        self.do_vibrato(ch_idx);
    }

    fn efx_arpeggio(&mut self, ch_idx: usize, param: u8) {
        let tick = (self.module.song.tick as usize) & 31;
        let tick_val = ARPEGGIO_TAB[tick];
        let real_period = self.channels[ch_idx].real_period;
        let out_period = if tick_val == 0 {
            real_period
        } else {
            let note_offset = if tick_val == 1 { param >> 4 } else { param & 0x0F };
            self.period2note_period(real_period, note_offset, ch_idx)
        };
        let ch = &mut self.channels[ch_idx];
        ch.out_period = out_period;
        ch.status |= CF_UPDATE_PERIOD;
    }

    fn efx_pitch_slide_up(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.pitch_slide_up_speed;
        }
        ch.pitch_slide_up_speed = param;
        ch.real_period = ch.real_period.wrapping_sub((param as u16) * 4);
        if (ch.real_period as i16) < 1 {
            ch.real_period = 1;
        }
        ch.out_period = ch.real_period;
        ch.status |= CF_UPDATE_PERIOD;
    }

    fn efx_pitch_slide_down(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.pitch_slide_down_speed;
        }
        ch.pitch_slide_down_speed = param;
        ch.real_period = ch.real_period.wrapping_add((param as u16) * 4);
        // FT2 bug: should've been unsigned comparison
        if (ch.real_period as i16) >= 32000 {
            ch.real_period = 32000 - 1;
        }
        ch.out_period = ch.real_period;
        ch.status |= CF_UPDATE_PERIOD;
    }

    fn efx_fine_pitch_slide_up(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.f_pitch_slide_up_speed;
        }
        ch.f_pitch_slide_up_speed = param;
        ch.real_period = ch.real_period.wrapping_sub((param as u16) * 4);
        if (ch.real_period as i16) < 1 {
            ch.real_period = 1;
        }
        ch.out_period = ch.real_period;
        ch.status |= CF_UPDATE_PERIOD;
    }

    fn efx_fine_pitch_slide_down(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.f_pitch_slide_down_speed;
        }
        ch.f_pitch_slide_down_speed = param;
        ch.real_period = ch.real_period.wrapping_add((param as u16) * 4);
        if (ch.real_period as i16) >= 32000 {
            ch.real_period = 32000 - 1;
        }
        ch.out_period = ch.real_period;
        ch.status |= CF_UPDATE_PERIOD;
    }

    fn efx_extra_fine_pitch_slide(&mut self, ch_idx: usize, param: u8) {
        let slide_type = param >> 4;
        let param = param & 0x0F;
        let ch = &mut self.channels[ch_idx];

        if slide_type == 1 {
            // slide up
            let mut param = param;
            if param == 0 {
                param = ch.ef_pitch_slide_up_speed;
            }
            ch.ef_pitch_slide_up_speed = param;
            let mut new_period = ch.real_period;
            new_period = new_period.wrapping_sub(param as u16);
            if (new_period as i16) < 1 {
                new_period = 1;
            }
            ch.out_period = new_period;
            ch.real_period = new_period;
            ch.status |= CF_UPDATE_PERIOD;
        } else if slide_type == 2 {
            // slide down
            let mut param = param;
            if param == 0 {
                param = ch.ef_pitch_slide_down_speed;
            }
            ch.ef_pitch_slide_down_speed = param;
            let mut new_period = ch.real_period;
            new_period = new_period.wrapping_add(param as u16);
            if (new_period as i16) >= 32000 {
                new_period = 32000 - 1;
            }
            ch.out_period = new_period;
            ch.real_period = new_period;
            ch.status |= CF_UPDATE_PERIOD;
        }
    }

    fn efx_set_portamento_ctrl(&mut self, ch_idx: usize, param: u8) {
        self.channels[ch_idx].semitone_porta_mode = param != 0;
    }

    fn efx_portamento(&mut self, ch_idx: usize) {
        if self.channels[ch_idx].portamento_direction == 0 {
            return;
        }

        {
            let ch = &mut self.channels[ch_idx];
            if ch.portamento_direction > 1 {
                // sliding down (period increasing toward target)
                ch.real_period = ch.real_period.wrapping_sub(ch.portamento_speed);
                if (ch.real_period as i16) <= (ch.portamento_target_period as i16) {
                    ch.portamento_direction = 1;
                    ch.real_period = ch.portamento_target_period;
                }
            } else {
                // sliding up
                ch.real_period = ch.real_period.wrapping_add(ch.portamento_speed);
                if ch.real_period >= ch.portamento_target_period {
                    ch.portamento_direction = 1;
                    ch.real_period = ch.portamento_target_period;
                }
            }
        }

        // ch borrow ended; period2note_period needs &self
        let semitone = self.channels[ch_idx].semitone_porta_mode;
        let real_period = self.channels[ch_idx].real_period;
        let out_period = if semitone { self.period2note_period(real_period, 0, ch_idx) } else { real_period };
        let ch = &mut self.channels[ch_idx];
        ch.out_period = out_period;
        ch.status |= CF_UPDATE_PERIOD;
    }

    // ==================================================================
    // volume effects
    // ==================================================================

    fn efx_vol_slide(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.vol_slide_speed;
        }
        ch.vol_slide_speed = param;

        let mut new_vol = ch.real_vol;
        if (param & 0xF0) == 0 {
            // slide down
            new_vol = new_vol.wrapping_sub(param);
            if (new_vol as i8) < 0 {
                new_vol = 0;
            }
        } else {
            // slide up
            let up = param >> 4;
            new_vol = new_vol.wrapping_add(up);
            if new_vol > 64 {
                new_vol = 64;
            }
        }
        ch.out_vol = new_vol;
        ch.real_vol = new_vol;
        ch.status |= CS_UPDATE_VOL;
    }

    fn efx_set_vol(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let param = param.min(64);
        ch.out_vol = param;
        ch.real_vol = param;
        ch.status |= CS_UPDATE_VOL | CS_USE_QUICK_VOLRAMP;
    }

    fn efx_fine_vol_slide_up(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.f_vol_slide_up_speed;
        }
        ch.f_vol_slide_up_speed = param;
        ch.real_vol = ch.real_vol.wrapping_add(param);
        if ch.real_vol > 64 {
            ch.real_vol = 64;
        }
        ch.out_vol = ch.real_vol;
        ch.status |= CS_UPDATE_VOL;
    }

    fn efx_fine_vol_slide_down(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.f_vol_slide_down_speed;
        }
        ch.f_vol_slide_down_speed = param;
        ch.real_vol = ch.real_vol.wrapping_sub(param);
        if (ch.real_vol as i8) < 0 {
            ch.real_vol = 0;
        }
        ch.out_vol = ch.real_vol;
        ch.status |= CS_UPDATE_VOL;
    }

    fn efx_note_cut0(&mut self, ch_idx: usize, param: u8) {
        if param == 0 {
            let ch = &mut self.channels[ch_idx];
            ch.real_vol = 0;
            ch.out_vol = 0;
            ch.status |= CS_UPDATE_VOL | CS_USE_QUICK_VOLRAMP;
        }
    }

    fn efx_tremolo(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        if param > 0 {
            let tremolo_depth = param & 0x0F;
            if tremolo_depth > 0 {
                ch.tremolo_depth = tremolo_depth;
            }
            let tremolo_speed = (param & 0xF0) >> 2;
            if tremolo_speed > 0 {
                ch.tremolo_speed = tremolo_speed;
            }
        }

        let mut tmp_trem = ((ch.tremolo_pos >> 2) & 0x1F) as usize;
        match (ch.vib_trem_ctrl >> 4) & 3 {
            0 => tmp_trem = VIBRATO_TAB[tmp_trem] as usize, // sine
            1 => {
                // ramp
                let mut v = (tmp_trem as i32) << 3;
                // FT2 bug: should've been ch.tremolo_pos
                if (ch.vibrato_pos as i8) < 0 {
                    v = !v;
                }
                tmp_trem = (v & 0xFF) as usize;
            }
            _ => tmp_trem = 255, // square
        }
        // logical shift (unsigned)
        let tmp_trem = ((tmp_trem as u32 * ch.tremolo_depth as u32) >> 6) as i32;

        let mut trem_vol;
        if (ch.tremolo_pos as i8) < 0 {
            trem_vol = (ch.real_vol as i32) - tmp_trem;
            if trem_vol < 0 {
                trem_vol = 0;
            }
        } else {
            trem_vol = (ch.real_vol as i32) + tmp_trem;
            if trem_vol > 64 {
                trem_vol = 64;
            }
        }

        ch.out_vol = trem_vol as u8;
        ch.status |= CS_UPDATE_VOL;
        ch.tremolo_pos = ch.tremolo_pos.wrapping_add(ch.tremolo_speed);
    }

    fn efx_tremor(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.tremor_param;
        }
        ch.tremor_param = param;

        let mut tremor_sign = ch.tremor_pos & 0x80;
        let mut tremor_data = ch.tremor_pos & 0x7F;

        tremor_data = tremor_data.wrapping_sub(1);
        if (tremor_data as i8) < 0 {
            if tremor_sign == 0x80 {
                tremor_sign = 0x00;
                tremor_data = param & 0x0F;
            } else {
                tremor_sign = 0x80;
                tremor_data = param >> 4;
            }
        }

        ch.tremor_pos = tremor_sign | tremor_data;
        ch.out_vol = if tremor_sign == 0x80 { ch.real_vol } else { 0 };
        ch.status |= CS_UPDATE_VOL | CS_USE_QUICK_VOLRAMP;
    }

    // ==================================================================
    // global / song effects
    // ==================================================================

    fn efx_set_speed(&mut self, ch_idx: usize, param: u8) {
        if param >= 32 {
            self.module.song.bpm = param as u16;
            self.set_mixer_bpm(param as u16);
        } else {
            self.module.song.tick = param as u16;
            self.module.song.speed = param as u16;
        }
        let _ = ch_idx;
    }

    fn efx_set_global_volume(&mut self, ch_idx: usize, param: u8) {
        let param = param.min(64);
        self.module.song.global_volume = param as u16;
        let n = self.module.song.num_channels;
        for ch in self.channels.iter_mut().take(n) {
            ch.status |= CS_UPDATE_VOL;
        }
        let _ = ch_idx;
    }

    fn efx_global_vol_slide(&mut self, ch_idx: usize, param: u8) {
        let mut param = param;
        if param == 0 {
            param = self.channels[ch_idx].glob_vol_slide_speed;
        }
        self.channels[ch_idx].glob_vol_slide_speed = param;

        let mut new_vol = self.module.song.global_volume as u8;
        if (param & 0xF0) == 0 {
            new_vol = new_vol.wrapping_sub(param);
            if (new_vol as i8) < 0 {
                new_vol = 0;
            }
        } else {
            let up = param >> 4;
            new_vol = new_vol.wrapping_add(up);
            if new_vol > 64 {
                new_vol = 64;
            }
        }
        self.module.song.global_volume = new_vol as u16;

        let n = self.module.song.num_channels;
        for ch in self.channels.iter_mut().take(n) {
            ch.status |= CS_UPDATE_VOL;
        }
    }

    fn efx_position_jump(&mut self, ch_idx: usize, param: u8) {
        if self.play_mode != PLAYMODE_PATT && self.play_mode != PLAYMODE_RECPATT {
            let pos = (param as i16) - 1;
            if pos < 0 || pos >= self.module.song.song_length as i16 {
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] position jump overflow param={param} pos={pos}");
                }
                self.bxx_overflow = true;
            } else {
                self.module.song.song_pos = pos;
            }
        }
        self.module.song.p_break_pos = 0;
        self.module.song.pos_jump_flag = true;
        let _ = ch_idx;
    }

    fn efx_pattern_break(&mut self, ch_idx: usize, param: u8) {
        let param = ((param >> 4) * 10) + (param & 0x0F);
        self.module.song.p_break_pos = if param <= 63 { param } else { 0 };
        self.module.song.pos_jump_flag = true;
        let _ = ch_idx;
    }

    fn efx_pattern_delay(&mut self, ch_idx: usize, param: u8) {
        if self.module.song.patt_del_time2 == 0 {
            self.module.song.patt_del_time = param + 1;
        }
        let _ = ch_idx;
    }

    fn efx_pattern_loop(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        if param == 0 {
            ch.pattern_loop_start_row = (self.module.song.row & 0xFF) as u8;
        } else if ch.pattern_loop_counter == 0 {
            ch.pattern_loop_counter = param;
            self.module.song.p_break_pos = ch.pattern_loop_start_row;
            self.module.song.p_break_flag = true;
        } else {
            ch.pattern_loop_counter = ch.pattern_loop_counter.wrapping_sub(1);
            if ch.pattern_loop_counter > 0 {
                self.module.song.p_break_pos = ch.pattern_loop_start_row;
                self.module.song.p_break_flag = true;
            }
        }
    }

    fn efx_set_vibrato_ctrl(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        ch.vib_trem_ctrl = (ch.vib_trem_ctrl & 0xF0) | param;
    }

    fn efx_set_tremolo_ctrl(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        ch.vib_trem_ctrl = (param << 4) | (ch.vib_trem_ctrl & 0x0F);
    }

    fn efx_key_off_cmd(&mut self, ch_idx: usize, param: u8) {
        let speed = self.module.song.speed as u8;
        let tick = self.module.song.tick as u8;
        if speed.wrapping_sub(tick) == (param & 31) {
            self.key_off(ch_idx);
        }
    }

    fn efx_panning_slide(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        let mut param = param;
        if param == 0 {
            param = ch.panning_slide_speed;
        }
        ch.panning_slide_speed = param;

        let mut new_pan = ch.out_pan as i32;
        if (param & 0xF0) == 0 {
            new_pan -= param as i32;
            if new_pan < 0 {
                new_pan = 0;
            }
        } else {
            let up = (param >> 4) as i32;
            new_pan += up;
            if new_pan > 255 {
                new_pan = 255;
            }
        }
        ch.out_pan = new_pan as u8;
        ch.status |= CS_UPDATE_PAN;
    }

    fn efx_set_pan(&mut self, ch_idx: usize, param: u8) {
        let ch = &mut self.channels[ch_idx];
        ch.out_pan = param;
        ch.status |= CS_UPDATE_PAN;
    }

    // ==================================================================
    // retrig / note cut / note delay
    // ==================================================================

    fn efx_retrig_note(&mut self, ch_idx: usize, param: u8) {
        if param == 0 {
            return; // E9x with param 0 handled in get_new_note
        }
        // C: (song.speed - song.tick) % param == 0  (u16 difference)
        let diff = self.module.song.speed.wrapping_sub(self.module.song.tick);
        if diff.is_multiple_of(param as u16) {
            self.trigger_note(ch_idx, 0, 0, 0);
            self.trigger_instrument(ch_idx);
        }
    }

    fn efx_note_cut(&mut self, ch_idx: usize, param: u8) {
        let speed = self.module.song.speed as u8;
        let tick = self.module.song.tick as u8;
        if speed.wrapping_sub(tick) == param {
            let ch = &mut self.channels[ch_idx];
            ch.out_vol = 0;
            ch.real_vol = 0;
            ch.status |= CS_UPDATE_VOL | CS_USE_QUICK_VOLRAMP;
        }
    }

    fn efx_note_delay(&mut self, ch_idx: usize, param: u8) {
        let speed = self.module.song.speed as u8;
        let tick = self.module.song.tick as u8;
        if speed.wrapping_sub(tick) == param {
            let copy = self.channels[ch_idx].copy_of_instr_and_note;
            let note = (copy & 0x00FF) as u8;
            self.trigger_note(ch_idx, note, 0, 0);

            let instrument = (copy >> 8) as u8;
            if instrument > 0 {
                self.reset_volumes(ch_idx);
            }
            self.trigger_instrument(ch_idx);

            let vol_col = self.channels[ch_idx].vol_column_vol;
            let ch = &mut self.channels[ch_idx];
            if (0x10..=0x50).contains(&vol_col) {
                ch.out_vol = vol_col.wrapping_sub(16);
                ch.real_vol = ch.out_vol;
            } else if (0xC0..=0xCF).contains(&vol_col) {
                ch.out_pan = (vol_col & 0x0F) << 4;
            }
        }
    }

    fn efx_do_multi_note_retrig(&mut self, ch_idx: usize) {
        let cnt = self.channels[ch_idx].note_retrig_counter + 1;
        if cnt < self.channels[ch_idx].note_retrig_speed {
            self.channels[ch_idx].note_retrig_counter = cnt;
            return;
        }
        self.channels[ch_idx].note_retrig_counter = 0;

        let mut vol = self.channels[ch_idx].real_vol as i32;
        match self.channels[ch_idx].note_retrig_vol {
            0x1 => vol -= 1,
            0x2 => vol -= 2,
            0x3 => vol -= 4,
            0x4 => vol -= 8,
            0x5 => vol -= 16,
            0x6 => vol = (vol >> 1) + (vol >> 3) + (vol >> 4),
            0x7 => vol >>= 1,
            0x8 => {}
            0x9 => vol += 1,
            0xA => vol += 2,
            0xB => vol += 4,
            0xC => vol += 8,
            0xD => vol += 16,
            0xE => vol = (vol >> 1) + vol,
            0xF => vol += vol,
            _ => {}
        }
        vol = vol.clamp(0, 64);

        {
            let ch = &mut self.channels[ch_idx];
            ch.real_vol = vol as u8;
            ch.out_vol = ch.real_vol;
        }

        let vol_col = self.channels[ch_idx].vol_column_vol;
        if (0x10..=0x50).contains(&vol_col) {
            let ch = &mut self.channels[ch_idx];
            ch.out_vol = vol_col.wrapping_sub(0x10);
            ch.real_vol = ch.out_vol;
        } else if (0xC0..=0xCF).contains(&vol_col) {
            let ch = &mut self.channels[ch_idx];
            ch.out_pan = (vol_col & 0x0F) << 4;
        }

        self.trigger_note(ch_idx, 0, 0, 0);
    }

    fn efx_multi_note_retrig(&mut self, ch_idx: usize, param: u8, new_vol_col: u8) {
        let mut tmp_param = param & 0x0F;
        if tmp_param == 0 {
            tmp_param = self.channels[ch_idx].note_retrig_speed;
        }
        self.channels[ch_idx].note_retrig_speed = tmp_param;

        tmp_param = param >> 4;
        if tmp_param == 0 {
            tmp_param = self.channels[ch_idx].note_retrig_vol;
        }
        self.channels[ch_idx].note_retrig_vol = tmp_param;

        // volume column == 0 triggers an immediate retrig (C's newVolCol
        // after the vol-column handlers rewrote it, ft2_replayer.c:1295)
        if new_vol_col == 0 {
            self.efx_do_multi_note_retrig(ch_idx);
        }
    }

    // ==================================================================
    // envelope position (Lxx)
    // ==================================================================

    fn efx_set_envelope_pos(&mut self, ch_idx: usize, param: u8) {
        let instr_num = self.channels[ch_idx].instr_num as usize;
        let (vol_env, pan_env, vol_sustain) = match self.module.instrument(instr_num) {
            Some(ins) => (ins.vol_env.clone(), ins.pan_env.clone(), ins.vol_env.sustain_on()),
            None => return,
        };

        // volume envelope
        if vol_env.enabled() {
            self.set_env_pos(ch_idx, param, &vol_env, true);
        }
        // FT2 logic bug: panning envelope uses volEnvFlags for the sustain check
        if vol_sustain {
            self.set_env_pos(ch_idx, param, &pan_env, false);
        }
    }

    fn set_env_pos(&mut self, ch_idx: usize, param: u8, env: &crate::data::Envelope, is_vol: bool) {
        let ch = &mut self.channels[ch_idx];
        write_env_tick(ch, is_vol, (param as u16).wrapping_sub(1));

        let (mut point, _tick, env_update, interp) = env_search(env, param as i32);

        if let Some((delta, value)) = interp {
            write_env(ch, is_vol, delta, value);
        }

        if env_update {
            let pt = point.clamp(0, 11) as usize;
            let value = ((env.points[pt].1 as i8) as i16 as i32) << 8;
            write_env(ch, is_vol, 0, value as i16);
        }

        if point >= env.length as i32 {
            point = env.length as i32 - 1;
            if point < 0 {
                point = 0;
            }
        }

        write_env_pos(ch, is_vol, point as u8);
    }

    // ==================================================================
    // volume column effects
    // ==================================================================

    fn vol_column_tick_zero(&mut self, ch_idx: usize, vol_col: u8) -> u8 {
        match vol_col >> 4 {
            1..=5 => {
                // set volume
                let mut v = vol_col.wrapping_sub(16);
                if v > 64 {
                    v = 64;
                }
                let ch = &mut self.channels[ch_idx];
                ch.out_vol = v;
                ch.real_vol = v;
                ch.status |= CS_UPDATE_VOL | CS_USE_QUICK_VOLRAMP;
                return v;
            }
            8 => {
                // fine volume slide down
                let ch = &mut self.channels[ch_idx];
                let mut v = (0i32).wrapping_sub((vol_col & 0x0F) as i32) + ch.real_vol as i32;
                if v < 0 {
                    v = 0;
                }
                ch.out_vol = v as u8;
                ch.real_vol = v as u8;
                ch.status |= CS_UPDATE_VOL;
                return v as u8;
            }
            9 => {
                // fine volume slide up
                let ch = &mut self.channels[ch_idx];
                let mut v = (vol_col & 0x0F) + ch.real_vol;
                if v > 64 {
                    v = 64;
                }
                ch.out_vol = v;
                ch.real_vol = v;
                ch.status |= CS_UPDATE_VOL;
                return v;
            }
            0xA => {
                // set vibrato speed
                let speed = (vol_col & 0x0F) * 4;
                if speed != 0 {
                    self.channels[ch_idx].vibrato_speed = speed;
                }
                return speed;
            }
            0xC => {
                // set pan
                let ch = &mut self.channels[ch_idx];
                ch.out_pan = vol_col << 4;
                ch.status |= CS_UPDATE_PAN;
            }
            _ => {}
        }
        vol_col
    }

    fn vol_column_tick_non_zero(&mut self, ch_idx: usize, vol_col: u8) {
        match vol_col >> 4 {
            6 => volcol_slide_down(&mut self.channels[ch_idx], vol_col & 0x0F),
            7 => volcol_slide_up(&mut self.channels[ch_idx], vol_col & 0x0F),
            0xB => {
                // vibrato
                let param = vol_col & 0x0F;
                if param > 0 {
                    self.channels[ch_idx].vibrato_depth = param;
                }
                self.do_vibrato(ch_idx);
            }
            0xD => volcol_pan_left(&mut self.channels[ch_idx], vol_col & 0x0F),
            0xE => volcol_pan_right(&mut self.channels[ch_idx], vol_col & 0x0F),
            0xF => {
                // portamento (uses portamentoSpeed from gxx)
                self.efx_portamento(ch_idx);
            }
            _ => {}
        }
    }
}

/// Volume slide down (vol column 6xx).
fn volcol_slide_down(ch: &mut crate::data::Channel, amount: u8) {
    let mut new_vol = (0i32).wrapping_sub((amount) as i32) + ch.real_vol as i32;
    if new_vol < 0 {
        new_vol = 0;
    }
    ch.out_vol = new_vol as u8;
    ch.real_vol = new_vol as u8;
    ch.status |= CS_UPDATE_VOL;
}

/// Volume slide up (vol column 7xx).
fn volcol_slide_up(ch: &mut crate::data::Channel, amount: u8) {
    let mut new_vol = (amount) + ch.real_vol;
    if new_vol > 64 {
        new_vol = 64;
    }
    ch.out_vol = new_vol;
    ch.real_vol = new_vol;
    ch.status |= CS_UPDATE_VOL;
}

/// Pan slide left (vol column Dxx); includes the FT2 bug where a 0 slide
/// sets the pan to 0.
fn volcol_pan_left(ch: &mut crate::data::Channel, amount: u8) {
    let mut tmp = (ch.out_pan as u32).wrapping_add((0i32).wrapping_sub((amount) as i32) as u32);
    if tmp < 256 {
        tmp = 0;
    }
    ch.out_pan = tmp as u8;
    ch.status |= CS_UPDATE_PAN;
}

/// Pan slide right (vol column Exx).
fn volcol_pan_right(ch: &mut crate::data::Channel, amount: u8) {
    let mut tmp = (ch.out_pan as u32) + (amount) as u32;
    if tmp > 255 {
        tmp = 255;
    }
    ch.out_pan = tmp as u8;
    ch.status |= CS_UPDATE_PAN;
}

/// Exy set-env-pos tick rewind (C: tick = param - 1).
fn write_env_tick(ch: &mut crate::data::Channel, is_vol: bool, tick: u16) {
    if is_vol {
        ch.vol_env_tick = tick;
    } else {
        ch.pan_env_tick = tick;
    }
}

fn write_env(ch: &mut crate::data::Channel, is_vol: bool, delta: i16, value: i16) {
    if is_vol {
        ch.vol_env_delta = delta;
        ch.vol_env_value = value;
    } else {
        ch.pan_env_delta = delta;
        ch.pan_env_value = value;
    }
}

fn write_env_pos(ch: &mut crate::data::Channel, is_vol: bool, pos: u8) {
    if is_vol {
        ch.vol_env_pos = pos;
    } else {
        ch.pan_env_pos = pos;
    }
}

/// C Exy point search: walk points until the tick lands inside one; returns
/// (point, remaining tick, env_update, interpolated delta/value on a hit).
fn env_search(env: &crate::data::Envelope, start_tick: i32) -> (i32, i32, bool, Option<(i16, i16)>) {
    let mut point: i32 = 0;
    let mut tick = start_tick;
    let mut env_update = true;

    if env.length > 1 {
        point = 1;
        for _ in 0..(env.length as i32 - 1) {
            let pt = point as usize;
            if pt < 12 && tick < env.points[pt].0 as i32 {
                point -= 1;
                let ptm = point as usize;
                tick -= env.points[ptm].0 as i32;
                if tick == 0 {
                    return (point, tick, false, None);
                }
                let x0 = env.points[ptm].0;
                let x1 = env.points[pt + 1].0;
                let x_diff = x1.wrapping_sub(x0);
                if x_diff <= 0 {
                    env_update = true;
                    break;
                }
                let y0 = env.points[ptm].1;
                let y1 = env.points[pt + 1].1;
                let y_diff = (y1 as i8).wrapping_sub(y0 as i8);
                let delta = (y_diff as i16).wrapping_mul(256) / x_diff;
                let value = ((y0 as i8) as i16).wrapping_mul(256) + delta.wrapping_mul((tick - 1) as i16);
                point += 1;
                return (point, tick, false, Some((delta, value)));
            }
            point += 1;
        }
        if env_update {
            point -= 1;
        }
    }

    (point, tick, env_update, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C handleEffects_TickZero ft2_replayer.c:1304-1315: the vol-column
    /// handlers rewrite a copy of the vol column (newVolCol) and the Rxy
    /// setup reads that copy, so e.g. an 8xx fine slide down landing on 0
    /// still fires the immediate multi-retrig even though the raw vol
    /// column byte is not 0.
    #[test]
    fn rxy_immediate_retrig_reads_the_rewritten_vol_column() {
        let mut eng = Engine::new(48000);
        {
            let ch = &mut eng.channels[0];
            ch.real_vol = 1;
            ch.out_vol = 1;
            ch.vol_column_vol = 0x81; // fine slide down 1: newVolCol = 1 - 1 = 0
            ch.efx = 27;
            ch.efx_data = 0x91; // speed 1, vol step +1
        }
        eng.handle_effects_tick_zero(0);
        let ch = &eng.channels[0];
        assert_eq!(ch.note_retrig_speed, 1);
        assert_eq!(ch.note_retrig_vol, 9);
        // the immediate retrig ran: 0 + 1 clamped into range
        assert_eq!(ch.real_vol, 1);
    }

    /// The same path with a rewritten vol column that is not 0 must NOT
    /// fire the immediate retrig (ft2_replayer.c:1295 gate).
    #[test]
    fn rxy_without_zero_rewrite_skips_the_immediate_retrig() {
        let mut eng = Engine::new(48000);
        {
            let ch = &mut eng.channels[0];
            ch.real_vol = 1;
            ch.out_vol = 1;
            ch.vol_column_vol = 0x91; // fine slide up 1: newVolCol = 2
            ch.efx = 27;
            ch.efx_data = 0x91;
        }
        eng.handle_effects_tick_zero(0);
        let ch = &eng.channels[0];
        assert_eq!(ch.real_vol, 2); // only the fine slide touched it
        assert_eq!(ch.note_retrig_counter, 0);
    }

    /// An empty vol column keeps the raw zero and still fires (C's plain
    /// Rxy quirk, unchanged by the rewrite).
    #[test]
    fn rxy_empty_vol_column_still_fires_immediate() {
        let mut eng = Engine::new(48000);
        {
            let ch = &mut eng.channels[0];
            ch.real_vol = 1;
            ch.out_vol = 1;
            ch.vol_column_vol = 0x00;
            ch.efx = 27;
            ch.efx_data = 0x91;
        }
        eng.handle_effects_tick_zero(0);
        let ch = &eng.channels[0];
        assert_eq!(ch.real_vol, 2); // immediate retrig stepped +1
    }
}
