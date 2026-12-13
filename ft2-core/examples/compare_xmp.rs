// Tool output goes to stdout on purpose: these binaries are pipes for humans
// and scripts (compare runs, dumps, probes), so the print_stdout lint is
// allowed file-wide with that reason; product code keeps its traces on stderr.
#![allow(clippy::print_stdout)]
//! Compare ft2-clone-rs rendering against a libxmp reference render.
//!
//! Usage:
//!   cargo run -p ft2-core --example compare_xmp -- <xm_dir> <raw_dir> <rate> <seconds>
//!
//! For each <xm_dir>/*.xm it renders with our engine, reads the matching
//! <raw_dir>/<stem>.raw (libxmp 16-bit stereo LE), downmixes both to mono and
//! reports waveform + RMS-envelope correlation plus levels. Correlation is
//! scale-invariant, so differing master-gain conventions don't skew it.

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

fn stats(x: &[f64]) -> (f64, f64) {
    let mut peak = 0.0f64;
    let mut sumsq = 0.0f64;
    for &v in x {
        peak = peak.max(v.abs());
        sumsq += v * v;
    }
    (peak, if x.is_empty() { 0.0 } else { (sumsq / x.len() as f64).sqrt() })
}

fn read_libxmp_raw(path: &str) -> Option<Vec<f64>> {
    let bytes = std::fs::read(path).ok()?;
    // 16-bit LE stereo interleaved -> mono downmix
    let n = bytes.len() / 4; // pairs of (L,R) i16
    let mut mono = Vec::with_capacity(n);
    for i in 0..n {
        let l = i16::from_le_bytes([bytes[4 * i], bytes[4 * i + 1]]) as f64 / 32768.0;
        let r = i16::from_le_bytes([bytes[4 * i + 2], bytes[4 * i + 3]]) as f64 / 32768.0;
        mono.push((l + r) * 0.5);
    }
    Some(mono)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        eprintln!("usage: compare_xmp <xm_dir> <raw_dir> <rate> <seconds>");
        std::process::exit(1);
    }
    let xm_dir = &args[0];
    let raw_dir = &args[1];
    let rate: usize = args[2].parse()?;
    let secs: f32 = args[3].parse()?;
    let n = (rate as f32 * secs) as usize;
    let win = (rate as f32 * 0.025) as usize; // 25 ms envelope window

    let mut xm_files: Vec<std::path::PathBuf> = std::fs::read_dir(xm_dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "xm").unwrap_or(false))
        .collect();
    xm_files.sort();

    let mut corr_sum = 0.0f64;
    let mut env_sum = 0.0f64;
    let mut count = 0;

    for path in &xm_files {
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).ok_or("no file stem")?;
        let raw_path = format!("{raw_dir}/{stem}.raw");
        let data = match std::fs::read(path) {
            Ok(d) => d,
            Err(e) => {
                println!("{stem}: read error {e}");
                continue;
            }
        };
        let module = match load_xm(&data) {
            Ok(m) => m,
            Err(e) => {
                println!("{stem}: LOAD ERROR {e}");
                continue;
            }
        };
        let ref_mono = match read_libxmp_raw(&raw_path) {
            Some(m) => m,
            None => {
                println!("{stem}: missing reference {raw_path}");
                continue;
            }
        };

        // render ours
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
        let our_mono: Vec<f64> = l.iter().zip(r.iter()).map(|(&a, &b)| (a as f64 + b as f64) * 0.5).collect();

        let m = our_mono.len().min(ref_mono.len());
        let (our, reference) = (&our_mono[..m], &ref_mono[..m]);

        let wave_corr = pearson(our, reference);
        let env_corr = pearson(&rms_env(our, win), &rms_env(reference, win));
        let (our_peak, our_rms) = stats(our);
        let (ref_peak, ref_rms) = stats(reference);

        println!(
            "{stem:<22} wave_corr={wave_corr:+.3}  env_corr={env_corr:+.3}  \
             ours[p={our_peak:.3} rms={our_rms:.3}]  ref[p={ref_peak:.3} rms={ref_rms:.3}]"
        );
        corr_sum += wave_corr;
        env_sum += env_corr;
        count += 1;
    }

    if count > 0 {
        println!(
            "\navg over {count} files: wave_corr={:+.3}  env_corr={:+.3}",
            corr_sum / count as f64,
            env_sum / count as f64
        );
    }
    Ok(())
}
