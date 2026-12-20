//! The difficulty rating (song card LV, sim and flow reports) on charts that
//! validate but are not what the charter makes: far-off notes, nothing to
//! shoot, every shape at once. `rating::rate` must stay finite, bounded in
//! memory and time, and never change because of what lies past the hour.

use pulsefire_core::chart::{Chart, MAX_TICK};
use pulsefire_core::rating::{rate, MAX_RATED_SECS, WINDOW_SECS};

const HEAD: &str = "pulsefire-chart 1\nsong s\nseed 0x1\ndifficulty hard\nppq 480\n";

fn chart(bpm: &str, notes: &str) -> Chart {
    let c = Chart::parse(&format!("{HEAD}tempo 0 {bpm}\n{notes}")).expect("parses");
    c.validate().expect("validates");
    c
}

/// A short phrase both hands play, near the start.
const PHRASE: &str = "tap 0 1 L b2\ntap 240 2 R f2\ntap 480 3 L c3\ntap 600 4 any e1\ntap 720 5 R f3\ntap 960 6 L b1\n";

fn max_windows() -> usize {
    (MAX_RATED_SECS / WINDOW_SECS).ceil() as usize
}

#[test]
fn a_note_at_the_last_tick_is_not_rated_and_costs_nothing() {
    // At 1 bpm the last tick is about 17 years in: one window each 0.4 s up
    // to it was over a billion windows, and the process was killed.
    for bpm in ["1.0", "120.0", "1000.0"] {
        let near = rate(&chart(bpm, PHRASE));
        let far = rate(&chart(bpm, &format!("{PHRASE}tap {MAX_TICK} 7 L d2\n")));
        assert!(far.windows.len() <= max_windows(), "{bpm}: {} windows", far.windows.len());
        assert_eq!((far.total, far.aim, far.tap), (near.total, near.aim, near.tap), "{bpm}");
        assert_eq!(far.windows, near.windows, "{bpm}");
    }
}

#[test]
fn shots_before_the_hour_count_and_shots_after_do_not() {
    // 60 bpm: one beat a second, 480 ticks a second.
    let at = |secs: u64| secs * 480;
    let inside = format!("tap {} 1 L b2\ntap {} 2 L f2\n", at(3598), at(3599));
    let r = rate(&chart("60.0", &inside));
    assert!(r.total > 0.0, "{r:?}");
    assert_eq!(r.windows.len(), (3599.0 / WINDOW_SECS) as usize + 1);
    assert!(r.strain(|t| t > 3590.0) > 0.0);

    let outside = format!("tap {} 1 L b2\ntap {} 2 L f2\n", at(3600), at(3601));
    let r = rate(&chart("60.0", &outside));
    assert_eq!(r.total, 0.0);
    assert!(r.windows.is_empty());
    assert_eq!(r.level(), 1);
}

#[test]
fn nothing_to_shoot_rates_as_the_easiest_level() {
    // A chart needs one note: mines alone, or a single shot with nothing
    // before it to move from.
    for notes in ["mine 960 1 - d2\nmine 1920 2 - b2\n", "tap 960 1 L d2\n"] {
        let r = rate(&chart("120.0", notes));
        assert_eq!((r.total, r.aim, r.tap), (0.0, 0.0, 0.0), "{notes:?}");
        assert!(r.windows.iter().all(|&w| w == 0.0), "{notes:?}");
        assert_eq!(r.level(), 1, "{notes:?}");
        assert_eq!(r.strain(|_| true), 0.0, "{notes:?}");
    }
}

#[test]
fn every_shape_rates_finite_and_the_same_every_time() {
    let notes = "tap 960 1 L b1\ntap 960 2 R f1\nmine 1440 3 - d3\ntwin 1920 4 - b2,f2\n\
        hold 2400 5 R e3 dur=960 path=e3>f3>f2\nburst 3840 6 any c2 n=4 step=120 dir=+1,-0.25\n\
        armour 4800 7 any c2 n=3 step=240\nsplit 6000 8 any c2 step=240 dir=+1,+0\n\
        guard 7200 9 any d2 shield=L\ntap 7320 10 any a3\ntap 7380 11 any g1\n";
    for bpm in ["1.0", "97.5", "240.0", "1000.0"] {
        let c = chart(bpm, notes);
        let r = rate(&c);
        for v in [r.total, r.aim, r.tap].into_iter().chain(r.windows.iter().copied()) {
            assert!(v.is_finite() && v >= 0.0, "{bpm}: {r:?}");
        }
        assert!((1..=99).contains(&r.level()), "{bpm}: {}", r.level());
        let again = rate(&c);
        assert_eq!((again.total.to_bits(), again.windows.len()), (r.total.to_bits(), r.windows.len()), "{bpm}");
    }
    // Faster play of the same chart is harder.
    assert!(rate(&chart("240.0", notes)).total > rate(&chart("97.5", notes)).total);
}
