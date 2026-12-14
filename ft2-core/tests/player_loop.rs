//! C song-end loop through the full Player wiring: commands -> audio
//! callback engine -> wrap at songLoopStart (ft2_replayer.c:2337)

use ft2_core::consts::PLAYMODE_SONG;
use ft2_core::data::{Module, Pattern, PatternNote};
use ft2_core::playback::Player;
use ft2_core::saver::save_xm;

fn module(loop_start: u16) -> Module {
    let mut m = Module::new_empty();
    m.song.song_length = 2;
    m.song.orders[0] = 0;
    m.song.orders[1] = 1;
    m.song.speed = 6;
    m.song.bpm = 200; // fast so the test wraps within a second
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

/// Poll the player's published position until it stops changing or time runs
/// out; returns the sequence of song positions seen
fn seen_positions(p: &Player, timeout_ms: u64) -> Vec<u16> {
    let mut seen = Vec::new();
    let mut last = p.position().map(|(s, _, _)| s).unwrap_or(0);
    seen.push(last);
    let start = std::time::Instant::now();
    while start.elapsed().as_millis() < timeout_ms as u128 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        if let Some((s, _, _)) = p.position() {
            if s != last {
                seen.push(s);
                last = s;
            }
        }
        if seen.len() >= 3 {
            break;
        }
    }
    seen
}

#[test]
fn player_wraps_at_the_loop_start_like_c() {
    let Ok(p) = Player::new(48000) else {
        eprintln!("no audio device, skipping");
        return;
    };
    let m = module(1);
    p.load(save_xm(&m, "TEST"));
    p.song_edits(&m);
    p.play_mode(PLAYMODE_SONG, 0);
    let seen = seen_positions(&p, 10000);
    p.stop();
    // 0 -> 1 -> (end) wrap stays on the loop start 1: never back to 0
    assert_eq!(seen.first(), Some(&0), "positions: {seen:?}");
    assert_eq!(seen[1], 1, "positions: {seen:?}");
    assert_eq!(seen.last(), Some(&1), "must loop on order 1: {seen:?}");
}
