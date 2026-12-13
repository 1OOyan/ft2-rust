// Tool output goes to stdout on purpose: these binaries are pipes for humans
// and scripts (compare runs, dumps, probes), so the print_stdout lint is
// allowed file-wide with that reason; product code keeps its traces on stderr.
#![allow(clippy::print_stdout)]
//! Detailed single-file comparison: per-window waveform/envelope correlation
//! plus a cross-correlation offset search. Diagnoses outliers like `rotten`.
//!
//! Usage: cargo run -p ft2-core --example compare_detail -- <file.xm> <raw> <rate> <secs>

use ft2_core::consts::PLAYMODE_SONG;
use ft2_core::engine::Engine;
use ft2_core::loader::load_xm;

fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    if n == 0 {
        return 0.0;
    }
    let (a, b) = (&a[..n], &b[..n]);
    let ma = a.iter().sum::<f64>() / n as f64;
    let mb = b.iter().sum::<f64>() / n as f64;
    let mut num = 0.0;
    let mut da = 0.0;
    let mut db = 0.0;
    for i in 0..n {
        let x = a[i] - ma;
        let y = b[i] - mb;
        num += x * y;
        da += x * x;
        db += y * y;
    }
    if da <= 0.0 || db <= 0.0 {
        0.0
    } else {
        num / (da * db).sqrt()
    }
}

fn rms_env(x: &[f64], win: usize) -> Vec<f64> {
    x.chunks(win.max(1)).map(|c| (c.iter().map(|v| v * v).sum::<f64>() / c.len() as f64).sqrt()).collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        eprintln!("usage: compare_detail <file.xm> <raw> <rate> <secs>");
        std::process::exit(1);
    }
    let path = &args[0];
    let raw_path = &args[1];
    let rate: usize = args[2].parse()?;
    let secs: f32 = args[3].parse()?;
    let n = (rate as f32 * secs) as usize;

    // reference (libxmp 16-bit stereo LE -> mono)
    let bytes = std::fs::read(raw_path)?;
    let np = bytes.len() / 4;
    let reference: Vec<f64> = (0..np)
        .map(|i| {
            let l = i16::from_le_bytes([bytes[4 * i], bytes[4 * i + 1]]) as f64 / 32768.0;
            let r = i16::from_le_bytes([bytes[4 * i + 2], bytes[4 * i + 3]]) as f64 / 32768.0;
            (l + r) * 0.5
        })
        .collect();

    // ours
    let data = std::fs::read(path)?;
    let module = load_xm(&data)?;
    let mut engine = Engine::new(rate as u32);
    engine.load_module(module);
    engine.start_playing(PLAYMODE_SONG, 0);
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let mut done = 0;
    while done < n {
        let c = 8192.min(n - done);
        engine.render_stereo(&mut l[done..done + c], &mut r[done..done + c]);
        done += c;
    }
    let our: Vec<f64> = l.iter().zip(r.iter()).map(|(&a, &b)| (a as f64 + b as f64) * 0.5).collect();

    let m = our.len().min(reference.len());
    let (our, reference) = (&our[..m], &reference[..m]);

    // per-window waveform correlation (0.25 s)
    let win = (rate as f32 * 0.25) as usize;
    println!("per-0.25s waveform correlation:");
    let mut chunks = Vec::new();
    let mut i = 0;
    while i + win <= m {
        let c = pearson(&our[i..i + win], &reference[i..i + win]);
        chunks.push(format!("{c:+.2}"));
        i += win;
    }
    println!("  {}", chunks.join(" "));

    // cross-correlation offset search (ours shifted vs reference), +-1000 samples
    let mut best = (0i64, 0.0f64);
    for off in -1000..=1000i64 {
        let (a, b) = if off >= 0 {
            let o = off as usize;
            (&our[o..], &reference[..m - o])
        } else {
            let k = (-off) as usize;
            (&our[..m - k], &reference[k..])
        };
        let c = pearson(a, b);
        if c > best.1 {
            best = (off, c);
        }
    }
    println!(
        "best cross-corr offset: {:+} samples -> corr {:+.3} (zero-offset corr {:+.3})",
        best.0,
        best.1,
        pearson(our, reference)
    );

    // envelope correlation per 0.5s for context
    let ewin = (rate as f32 * 0.025) as usize;
    println!("env_corr={:+.3}", pearson(&rms_env(our, ewin), &rms_env(reference, ewin)));
    Ok(())
}
