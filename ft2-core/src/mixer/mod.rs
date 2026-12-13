//! Software mixer: per-channel voices, resampling/interpolation, loop handling
//! and FT2-style linear volume ramping.
//!
//! The C original specialises a mixing routine for every (bit depth × loop
//! type × interpolation × ramp) combination (~90 functions). This rewrite uses
//! one generic loop parameterised by those factors — same fixed-point position
//! arithmetic and interpolation formulas, so the output matches.

pub mod sinc;
pub mod voice;

use crate::consts::*;
use crate::data::SamplePcm;
use crate::engine::Engine;
use sinc::{SINC8_TAPS, SINC16_TAPS, SINC_PHASE_MASK, SINC_PHASE_SHIFT, SINC_PHASE_SCALE};

impl Engine {
    // ------------------------------------------------------------------
    // voice state updates (called once per replayer tick)
    // ------------------------------------------------------------------

    pub fn update_voices(&mut self) {
        let num_channels = self.module.song.num_channels;
        for i in 0..num_channels {
            let status = self.channels[i].status;
            self.channels[i].tmp_status = status;
            if status == 0 {
                continue;
            }
            self.channels[i].status = 0;

            if self.channels[i].dont_render_this_channel {
                continue;
            }

            if status & CS_UPDATE_VOL != 0 {
                self.voices[i].f_volume = self.channels[i].f_final_vol;
                if std::env::var_os("FT2_RECDBG").is_some() {
                    eprintln!("[recdbg] mixer vol ch={i} f_final_vol={} f_curr={}", self.channels[i].f_final_vol, self.voices[i].f_curr_volume_l);
                }
            }
            if status & CS_UPDATE_PAN != 0 {
                self.voices[i].panning = self.channels[i].final_pan;
            }
            if status & (CS_UPDATE_VOL | CS_UPDATE_PAN) != 0 {
                self.voice_update_volumes(i, status);
            }
            if status & CF_UPDATE_PERIOD != 0 {
                let delta = self.period2voice_delta(self.channels[i].final_period as u32);
                self.voices[i].delta = delta;
            }
            if status & CS_TRIGGER_VOICE != 0 {
                let pos = self.channels[i].smp_start_pos;
                self.voice_trigger(i, pos);
                // C handleScopesFromChQueue (ft2_scopes.c:497): mirror the
                // last (instr, smp) per channel and track the editor's
                // sample-playback channel for the Smp. Ed. position line
                if let Ok(mut sc) = self.scopes.lock() {
                    if i < sc.ch.len() {
                        let instr_num = self.channels[i].instr_num;
                        let smp_num = self.channels[i].smp_num;
                        let empty = self.module.instrument(instr_num as usize).is_none();
                        if empty {
                            sc.ch[i].active = false;
                            sc.ch[i].last_instr = 255;
                            sc.ch[i].last_smp = 255;
                        } else {
                            sc.ch[i].last_instr = instr_num;
                            sc.ch[i].last_smp = smp_num;
                            if instr_num == 130
                                || (instr_num == sc.gui_cur_instr
                                    && smp_num == sc.gui_cur_smp)
                            {
                                sc.cur_smp_channel = i as u8;
                            }
                        }
                    }
                }
            }

            // scope state mirrors (C updateScopeState): volume from the
            // channel final volume, deltas from the channel period
            if status & CS_UPDATE_VOL != 0 || status & CF_UPDATE_PERIOD != 0 {
                if let Ok(mut sc) = self.scopes.lock() {
                    if i < sc.ch.len() {
                        if status & CS_UPDATE_VOL != 0 {
                            sc.ch[i].volume =
                                (self.channels[i].f_final_vol * 32768.0 + 0.5) as u32;
                        }
                        if status & CF_UPDATE_PERIOD != 0 {
                            let ft2 =
                                self.period2ft2_delta(self.channels[i].final_period as u32) as f64;
                            sc.ch[i].delta = (ft2 * self.d_scope_delta_mul + 0.5) as i64;
                            sc.ch[i].draw_delta =
                                (ft2 * self.d_scope_draw_delta_mul + 0.5) as i64;
                        }
                    }
                }
            }
        }
    }

