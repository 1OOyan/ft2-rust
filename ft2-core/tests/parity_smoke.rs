//! Behavioural parity smoke tests for features that are easy to ship broken:
//! sample loop playback (forward / ping-pong) and instrument volume envelopes.
//!
//! Each test builds a synthetic module in memory (no file IO), plays it and
//! measures peak amplitude in time windows:
//!  - a 22050-sample (0.5 s at 44.1 kHz) constant sample, so a non-looping
//!    voice is silent after ~0.5 s,
//!  - a looping voice keeps sounding indefinitely,
//!  - a fade-out volume envelope silences the voice early.

use std::sync::Arc;

use ft2_core::consts::{MAX_PATTERNS, PLAYMODE_SONG, SMP_LEFT_PAD};
use ft2_core::data::{Instrument, Module, Pattern, PatternNote, Sample, SamplePcm, Song};
use ft2_core::engine::Engine;

const SMP_LEN: i32 = 22050; // 0.5 s at 44100 Hz
const RATE: u32 = 44100;

fn test_instrument(loop_flags: u8, vol_env: bool) -> Instrument {
    // constant DC sample so any window peak is unambiguous
    let mut buf = vec![0i8; SMP_LEFT_PAD + SMP_LEN as usize + 16];
    for i in 0..SMP_LEN as usize {
        buf[SMP_LEFT_PAD + i] = 64;
    }
    let mut ins = Instrument::new_empty();
    // new_empty pre-fills 16 empty samples; write into slot 0 (the LUT
    // index the replayer reads) instead of pushing past them
    ins.samples[0] = Sample {
        name: [b'l'; 22],
        finetune: 0,
        relative_note: 0,
        volume: 64,
        flags: loop_flags,
        panning: 128,
        length: SMP_LEN,
        loop_start: 1000,
        loop_length: 1000,
        pcm: Some(Arc::new(SamplePcm::I8(buf))),
        left_edge_taps: vec![64; 32],
    };
    ins.note2sample_lut[47] = 0; // note 48 -> sample index 0 (C indexes the LUT directly)
    if vol_env {
        // fade to silence over one envelope tick
        ins.vol_env.points[0] = (0, 64);
        ins.vol_env.points[1] = (1, 0);
        ins.vol_env.length = 2;
        ins.vol_env.flags |= 1; // ENV_ENABLED
    }

    ins
}

fn make_module(loop_flags: u8, vol_env: bool) -> Module {
    let ins = test_instrument(loop_flags, vol_env);

    let mut pat = Pattern::new(64, 1);
    pat.notes[0] = PatternNote {
        note: 48,
        instr: 1,
        vol: 0,
        efx: 0,
        efx_data: 0,
    };

    let mut song = Song::new_empty();
    song.song_length = 1;
    song.num_channels = 1;
    song.bpm = 125;
    song.speed = 6;
    song.initial_speed = 6;
    song.global_volume = 64;
    song.orders[0] = 0;
    song.tick = 1;

    let mut pattern_num_rows = [0i16; MAX_PATTERNS];
    pattern_num_rows[0] = 64;

    Module {
        song,
        linear_periods: true,
        instruments: vec![None, Some(ins)],
        patterns: vec![Some(pat)],
        pattern_num_rows,
    }
}

/// Render `secs` and return (peak in [t0,t1), peak in [t2,t3)) windows.
fn peaks(loop_flags: u8, vol_env: bool, secs: f32, w: [(f32, f32); 2]) -> [f32; 2] {
    peaks_row(loop_flags, vol_env, None, secs, w)
}

/// Same, with an optional note-off cell (note 97) placed on row `row` of
/// channel 0 to test key-off cutting a running voice.
fn peaks_row(loop_flags: u8, vol_env: bool, row: Option<usize>, secs: f32, w: [(f32, f32); 2]) -> [f32; 2] {
    peaks_row_env(loop_flags, vol_env, row, secs, w, false)
}

/// Same, with an optional looping sustain volume envelope instead of the
/// fade-to-silence envelope make_module installs.
fn apply_sustain_env(m: &mut Module) {
    let Some(ins) = m.instruments.get_mut(1).and_then(|o| o.as_mut()) else {
        panic!("inst 1 missing");
    };
    ins.vol_env.points[0] = (0, 64);
    ins.vol_env.points[1] = (1, 64);
    ins.vol_env.points[2] = (2, 0);
    ins.vol_env.length = 3;
    ins.vol_env.sustain = 1;
    ins.vol_env.loop_start = 0;
    ins.vol_env.loop_end = 1;
    ins.vol_env.flags |= 1 | ft2_core::consts::ENV_SUSTAIN | ft2_core::consts::ENV_LOOP;
}

/// C instrument fadeout speed: values above 32768 make keyOff's own
/// fadeout-on-key-off branch (ft2_replayer.c:1476) zero both fields on
/// the first tick, which is C's outright-cut path for plain instruments.
fn apply_fadeout(m: &mut Module, speed: u16) {
    let Some(ins) = m.instruments.get_mut(1).and_then(|o| o.as_mut()) else {
        panic!("inst 1 missing");
    };
    ins.fadeout = speed;
}

