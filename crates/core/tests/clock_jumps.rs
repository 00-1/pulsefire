//! Clock jumps and wild timestamps. A runtime or audio stack can hand the
//! game a garbage presentation stamp (a frame counter that wrapped, a time
//! of zero, a stamp hours away after a suspend). The clock must never panic
//! on one, and a song frame must never come back with the wrong sign: shots
//! and targets are placed by these numbers.

use pulsefire_core::clock::{song_frame, Anchor, AnchorMonitor, AnchorUpdate, ClockFilter, ClockUpdate};

const RATE: u32 = 48_000;
const HOUR_NS: i64 = 3_600_000_000_000;

/// Times and frames at and near the ends of `i64`, and ordinary ones.
const WILD: [i64; 13] = [
    i64::MIN, i64::MIN + 1, i64::MIN / 2, -(1 << 40), -1, 0, 1, 4_800, 5_000_000_000, 1 << 40, i64::MAX / 2, i64::MAX - 1, i64::MAX,
];

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

fn wild(s: &mut u64) -> i64 {
    match xorshift(s) % 3 {
        0 => WILD[(xorshift(s) % WILD.len() as u64) as usize],
        1 => (xorshift(s) as i64) >> (xorshift(s) % 64),
        _ => (xorshift(s) % 10_000_000_000) as i64,
    }
}

#[test]
fn far_times_map_to_the_nearest_end_never_the_wrong_sign() {
    for rate in [8_000, 44_100, RATE, 192_000, u32::MAX] {
        for &frame in &WILD {
            for &origin in &[0, 960, i64::MIN, i64::MAX] {
                let a = Anchor { epoch: 1, frame, ns: 5_000_000_000, origin, rate };
                // Later times never map to earlier frames, and back.
                let frames: Vec<i64> = WILD.iter().map(|&ns| a.song_frame(ns)).collect();
                assert!(frames.windows(2).all(|w| w[0] <= w[1]), "rate {rate} frame {frame} origin {origin}: {frames:?}");
                let times: Vec<i64> = WILD.iter().map(|&f| a.ns_for_song_frame(f)).collect();
                assert!(times.windows(2).all(|w| w[0] <= w[1]), "rate {rate} frame {frame} origin {origin}: {times:?}");
                assert_eq!(a.song_frame(i64::MAX).max(a.song_frame(i64::MIN)), a.song_frame(i64::MAX));
            }
        }
    }
    // A frame a few hundred years out is past the end of time: the latest
    // time there is, not one before the song began.
    let a = Anchor { epoch: 1, frame: 4_800, ns: 5_000_000_000, origin: 960, rate: RATE };
    assert_eq!(a.ns_for_song_frame(i64::MAX), i64::MAX);
    assert_eq!(a.ns_for_song_frame(i64::MIN), i64::MIN);
    let fast = Anchor { rate: u32::MAX, ..a };
    assert_eq!(fast.song_frame(i64::MAX), i64::MAX);
    assert_eq!(fast.song_frame(i64::MIN), i64::MIN);
    // The free function keeps the exact value for callers that want it.
    assert!(song_frame(0, i64::MIN, i64::MAX, u32::MAX, 0) > i128::from(i64::MAX));
}

#[test]
fn the_mapping_still_round_trips_far_from_zero() {
    for ns in [0, 5_000_000_000, i64::MAX / 4, -(i64::MAX / 4)] {
        let a = Anchor { epoch: 1, frame: 1 << 40, ns, origin: 1 << 39, rate: 44_100 };
        for f in [-(1 << 45), -1, 0, 1, 1 << 30, 1 << 45] {
            let at = a.ns_for_song_frame(f);
            assert_eq!(a.song_frame(at), f, "ns {ns} f {f}");
            assert_eq!(a.song_frame(at - 1), f - 1, "ns {ns} f {f}");
        }
    }
}