    /// C scopeTrigger: copy sample geometry + play offset into the scope
    /// mirror; illegal params or overflowed offset deactivate the scope.
    fn scope_trigger(
        &mut self,
        ch_idx: usize,
        scope_data: &(Option<std::sync::Arc<crate::data::SamplePcm>>, u8, i32, i32, i32),
        position: i32,
    ) {
        let (pcm, flags, length, loop_start, loop_length) = scope_data;
        if let Ok(mut sc) = self.scopes.lock() {
            if ch_idx >= sc.ch.len() {
                return;
            }
            let chs = &mut sc.ch[ch_idx];
            if pcm.is_none() || *length < 1 {
                chs.active = false;
                return;
            }
            let mut loop_type = flags & 3;
            if *loop_length < 1 {
                loop_type = 0;
            }
            let loop_end = loop_start + loop_length;
            chs.pcm = pcm.clone();
            chs.sample16 = flags & crate::consts::SAMPLE_16BIT != 0;
            chs.loop_type = loop_type;
            chs.has_loop = false;
            chs.backwards = false;
            chs.sample_end = if loop_type == 0 { *length as i64 } else { loop_end as i64 };
            chs.loop_start = *loop_start as i64;
            chs.loop_length = *loop_length as i64;
            chs.loop_end = loop_end as i64;
            chs.position = position as i64;
            chs.position_frac = 0;
            if chs.position >= chs.sample_end {
                chs.active = false;
                return;
            }
            chs.active = true;
        }
    }

    fn voice_update_volumes(&mut self, ch_idx: usize, status: u8) {
        let panning = self.voices[ch_idx].panning as usize;
        let f_volume = self.voices[ch_idx].f_volume;
        let target_l = f_volume * self.panning_table[256 - panning];
        let target_r = f_volume * self.panning_table[panning];
        self.voices[ch_idx].f_target_volume_l = target_l;
        self.voices[ch_idx].f_target_volume_r = target_r;

        if !self.volume_ramping {
            self.voices[ch_idx].f_curr_volume_l = target_l;
            self.voices[ch_idx].f_curr_volume_r = target_r;
            self.voices[ch_idx].volume_ramp_length = 0;
            return;
        }

        let voice_trigger_flag = status & CS_TRIGGER_VOICE != 0;
        if voice_trigger_flag {
            // ramp out the old voice / ramp in the new one at the same time
            if self.voices[ch_idx].f_curr_volume_l > 0.0 || self.voices[ch_idx].f_curr_volume_r > 0.0
            {
                let copy = self.voices[ch_idx].clone();
                let f = &mut self.voices[MAX_CHANNELS + ch_idx];
                *f = copy;
                let diff_l = 0.0 - f.f_curr_volume_l;
                let diff_r = 0.0 - f.f_curr_volume_r;
                f.volume_ramp_length = self.quick_vol_ramp_samples;
                f.f_volume_l_delta = diff_l * self.f_quick_vol_ramp_samples_mul;
                f.f_volume_r_delta = diff_r * self.f_quick_vol_ramp_samples_mul;
                f.is_fade_out_voice = true;
            }
            self.voices[ch_idx].f_curr_volume_l = 0.0;
            self.voices[ch_idx].f_curr_volume_r = 0.0;
        }

        let curr_l = self.voices[ch_idx].f_curr_volume_l;
        let curr_r = self.voices[ch_idx].f_curr_volume_r;
        if !voice_trigger_flag && target_l == curr_l && target_r == curr_r {
            self.voices[ch_idx].volume_ramp_length = 0;
        } else {
            let diff_l = target_l - curr_l;
            let diff_r = target_r - curr_r;
            let (ramp_len, ramp_mul) = if status & CS_USE_QUICK_VOLRAMP != 0 {
                (self.quick_vol_ramp_samples, self.f_quick_vol_ramp_samples_mul)
            } else {
                (self.samples_per_tick_int, self.f_samples_per_tick_int_mul)
            };
            self.voices[ch_idx].volume_ramp_length = ramp_len;
            self.voices[ch_idx].f_volume_l_delta = diff_l * ramp_mul;
            self.voices[ch_idx].f_volume_r_delta = diff_r * ramp_mul;
        }
    }