fn peaks_row_fadeout(row: usize, secs: f32, w: [(f32, f32); 2], speed: u16) -> [f32; 2] {
    let mut eng = Engine::new(RATE);
    let mut m = make_module(1, false);
    apply_fadeout(&mut m, speed);
    apply_note_off(&mut m, row);
    eng.load_module(m);
    eng.start_playing(PLAYMODE_SONG, 0);
    let chunk = 1024usize;
    let mut l = vec![0.0f32; chunk];
    let mut r = vec![0.0f32; chunk];
    let total = (RATE as f32 * secs) as usize;
    let mut done = 0usize;
    let mut out = [0.0f32; 2];
    while done < total {
        eng.render_stereo(&mut l, &mut r);
        for (i, (s, _)) in l.iter().zip(r.iter()).enumerate() {
            let t = (done + i) as f32 / RATE as f32;
            let m = s.abs().max(*s);
            if t >= w[0].0 && t < w[0].1 {
                out[0] = out[0].max(m);
            }
            if t >= w[1].0 && t < w[1].1 {
                out[1] = out[1].max(m);
            }
        }
        done += chunk;
    }
    out
}

fn apply_note_off(m: &mut Module, row: usize) {
    let Some(p0) = m.patterns.get_mut(0).and_then(|o| o.as_mut()) else {
        panic!("pat 0 missing");
    };
    p0.notes[row * 32] = PatternNote {
        note: ft2_core::consts::NOTE_OFF,
        instr: 1,
        vol: 0,
        efx: 0,
        efx_data: 0,
    };
}

fn dbg_dump(eng: &Engine) {
    eprintln!(
        "DBG pos={:?} playing={} tick={} ch0 instr={} smp={} per={} vol={} v0 active={} pos={} end={} delta={} pcm={}",
        eng.position(),
        eng.song_playing,
        eng.module.song.tick,
        eng.channels[0].instr_num,
        eng.channels[0].smp_num,
        eng.channels[0].out_period,
        eng.channels[0].out_vol,
        eng.voices[0].active,
        eng.voices[0].position,
        eng.voices[0].sample_end,
        eng.voices[0].delta,
        eng.voices[0].pcm.is_some()
    );
    eprintln!("DBG2 active: {:?}", eng.voices.iter().map(|v| v.active).collect::<Vec<_>>());
    eprintln!("DBG2 pcm: {:?}", eng.voices.iter().map(|v| v.pcm.is_some()).collect::<Vec<_>>());
    eprintln!(
        "DBG3 row={} patt={} note_num={} status={:#x} dont_render={} curr_rows={}",
        eng.module.song.row,
        eng.module.song.patt_num,
        eng.channels[0].note_num,
        eng.channels[0].status,
        eng.channels[0].dont_render_this_channel,
        eng.module.song.curr_num_rows
    );
}

fn peaks_row_env(loop_flags: u8, vol_env: bool, row: Option<usize>, secs: f32, w: [(f32, f32); 2], sustain_env: bool) -> [f32; 2] {
    let mut eng = Engine::new(RATE);
    let mut m = make_module(loop_flags, vol_env);
    if sustain_env {
        apply_sustain_env(&mut m);
    }
    if let Some(row) = row {
        apply_note_off(&mut m, row);
    }
    eng.load_module(m);
    eng.start_playing(PLAYMODE_SONG, 0);
    let chunk = 1024usize;
    let mut l = vec![0.0f32; chunk];
    let mut r = vec![0.0f32; chunk];
    let total = (RATE as f32 * secs) as usize;
    let mut done = 0usize;
    let mut out = [0.0f32; 2];
    while done < total {
        eng.render_stereo(&mut l, &mut r);
        if done == 0 {
            dbg_dump(&eng);
        }
        for (i, (s, _)) in l.iter().zip(r.iter()).enumerate() {
            let t = (done + i) as f32 / RATE as f32;
            let m = s.abs().max(*s);
            if t >= w[0].0 && t < w[0].1 {
                out[0] = out[0].max(m);
            }
            if t >= w[1].0 && t < w[1].1 {
                out[1] = out[1].max(m);
            }
        }
        done += chunk;
    }
    eprintln!("PEAKS {loop_flags} {vol_env}: {out:?} total={total:?}");
    out
}

#[test]
fn forward_loop_keeps_voice_sounding_past_sample_end() {
    // 0 = LOOP_DISABLED, 1 = forward, 2 = ping-pong (consts loop bits).
    // At this period the voice lasts ~2.8 s of output for the 0.5 s sample,
    // so the late window sits past that for the control.
    let w = [(0.0, 0.3), (2.9, 3.2)];
    let ctl = peaks(0, false, 3.2, w);
    assert!(ctl[0] > 0.01, "control: voice sounds early");
    assert_eq!(ctl[1], 0.0, "control: non-looping voice is silent after the end");

    let fwd = peaks(1, false, 3.2, w);
    assert!(fwd[0] > 0.01, "forward loop: voice sounds early");
    assert!(fwd[1] > 0.01, "forward loop must keep sounding after loop_end, got {:?}", fwd);

    let pp = peaks(2, false, 3.2, w);
    assert!(pp[0] > 0.01, "ping-pong loop: voice sounds early");
    assert!(pp[1] > 0.01, "ping-pong loop must keep sounding after loop_end, got {:?}", pp);
}

