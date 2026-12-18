//! Executable design example. Input times share CLOCK_MONOTONIC and one stream epoch.
#[cfg(test)]
#[path = "../../crates/quest/src/trigger.rs"]
mod trigger;

fn song_frame(anchor_frame: i64, anchor_ns: i64, event_ns: i64, rate: u32, origin: i64) -> i128 {
    assert!(rate > 0);
    let elapsed = i128::from(event_ns) - i128::from(anchor_ns);
    i128::from(anchor_frame) - i128::from(origin)
        + (elapsed * i128::from(rate)).div_euclid(1_000_000_000)
}

#[test]
fn pre_roll_and_boundary_round_down() {
    let at = |ns| song_frame(960, 20_000_000, ns, 48_000, 960);
    assert_eq!(at(19_999_999), -1);
    assert_eq!(at(20_000_000), 0);
    assert_eq!(at(30_000_000), 480);
}

#[test]
fn later_poll_with_new_anchor_preserves_input_time() {
    let event = 1_010_000_000;
    for (frame, ns) in [(0, 1_000_000_000), (882, 1_020_000_000)] {
        assert_eq!(song_frame(frame, ns, event, 44_100, 0), 441);
    }
}