    fn voice_trigger(&mut self, ch_idx: usize, position: i32) {

        let instr_num = self.channels[ch_idx].instr_num as usize;
        let smp_num = self.channels[ch_idx].smp_num as usize;
        // scope trigger data extracted before the mutable scope write
        let scope_data = self
            .module
            .instrument(instr_num)
            .and_then(|ins| ins.samples.get(smp_num))
            .map(|s| (s.pcm.clone(), s.flags, s.length, s.loop_start, s.loop_length));
        match &scope_data {
            Some(d) => self.scope_trigger(ch_idx, d, position),
            None => {
                if let Ok(mut sc) = self.scopes.lock() {
                    if ch_idx < sc.ch.len() {
                        sc.ch[ch_idx].active = false;
                    }
                }
            }
        }

        let pcm = match self.module.instrument(instr_num).and_then(|ins| ins.samples.get(smp_num)) {
            Some(s) => match &s.pcm {
                Some(p) => p.clone(),
                None => {
                    self.voices[ch_idx].active = false;
                    return;
                }
            },
            None => {

                self.voices[ch_idx].active = false;
                return;
            }
        };


        let s = self
            .module
            .instrument(instr_num)
            .and_then(|ins| ins.samples.get(smp_num))
            .unwrap();
        let length = s.length;
        let loop_start = s.loop_start;
        let loop_length = s.loop_length;
        let left_edge_taps = s.left_edge_taps.clone();
        let loop_end = loop_start + loop_length;
        let mut loop_type = get_loop_type(s.flags);

        if length < 1 {

            self.voices[ch_idx].active = false;
            return;
        }
        if loop_length < 1 {
            loop_type = LOOP_DISABLED;
        }

        let v = &mut self.voices[ch_idx];
        v.pcm = Some(pcm);
        v.left_edge_taps = left_edge_taps;
        v.has_loop = false;
        v.sampling_backwards = false;
        v.loop_type = loop_type;
        v.sample_end = if loop_type == LOOP_DISABLED {
            length
        } else {
            loop_end
        };
        v.loop_start = loop_start;
        v.loop_length = loop_length;
        v.position = position;
        v.position_frac = 0;

        if v.position >= v.sample_end {

            v.active = false;
            return;
        }
        v.active = true;

    }

    // ------------------------------------------------------------------
    // mixing
    // ------------------------------------------------------------------

    pub fn do_channel_mixing(&mut self, buffer_position: usize, samples_to_mix: usize) {
        let num_channels = self.module.song.num_channels;
        for i in 0..num_channels {
            if self.voices[i].active {
                let vol_ramp_flag = self.voices[i].volume_ramp_length > 0;
                if !vol_ramp_flag
                    && self.voices[i].f_curr_volume_l == 0.0
                    && self.voices[i].f_curr_volume_r == 0.0
                {
                    // silent voice: advance sampling position only
                    self.update_sampling_position(i, samples_to_mix);
                } else {
                    self.mix_voice(i, buffer_position, samples_to_mix, vol_ramp_flag);
                }
            }

            // volume-ramp fadeout voice
            if self.voices[MAX_CHANNELS + i].active {
                self.mix_voice(MAX_CHANNELS + i, buffer_position, samples_to_mix, true);
            }
        }
    }

