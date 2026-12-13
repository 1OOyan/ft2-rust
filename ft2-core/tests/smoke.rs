//! End-to-end smoke test: build a minimal valid XM in memory, load it, render
//! it, and check the engine produces structured, non-silent output.

use ft2_core::consts::PLAYMODE_SONG;
use ft2_core::engine::Engine;
use ft2_core::loader::load_xm;

/// Build a minimal XM v1.04: 1 channel, 1 pattern (4 rows), 1 instrument with
/// one 8-bit forward-looping square-wave sample.
fn pad(s: &[u8], n: usize) -> Vec<u8> {
    let mut v = s.to_vec();
    v.resize(n, 0);
    v.truncate(n);
    v
}

fn xm_header() -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut out = Vec::new();

    out.extend_from_slice(b"Extended Module: "); // 0..17
    out.extend_from_slice(&pad(b"TESTMODULE", 20)); // 17..37 name
    out.push(0x1A); // 37
    out.extend_from_slice(&pad(b"ft2-clone-rs", 20)); // 38..58 tracker name
    out.extend_from_slice(&0x0104u16.to_le_bytes()); // version (58..60)
    out.extend_from_slice(&276i32.to_le_bytes()); // header_size (60..64) -> data at 336
    out.extend_from_slice(&1u16.to_le_bytes()); // numOrders
    out.extend_from_slice(&0u16.to_le_bytes()); // songLoopStart
    out.extend_from_slice(&1u16.to_le_bytes()); // numChannels
    out.extend_from_slice(&1u16.to_le_bytes()); // numPatterns
    out.extend_from_slice(&1u16.to_le_bytes()); // numInstr
    out.extend_from_slice(&1u16.to_le_bytes()); // flags: bit0 = linear periods
    out.extend_from_slice(&6u16.to_le_bytes()); // speed
    out.extend_from_slice(&125u16.to_le_bytes()); // BPM
    out.extend_from_slice(&[0u8; 256]); // orders[256] (order 0 = pattern 0)
    assert_eq!(out.len(), 336);

    out
}

fn xm_pattern(num_rows: usize, num_channels: usize, note: u8) -> Vec<u8> {
    let mut out = Vec::new();
    // ---- pattern (v1.04: patterns come before instruments) ----
    // uncompressed cells: [note, inst, vol, efx, efxdata] per channel per row
    let mut packed: Vec<u8> = Vec::new();
    for _ in 0..num_rows {
        for _ in 0..num_channels {
            packed.push(note); // note (bit7 = 0 -> uncompressed)
            packed.push(1); // instrument
            packed.push(0); // volume column (0 = use sample volume)
            packed.push(0); // effect
            packed.push(0); // effect data
        }
    }
    out.extend_from_slice(&9u32.to_le_bytes()); // pattern header_length
    out.push(0); // packing type
    out.extend_from_slice(&(num_rows as u16).to_le_bytes()); // num rows
    out.extend_from_slice(&(packed.len() as u16).to_le_bytes()); // packed data size
    out.extend_from_slice(&packed);

    out
}

fn xm_instrument(sample_len: i32) -> Vec<u8> {
    let mut out = Vec::new();
    // ---- instrument ----
    // instrument header (263 bytes)
    out.extend_from_slice(&263u32.to_le_bytes()); // instrSize
    out.extend_from_slice(b"TESTINS");
    out.extend_from_slice(&[0u8; 15]); // pad name to 22
    out.push(0); // type
    out.extend_from_slice(&1i16.to_le_bytes()); // num samples
    out.extend_from_slice(&40i32.to_le_bytes()); // sample header size
    out.extend_from_slice(&[0u8; 96]); // note->sample LUT (all -> sample 0)
    out.extend_from_slice(&[0u8; 48]); // volume envelope points
    out.extend_from_slice(&[0u8; 48]); // panning envelope points
    out.extend(std::iter::repeat_n(0u8, 10)); // env lengths/sustain/loop/flags
    out.extend(std::iter::repeat_n(0u8, 4)); // vibrato type/sweep/depth/rate
    out.extend_from_slice(&0u16.to_le_bytes()); // fadeout
    out.push(0); // midi on
    out.push(0); // midi channel
    out.extend_from_slice(&0i16.to_le_bytes()); // midi program
    out.extend_from_slice(&0i16.to_le_bytes()); // midi bend
    out.push(0); // mute
    out.extend_from_slice(&[0u8; 15]); // junk

    // sample header (40 bytes)
    let sample_len = 64i32;
    out.extend_from_slice(&sample_len.to_le_bytes()); // length
    out.extend_from_slice(&0u32.to_le_bytes()); // loop start
    out.extend_from_slice(&(sample_len as u32).to_le_bytes()); // loop length (full)
    out.push(64); // volume
    out.push(0i8 as u8); // finetune
    out.push(1); // flags: bit0 = forward loop (8-bit, mono)
    out.push(128); // panning (center)
    out.push(0i8 as u8); // relative note
    out.push(0); // name length (reserved; not 0xAD)
    out.extend_from_slice(b"TESTSMP");
    out.extend_from_slice(&[0u8; 15]); // pad name to 22

    out
}

