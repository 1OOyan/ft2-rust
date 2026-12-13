//! Smoke test for the IT loader: a minimal Impulse Tracker module built in
//! memory (new-format instrument header, 1 sample, 1 packed pattern).

use ft2_core::consts::*;
use ft2_core::engine::Engine;
use ft2_core::loader::load_it;

const INS_OFF: usize = 208;
const SMP_OFF: usize = 758;
const SMP_DATA_OFF: usize = 838;
const PATT_OFF: usize = 900;

fn build_test_it() -> Vec<u8> {
    let mut v = vec![0u8; IT_HEADER];
    v[0..4].copy_from_slice(b"IMPM");
    v[4..18].copy_from_slice(b"ft2-rs test it");
    v[32..34].copy_from_slice(&2u16.to_le_bytes()); // ordNum (entries + 0xFF terminator)
    v[34..36].copy_from_slice(&1u16.to_le_bytes()); // insNum
    v[36..38].copy_from_slice(&1u16.to_le_bytes()); // smpNum
    v[38..40].copy_from_slice(&1u16.to_le_bytes()); // patNum
    v[42..44].copy_from_slice(&512u16.to_le_bytes()); // cmwt >= 0x200 -> new format
    v[44..46].copy_from_slice(&4u16.to_le_bytes()); // flags: uses instruments
    v[50] = 6; // speed
    v[51] = 125; // BPM

    // orders @192: [0, 255]
    v.push(0);
    v.push(255);
    assert_eq!(v.len(), 194);

    // offset tables
    v.extend_from_slice(&(INS_OFF as u32).to_le_bytes());
    v.extend_from_slice(&(SMP_OFF as u32).to_le_bytes());
    v.extend_from_slice(&(PATT_OFF as u32).to_le_bytes());
    assert_eq!(v.len(), 206);

    // pad to the instrument header
    v.resize(INS_OFF, 0);

    // instrument header (itInsHdr_t, 550 bytes)
    let mut ih = vec![0u8; 550];
    ih[0..4].copy_from_slice(b"IMPI");
    ih[32..39].copy_from_slice(b"TestIns");
    // smpNoteTable @64: entry [12+23] = sample 1 (1-based)
    ih[64 + (12 + 23) * 2..64 + (12 + 23) * 2 + 2].copy_from_slice(&(1u16 << 8).to_le_bytes()); // sample no. in high byte
                                                                                                // fadeOut @20 = 0; volEnv @304 flags = 0 (disabled)
    v.extend_from_slice(&ih);
    assert_eq!(v.len(), INS_OFF + 550);

    // sample header (itSmpHdr_t, 80 bytes)
    let mut sh = vec![0u8; 80];
    sh[0..4].copy_from_slice(b"IMPS");
    sh[18] = 0; // flags: 8-bit, no loop, uncompressed
    sh[19] = 64; // volume
    sh[20..27].copy_from_slice(b"TestSmp");
    sh[46] = 1; // cvt: signed
    sh[48..52].copy_from_slice(&64u32.to_le_bytes()); // length
    sh[60..64].copy_from_slice(&8363u32.to_le_bytes()); // c5Speed
    sh[72..76].copy_from_slice(&(SMP_DATA_OFF as u32).to_le_bytes());
    v.extend_from_slice(&sh);
    assert_eq!(v.len(), SMP_OFF + 80);

    // sample data: raw 8-bit square wave
    v.resize(SMP_DATA_OFF, 0);
    for i in 0..64 {
        v.push(if (i / 8) % 2 == 0 { 60u8 } else { (-60i8) as u8 });
    }

    // pattern data: length u16, numRows u16, 4 skip bytes, then packed cells
    v.resize(PATT_OFF, 0);
    let packed = [0x81u8, 0x03, 35, 0x01, 0x00, 0x00, 0x00, 0x00];
    v.extend_from_slice(&(packed.len() as u16).to_le_bytes());
    v.extend_from_slice(&4u16.to_le_bytes()); // numRows
    v.extend_from_slice(&[0u8; 4]);
    v.extend_from_slice(&packed);

    v
}

const IT_HEADER: usize = 192;

#[test]
fn loads_test_it() {
    let m = load_it(&build_test_it()).expect("test IT should load");
    assert_eq!(m.song.bpm, 125);
    assert_eq!(m.song.speed, 6);
    assert_eq!(m.song.song_length, 1);
    assert!(!m.linear_periods);
    assert_eq!(m.song.num_channels, 2, "(max_ch 0 + 1 + 1) & ~1");

    let patt = m.patterns[0].as_ref().expect("pattern 0");
    assert_eq!(m.pattern_num_rows[0], 4);
    let cell = patt.get(0, 0);
    assert_eq!(cell.note, 24, "IT note byte 35 -> FT2 note 24");
    assert_eq!(cell.instr, 1);

    let ins = m.instruments[1].as_ref().expect("instrument 1");
    assert_eq!(&ins.name[..7], b"TestIns");
    let s = &ins.samples[0];
    assert_eq!(s.length, 64);
    assert_eq!(s.volume, 64);
    assert_eq!(s.finetune, 0);
    assert_eq!(s.relative_note, 0);
    // note 24 maps to sample 0 via the rebuilt LUT
    assert_eq!(ins.note2sample_lut[23], 0);
}

#[test]
fn renders_non_silent() {
    let m = load_it(&build_test_it()).unwrap();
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
fn rejects_bad_counts() {
    let mut v = build_test_it();
    v[38..40].copy_from_slice(&257u16.to_le_bytes()); // patNum > 256
    assert!(load_it(&v).is_err());
}