    /// Advance a zero-volume voice's position without mixing (keeps it in sync).
    fn update_sampling_position(&mut self, voice_idx: usize, num_samples: usize) {
        let delta = self.voices[voice_idx].delta;
        let position_frac = self.voices[voice_idx].position_frac;
        let mut position = self.voices[voice_idx].position;
        let sample_end = self.voices[voice_idx].sample_end;
        let loop_start = self.voices[voice_idx].loop_start;
        let loop_length = self.voices[voice_idx].loop_length;

        let samples_to_mix = delta * (num_samples as u64); // fixed-point
        let samples = (samples_to_mix >> MIXER_FRAC_BITS) as u32;
        let samples_frac = (samples_to_mix & MIXER_FRAC_MASK) + position_frac;
        position = position.wrapping_add(samples as i32)
            + ((samples_frac >> MIXER_FRAC_BITS) as i32);
        let position_frac = samples_frac & MIXER_FRAC_MASK;

        if (position as u32) < (sample_end as u32) {
            self.voices[voice_idx].position_frac = position_frac;
            self.voices[voice_idx].position = position;
            return;
        }

        // end of sample (or loop) reached
        let loop_type = self.voices[voice_idx].loop_type;
        if loop_type == LOOP_DISABLED {
            self.voices[voice_idx].active = false;
            return;
        }

        if loop_type == LOOP_FORWARD {
            if loop_length >= 2 {
                position = loop_start + ((position - sample_end) % loop_length);
            } else {
                position = loop_start;
            }
        } else {
            // pingpong
            if loop_length >= 2 {
                let overflow = (position - sample_end) as u32;
                let cycles = overflow / (loop_length as u32);
                let phase = overflow % (loop_length as u32);
                position = loop_start + phase as i32;
                self.voices[voice_idx].sampling_backwards ^= (cycles & 1) == 0;
            } else {
                position = loop_start;
            }
        }

        self.voices[voice_idx].has_loop = true;
        self.voices[voice_idx].position_frac = position_frac;
        self.voices[voice_idx].position = position;
    }

