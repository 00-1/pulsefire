//! The tempo map at the ends of its range: song times from a wild clock
//! stamp (or infinity), ticks past any chart, rates up to `u32::MAX`, and
//! maps at the edge of what exact arithmetic accepts.

use pulsefire_core::chart::MAX_TICK;
use pulsefire_core::tempo::{TempoChange, TempoError, TempoMap, PPQ};

const RATE: u32 = 48_000;

fn map(changes: &[(u64, u32)]) -> TempoMap {
    TempoMap::new(&changes.iter().map(|&(tick, bpm_milli)| TempoChange { tick, bpm_milli }).collect::<Vec<_>>()).unwrap()
}

/// Steady, swung (as the catalogue's shuffles), a last change off the beat,
/// and a 1 BPM crawl.
fn maps() -> Vec<TempoMap> {
    let swung: Vec<_> = (0..64u64).map(|i| (i * 240, if i % 2 == 0 { 90_000 } else { 180_000 })).collect();
    vec![TempoMap::constant(120_000), map(&swung), map(&[(0, 100_000), (480 * 8 + 240, 173_000)]), map(&[(0, 1_000), (7, 1_000_000)])]
}

/// Song times as the ride gets them: frames capped at the ends of `i64` at
/// any rate, and times no frame gives.
fn wild_seconds() -> Vec<f64> {
    let mut s = vec![f64::INFINITY, f64::NEG_INFINITY, f64::MAX, f64::MIN, 1e30, -1e30];
    for rate in [1, 8_000, RATE, u32::MAX] {
        s.extend([i64::MAX, i64::MIN, i64::MAX / 4].map(|f| f as f64 / f64::from(rate)));
    }
    s
}

#[test]
fn the_even_beat_takes_any_song_time() {
    for (k, m) in maps().iter().enumerate() {
        for s in wild_seconds() {
            let even = m.even_beat_at_seconds(s);
            if s > 0.0 {
                // Far past the last change the tempo holds: the even beat is the beat.
                assert_eq!(even, m.beat_at_seconds(s), "map {k}, {s} s");
            } else {
                // Far before the song it runs back at the first beat's pace.
                assert!(even <= 0.0, "map {k}, {s} s: {even}");
            }
        }
        assert!(m.even_beat_at_seconds(f64::NAN).is_nan(), "map {k}");
    }
}

#[test]
fn the_beat_that_holds_the_last_change_is_still_even() {
    // The last change is half way through beat 8: that beat is evened, the
    // next ones follow the new tempo exactly.
    let m = &maps()[2];
    let at = |beat: u64| m.tick_to_seconds(beat * u64::from(PPQ));
    for beat in 0..20 {
        assert!((m.even_beat_at_seconds(at(beat)) - beat as f64).abs() < 1e-9, "beat {beat}");
    }
    let (from, to) = (at(8), at(9));
    let mid = m.even_beat_at_seconds((from + to) / 2.0);
    assert!((mid - 8.5).abs() < 1e-9, "beat 8 runs at its average pace, got {mid}");
    assert!(m.beat_at_seconds((from + to) / 2.0) != mid, "the music's own beat changes pace in it");
    // Steady through the change: each step of time moves it the same.
    let steps: Vec<f64> = (0..=10).map(|i| m.even_beat_at_seconds(from + (to - from) * f64::from(i) / 10.0)).collect();
    for w in steps.windows(2) {
        assert!((w[1] - w[0] - 0.1).abs() < 1e-9, "{steps:?}");
    }
}

#[test]
fn a_tick_past_any_chart_gives_the_last_frame_not_a_wrapped_one() {
    for (k, m) in maps().iter().enumerate() {
        for rate in [1, RATE, u32::MAX] {
            let far = m.tick_to_frame(MAX_TICK, rate);
            assert!(far > 0, "map {k} at {rate} Hz");
            for tick in [u64::MAX / 2, u64::MAX - 1, u64::MAX] {
                assert!(m.tick_to_frame(tick, rate) >= far, "map {k}, tick {tick} at {rate} Hz");
            }
        }
    }
    // One that fits still rounds exactly: 2^64 - 1 ticks at 1000 BPM and
    // 1 Hz are 1/8000 s each, to the nearest second.
    let fast = TempoMap::constant(1_000_000);
    assert_eq!(fast.tick_to_frame(u64::MAX, 1) as u128, (u128::from(u64::MAX) + 4_000) / 8_000);
    assert_eq!(TempoMap::constant(120_000).tick_to_frame(u64::MAX, RATE), i64::MAX);
}

/// Tempi with large prime BPM values make the exact denominators grow
/// fastest. Every map `TempoMap::new` accepts must still give frames in
/// order up to `MAX_TICK`, at any rate.
#[test]
fn the_most_complex_maps_accepted_give_frames_in_order() {
    let primes = [999_983u32, 999_979, 999_961, 999_959, 1_009, 1_013, 1_019];
    let (mut accepted, mut refused) = (0, 0);
    for &a in &primes {
        for &b in &primes {
            for &c in &primes {
                for &d in &[999_953u32, 1_021] {
                    let changes = [(0, a), (7, b), (13, c), (MAX_TICK / 2 + 1, d)];
                    let built: Result<TempoMap, _> = TempoMap::new(&changes.map(|(tick, bpm_milli)| TempoChange { tick, bpm_milli }));
                    let m = match built {
                        Ok(m) => m,
                        Err(e) => {
                            assert_eq!(e, TempoError::TooComplex);
                            refused += 1;
                            continue;
                        }
                    };
                    accepted += 1;
                    for rate in [1, RATE, u32::MAX] {
                        let ticks = [0, 6, 7, 8, 13, 14, 1 << 20, MAX_TICK / 2, MAX_TICK / 2 + 1, MAX_TICK / 2 + 2, MAX_TICK - 1, MAX_TICK];
                        let frames = ticks.map(|t| m.tick_to_frame(t, rate));
                        assert!(frames.windows(2).all(|w| w[0] <= w[1]), "{changes:?} at {rate} Hz: {frames:?}");
                        let secs = m.tick_to_seconds(MAX_TICK);
                        assert!((frames[11] as f64 - secs * f64::from(rate)).abs() <= 1.0 + secs * f64::from(rate) * 1e-12, "{changes:?} at {rate} Hz");
                    }
                }
            }
        }
    }
    assert!(accepted > 50 && refused > 50, "{accepted} accepted, {refused} refused");
}
