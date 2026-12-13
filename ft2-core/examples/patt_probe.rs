fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = std::fs::read("/tmp/xmtest/camelmag.xm")?;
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
