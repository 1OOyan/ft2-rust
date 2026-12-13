//! Delta-scale comparison against ft2-clone's exported replayer functions
//! (tools/ft2h/cmp_scope.c): prints period2voice_delta plus the scope deltas
//! with C's multiplier chain ((2^32/65536 * ref)/64 and /(MID_C/2)).
fn main() {
    let mut e = ft2_core::engine::Engine::new(48000);
    e.calc_replayer_vars(44000, 48000);
    e.module.linear_periods = true;
    let ref_freq = 44000.0f64;
    let scope_mul = (4294967296.0f64 / 65536.0 * ref_freq) / 64.0;
    let draw_mul = (4294967296.0f64 / 65536.0 * ref_freq) / (8363.0 / 2.0);
    for p in [432u32, 437, 865, 1730, 3460, 6920] {
        let ft2 = e.period2ft2_delta(p);
        println!(
            "RS period={p} voiceDelta={} ft2Delta={ft2} scopeDelta={} drawDelta={}",
            e.period2voice_delta(p),
            (ft2 as f64 * scope_mul + 0.5) as i64,
            (ft2 as f64 * draw_mul + 0.5) as i64
        );
    }
}
