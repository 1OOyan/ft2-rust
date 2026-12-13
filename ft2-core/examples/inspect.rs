// Tool output goes to stdout on purpose: these binaries are pipes for humans
// and scripts (compare runs, dumps, probes), so the print_stdout lint is
// allowed file-wide with that reason; product code keeps its traces on stderr.
#![allow(clippy::print_stdout)]
//! Inspect + render-test one or more module files.
//!
//! Usage: `cargo run -p ft2-core --example inspect -- file1.xm file2.xm [...]`
//!
//! For each file it prints the parsed structure, then renders a few seconds and
//! reports peak/RMS/finiteness so real-world modules can be sanity-checked.

use ft2_core::consts::PLAYMODE_SONG;
use ft2_core::data::SamplePcm;
use ft2_core::engine::Engine;
use ft2_core::loader::load_xm;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: inspect <file.xm|mod|...> [...]");
        std::process::exit(1);
    }

    // FT2_SMPFLAGS: print per-sample loop geometry (debug probe for the
    // sample-editor loop pin sprites)
    if std::env::var_os("FT2_SMPFLAGS").is_some() {
        for a in &args {
            if let Ok(m) = ft2_core::loader::load_module_auto(&std::fs::read(a).unwrap_or_default()) {
                for (ii, ins) in m.instruments.iter().enumerate() {
                    if let Some(ins) = ins {
                        for (si, s) in ins.samples.iter().enumerate() {
                            println!(
                                "{} ins{} smp{} flags={:#04x} loop={} len={} ls={} ll={}",
                                a,
                                ii,
                                si,
                                s.flags,
                                s.flags & 3,
                                s.length,
                                s.loop_start,
                                s.loop_length
                            );
                        }
                    }
                }
            }
        }
    }

    let freq = 48_000u32;
    let render_secs = 3.0f32;
    let n = (freq as f32 * render_secs) as usize;

    let mut failures = 0;
    for path in &args {
        print!("{path}: ");
        let data = match std::fs::read(path) {
            Ok(d) => d,
            Err(e) => {
                println!("READ ERROR: {e}");
                failures += 1;
                continue;
            }
        };

        let module = match load_xm(&data) {
            Ok(m) => m,
            Err(e) => {
                println!("LOAD ERROR: {e}");
                failures += 1;
                continue;
            }
        };

        // structure summary
        let num_samples: usize = module
            .instruments
            .iter()
            .flatten()
            .map(|ins| ins.samples.iter().filter(|s| s.pcm.is_some()).count())
            .sum();
        let mut n8 = 0usize;
        let mut n16 = 0usize;
        for ins in module.instruments.iter().flatten() {
            for s in &ins.samples {
                match s.pcm.as_deref() {
                    Some(SamplePcm::I8(_)) => n8 += 1,
                    Some(SamplePcm::I16(_)) => n16 += 1,
                    None => {}
                }
            }
        }
        let num_patterns = module.patterns.iter().filter(|p| p.is_some()).count();
        let total_rows: usize = module.patterns.iter().flatten().map(|p| p.num_rows).sum();

        println!(
            "OK  channels={} orders={} patterns={} rows={} samples(pcm)={} (8bit={} 16bit={}) BPM={} speed={}",
            module.song.num_channels, module.song.song_length, num_patterns, total_rows, num_samples, n8, n16, module.song.bpm, module.song.speed,
        );

        // render + analyze
        let mut engine = Engine::new(freq);
        engine.load_module(module);
        engine.start_playing(PLAYMODE_SONG, 0);

        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut done = 0;
            let chunk = 8192;
            while done < n {
                let c = chunk.min(n - done);
                engine.render_stereo(&mut l[done..done + c], &mut r[done..done + c]);
                done += c;
            }
        }));

        if result.is_err() {
            println!("  RENDER PANICKED");
            failures += 1;
            continue;
        }

        let mut peak = 0.0f32;
        let mut sum_sq = 0.0f64;
        let mut nonfinite = 0;
        for &v in l.iter().chain(r.iter()) {
            if !v.is_finite() {
                nonfinite += 1;
            }
            peak = peak.max(v.abs());
            sum_sq += (v as f64) * (v as f64);
        }
        let rms = ((sum_sq / (2 * n) as f64).sqrt()) as f32;
        let status = if nonfinite > 0 {
            format!("NON-FINITE ({nonfinite} samples)")
        } else if peak < 1e-4 {
            "SILENT".to_string()
        } else {
            format!("peak={peak:.3} rms={rms:.3}")
        };
        println!("  rendered {render_secs}s: {status}");
    }

    println!("\n{} file(s), {failures} failure(s)", args.len());
    if failures > 0 {
        std::process::exit(1);
    }
}
