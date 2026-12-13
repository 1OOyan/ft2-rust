//! C song-end wrap: with a loop start the song resumes at songLoopStart
//! instead of stopping or wrapping to 0 (ft2_replayer.c:2337)

use ft2_core::consts::PLAYMODE_SONG;
use ft2_core::data::{Module, Pattern, PatternNote};
use ft2_core::engine::Engine;

fn module(loop_start: u16) -> Module {
    let mut m = Module::new_empty();
    m.song.song_length = 2;
    m.song.orders[0] = 0;
    m.song.orders[1] = 1;
    m.song.speed = 6;
    m.song.bpm = 125;
    m.song.song_loop_start = loop_start;
    m.song.num_channels = 2;
    for i in 0..2 {
        let mut p = Pattern::new(2, 32);
        p.notes[0] = PatternNote {
            note: 48,
            instr: 1,
            ..Default::default()
        };
        m.patterns[i] = Some(p);
        m.pattern_num_rows[i] = 2;
    }
    m
}

fn render_positions(m: &Module) -> Vec<i16> {
    let mut e = Engine::new(44100);
    e.load_module(m.clone());
    e.start_playing(PLAYMODE_SONG, 0);
    let mut l = [0.0f32; 1024];
    let mut r = [0.0f32; 1024];
    let mut seen = Vec::new();
    let mut last = e.module.song.song_pos;
    for _ in 0..4000 {
        e.render_stereo(&mut l, &mut r);
        let pos = e.module.song.song_pos;
        if pos != last {
            seen.push(pos);
            last = pos;
        }
        if seen.len() >= 4 {
            break;
        }
    }
    seen
}

#[test]
fn song_end_wraps_to_the_loop_start_like_c() {
    // loop start 1: the song must resume at order 1, never at 0
    let m = module(1);
    let seen = render_positions(&m);
    assert_eq!(seen.first(), Some(&1));
    assert!(seen.contains(&1), "wrap positions: {seen:?}");
    assert_eq!(seen.last(), Some(&1), "after the end the song loops on the loop start: {seen:?}");
}

#[test]
fn song_end_without_loop_start_wraps_to_zero_like_c() {
    let m = module(0);
    let seen = render_positions(&m);
    assert_eq!(seen.first(), Some(&1));
    assert_eq!(seen.last(), Some(&0), "loop start 0 wraps to the top: {seen:?}");
}