    /// Mix one voice into the mix buffer. `ramp` selects the volume-ramping
    /// variant (fadeout voices always ramp).
    fn mix_voice(&mut self, voice_idx: usize, buffer_position: usize, num_samples: usize, ramp: bool) {
        // snapshot voice state into locals (avoids holding borrows across the loop)
        let pcm = match &self.voices[voice_idx].pcm {
            Some(p) => p.clone(),
            None => return,
        };
        let left_edge_taps = self.voices[voice_idx].left_edge_taps.clone();
        let delta = self.voices[voice_idx].delta;
        let mut pos = self.voices[voice_idx].position;
        let mut frac = self.voices[voice_idx].position_frac;
        let sample_end = self.voices[voice_idx].sample_end;
        let loop_start = self.voices[voice_idx].loop_start;
        let loop_length = self.voices[voice_idx].loop_length;
        let loop_end = loop_start + loop_length;
        let loop_type = self.voices[voice_idx].loop_type;
        let mut sb = self.voices[voice_idx].sampling_backwards;
        let mut has_loop = self.voices[voice_idx].has_loop;
        let mut ramp_length = self.voices[voice_idx].volume_ramp_length;
        let is_fade_out = self.voices[voice_idx].is_fade_out_voice;
        let mut vol_l = self.voices[voice_idx].f_curr_volume_l;
        let mut vol_r = self.voices[voice_idx].f_curr_volume_r;
        let mut vol_l_delta = if ramp {
            self.voices[voice_idx].f_volume_l_delta
        } else {
            0.0
        };
        let mut vol_r_delta = if ramp {
            self.voices[voice_idx].f_volume_r_delta
        } else {
            0.0
        };
        let interp = self.interpolation;
        let is16 = pcm.is_16bit();
        // windowed-sinc kernel LUT (selected by resampling delta); empty for
        // other interpolation types
        let sinc_lut: &[f32] = if interp == INTERPOLATION_SINC8 || interp == INTERPOLATION_SINC16
        {
            let tables = sinc::sinc_tables();
            let kernel = tables.kernel_for_delta(delta);
            tables.lut_for(interp, kernel)
        } else {
            &[]
        };

        let end = (buffer_position + num_samples).min(self.mix_buffer_l.len());
        let mut active = true;
        {
            let buf_l = &mut self.mix_buffer_l[buffer_position..end];
            let buf_r = &mut self.mix_buffer_r[buffer_position..end];

            let mut samples_left = num_samples;
            let mut buf_idx = 0usize;

            while samples_left > 0 && active {
                // LIMIT_MIX_NUM: how many samples until we reach sample_end
                let mut samples_to_mix: u32 = {
                    let i = (sample_end - 1 - pos) as i64;
                    let frac32 = frac & MIXER_FRAC_MASK;
                    let dividend = ((i as u64) << MIXER_FRAC_BITS) | (MIXER_FRAC_MASK - frac32);
                    match dividend.checked_div(delta) {
                        Some(p) => (p as u32) + 1,
                        None => u32::MAX,
                    }
                };
                if (samples_to_mix as usize) > samples_left {
                    samples_to_mix = samples_left as u32;
                }

                // LIMIT_MIX_NUM_RAMP
                if ramp {
                    if ramp_length == 0 {
                        vol_l_delta = 0.0;
                        vol_r_delta = 0.0;
                        if is_fade_out {
                            active = false;
                            break;
                        }
                    } else {
                        if samples_to_mix > ramp_length {
                            samples_to_mix = ramp_length;
                        }
                        ramp_length -= samples_to_mix;
                    }
                }

                samples_left -= samples_to_mix as usize;
                if samples_to_mix == 0 {
                    break;
                }

                if sb && loop_type == LOOP_PINGPONG {
                    // ---- backward (ping-pong reverse) chunk ----
                    // C: tmpDelta = 0 - delta (uint64); deltaHi = (int32)((int64)tmpDelta >> 32);
                    //    deltaLo = (uint32)(tmpDelta & MASK)
                    let tmp_delta = delta.wrapping_neg();
                    let rev_base_off = (loop_start + loop_end) as i64;
                    let rpos = !pos;
                    let mut roff = rev_base_off + (rpos as i64);
                    let mut bfrac = frac ^ MIXER_FRAC_MASK;
                    let delta_hi = ((tmp_delta as i64) >> 32) as i32;
                    let delta_lo = (tmp_delta & MIXER_FRAC_MASK) as u32;

                    for _ in 0..samples_to_mix {
                        if buf_idx >= buf_l.len() {
                            break;
                        }
                        let tapfix = if has_loop
                            && roff <= loop_start as i64 + MAX_LEFT_TAPS as i64
                        {
                            Some((left_edge_taps.as_slice(), loop_start))
                        } else {
                            None
                        };
                        let fs = render_sample(&pcm, roff, bfrac, interp, is16, sinc_lut, tapfix);
                        buf_l[buf_idx] += fs * vol_l;
                        buf_r[buf_idx] += fs * vol_r;
                        buf_idx += 1;
                        vol_l += vol_l_delta;
                        vol_r += vol_r_delta;
                        // INC_POS_PINGPONG
                        bfrac = bfrac.wrapping_add(delta_lo as u64);
                        roff += (bfrac >> MIXER_FRAC_BITS) as i64;
                        roff += delta_hi as i64;
                        bfrac &= MIXER_FRAC_MASK;
                    }

                    // END_PINGPONG (backward)
                    bfrac ^= MIXER_FRAC_MASK;
                    pos = !((roff - rev_base_off) as i32);
                    frac = bfrac;

                    // WRAP_PINGPONG_LOOP
                    if pos >= sample_end {
                        let mut guard = 0;
                        while pos >= sample_end && guard < 1_000_000 {
                            pos = pos.wrapping_sub(loop_length);
                            sb = !sb;
                            guard += 1;
                        }
                        has_loop = true;
                    }
                } else {
                    // ---- forward chunk ----
                    for _ in 0..samples_to_mix {
                        if buf_idx >= buf_l.len() {
                            break;
                        }
                        let tapfix = if has_loop
                            && (pos as i64) <= loop_start as i64 + MAX_LEFT_TAPS as i64
                        {
                            Some((left_edge_taps.as_slice(), loop_start))
                        } else {
                            None
                        };
                        let fs = render_sample(&pcm, pos as i64, frac, interp, is16, sinc_lut, tapfix);
                        buf_l[buf_idx] += fs * vol_l;
                        buf_r[buf_idx] += fs * vol_r;
                        buf_idx += 1;
                        vol_l += vol_l_delta;
                        vol_r += vol_r_delta;
                        // INC_POS
                        frac = frac.wrapping_add(delta);
                        pos = pos.wrapping_add((frac >> MIXER_FRAC_BITS) as i32);
                        frac &= MIXER_FRAC_MASK;
                    }

                    if pos >= sample_end {
                        match loop_type {
                            LOOP_DISABLED => {
                                // HANDLE_SAMPLE_END
                                active = false;
                                break;
                            }
                            LOOP_FORWARD => {
                                // WRAP_LOOP
                                let mut guard = 0;
                                while pos >= sample_end && guard < 1_000_000 {
                                    pos = pos.wrapping_sub(loop_length);
                                    guard += 1;
                                }
                                has_loop = true;
                            }
                            _ => {
                                // ping-pong forward chunk done → wrap + flip
                                let mut guard = 0;
                                while pos >= sample_end && guard < 1_000_000 {
                                    pos = pos.wrapping_sub(loop_length);
                                    sb = !sb;
                                    guard += 1;
                                }
                                has_loop = true;
                            }
                        }
                    }
                }
            }
        }

        // write voice state back
        let v = &mut self.voices[voice_idx];
        v.position = pos;
        v.position_frac = frac;
        v.sampling_backwards = sb;
        v.has_loop = has_loop;
        v.volume_ramp_length = ramp_length;
        v.f_curr_volume_l = vol_l;
        v.f_curr_volume_r = vol_r;
        v.active = active;
    }
}

