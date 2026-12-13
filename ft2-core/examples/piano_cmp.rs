// Tool output goes to stdout on purpose: these binaries are pipes for humans
// and scripts (compare runs, dumps, probes), so the print_stdout lint is
// allowed file-wide with that reason; product code keeps its traces on stderr.
#![allow(clippy::print_stdout)]
//! Cross-check ft2-core's get_piano_key against C's getPianoKey dump
//! (tools probe cmp_piano.c -> /tmp/piano_c.bin). Prints MISMATCH lines;
//! exits nonzero on any mismatch or missing dump.
use ft2_core::replayer::get_piano_key;

fn main() {
    let path = std::env::args().nth(1).unwrap_or("/tmp/piano_c.bin".to_string());
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            std::process::exit(1);
        }
    };
    let periods = [0i32, 100, 1000, 1712, 4672, 6848, 12800, 32000];
    let fts = [0i8, 28, -28];
    let rels = [0i8, 5, -12];
    let mut idx = 0usize;
    let mut mismatches = 0usize;
    for lin in 0..2 {
        for &p in periods.iter() {
            for &ft in fts.iter() {
                for &rel in rels.iter() {
                    let c = i32::from_le_bytes([data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]);
                    idx += 4;
                    let rs = get_piano_key(p, ft, rel, lin == 1);
                    if c != rs {
                        mismatches += 1;
                        println!("MISMATCH lin={} period={} ft={} rel={}: c={} rust={}", lin, p, ft, rel, c, rs);
                    }
                }
            }
        }
    }
    if mismatches == 0 {
        println!("get_piano_key matches C on all {} cases", idx / 4);
    } else {
        std::process::exit(1);
    }
}
