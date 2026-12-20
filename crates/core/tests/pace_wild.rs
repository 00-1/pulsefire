//! Best pace at song frames at the ends of `i64`. The clock saturates a
//! garbage stamp instead of wrapping (`clock_jumps.rs`), so a poll can reach
//! [`Pace::advance`] and the rival shots as `i64::MIN` or `i64::MAX`, just as
//! it reaches the judge (`wild_frames.rs`). Neither may panic (overflow
//! checks are on in dev and test builds), and a poll from before time began
//! must not change the readout, as it does not change the judging.

use pulsefire_core::autoplay;
use pulsefire_core::chart::Chart;
use pulsefire_core::judge::{Arena, InputKind, Outcome};
use pulsefire_core::pace::{Pace, PaceLine};
use pulsefire_core::replay::Replay;
use pulsefire_core::score::ScoreState;

const RATE: u32 = 48_000;
/// About what the game passes: the good window, late grace and one frame.
const SETTLE: i64 = 8_000;

const WILD: [i64; 11] = [i64::MIN, i64::MIN + 1, i64::MIN / 2, -(1 << 40), -1, 0, 1, 1 << 40, i64::MAX / 2, i64::MAX - 1, i64::MAX];
const PAST: [i64; 4] = [i64::MIN, i64::MIN + 1, i64::MIN / 2, -(1 << 40)];

const CHART: &str = "pulsefire-chart 1\nsong s\ntitle T\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n\
tap 960 1 L b1\ntap 1440 2 R f1\ntap 1920 3 any c2\ntwin 2400 4 - b2,f2\ntap 2880 5 L b2\ntap 3360 6 R f2\n\
burst 3840 7 any c2 n=3 step=120 dir=+1,-0.25\ntap 4800 8 any d2\ntap 5280 9 L b1\ntap 5760 10 R f1\n";

fn chart() -> Chart {
    Chart::parse(CHART).unwrap()
}

/// The bot's run with the presses for the notes in `skip` left out.
fn bot(c: &Chart, skip: &[usize]) -> Replay {
    let mut r = autoplay::replay(c, RATE, Arena::default());
    let mut press = 0;
    r.inputs.retain(|i| {
        if i.kind != InputKind::Press {
            return true;
        }
        press += 1;
        !skip.contains(&(press - 1))
    });
    r
}

/// Races `live` against `best`, polling every 10 ms and also at `wild`
/// before each regular poll. The readout after every regular poll.
fn race(c: &Chart, live: &Replay, best: &Replay, wild: Option<i64>) -> (Vec<Option<i64>>, Pace) {
    let (_, outcomes): (_, Vec<Outcome>) = live.play_back(c).unwrap();
    let mut pace = Pace::new(PaceLine::of(best, c).unwrap()).join(SETTLE, 0);
    let mut score = ScoreState::new(c.difficulty, true);
    let (mut i, mut seen) = (0, Vec::new());
    for now in (0..i64::from(RATE) * 8).step_by(480) {
        while i < outcomes.len() && outcomes[i].frame <= now {
            let before = score.score;
            score.apply(&outcomes[i]);
            pace.scored(&outcomes[i], score.score - before);
            i += 1;
        }
        if let Some(w) = wild {
            pace.advance(w);
            let _ = pace.shots(w, i64::from(RATE));
        }
        pace.advance(now);
        seen.push(pace.delta());
    }
    (seen, pace)
}

#[test]
fn a_poll_from_before_time_began_changes_nothing() {
    let c = chart();
    let (full, holed) = (bot(&c, &[]), bot(&c, &[2, 6]));
    for (live, best) in [(&holed, &full), (&full, &holed), (&full, &full)] {
        let (clean, clean_pace) = race(&c, live, best, None);
        assert!(clean.iter().any(Option::is_some), "the race never started");
        for &w in &PAST {
            let (seen, pace) = race(&c, live, best, Some(w));
            assert_eq!(seen, clean, "polled at {w}");
            assert_eq!(pace.beaten(), clean_pace.beaten());
        }
    }
    // A run that has only just started reads nothing yet, wild poll or not.
    let mut pace = Pace::new(PaceLine::of(&full, &c).unwrap()).join(SETTLE, 0);
    for &w in &PAST {
        pace.advance(w);
        assert_eq!(pace.delta(), None, "polled at {w}");
    }
}

#[test]
fn a_poll_at_any_time_while_loading_or_racing_does_not_panic() {
    let c = chart();
    let line = PaceLine::of(&bot(&c, &[]), &c).unwrap();
    for settle in [0, 1, SETTLE, i64::MAX] {
        for &now in &WILD {
            let mut loading = Pace::loading(settle);
            loading.advance(now);
            loading.loaded(line.clone());
            loading.advance(now);
            let _ = loading.delta();
            let mut racing = Pace::new(line.clone()).join(settle, u64::MAX / 2);
            racing.advance(now);
            let _ = (racing.delta(), racing.beaten());
        }
    }
}

#[test]
fn rival_shots_at_any_time_and_any_lifetime_stay_in_their_window() {
    let c = chart();
    let line = PaceLine::of(&bot(&c, &[]), &c).unwrap();
    let pace = Pace::new(line.clone());
    let all = pace.shots(i64::MAX, i64::MAX);
    assert!(!all.is_empty(), "the bot's hits come with shots");
    assert!(all.windows(2).all(|w| w[0].frame <= w[1].frame));
    let mut probes: Vec<i64> = WILD.to_vec();
    probes.extend(all.iter().flat_map(|s| [s.frame - 1, s.frame, s.frame + 1]));
    for &now in &probes {
        for life in [i64::MIN, -1, 0, 1, 480, i64::from(RATE), 1 << 40, i64::MAX] {
            let got = pace.shots(now, life);
            let want: Vec<_> = all.iter().filter(|s| s.frame <= now && (i128::from(s.frame) > i128::from(now) - i128::from(life))).copied().collect();
            if life > 0 {
                assert_eq!(got, &want[..], "now {now}, life {life}");
            } else {
                assert!(got.is_empty(), "now {now}, life {life}");
            }
        }
    }
}

#[test]
fn a_poll_at_the_end_of_time_settles_both_runs() {
    let c = chart();
    let (full, holed) = (bot(&c, &[]), bot(&c, &[2, 6]));
    let total = |r: &Replay| r.play_back(&c).unwrap().0.score as i64;
    let (_, mut pace) = race(&c, &holed, &full, None);
    pace.advance(i64::MAX);
    assert_eq!(pace.delta(), Some(total(&holed) - total(&full)));
    // And stays there: a later ordinary poll never un-settles a point.
    pace.advance(0);
    assert_eq!(pace.delta(), Some(total(&holed) - total(&full)));
    assert!(total(&holed) < total(&full));
}
