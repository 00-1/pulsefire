//! Song frames at the ends of `i64`. Since the clock saturates a garbage
//! presentation stamp instead of wrapping (`clock_jumps.rs`), a trigger
//! edge, a poll or a display time can reach calibration and the judge as
//! `i64::MIN` or `i64::MAX`. Neither may panic on one (overflow checks are
//! on in dev and test builds), and an input from before time began must not
//! change how the rest of a run is judged.

use pulsefire_core::autoplay;
use pulsefire_core::calibration::{TapError, TapSession};
use pulsefire_core::chart::{Chart, Hand};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::{Arena, Input, InputKind, Judge, Judgement, Outcome};

const RATE: u32 = 48_000;

const WILD: [i64; 11] = [i64::MIN, i64::MIN + 1, i64::MIN / 2, -(1 << 40), -1, 0, 1, 1 << 40, i64::MAX / 2, i64::MAX - 1, i64::MAX];

/// Every shape, a hold, a mine and an obstacle (as in `chart_malformed.rs`).
const RICH: &str = "pulsefire-chart 1\nsong s\ntitle T\nseed 0x1\ndifficulty hard\nppq 480\n\
tempo 0 120.0\ntempo 1920 116.5\nmeter 0 4/4\nlead 1.5\nwindows 30 60 100\nradius 0.4\n\
tap 960 1 L b1\ntap 960 2 R f1\nmine 1440 3 - d3\ntwin 1920 4 - b2,f2\n\
hold 2400 5 R e3 dur=960 path=e3>f3>f2\nburst 3840 6 any c2 n=4 step=120 dir=+1,-0.25\n\
armour 4800 7 any c2 n=3 step=240\nsplit 6000 8 any c2 step=240 dir=+1,+0\n\
guard 7200 9 any d2 shield=L\nobstacle 9600 beam\n";

const KINDS: [InputKind; 8] = [
    InputKind::Release,
    InputKind::Aim,
    InputKind::Press,
    InputKind::Sync,
    InputKind::Head,
    InputKind::DodgeWait,
    InputKind::DodgeReady,
    InputKind::Overdrive,
];

fn sessions(rate: u32, first: i64) -> [TapSession; 2] {
    [TapSession::audio(rate, first), TapSession::visual(rate, first)]
}

#[test]
fn a_tap_at_the_ends_of_time_counts_only_when_it_is_on_a_stimulus() {
    for rate in [1, 2, 3, 44_100, RATE, 192_000, u32::MAX] {
        for &first in &WILD {
            for mut s in sessions(rate, first) {
                let period = s.period_frames();
                let stimuli: Vec<i64> = s.stimuli().collect();
                assert!(stimuli.windows(2).all(|w| w[0] <= w[1]), "rate {rate} first {first}");
                for &f in &WILD {
                    if let Some(i) = s.tap(f) {
                        let err = i128::from(f) - i128::from(stimuli[i]);
                        assert!(err.abs() * 2 < i128::from(period), "rate {rate} first {first} tap {f} -> {i}");
                    }
                }
                // Ordered in time, and the latest moment is past every window.
                let done: Vec<bool> = WILD.iter().map(|&n| s.finished(n)).collect();
                assert!(done.windows(2).all(|w| w[0] <= w[1]), "rate {rate} first {first}: {done:?}");
                assert!(!s.finished(i64::MIN));
                let _ = s.result();
            }
        }
    }
}

#[test]
fn a_rate_too_low_for_a_frame_per_stimulus_counts_nothing() {
    for mut s in sessions(1, 0) {
        assert_eq!(s.period_frames(), 0);
        assert!((-5..5).all(|f| s.tap(f).is_none()));
        assert!(matches!(s.result(), Err(TapError::TooFewTaps { got: 0, .. })));
    }
}