/// Read a raw sample value at logical offset `roff + tap` (zero-filled outside
/// the logical data, matching the padded buffer).
#[inline]
fn read_raw(pcm: &SamplePcm, roff: i64, tap: i64) -> i32 {
    let idx = SMP_LEFT_PAD as i64 + roff + tap;
    match pcm {
        SamplePcm::I8(b) => {
            if idx < 0 || idx as usize >= b.len() {
                0
            } else {
                b[idx as usize] as i32
            }
        }
        SamplePcm::I16(b) => {
            if idx < 0 || idx as usize >= b.len() {
                0
            } else {
                b[idx as usize] as i32
            }
        }
    }
}

/// Read one interpolation tap, applying the loop tap-fix when active.
/// `tapfix` is `Some((left_edge_taps, loop_start))` when the voice has looped
/// and the playhead is within MAX_LEFT_TAPS of loopStart; otherwise taps read
/// the raw padded buffer.
#[inline]
fn read_tap(pcm: &SamplePcm, roff: i64, tap: i64, tapfix: Option<(&[i32], i32)>) -> i32 {
    if let Some((taps, ls)) = tapfix {
        let idx = MAX_LEFT_TAPS as i64 + roff + tap - ls as i64;
        if idx >= 0 && (idx as usize) < taps.len() {
            return taps[idx as usize];
        }
    }
    read_raw(pcm, roff, tap)
}

