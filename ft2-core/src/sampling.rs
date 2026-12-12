//! C live sample recording (ft2_sampling.c): opens the audio input device
//! and appends the captured samples to the target sample slot while a
//! scrolling preview buffer feeds the sample editor's waveform area.

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// C PREVIEW_SAMPLES (non-Win/Mac branch of ft2_sampling.c:29)
pub const PREVIEW_SAMPLES: usize = 8192;
/// C MAX_SAMPLE_LEN (ft2_replayer.h:65)
pub const MAX_SAMPLE_LEN: i32 = 0x3FFF_FFFF;

/// C static recording state (ft2_sampling.c:32-36)
#[derive(Default)]
pub struct SamplerData {
    pub left: Vec<i16>,
    pub right: Vec<i16>,
    pub curr_len: i32,
    samples_sampled: u32,
    old_preview_pos: i32,
    /// double-buffered preview windows: [buf0 left | buf0 right | buf1 left | buf1 right]
    pub prev: Vec<i16>,
    pub curr_num: usize,
    pub draw_flag: bool,
    pub out_of_memory: bool,
    pub no_more_room: bool,
}

fn callback(d: &Mutex<SamplerData>, src: &[i16], stereo: bool) {
    let Ok(mut g) = d.lock() else { return };
    let stride = if stereo { 2 } else { 1 };
    let samples = src.len() / stride;
    if samples == 0 {
        return;
    }
    // C reallocates first and rolls the chunk back on overflow; the pre-check
    // has the same observable effect (length never exceeds MAX_SAMPLE_LEN)
    let extra = samples as i64;
    if g.left.len() as i64 + extra > MAX_SAMPLE_LEN as i64 {
        g.no_more_room = true;
        return;
    }
    if stereo && g.right.len() as i64 + extra > MAX_SAMPLE_LEN as i64 {
        g.no_more_room = true;
        return;
    }
    if stereo {
        for i in 0..samples {
            g.left.push(src[i * 2]);
            g.right.push(src[i * 2 + 1]);
        }
    } else {
        g.left.extend_from_slice(&src[..samples]);
    }
    let len = g.left.len() as i32;
    if len > MAX_SAMPLE_LEN {
        g.left.truncate(MAX_SAMPLE_LEN as usize);
        g.no_more_room = true;
        return;
    }
    g.curr_len = len;

    // C: every PREVIEW_SAMPLES gathered, refresh the display buffer
    g.samples_sampled += samples as u32;
    if g.samples_sampled >= PREVIEW_SAMPLES as u32 {
        g.samples_sampled -= PREVIEW_SAMPLES as u32;
        if g.old_preview_pos > 0 {
            let off = g.old_preview_pos as usize;
            if off + PREVIEW_SAMPLES <= g.left.len() {
                let base = (g.curr_num ^ 1) * PREVIEW_SAMPLES * 2;
                let win: Vec<i16> = g.left[off..off + PREVIEW_SAMPLES].to_vec();
                g.prev[base..base + PREVIEW_SAMPLES].copy_from_slice(&win);
                if stereo && off + PREVIEW_SAMPLES <= g.right.len() {
                    let win_r: Vec<i16> = g.right[off..off + PREVIEW_SAMPLES].to_vec();
                    g.prev[base + PREVIEW_SAMPLES..base + PREVIEW_SAMPLES * 2]
                        .copy_from_slice(&win_r);
                }
                g.draw_flag = true;
            }
        }
        g.old_preview_pos = len - PREVIEW_SAMPLES as i32;
    }
}

pub struct Sampler {
    pub stereo: bool,
    pub rate: u32,
    data: Arc<Mutex<SamplerData>>,
    stream: Option<Box<dyn cpal::traits::StreamTrait>>,
}

/// C startSampling's device open: returns Err when the input device or the
/// requested format cannot be opened
pub fn start(rate: u32, stereo: bool) -> Result<Sampler, &'static str> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("couldn't open the input device")?;
    let cfg = cpal::StreamConfig {
        channels: if stereo { 2 } else { 1 },
        sample_rate: rate,
        buffer_size: cpal::BufferSize::Default,
    };
    let data = Arc::new(Mutex::new(SamplerData {
        prev: vec![0i16; PREVIEW_SAMPLES * 4],
        ..Default::default()
    }));
    let d = data.clone();
    let stream = device
        .build_input_stream::<i16, _, _>(
            cfg,
            move |buf: &[i16], _| callback(&d, buf, stereo),
            |e| eprintln!("ft2 sampling stream error: {e}"),
            None,
        )
        .map_err(|_| "couldn't open the input device")?;
    stream
        .play()
        .map_err(|_| "couldn't open the input device")?;
    Ok(Sampler {
        stereo,
        rate,
        data,
        stream: Some(Box::new(stream)),
    })
}

impl Sampler {
    /// C stopSampling: closes the record device and hands the captured data
    /// back; the caller writes it into the sample slots
    pub fn stop(&mut self) -> (Vec<i16>, Vec<i16>, i32) {
        self.stream = None;
        if let Ok(g) = self.data.lock() {
            (g.left.clone(), g.right.clone(), g.curr_len)
        } else {
            (Vec::new(), Vec::new(), 0)
        }
    }

    /// C handleSamplingUpdates' error flags (cleared on read)
    pub fn poll_flags(&mut self) -> (bool, bool, bool) {
        if let Ok(mut g) = self.data.lock() {
            let (oom, nr, draw) = (g.out_of_memory, g.no_more_room, g.draw_flag);
            g.out_of_memory = false;
            g.no_more_room = false;
            g.draw_flag = false;
            (oom, nr, draw)
        } else {
            (false, false, false)
        }
    }

    /// C drawSamplingPreview's source window for the current preview buffer
    pub fn preview_window(&self) -> (bool, Vec<i16>, Vec<i16>) {
        if let Ok(g) = self.data.lock() {
            let base = g.curr_num * PREVIEW_SAMPLES * 2;
            (
                self.stereo,
                g.prev[base..base + PREVIEW_SAMPLES].to_vec(),
                g.prev[base + PREVIEW_SAMPLES..base + PREVIEW_SAMPLES * 2].to_vec(),
            )
        } else {
            (false, Vec::new(), Vec::new())
        }
    }

    /// C currPreviewBufNum ^= 1 after a preview draw
    pub fn flip_preview(&mut self) {
        if let Ok(mut g) = self.data.lock() {
            g.curr_num ^= 1;
        }
    }

    pub fn curr_len(&self) -> i32 {
        self.data.lock().map(|g| g.curr_len).unwrap_or(0)
    }
}