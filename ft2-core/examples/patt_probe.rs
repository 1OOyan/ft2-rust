// Tool output goes to stdout on purpose: these binaries are pipes for humans
// and scripts (compare runs, dumps, probes), so the print_stdout lint is
// allowed file-wide with that reason; product code keeps its traces on stderr.
#![allow(clippy::print_stdout)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = ft2_core::test_module_bytes().ok_or("no test module in /tmp/xmtest")?;
    let m = ft2_core::loader::load_module_auto(&data)?;
    println!("orders[0..8] = {:?}", &m.song.orders[0..8]);
    println!("song_length={} patterns.len={}", m.song.song_length, m.patterns.len());
    for (i, p) in m.patterns.iter().enumerate() {
        match p {
            Some(pt) => println!("slot {i}: Some rows={}", pt.num_rows),
            None => println!("slot {i}: None"),
        }
    }
    Ok(())
}
