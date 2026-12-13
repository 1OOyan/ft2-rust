//! Per-channel replayer state. Transcribed field-for-field from ft2-clone's
//! `channel_t`. The C `smpPtr`/`instrPtr` raw pointers become instrument/sample
//! indices resolved against the [`Module`](crate::data::song::Module) by the
//! replayer/mixer (safe in Rust, no lifetimes).

use crate::consts::*;

#[derive(Clone, Debug)]
pub struct Channel {
    // --- control flags ---
    /// WAV-render "render individual tracks" mode: skip this channel.
    pub dont_render_this_channel: bool,
    pub key_off: bool,
    /// Channel muted (from the global channel-mute list).
    pub channel_off: bool,
    /// Instrument muted.
    pub mute: bool,
    /// Effect 3xxx semitone portamento mode.
    pub semitone_porta_mode: bool,

    /// Status flags consumed by the mixer each tick (CS_*/CF_*).
    pub status: u8,
    /// C tmpStatus: the status copy updateVoices keeps for the sync queues
    /// (piano/scope gates read this, not the cleared status).
    pub tmp_status: u8,

    // --- note / instrument ---
    pub relative_note: i8,
    pub finetune: i8,
    pub smp_num: u8,
    pub instr_num: u8,
    pub efx_data: u8,
    /// Current extended effect number (0..35, the "more effects" index).
    pub efx: u8,
    pub sample_offset: u8,
    pub tremor_param: u8,
    pub tremor_pos: u8,

    // --- slide / vibrato / tremolo state ---
    pub glob_vol_slide_speed: u8,
    pub panning_slide_speed: u8,
    /// Low nibble = vibrato type, high nibble = tremolo type.
    pub vib_trem_ctrl: u8,
    /// 0 = none, 1 = up, 2 = down.
    pub portamento_direction: u8,
    pub vibrato_pos: u8,
    pub tremolo_pos: u8,
    pub vibrato_speed: u8,
    pub vibrato_depth: u8,
    pub tremolo_speed: u8,
    pub tremolo_depth: u8,

    // --- pattern loop ---
    pub pattern_loop_start_row: u8,
    pub pattern_loop_counter: u8,

    // --- slide speeds ---
    pub vol_slide_speed: u8,
    pub f_vol_slide_up_speed: u8,
    pub f_vol_slide_down_speed: u8,
    pub f_pitch_slide_up_speed: u8,
    pub f_pitch_slide_down_speed: u8,
    pub ef_pitch_slide_up_speed: u8,
    pub ef_pitch_slide_down_speed: u8,
    pub pitch_slide_up_speed: u8,
    pub pitch_slide_down_speed: u8,
    pub note_retrig_speed: u8,
    pub note_retrig_counter: u8,
    pub note_retrig_vol: u8,

    // --- volume / pan / envelope positions ---
    pub vol_column_vol: u8,
    pub note_num: u8,
    pub pan_env_pos: u8,
    pub auto_vib_pos: u8,
    pub vol_env_pos: u8,
    pub real_vol: u8,
    pub old_vol: u8,
    pub out_vol: u8,
    pub old_pan: u8,
    pub out_pan: u8,
    pub final_pan: u8,

    // --- signed 16-bit state ---
    pub midi_pitch: i16,
    pub vol_env_delta: i16,
    pub vol_env_value: i16,
    pub pan_env_delta: i16,
    pub pan_env_value: i16,

    // --- unsigned 16-bit state ---
    pub out_period: u16,
    pub real_period: u16,
    pub final_period: u16,
    /// (instr << 8) | note, for retrig/note-delay.
    pub copy_of_instr_and_note: u16,
    pub portamento_target_period: u16,
    pub portamento_speed: u16,
    pub vol_env_tick: u16,
    pub pan_env_tick: u16,
    pub auto_vib_amp: u16,
    pub auto_vib_sweep: u16,
    pub midi_vib_depth: u16,
    pub fadeout_vol: u16,
    pub fadeout_speed: u16,

    // --- misc ---
    /// Sample start position in 8.8 fixed point (from 9xx Set Sample Offset).
    pub smp_start_pos: i32,
    /// Final volume 0.0..1.0 computed by updateVolPanAutoVib.
    pub f_final_vol: f32,
    /// Last note sent to the MIDI out for this channel (0 = none), so
    /// retriggers and key-offs emit matching NoteOff/NoteOn pairs.
    pub midi_last_note: u8,
    /// Last instrument number announced to the MIDI out for this channel.
    pub midi_last_ins: u8,
}

impl Channel {
    /// A fresh channel in the state `resetChannels()` produces: zeroed, then
    /// pan centered, status = CS_UPDATE_VOL, instrument 0.
    pub fn new() -> Self {
        Self {
            dont_render_this_channel: false,
            key_off: false,
            channel_off: false,
            mute: false,
            semitone_porta_mode: false,
            status: CS_UPDATE_VOL,
            tmp_status: 0,
            relative_note: 0,
            finetune: 0,
            midi_last_note: 0,
            midi_last_ins: 0,
            smp_num: 0,
            instr_num: 0,
            efx_data: 0,
            efx: 0,
            sample_offset: 0,
            tremor_param: 0,
            tremor_pos: 0,
            glob_vol_slide_speed: 0,
            panning_slide_speed: 0,
            vib_trem_ctrl: 0,
            portamento_direction: 0,
            vibrato_pos: 0,
            tremolo_pos: 0,
            vibrato_speed: 0,
            vibrato_depth: 0,
            tremolo_speed: 0,
            tremolo_depth: 0,
            pattern_loop_start_row: 0,
            pattern_loop_counter: 0,
            vol_slide_speed: 0,
            f_vol_slide_up_speed: 0,
            f_vol_slide_down_speed: 0,
            f_pitch_slide_up_speed: 0,
            f_pitch_slide_down_speed: 0,
            ef_pitch_slide_up_speed: 0,
            ef_pitch_slide_down_speed: 0,
            pitch_slide_up_speed: 0,
            pitch_slide_down_speed: 0,
            note_retrig_speed: 0,
            note_retrig_counter: 0,
            note_retrig_vol: 0,
            vol_column_vol: 0,
            note_num: 0,
            pan_env_pos: 0,
            auto_vib_pos: 0,
            vol_env_pos: 0,
            real_vol: 0,
            old_vol: 0,
            out_vol: 0,
            old_pan: 128,
            out_pan: 128,
            final_pan: 128,
            midi_pitch: 0,
            vol_env_delta: 0,
            vol_env_value: 0,
            pan_env_delta: 0,
            pan_env_value: 0,
            out_period: 0,
            real_period: 0,
            final_period: 0,
            copy_of_instr_and_note: 0,
            portamento_target_period: 0,
            portamento_speed: 0,
            vol_env_tick: 0,
            pan_env_tick: 0,
            auto_vib_amp: 0,
            auto_vib_sweep: 0,
            midi_vib_depth: 0,
            fadeout_vol: 0,
            fadeout_speed: 0,
            smp_start_pos: 0,
            f_final_vol: 0.0,
        }
    }

    /// Reset to the `resetChannels()` state (keeps `channel_off` as given).
    pub fn reset(&mut self, channel_off: bool) {
        *self = Self::new();
        self.channel_off = channel_off;
    }
}

impl Default for Channel {
    fn default() -> Self {
        Self::new()
    }
}