fn test_pcm_bytes(sample_len: i32) -> Vec<u8> {
    let mut out = Vec::new();
    // sample data: 8-bit square wave, delta-encoded
    let pcm: Vec<i8> = (0..sample_len as usize)
        .map(|i| {
            // 16-sample period: 8 samples high, 8 low; amplitude 60
            if (i % 16) < 8 {
                60
            } else {
                -60
            }
        })
        .collect();
    let mut prev: i8 = 0;
    for &p in &pcm {
        out.push(p.wrapping_sub(prev) as u8);
        prev = p;
    }

    out
}

fn build_test_xm() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&xm_header());
    out.extend_from_slice(&xm_pattern(4, 1, 49));
    out.extend_from_slice(&xm_instrument(64));
    out.extend_from_slice(&test_pcm_bytes(64));
    out
}

#[test]
fn loads_test_xm() {
    let data = build_test_xm();
    let module = load_xm(&data).expect("test XM should load");

    assert_eq!(module.song.num_channels, 1);
    assert_eq!(module.song.song_length, 1);
    assert!(module.linear_periods);
    assert_eq!(module.song.bpm, 125);
    assert_eq!(module.song.speed, 6);
    assert!(module.patterns[0].is_some(), "pattern 0 should exist");
    assert_eq!(module.pattern_num_rows[0], 4);

    let ins = module.instruments[1].as_ref().expect("instrument 1");
    assert_eq!(ins.samples.len(), 16);
    let s = &ins.samples[0];
    assert_eq!(s.length, 64);
    assert!(s.pcm.is_some());
    assert!(!s.is_16bit());
}

#[test]
fn renders_non_silent_output() {
    let data = build_test_xm();
    let module = load_xm(&data).expect("test XM should load");

    let freq = 48_000u32;
    let mut engine = Engine::new(freq);
    engine.load_module(module);
    engine.start_playing(PLAYMODE_SONG, 0);

    // render ~0.25s
    let n = (freq / 4) as usize;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    engine.render_stereo(&mut l, &mut r);

    // no NaN / inf
    assert!(l.iter().all(|v| v.is_finite()), "left channel has NaN/inf");
    assert!(r.iter().all(|v| v.is_finite()), "right channel has NaN/inf");

    // non-silent: some sample exceeds a small threshold
    let peak = l.iter().chain(r.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.01, "output is silent (peak = {peak})");

    // within range
    assert!(l.iter().chain(r.iter()).all(|v| v.abs() <= 1.0));

    // structured: not a constant signal
    let first = l[0];
    assert!(l.iter().any(|v| (*v - first).abs() > 1e-4), "output is constant");

    eprintln!("peak = {peak:.4}, rendered {n} samples");
}

#[test]
fn stereo_and_looped_render_stay_finite() {
    // sanity: rendering well past one pattern row shouldn't blow up
    let data = build_test_xm();
    let module = load_xm(&data).unwrap();
    let mut engine = Engine::new(44_100);
    engine.load_module(module);
    engine.start_playing(PLAYMODE_SONG, 0);

    let n = 44_100usize; // 1 second
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    engine.render_stereo(&mut l, &mut r);
    assert!(l.iter().chain(r.iter()).all(|v| v.is_finite()));
}