/// Render one interpolated sample. `roff` is the integer offset into the
/// logical sample data, `frac` the 32-bit fractional position.
#[inline]
fn render_sample(
    pcm: &SamplePcm,
    roff: i64,
    frac: u64,
    interp: u8,
    is16: bool,
    sinc_lut: &[f32],
    tapfix: Option<(&[i32], i32)>,
) -> f32 {
    let scale = if is16 { 1.0 / 32768.0 } else { 1.0 / 128.0 };
    let frac32 = (frac & MIXER_FRAC_MASK) as u32;
    let frac31 = (frac32 >> (MIXER_FRAC_BITS - 31)) as f32;
    let x = frac31 * (1.0 / ((1u32 << 31) as f32));

    match interp {
        INTERPOLATION_DISABLED => (read_tap(pcm, roff, 0, tapfix) as f32) * scale,
        INTERPOLATION_LINEAR => {
            let p1 = read_tap(pcm, roff, 0, tapfix) as f32;
            let p2 = read_tap(pcm, roff, 1, tapfix) as f32;
            (p1 + ((p2 - p1) * x)) * scale
        }
        INTERPOLATION_SINC8 | INTERPOLATION_SINC16 => {
            render_sinc(pcm, roff, frac32, sinc_lut, interp, is16, tapfix)
        }
        INTERPOLATION_QUADRATIC => {
            let p1 = read_tap(pcm, roff, -1, tapfix) as f32;
            let p2 = read_tap(pcm, roff, 0, tapfix) as f32;
            let p3 = read_tap(pcm, roff, 1, tapfix) as f32;
            let a = ((p1 + p3) * 0.5) - p2;
            let b = (p3 - p1) * 0.5;
            let c = p2;
            ((a * x + b) * x + c) * scale
        }
        INTERPOLATION_CUBIC => {
            let p1 = read_tap(pcm, roff, -1, tapfix) as f32;
            let p2 = read_tap(pcm, roff, 0, tapfix) as f32;
            let p3 = read_tap(pcm, roff, 1, tapfix) as f32;
            let p4 = read_tap(pcm, roff, 2, tapfix) as f32;
            let a = ((p4 - p1) * 0.5) + ((p2 - p3) * 1.5);
            let b = ((p1 - (p2 * 2.5)) + (p3 * 2.0)) - (p4 * 0.5);
            let c = (p3 - p1) * 0.5;
            let d = p2;
            (((a * x + b) * x + c) * x + d) * scale
        }
        _ => 0.0,
    }
}

/// Windowed-sinc interpolation: convolve `num_taps` samples around `roff` with
/// the polyphase kernel, linearly interpolating between adjacent phases
/// (ft2-clone `WSINC_INTRP` macro).
#[inline]
fn render_sinc(
    pcm: &SamplePcm,
    roff: i64,
    frac32: u32,
    lut: &[f32],
    interp: u8,
    is16: bool,
    tapfix: Option<(&[i32], i32)>,
) -> f32 {
    let num_taps = if interp == INTERPOLATION_SINC16 {
        SINC16_TAPS
    } else {
        SINC8_TAPS
    };
    let scale = if is16 { 1.0 / 32768.0 } else { 1.0 / 128.0 };

    let phase_int = (frac32 >> SINC_PHASE_SHIFT) as usize; // 0..=255
    let phase_frac =
        ((frac32 & (SINC_PHASE_MASK as u32)) as f32) * ((1.0 / SINC_PHASE_SCALE as f64) as f32);

    let f_sinc = &lut[phase_int * num_taps..];
    let center_offset = (num_taps / 2) - 1;

    let mut f_sum = 0.0f32;
    for tap in 0..num_taps {
        let f_y1 = f_sinc[tap];
        let f_y2 = f_sinc[num_taps + tap]; // next phase
        let weight = f_y1 + ((f_y2 - f_y1) * phase_frac);
        f_sum += read_tap(pcm, roff, tap as i64 - center_offset as i64, tapfix) as f32 * weight;
    }
    f_sum * scale
}