#[test]
fn a_garbage_anchor_is_a_discontinuity_not_a_panic() {
    let a = Anchor { epoch: 1, frame: 48_000, ns: 5_000_000_000, origin: 0, rate: RATE };
    for &frame in &WILD {
        for &ns in &WILD {
            let mut m = AnchorMonitor::default();
            assert_eq!(m.update(a, 96), AnchorUpdate::First);
            m.update(Anchor { frame, ns, ..a }, 96);
            assert!(m.max_residual >= 0);
            // Then a good one again: judged against the garbage, as before.
            m.update(a, 96);
        }
    }
    // Ordinary anchors are judged as they always were.
    let mut m = AnchorMonitor::default();
    m.update(a, 96);
    assert_eq!(m.update(Anchor { frame: 48_000 + 4_800, ns: 5_100_000_000, ..a }, 96), AnchorUpdate::Ok { residual: 0 });
    let mut m = AnchorMonitor::default();
    m.update(a, 96);
    let wrapped = m.update(Anchor { frame: i64::MIN, ..a }, 96);
    assert!(matches!(wrapped, AnchorUpdate::Discontinuity { residual } if residual < 0), "{wrapped:?}");
    assert_eq!(m.max_residual, i64::MAX);
}

#[test]
fn the_filter_survives_any_stamp_and_keeps_its_anchor_ordered() {
    for seed in 1..3_000u64 {
        let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut fl = ClockFilter::default();
        for _ in 0..40 {
            let epoch = 1 + (xorshift(&mut s) % 8 == 0) as u32;
            let (frame, ns) = (wild(&mut s), wild(&mut s));
            fl.update(epoch, RATE, frame, ns);
            let a = fl.anchor(wild(&mut s)).expect("seeded");
            assert!(fl.sample_age_ns(wild(&mut s)).is_some());
            let (early, late) = (a.song_frame(i64::MIN), a.song_frame(i64::MAX));
            assert!(early <= a.song_frame(ns) && a.song_frame(ns) <= late, "seed {seed}");
        }
    }
}

/// Presentation time of stream frame `f` on a timeline that starts at `t0`.
fn stamp(t0: i64, f: i64) -> i64 {
    t0 + f * 1_000_000_000 / i64::from(RATE)
}

#[test]
fn an_hour_long_suspend_resyncs_in_four_stamps() {
    let mut fl = ClockFilter::default();
    let t0 = 7 * HOUR_NS;
    let mut f = 480;
    fl.update(1, RATE, f, stamp(t0, f));
    for _ in 0..50 {
        f += 480;
        assert!(matches!(fl.update(1, RATE, f, stamp(t0, f)), ClockUpdate::Ok { .. }));
    }
    // The headset slept for an hour with the stream paused: the frame count
    // carries on where it was, the clock does not.
    let woke = t0 + HOUR_NS;
    let mut last = ClockUpdate::Stale;
    for k in 0..4 {
        f += 480;
        assert!(!matches!(last, ClockUpdate::Reset), "reset early at {k}");
        last = fl.update(1, RATE, f, stamp(woke, f));
        assert_eq!(fl.suspect(), k < 3, "stamp {k}");
    }
    assert_eq!(last, ClockUpdate::Reset);
    let a = fl.anchor(0).unwrap();
    for g in [f, f + 48_000, f + 10 * 48_000] {
        assert!((a.ns_for_song_frame(g) - stamp(woke, g)).abs() <= 1, "frame {g}");
        assert_eq!(a.song_frame(stamp(woke, g)), g);
    }
    // And back to ordinary stamps on the new timeline.
    f += 480;
    assert!(matches!(fl.update(1, RATE, f, stamp(woke, f)), ClockUpdate::Ok { residual_ns } if residual_ns.abs() <= 1));
}

#[test]
fn a_frame_counter_that_starts_over_reseeds_at_once() {
    let mut fl = ClockFilter::default();
    let t0 = HOUR_NS;
    for k in 1..=20 {
        fl.update(1, RATE, k * 480, stamp(t0, k * 480));
    }
    // Same epoch, counter back near zero (a stream restarted under us).
    let t1 = t0 + 30_000_000_000;
    assert_eq!(fl.update(1, RATE, 96, stamp(t1, 96)), ClockUpdate::Reset);
    assert!(!fl.suspect());
    assert_eq!(fl.anchor(0).unwrap().song_frame(stamp(t1, 4_896)), 4_896);
}
