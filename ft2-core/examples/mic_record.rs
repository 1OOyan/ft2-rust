// Tool output goes to stdout on purpose: these binaries are pipes for humans
// and scripts (compare runs, dumps, probes), so the print_stdout lint is
// allowed file-wide with that reason; product code keeps its traces on stderr.
#![allow(clippy::print_stdout)]
//! Temporary demo: record 3 s from the selected input and write a WAV.
use cpal::traits::{DeviceTrait, HostTrait};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let dev = args.get(1).cloned();
    let host = cpal::default_host();
    if let Some(_name) = dev.as_deref() {
        if let Ok(ds) = host.input_devices() {
            for d in ds {
                if let Ok(desc) = d.description() {
                    println!("candidate: {}", desc.name());
                }
            }
        }
    }
    match ft2_core::sampling::start(48000, false, dev.as_deref()) {
        Ok(mut sp) => {
            std::thread::sleep(std::time::Duration::from_millis(3000));
            let (left, _, len) = sp.stop();
            let peak = left.iter().map(|v| v.abs()).max().unwrap_or(0);
            println!("recorded {len} samples, peak {peak}");
            // write WAV
            let mut f = std::fs::File::create("/tmp/mic_record.wav")?;
            use std::io::Write;
            let data_len = (left.len() as u32) * 2;
            f.write_all(b"RIFF")?;
            f.write_all(&(36 + data_len).to_le_bytes())?;
            f.write_all(b"WAVEfmt ")?;
            f.write_all(&16u32.to_le_bytes())?;
            f.write_all(&1u16.to_le_bytes())?;
            f.write_all(&1u16.to_le_bytes())?;
            f.write_all(&48000u32.to_le_bytes())?;
            f.write_all(&(48000u32 * 2).to_le_bytes())?;
            f.write_all(&2u16.to_le_bytes())?;
            f.write_all(&16u16.to_le_bytes())?;
            f.write_all(b"data")?;
            f.write_all(&data_len.to_le_bytes())?;
            for v in &left {
                f.write_all(&v.to_le_bytes())?;
            }
        }
        Err(e) => println!("start failed: {e}"),
    }
    Ok(())
}
