// Tool output goes to stdout on purpose: these binaries are pipes for humans
// and scripts (compare runs, dumps, probes), so the print_stdout lint is
// allowed file-wide with that reason; product code keeps its traces on stderr.
#![allow(clippy::print_stdout)]
//! Dump the Rust windowed-sinc LUTs to a binary file for bit-exact comparison
//! against ft2-clone's C-generated tables.
//!
//! Usage: `cargo run -p ft2-core --example dump_sinc`
//! Writes /tmp/sinc_rs.bin (same layout/order as the C dumper).

use ft2_core::consts::{INTERPOLATION_SINC16, INTERPOLATION_SINC8};
use ft2_core::mixer::sinc::sinc_tables;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let t = sinc_tables();
    let mut out = Vec::new();
    for k in 0..4 {
        let l8 = t.lut_for(INTERPOLATION_SINC8, k);
        let l16 = t.lut_for(INTERPOLATION_SINC16, k);
        for &v in l8.iter().chain(l16.iter()) {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    std::fs::write("/tmp/sinc_rs.bin", &out)?;
    println!("wrote /tmp/sinc_rs.bin ({} floats)", out.len() / 4);
    Ok(())
}
