//! ft2-cli: headless XM→WAV renderer + real-time cpal playback.

use ft2_core::{
    consts::PLAYMODE_SONG, engine::Engine, loader::load_module_auto, playback::Player,
};
use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("ft2-cli — FastTracker II clone (Rust engine)\n");
        eprintln!("usage:");
        eprintln!("  ft2-cli render <in.xm> <out.wav> [--seconds N] [--freq HZ]");
        eprintln!("  ft2-cli play <in.xm> [--seconds N]   (N omitted: play until Ctrl+C)");
        exit(1);
    }

    match args[0].as_str() {
        "render" => {
            if args.len() < 3 {
                eprintln!("usage: ft2-cli render <in.xm> <out.wav> [--seconds N] [--freq HZ]");
                exit(1);
            }
            let input = &args[1];
            let output = &args[2];
            let mut seconds = 10.0f32;
            let mut freq = 48_000u32;
            let mut i = 3;
            while i < args.len() {
                match args[i].as_str() {
                    "--seconds" => {
                        seconds = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(10.0);
                        i += 2;
                    }
                    "--freq" => {
                        freq = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(48_000);
                        i += 2;
                    }
                    _ => {
                        i += 1;
                    }
                }
            }
            render(input, output, seconds, freq);
        }
        "play" => {
            if args.len() < 2 {
                eprintln!("usage: ft2-cli play <in.xm> [--seconds N]");
                exit(1);
            }
            let input = &args[1];
            let mut seconds = None;
            let mut i = 2;
            while i < args.len() {
                if args[i] == "--seconds" {
                    seconds = args.get(i + 1).and_then(|s| s.parse().ok());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            play(input, seconds);
        }
        other => {
            eprintln!("unknown command: {other}");
            exit(1);
        }
    }
}

fn play(input: &str, seconds: Option<f32>) {
    let bytes = match std::fs::read(input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("failed to read {input}: {e}");
            exit(1);
        }
    };

    let player = match Player::new() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("audio playback unavailable: {e}");
            eprintln!("(hint: use `ft2-cli render` for headless output)");
            exit(1);
        }
    };

    player.load(bytes);
    player.play();
    println!("playing {input} ... (Ctrl+C to stop)");

    match seconds {
        Some(secs) => std::thread::sleep(std::time::Duration::from_secs_f32(secs)),
        None => {
            while player.is_running() {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }

    let frames = player.frames_rendered();
    println!("rendered {frames} frames through the audio device");
    player.quit();
    // `player` (and its cpal stream) drops here -> playback stops
}

fn render(input: &str, output: &str, seconds: f32, freq: u32) {
    let data = match std::fs::read(input) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("failed to read {input}: {e}");
            exit(1);
        }
    };
    let module = match load_module_auto(&data) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("failed to load XM: {e}");
            exit(1);
        }
    };

    let mut engine = Engine::new(freq);
    engine.load_module(module);
    engine.start_playing(PLAYMODE_SONG, 0);

    let total = (seconds * freq as f32) as usize;
    let mut writer = match WavWriter16::create(output, 2, freq) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("failed to create {output}: {e}");
            exit(1);
        }
    };

    let chunk = 4096usize;
    let mut l = vec![0.0f32; chunk];
    let mut r = vec![0.0f32; chunk];
    let mut done = 0usize;
    while done < total {
        let n = chunk.min(total - done);
        engine.render_stereo(&mut l[..n], &mut r[..n]);
        for i in 0..n {
            writer.write_sample(l[i]);
            writer.write_sample(r[i]);
        }
        done += n;
    }
    writer.finalize();
    println!("rendered {seconds}s of {input} -> {output} ({freq} Hz)");
}

/// Minimal 16-bit PCM stereo WAV writer (no external deps).
struct WavWriter16 {
    file: std::fs::File,
    data_bytes: u32,
    channels: u16,
    sample_rate: u32,
}

impl WavWriter16 {
    fn create(path: &str, channels: u16, sample_rate: u32) -> std::io::Result<Self> {
        let file = std::fs::File::create(path)?;
        let mut w = WavWriter16 {
            file,
            data_bytes: 0,
            channels,
            sample_rate,
        };
        // RIFF header placeholder (patched on finalize)
        w.write_header()?;
        Ok(w)
    }

    fn write_header(&mut self) -> std::io::Result<()> {
        use std::io::Write;
        let bits = 16u16;
        let byte_rate = self.sample_rate * (self.channels as u32) * (bits as u32 / 8);
        let block_align = self.channels * (bits / 8);
        let mut hdr = Vec::new();
        hdr.extend_from_slice(b"RIFF");
        hdr.extend_from_slice(&0u32.to_le_bytes()); // file size - 8 (placeholder)
        hdr.extend_from_slice(b"WAVE");
        hdr.extend_from_slice(b"fmt ");
        hdr.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
        hdr.extend_from_slice(&1u16.to_le_bytes()); // PCM
        hdr.extend_from_slice(&self.channels.to_le_bytes());
        hdr.extend_from_slice(&self.sample_rate.to_le_bytes());
        hdr.extend_from_slice(&byte_rate.to_le_bytes());
        hdr.extend_from_slice(&block_align.to_le_bytes());
        hdr.extend_from_slice(&bits.to_le_bytes());
        hdr.extend_from_slice(b"data");
        hdr.extend_from_slice(&0u32.to_le_bytes()); // data size (placeholder)
        self.file.write_all(&hdr)?;
        Ok(())
    }

    fn write_sample(&mut self, s: f32) {
        use std::io::Write;
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        let _ = self.file.write_all(&v.to_le_bytes());
        self.data_bytes += 2;
    }

    fn finalize(mut self) {
        use std::io::{Seek, SeekFrom, Write};
        let file_size = 36 + self.data_bytes;
        let _ = self.file.seek(SeekFrom::Start(4));
        let _ = self.file.write_all(&file_size.to_le_bytes());
        let _ = self.file.seek(SeekFrom::Start(40));
        let _ = self.file.write_all(&self.data_bytes.to_le_bytes());
        let _ = self.file.flush();
    }
}