//! C wav renderer (ft2_wav_renderer.c): offline render of the song to a WAV
//! file at a chosen rate, amplification and bit depth, over a start/stop
//! song-position range.

use ft2_core::data::Module;

/// C WDFrequency step table (pbWavFreqUp/Down, ft2_wav_renderer.c:722-756)
pub const FREQ_STEPS: [u32; 10] = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 96000, 192000, 384000];

/// C static wav-renderer state (ft2_wav_renderer.c:42-46)
#[derive(Clone)]
pub struct WavState {
    pub freq: u32,
    pub amp: i16,
    /// C config.masterVol fed to setAudioAmp at render time
    pub master_vol: u16,
    pub bit_depth: u8,
    pub start: u8,
    pub stop: u8,
    pub individual: bool,
}

impl Default for WavState {
    fn default() -> Self {
        Self {
            freq: 44100,
            amp: 10, // C: config.boostLevel
            master_vol: 256,
            bit_depth: 16,
            start: 0,
            stop: 0,
            individual: false,
        }
    }
}

impl WavState {
    /// C showWavRenderer resets the range to the whole song
    pub fn reset(&mut self, song_length: u16) {
        self.start = 0;
        self.stop = (song_length.saturating_sub(1)).min(255) as u8;
    }

    pub fn freq_up(&mut self) {
        if let Some(i) = FREQ_STEPS.iter().position(|f| *f == self.freq) {
            if i + 1 < FREQ_STEPS.len() {
                self.freq = FREQ_STEPS[i + 1];
            }
        }
    }

    pub fn freq_down(&mut self) {
        if let Some(i) = FREQ_STEPS.iter().position(|f| *f == self.freq) {
            if i > 0 {
                self.freq = FREQ_STEPS[i - 1];
            }
        }
    }

    pub fn amp_up(&mut self) {
        if self.amp < 32 {
            self.amp += 1;
        }
    }

    pub fn amp_down(&mut self) {
        if self.amp > 1 {
            self.amp -= 1;
        }
    }

    pub fn start_up(&mut self, song_length: u16) {
        if (self.start as u16) >= song_length.saturating_sub(1) {
            return;
        }
        self.start += 1;
        let lim = (song_length.saturating_sub(1)).min(255) as u8;
        self.stop = self.start.max(self.stop).min(lim);
    }

    pub fn start_down(&mut self) {
        if self.start > 0 {
            self.start -= 1;
        }
    }

    pub fn end_up(&mut self, song_length: u16) {
        // u8: C's >= 255 is == 255 here
        if self.stop == 255 {
            return;
        }
        self.stop += 1;
        let lim = (song_length.saturating_sub(1)).min(255) as u8;
        self.stop = self.start.max(self.stop).min(lim);
    }

    pub fn end_down(&mut self, song_length: u16) {
        if self.stop > 0 {
            self.stop -= 1;
        }
        // C pbWavSongEndDown: stop = MIN(MAX(start,stop), songLength-1)
        let lim = (song_length.saturating_sub(1)).min(255) as u8;
        self.stop = self.start.max(self.stop).min(lim);
    }

    /// C wavRender clamps the range to the song length
    pub fn clamp_range(&mut self, song_length: u16) {
        let lim = (song_length.saturating_sub(1)).min(255) as u8;
        self.start = self.start.min(lim);
        self.stop = self.start.max(self.stop).min(lim);
    }
}

/// C dump_Close's WAV header with C's format codes (1 = PCM, 3 = IEEE float)
fn wav_header(freq: u32, bits: u8, data_len: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data_len).to_le_bytes());
    h.extend_from_slice(b"WAVE");
    h.extend_from_slice(b"fmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&if bits == 32 { 3u16 } else { 1u16 }.to_le_bytes());
    h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&freq.to_le_bytes());
    h.extend_from_slice(&((freq * 2 * bits as u32) / 8).to_le_bytes());
    h.extend_from_slice(&((2 * bits as u32) / 8).to_le_bytes());
    h.extend_from_slice(&bits.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data_len.to_le_bytes());
    h
}

