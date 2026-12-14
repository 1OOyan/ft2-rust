#![allow(clippy::print_stdout, clippy::unwrap_used, clippy::needless_range_loop)]
//! Writes /tmp/loop12.xm: an eight-order probe module for live
//! loop-start cross-checking against ft2-clone (two rows per pattern,
//! slow tempo so one song cycle takes a couple of seconds)

use ft2_core::data::{Module, Pattern, PatternNote};
use ft2_core::saver::save_xm;
use std::sync::Arc;

fn main() {
    let mut m = Module::new_empty();
    m.song.name[..8].copy_from_slice(b"LOOP12PR");
    m.song.song_length = 8;
    for i in 0..8 {
        m.song.orders[i] = i as u8;
    }
    m.song.speed = 6;
    m.song.bpm = 25;
    m.song.num_channels = 12;
    m.song.song_loop_start = 0;
    for i in 0..8 {
        let mut p = Pattern::new(2, 32);
        p.notes[0] = PatternNote {
            note: 48 + i as u8,
            instr: 1,
            ..Default::default()
        };
        m.patterns[i] = Some(p);
        m.pattern_num_rows[i] = 2;
    }
    // audible square wave so the scope shows playback running
    let mut ins = ft2_core::data::Instrument::new_empty();
    ins.samples[0].name[..6].copy_from_slice(b"SQUARE");
    ins.samples[0].volume = 64;
    ins.samples[0].panning = 128;
    ins.samples[0].flags |= ft2_core::consts::SAMPLE_16BIT;
    ins.samples[0].length = 256;
    let pcm: Vec<i16> = (0..256).map(|i| if i % 16 < 8 { 4000 } else { -4000 }).collect();
    ins.samples[0].pcm = Some(Arc::new(ft2_core::data::SamplePcm::from_i16(&pcm)));
    ins.note2sample_lut[47] = 0;
    m.instruments[1] = Some(ins);
    std::fs::write("/tmp/loop12.xm", save_xm(&m, "LOOP12")).unwrap();
    println!("wrote /tmp/loop12.xm");
}