#[test]
fn wild_taps_among_steady_ones_leave_the_offset_unchanged() {
    let first = RATE as i64 * 3 / 2;
    for [mut clean, mut noisy] in [
        [TapSession::audio(RATE, first), TapSession::audio(RATE, first)],
        [TapSession::visual(RATE, first), TapSession::visual(RATE, first)],
    ] {
        let stimuli: Vec<i64> = clean.stimuli().collect();
        for (k, &at) in stimuli.iter().enumerate() {
            let late = 30 * 48 + (k as i64 % 3 - 1) * 96;
            for &w in &WILD[..3] {
                assert_eq!(noisy.tap(w), None);
            }
            assert_eq!(clean.tap(at + late), Some(k));
            assert_eq!(noisy.tap(at + late), Some(k));
            for &w in &WILD[8..] {
                assert_eq!(noisy.tap(w), None);
            }
        }
        let r = noisy.result().expect("steady");
        assert_eq!(r, clean.result().unwrap());
        assert_eq!(r.median_ms, 30.0);
    }
}

fn input(kind: InputKind, frame: i64, hand: Hand) -> Input {
    Input { frame, hand, kind, ray: Ray { origin: Vec3 { x: 0.0, y: 1.5, z: 0.0 }, dir: Vec3 { x: 0.0, y: 0.0, z: -1.0 } } }
}

fn judge(c: &Chart) -> Judge {
    Judge::new(c, RATE, Arena::default())
}

#[test]
fn the_judge_takes_any_input_at_any_frame_and_polls_at_any_time() {
    let c = Chart::parse(RICH).unwrap();
    let bot = autoplay::inputs(&judge(&c));
    for &kind in &KINDS {
        for hand in [Hand::Left, Hand::Right] {
            for &f in &WILD {
                for &now in &WILD {
                    // Before the song, mid hold (the bot's 8th input is an aim in the hold) and after it.
                    for split in [0, 8, bot.len()] {
                        let mut j = judge(&c);
                        let mut out = Vec::new();
                        let (a, b) = bot.split_at(split);
                        j.update_inputs(a, a.last().map_or(0, |i| i.frame), &mut out);
                        let wild = input(kind, f, hand);
                        let _ = j.catch_up(&[wild]);
                        j.update_inputs(&[wild], now, &mut out);
                        j.update_inputs(b, now, &mut out);
                        j.update(&[], now, &mut out);
                        let _ = j.dodge_sync(f, true);
                        let range = j.visible_range(f);
                        assert!(range.start <= range.end && range.end <= j.targets().len());
                        for t in j.targets() {
                            let p = j.position(t, f);
                            assert!(p.x.is_finite() && p.y.is_finite() && p.z.is_finite(), "{kind:?} at {f}");
                        }
                        for h in j.holds() {
                            let p = j.hold_cursor(h, f);
                            assert!(p.x.is_finite() && p.y.is_finite() && p.z.is_finite(), "{kind:?} at {f}");
                        }
                    }
                }
            }
        }
    }
}

/// The bot's run, with `extra` judged first and the judge polled at `poll`
/// between its inputs.
fn run(c: &Chart, extra: &[Input], poll: i64) -> Vec<Outcome> {
    let mut j = judge(c);
    let mut out = Vec::new();
    j.update_inputs(extra, poll, &mut out);
    for i in autoplay::inputs(&j) {
        j.update_inputs(&[i], i.frame, &mut out);
        j.update(&[], poll, &mut out);
    }
    j.update(&[], j.last_frame() + RATE as i64, &mut out);
    out
}

#[test]
fn input_from_before_time_began_does_not_change_the_run() {
    let c = Chart::parse(RICH).unwrap();
    let clean = run(&c, &[], 0);
    assert!(!clean.is_empty());
    assert_eq!(run(&c, &[], i64::MIN), clean, "a poll at the earliest time");
    for &kind in &[InputKind::Release, InputKind::Aim, InputKind::Sync, InputKind::Head, InputKind::DodgeWait, InputKind::DodgeReady] {
        for hand in [Hand::Left, Hand::Right] {
            let early = [input(kind, i64::MIN, hand), input(kind, i64::MIN + 1, hand)];
            assert_eq!(run(&c, &early, i64::MIN), clean, "{kind:?} {hand:?}");
        }
    }
    // A press then is a stray shot and nothing else; the notes are all still hit.
    let with_press = run(&c, &[input(InputKind::Press, i64::MIN, Hand::Left)], 0);
    assert_eq!(with_press[0].judgement, Judgement::Stray);
    assert_eq!(with_press[0].frame, i64::MIN);
    assert_eq!(&with_press[1..], &clean[..]);
}
