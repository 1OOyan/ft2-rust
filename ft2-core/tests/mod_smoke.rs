//! Smoke test for the MOD loader: a minimal 4-channel ProTracker module built
//! in memory (header + 1 pattern + 1 delta-encoded sample), verified field by
//! field and through a rendered buffer.

use ft2_core::consts::*;
use ft2_core::engine::Engine;
use ft2_core::loader::load_mod;
use ft2_core::tables::MOD_PERIODS;

/// Amiga period for note 24 in ft2-clone's modPeriods table.
const TEST_PERIOD: u16 = MOD_PERIODS[23];

fn build_test_mod() -> Vec<u8> {
    let mut v: Vec<u8> = Vec::new();

    // name (20 bytes)
    v.extend_from_slice(b"ft2-rs test mod\x00\x00\x00\x00\x00");

    // 31 sample headers (30 bytes each); only the first has data
    let mut smp0 = [0u8; 30];
    smp0[0..8].copy_from_slice(b"TestSmp\x00");
    smp0[22..24].copy_from_slice(&(64u16 / 2).to_be_bytes()); // length in words
    smp0[24] = 0; // finetune
    smp0[25] = 64; // volume
    smp0[26..28].copy_from_slice(&0u16.to_be_bytes()); // loop start
    smp0[28..30].copy_from_slice(&0u16.to_be_bytes()); // loop length (no loop)
    for i in 0..31 {
        if i == 0 {
            v.extend_from_slice(&smp0);
        } else {
            v.extend_from_slice(&[0u8; 30]);
        }
    }
    assert_eq!(v.len(), 20 + 31 * 30);

    // num orders, restart position, order table, ID
    v.push(1); // numOrders @950
    v.push(127); // songLoopStart @951
    let mut orders = [0u8; 128];
    orders[0] = 0;
    v.extend_from_slice(&orders);
    v.extend_from_slice(b"M.K.");
    assert_eq!(v.len(), 1084);

    // pattern data: 1 pattern, 64 rows, 4 channels, 4 bytes/cell
    for row in 0..64 {
        for ch in 0..4 {
            if row == 0 && ch == 0 {
                // period TEST_PERIOD, instrument 1, no effect
                let hi = ((TEST_PERIOD >> 8) & 0x0F) as u8;
                let lo = (TEST_PERIOD & 0xFF) as u8;
                v.push(hi); // sample number high nibble = 0, period high nibble
                v.push(lo);
                v.push(0x10); // instrument low nibble = 1, effect = 0
                v.push(0x00); // effect data
            } else {
                v.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }

    // sample data: 64-byte square wave, delta encoded
    let mut pcm = vec![0i8; 64];
    for (i, v) in pcm.iter_mut().take(64).enumerate() {
        *v = if (i / 8) % 2 == 0 { 60 } else { -60 };
    }
    let mut prev = 0i8;
    for &s in &pcm {
        v.push((s.wrapping_sub(prev)) as u8);
        prev = s;
    }

    v
}

#[test]
fn loads_test_mod() {
    let m = load_mod(&build_test_mod()).expect("test MOD should load");
    assert_eq!(m.song.num_channels, 4);
    assert_eq!(m.song.bpm, 125);
    assert_eq!(m.song.speed, 6);
    assert!(!m.linear_periods, "MOD uses Amiga periods");
    assert_eq!(m.song.song_length, 1);
    assert_eq!(m.pattern_num_rows[0], 64);

    let patt = m.patterns[0].as_ref().expect("pattern 0");
    let cell = patt.get(0, 0);
    assert_eq!(cell.note, 24, "period {} -> note 24", TEST_PERIOD);
    assert_eq!(cell.instr, 1);

    let ins = m.instruments[1].as_ref().expect("instrument 1");
    let s = &ins.samples[0];
    assert_eq!(s.length, 64);
    assert_eq!(s.volume, 64);
    assert_eq!(s.loop_start, 0);
    assert_eq!(s.loop_length, 0);
    assert_eq!(s.flags & LOOP_FORWARD, 0, "loopLength 0 -> no loop");
}

#[test]
fn renders_non_silent() {
    let m = load_mod(&build_test_mod()).unwrap();
    let mut e = Engine::new(48_000);
    e.load_module(m);
    e.start_playing(PLAYMODE_SONG, 0);

    let n = 4800; // 0.1 s
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    e.render_stereo(&mut l, &mut r);

    let peak = l.iter().chain(r.iter()).fold(0.0f32, |a, &x| a.max(x.abs()));
    assert!(peak > 0.001, "render should be non-silent (peak {peak})");
    assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
    assert!(l.iter().chain(r.iter()).all(|&x| (-1.0..=1.0).contains(&x)));
}

#[test]
fn rejects_bad_id() {
    let mut v = build_test_mod();
    v[1080..1084].copy_from_slice(b"ZZZZ");
    assert!(load_mod(&v).is_err());
}