#[test]
fn volume_envelope_silences_voice_early() {
    let ctl = peaks(0, false, 0.4, [(0.0, 0.05), (0.3, 0.4)]);
    assert!(ctl[0] > 0.01 && ctl[1] > 0.01, "control sounds throughout");

    let env = peaks(0, true, 0.4, [(0.0, 0.05), (0.3, 0.4)]);
    assert!(env[0] > 0.01, "envelope voice sounds at onset");
    assert!(env[1] < 0.001, "fade envelope must silence the voice, got {:?}", env);
}

#[test]
fn note_off_cuts_envelope_instruments_too_per_c() {
    // same cut with a looping sustain volume envelope enabled, where
    // ft2-clone would hold sustain and never release
    let w = [(0.0, 0.3), (2.95, 3.2)];
    let ctl = peaks_row_env(1, true, None, 3.2, w, true);
    assert!(ctl[1] > 0.01, "control: envelope voice still sounds at 2.95 s");
    let cut = peaks_row_env(1, true, Some(4), 3.2, w, true);
    assert_eq!(cut[1], 0.0, "note-off must cut an envelope voice, got {:?}", cut);
}

#[test]
fn note_off_cell_keeps_plain_voice_sounding_per_c() {
    // C parity: a pattern cell with note 97 does NOT cut a plain
    // instrument. keyOff zeroes the volumes but the tick-0 caller's
    // resetVolumes restores outVol from oldVol (ft2_replayer.c:1449-1455),
    // so only the envelope sustain release or the fadeout can cut. Row 4
    // starts at 4 * 6 ticks * 5292 samples / 44100 = 2.88 s.
    let w = [(0.0, 0.3), (2.95, 3.2)];
    let ctl = peaks_row(1, false, None, 3.2, w);
    assert!(ctl[0] > 0.01, "control: voice sounds early");
    assert!(ctl[1] > 0.01, "control: looping voice still sounds at 2.95 s");

    let held = peaks_row(1, false, Some(4), 3.2, w);
    assert!(held[0] > 0.01, "note-off module still sounds before row 4");
    assert!(
        held[1] > 0.01,
        "a plain instrument must keep sounding through note-off like the original, got {:?}",
        held
    );
}

#[test]
fn note_off_fades_high_fadeout_instrument_per_c() {
    // C's fadeout-on-key-off branch zeroes fadeoutVol/Speed on the first
    // key-off tick when fadeoutSpeed > fadeoutVol (ft2_replayer.c:1476):
    // that is the original's outright cut, and it survives parity.
    let w = [(0.0, 0.3), (2.95, 3.2)];
    let ctl = peaks_row_fadeout(4, 3.2, w, 0);
    assert!(ctl[1] > 0.01, "control: looping voice still sounds at 2.95 s");
    let cut = peaks_row_fadeout(4, 3.2, w, 40000);
    assert!(cut[0] > 0.01, "fadeout module still sounds before row 4");
    assert_eq!(cut[1], 0.0, "high-fadeout note-off must cut like C, got {:?}", cut);
}

/// C stopPlaying (ft2_replayer.c:3012) keeps the song where playback
/// stopped: songPos/row stay, only tick and the global volume reset.
#[test]
fn stop_playing_keeps_the_position_per_c() {
    let mut eng = Engine::new(48000);
    eng.module.song.song_length = 8;
    eng.set_song_pos(2, 5, true);
    eng.start_playing(PLAYMODE_SONG, 5);
    eng.stop_playing();
    assert_eq!(eng.module.song.song_pos, 2, "stop must not rewind the order");
    assert_eq!(eng.module.song.row, 5, "stop must not rewind the row");
    assert_eq!(eng.module.song.tick, 1);
    assert_eq!(eng.module.song.global_volume, 64);
    assert!(!eng.song_playing);
}

/// C startPlaying(PLAYMODE_SONG, 0) (ft2_replayer.c:2983) does
/// setSongPos(editor.songPos, 0): a right-Ctrl restart keeps the current
/// order and takes row 0 of it.
#[test]
fn ctrl_restart_keeps_the_current_order_per_c() {
    let mut eng = Engine::new(48000);
    eng.module.song.song_length = 8;
    eng.set_song_pos(2, 5, true);
    eng.start_playing(PLAYMODE_SONG, 0);
    assert_eq!(eng.module.song.song_pos, 2);
    assert_eq!(eng.module.song.row, 0);
    assert!(eng.song_playing);
}
