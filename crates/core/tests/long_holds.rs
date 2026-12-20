//! Holds that last far longer than any song plays them. The judge keeps one
//! frame per eighth note of every hold, so a chart could ask for a hold
//! from the first beat to `MAX_TICK`: 17.9 million ticks each, and sixteen
//! of them took 21 s and 2.3 GB in `Judge::new`, enough for the headset to
//! kill the game. `validate` now stops a hold at `MAX_HOLD_TICKS`, and what
//! the judge keeps stays a few hundred entries per note.

use pulsefire_core::chart::{Chart, ChartError, Shape, HOLD_TICK, MAX_HOLD_TICKS, MAX_TICK};
use pulsefire_core::judge::{Arena, Judge};
use pulsefire_core::tempo::PPQ;
use std::time::{Duration, Instant};

const HEAD: &str = "pulsefire-chart 1\nsong s\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n";

fn hold(id: u32, tick: u64, dur: u64) -> String {
    let (hand, cell) = if id % 2 == 1 { ("L", "b2") } else { ("R", "f2") };
    format!("hold {tick} {id} {hand} {cell} dur={dur} path={cell}>{cell}\n")
}

fn parsed(notes: &str) -> Result<Chart, ChartError> {
    Chart::parse(&format!("{HEAD}{notes}"))
}

#[test]
fn the_limit_sits_far_above_every_hold_songs_and_lessons_play() {
    // The catalogue and the tutorial hold for 6 beats at most.
    assert_eq!(MAX_HOLD_TICKS, 64 * u64::from(PPQ));
    assert!(MAX_HOLD_TICKS >= 10 * 6 * u64::from(PPQ));
    assert_eq!(MAX_HOLD_TICKS % HOLD_TICK, 0);
}

#[test]
fn a_hold_to_the_limit_validates_and_one_tick_more_does_not() {
    let c = parsed(&hold(1, 960, MAX_HOLD_TICKS)).expect("parses");
    assert_eq!(c.validate(), Ok(()));
    let j = Judge::new(&c, 48_000, Arena::default());
    assert_eq!(j.holds()[0].ticks.len() as u64, MAX_HOLD_TICKS / HOLD_TICK);
    // Written out and read back, it is the same chart.
    let back = Chart::parse(&c.to_text()).expect("reads back");
    assert_eq!(back.to_text(), c.to_text());

    for dur in [MAX_HOLD_TICKS + 1, MAX_HOLD_TICKS + HOLD_TICK, MAX_TICK - 960, u64::from(u32::MAX)] {
        // Refused as text, and as a chart built in code.
        assert_eq!(parsed(&hold(1, 960, dur)).err(), Some(ChartError::ShapeRange { id: 1 }), "dur {dur}");
        let mut long = c.clone();
        let Shape::Hold { path, len, .. } = long.notes[0].shape else { unreachable!() };
        long.notes[0].shape = Shape::Hold { dur, path, len };
        assert_eq!(long.validate(), Err(ChartError::ShapeRange { id: 1 }), "dur {dur}");
    }
}

#[test]
fn holds_to_the_end_of_time_are_refused_before_the_judge_sees_them() {
    // The chart that took 21 s and 2.3 GB: sixteen holds from near the
    // start to `MAX_TICK`, both hands, one every two beats.
    let notes: String = (0..16u32)
        .map(|i| {
            let tick = u64::from(i) * 960;
            hold(i + 1, tick, (MAX_TICK - tick) / HOLD_TICK * HOLD_TICK)
        })
        .collect();
    assert_eq!(parsed(&notes).err(), Some(ChartError::ShapeRange { id: 1 }));
}

#[test]
fn the_worst_valid_hold_chart_builds_a_judge_quickly() {
    // Two thousand holds at the limit, overlapping on both hands: what the
    // judge keeps grows with the notes, not with how long they last.
    let n = 2_000u32;
    let notes: String = (0..n).map(|i| hold(i + 1, u64::from(i) * 240, MAX_HOLD_TICKS)).collect();
    let c = parsed(&notes).expect("parses");
    assert_eq!(c.validate(), Ok(()));
    let t = Instant::now();
    let j = Judge::new(&c, 48_000, Arena::default());
    let ticks: usize = j.holds().iter().map(|h| h.ticks.len()).sum();
    assert_eq!(ticks as u64, u64::from(n) * (MAX_HOLD_TICKS / HOLD_TICK));
    assert_eq!(j.targets().len(), n as usize);
    // Milliseconds here; a generous bound for slow CI machines.
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}
