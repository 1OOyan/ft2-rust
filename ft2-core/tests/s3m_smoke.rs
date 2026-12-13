//! Smoke test for the S3M loader: a minimal 1-channel Scream Tracker 3 module
//! built in memory (header + 1 order + 1 packed pattern + 1 raw 8-bit sample).

use ft2_core::consts::*;
use ft2_core::engine::Engine;
use ft2_core::loader::load_s3m;

const SMP_HDR_OFF: usize = 112;
const SMP_DATA_OFF: usize = 192;
const PATT_DATA_OFF: usize = 256;

fn build_test_s3m() -> Vec<u8> {
    let mut v = vec![0u8; 96]; // s3m header

    // name (28)
    v[0..15].copy_from_slice(b"ft2-rs test s3m");
    // @28 magic 0x1A, @29 type = 16
    v[28] = 0x1A;
    v[29] = 16;
    // @32 numOrders, @34 numSamples, @36 numPatterns (i16 le)
    v[32..34].copy_from_slice(&1i16.to_le_bytes());
    v[34..36].copy_from_slice(&1i16.to_le_bytes());
    v[36..38].copy_from_slice(&1i16.to_le_bytes());
    // @42 ffi = 1 (signed)
    v[42..44].copy_from_slice(&1u16.to_le_bytes());
    // @44 "SCRM"
    v[44..48].copy_from_slice(b"SCRM");
    // @48 globalVol, @49 speed, @50 BPM
    v[48] = 64;
    v[49] = 6;
    v[50] = 125;

    // order table at 96
    v.push(0);
    // sample offset table at 97 (u16, in 16-byte units)
    v.extend_from_slice(&(SMP_HDR_OFF as u16 / 16).to_le_bytes());
    // pattern offset table at 99
    v.extend_from_slice(&(PATT_DATA_OFF as u16 / 16).to_le_bytes());
    assert_eq!(v.len(), 101);

    // pad up to the sample header
    v.resize(SMP_HDR_OFF, 0);

    // sample header (80 bytes)
    let mut sh = [0u8; 80];
    sh[0] = 1; // type: digital sample
    sh[13] = 0; // offsetInFileH
    sh[14..16].copy_from_slice(&((SMP_DATA_OFF as u16 / 16).to_le_bytes())); // offsetInFile
    sh[16..20].copy_from_slice(&64i32.to_le_bytes()); // length
    sh[20..24].copy_from_slice(&0i32.to_le_bytes()); // loop start
    sh[24..28].copy_from_slice(&0i32.to_le_bytes()); // loop end
    sh[28] = 64; // volume
    sh[30] = 0; // pack flag (compressed rejected)
    sh[31] = 0; // flags: no loop, mono, 8-bit
    sh[32..36].copy_from_slice(&8363i32.to_le_bytes()); // mid C freq = default
    sh[48..55].copy_from_slice(b"TestSmp");
    sh[76..80].copy_from_slice(b"SCRM");
    v.extend_from_slice(&sh);
    assert_eq!(v.len(), SMP_HDR_OFF + 80);

    // pad up to the sample data: raw (non-delta) 8-bit square wave
    v.resize(SMP_DATA_OFF, 0);
    for i in 0..64 {
        v.push(if (i / 8) % 2 == 0 { 60u8 } else { (-60i8) as u8 });
    }

    // pad up to the pattern data
    v.resize(PATT_DATA_OFF, 0);
    // packed pattern: length u16, then cells
    let cells = [32u8, 0x1B, 0x01]; // bits=note+instr, ch 0; note byte -> 24; instr 1
    v.extend_from_slice(&(cells.len() as u16).to_le_bytes());
    v.extend_from_slice(&cells);

    v
}

#[test]
fn loads_test_s3m() {
    let m = load_s3m(&build_test_s3m()).expect("test S3M should load");
    assert_eq!(m.song.bpm, 125);
    assert_eq!(m.song.speed, 6);
    assert!(!m.linear_periods, "S3M uses Amiga periods");
    assert_eq!(m.song.song_length, 1);

    let patt = m.patterns[0].as_ref().expect("pattern 0");
    let cell = patt.get(0, 0);
    assert_eq!(cell.note, 24);
    assert_eq!(cell.instr, 1);

    let ins = m.instruments[1].as_ref().expect("instrument 1");
    let s = &ins.samples[0];
    assert_eq!(s.length, 64);
    assert_eq!(s.volume, 64);
    assert_eq!(s.finetune, 0, "midC 8363 Hz -> finetune 0");
    assert_eq!(s.relative_note, 0, "midC 8363 Hz -> relative note 0");
    assert_eq!(s.flags & LOOP_FORWARD, 0);
}

#[test]
fn renders_non_silent() {
    let m = load_s3m(&build_test_s3m()).unwrap();
    let mut e = Engine::new(48_000);
    e.load_module(m);
    e.start_playing(PLAYMODE_SONG, 0);

    let n = 4800;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    e.render_stereo(&mut l, &mut r);

    let peak = l.iter().chain(r.iter()).fold(0.0f32, |a, &x| a.max(x.abs()));
    assert!(peak > 0.001, "render should be non-silent (peak {peak})");
    assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
}

#[test]
fn rejects_compressed_and_bad_type() {
    // packFlag != 0 -> incompatible
    let mut v = build_test_s3m();
    v[SMP_HDR_OFF + 30] = 1;
    assert!(load_s3m(&v).is_err());

    // type != 16 -> corrupt
    let mut v = build_test_s3m();
    v[29] = 17;
    assert!(load_s3m(&v).is_err());

    // ffi out of range -> corrupt
    let mut v = build_test_s3m();
    v[42..44].copy_from_slice(&3u16.to_le_bytes());
    assert!(load_s3m(&v).is_err());
}