/// C renderWavThread offline: play the song from the start position on a
/// fresh engine at the render rate and capture the mix until the stop
/// position (or speed 0), writing 16-bit PCM or 32-bit float
pub fn render_offline(module: &Module, st: &WavState) -> Result<Vec<u8>, ()> {
    render_offline_inner(module, st, None)
}

/// C renderWavIndividualTracksThread: the same offline render with every
/// channel except `only` muted via dontRenderThisChannel (and all channels
/// unmuted first, like C's oldMutes pass)
pub fn render_offline_channel(module: &Module, st: &WavState, only: usize) -> Result<Vec<u8>, ()> {
    render_offline_inner(module, st, Some(only))
}

fn render_offline_inner(module: &Module, st: &WavState, only: Option<usize>) -> Result<Vec<u8>, ()> {
    let mut eng = ft2_core::engine::Engine::new(st.freq);
    let mut m = module.clone();
    // C dump_Init sets the live song's global volume to 64 for the render
    m.song.global_volume = 64;
    eng.load_module(m);
    eng.set_audio_amp(st.amp.max(0) as u8, st.master_vol, st.bit_depth == 32);
    eng.set_song_pos(st.start as i16, 0, true);
    eng.start_playing(ft2_core::consts::PLAYMODE_SONG, 0);
    eng.stop_voices();
    // C sets dontRenderThisChannel after the per-channel reset
    for k in 0..ft2_core::consts::MAX_CHANNELS {
        if let Some(ch) = eng.channels.get_mut(k) {
            if only.is_some() {
                ch.channel_off = false;
            }
            ch.dont_render_this_channel = match only {
                Some(j) => k != j,
                None => false,
            };
        }
    }

    let mut left: Vec<f32> = Vec::new();
    let mut right: Vec<f32> = Vec::new();
    let mut buf_l = vec![0.0f32; 4096];
    let mut buf_r = vec![0.0f32; 4096];
    let mut reached = false;
    // safety cap: ~20 minutes at the render rate
    let cap = (st.freq as usize) * 60 * 20 * 2;
    for _ in 0..cap.div_ceil(4096) {
        eng.render_stereo(&mut buf_l, &mut buf_r);
        left.extend_from_slice(&buf_l);
        right.extend_from_slice(&buf_r);
        let (sp, row, tick) = eng.position();
        if sp == st.stop as u16 && row == 0 && tick == 1 {
            reached = true;
        }
        let speed = eng.module.song.speed;
        if (reached && row == 0 && tick == 1) || speed == 0 {
            break;
        }
    }
    eng.stop_playing();

    let n = left.len();
    let mut body: Vec<u8> = Vec::with_capacity(n * 4);
    if st.bit_depth == 32 {
        for i in 0..n {
            body.extend_from_slice(&left[i].to_le_bytes());
            body.extend_from_slice(&right[i].to_le_bytes());
        }
    } else {
        for i in 0..n {
            let l = (left[i] * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
            let r = (right[i] * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
            body.extend_from_slice(&l.to_le_bytes());
            body.extend_from_slice(&r.to_le_bytes());
        }
    }
    if !body.len().is_multiple_of(2) {
        body.push(0); // C dump_Close pad byte
    }
    let mut out = wav_header(st.freq, st.bit_depth, body.len() as u32);
    out.extend_from_slice(&body);
    Ok(out)
}

/// C drawWavRenderer button set (shared with the pressed-state hit list)
pub const WAV_BUTTONS: [crate::framework::PushButton; 10] = [
    crate::framework::PushButton {
        x: 3,
        y: 111,
        w: 53,
        h: 43,
        cap1: "Export",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 3,
        y: 155,
        w: 53,
        h: 16,
        cap1: "Exit",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 253,
        y: 114,
        w: 18,
        h: 13,
        cap1: "\x01",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 270,
        y: 114,
        w: 18,
        h: 13,
        cap1: "\x02",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 253,
        y: 128,
        w: 18,
        h: 13,
        cap1: "\x01",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 270,
        y: 128,
        w: 18,
        h: 13,
        cap1: "\x02",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 138,
        y: 142,
        w: 18,
        h: 13,
        cap1: "\x01",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 155,
        y: 142,
        w: 18,
        h: 13,
        cap1: "\x02",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 253,
        y: 142,
        w: 18,
        h: 13,
        cap1: "\x01",
        cap2: None,
    },
    crate::framework::PushButton {
        x: 270,
        y: 142,
        w: 18,
        h: 13,
        cap1: "\x02",
        cap2: None,
    },
];

/// C drawWavRenderer
pub fn draw_wav(v: &mut crate::video::Video, st: &WavState, held: Option<[u16; 4]>) {
    use crate::video::{Font, PAL_DESKTOP, PAL_DSKTOP2, PAL_FORGRND};
    crate::framework::draw_framework(v, 0, 92, 291, 17, true);
    crate::framework::draw_framework(v, 0, 109, 59, 64, true);
    crate::framework::draw_framework(v, 59, 109, 232, 64, true);
    v.text_out_shadow(Font::Font1, 4, 96, PAL_FORGRND, PAL_DSKTOP2, "WAV exporting:");
    v.text_out_shadow(Font::Font1, 146, 96, PAL_FORGRND, PAL_DSKTOP2, "16-bit");
    v.text_out_shadow(Font::Font1, 211, 96, PAL_FORGRND, PAL_DSKTOP2, "32-bit (float)");
    v.text_out_shadow(Font::Font1, 63, 116, PAL_FORGRND, PAL_DSKTOP2, "Audio output rate");
    v.text_out_shadow(Font::Font1, 63, 130, PAL_FORGRND, PAL_DSKTOP2, "Amplification");
    v.text_out_shadow(Font::Font1, 63, 144, PAL_FORGRND, PAL_DSKTOP2, "Start pos");
    v.text_out_shadow(Font::Font1, 181, 144, PAL_FORGRND, PAL_DSKTOP2, "Stop pos");
    v.text_out_shadow(Font::Font1, 79, 159, PAL_FORGRND, PAL_DSKTOP2, "Render individual tracks");
    // bit-depth radios + individual-tracks checkbox
    crate::inst_ed::draw_radio(v, 130, 95, st.bit_depth == 16, crate::framework::rect_held(held, [130, 95, 52, 11]));
    crate::inst_ed::draw_radio(v, 195, 95, st.bit_depth == 32, crate::framework::rect_held(held, [195, 95, 93, 11]));
    crate::inst_ed::draw_checkbox(v, 62, 157, st.individual, crate::framework::rect_held(held, [62, 157, 159, 12]));
    // readouts
    v.fill_rect(194, 116, 56, 8, PAL_DESKTOP);
    v.text_out_fixed(Font::Font1, 194, 116, PAL_FORGRND, PAL_DESKTOP, &format!("{:6}", st.freq));
    v.text_out(Font::Font1, 236, 116, PAL_FORGRND, "Hz");
    v.fill_rect(229, 130, 21, 8, PAL_DESKTOP);
    v.text_out(Font::Font1, 229, 130, PAL_FORGRND, &format!("{:02}", st.amp));
    v.char_out(Font::Font1, 243, 130, PAL_FORGRND, b'x');
    v.fill_rect(122, 144, 13, 8, PAL_DESKTOP);
    v.hex_out_fg(122, 144, PAL_FORGRND, st.start as u32, 2);
    v.fill_rect(237, 144, 13, 8, PAL_DESKTOP);
    v.hex_out_fg(237, 144, PAL_FORGRND, st.stop as u32, 2);
    // buttons
    for b in WAV_BUTTONS {
        crate::framework::draw_push_button(v, &b, crate::framework::btn_is_held(held, &b));
    }
}
