//! Lessons a newer build left for later that this build does not have
//! (bits past `tutorial::LATER`, or wider than a byte) survive a save by
//! this build, and never start a lesson or a lesson bank here.

use super::*;
use crate::tutorial::{later_bits, Stage, LATER};

#[test]
fn a_newer_builds_lessons_survive_our_save() {
    let ours = u64::from(later_bits(LATER));
    // Twins and mines still to come, plus a newer build's 8th and 10th lessons.
    let theirs = (1u64 << 7) | (1 << 9);
    let mine = u64::from(later_bits([Stage::Twins, Stage::Mines]));
    let text = format!("pulsefire-profile 1\ntutorial 1\nuntaught {}\n", mine | theirs);
    let p = Profile::parse(&text).unwrap();
    assert_eq!(u64::from(p.untaught), mine, "ours play as before");
    assert_eq!((p.untaught_newer, p.untaught_newer & ours), (theirs, 0));
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == format!("untaught {}", mine | theirs)), "{saved}");
    let again = Profile::parse(&saved).unwrap();
    assert_eq!(again, p);
    assert_eq!(again.to_text(), saved, "a second save changes no byte");
}

#[test]
fn only_newer_lessons_left_start_nothing_here_and_stay_on_disk() {
    // Before, 1536 did not fit a byte: it read as 0 and the row was dropped,
    // so the newer build thought both its lessons were taught.
    for (bits, theirs) in [(1536u64, 1536u64), (128, 128), (u64::MAX, u64::MAX & !u64::from(later_bits(LATER)))] {
        let p = Profile::parse(&format!("pulsefire-profile 1\ntutorial 1\nuntaught {bits}\n")).unwrap();
        // Nothing for this build to teach: no warm-up, no lesson songs.
        assert_eq!(p.untaught, if bits == u64::MAX { later_bits(LATER) } else { 0 }, "{bits}");
        assert_eq!(p.untaught_newer, theirs, "{bits}");
        assert!(p.to_text().lines().any(|l| l == format!("untaught {bits}")), "{bits}");
    }
}

#[test]
fn our_last_lesson_played_keeps_theirs_and_its_field() {
    let mut p = Profile::parse("pulsefire-profile 1\nuntaught 513 note\n").unwrap();
    assert_eq!((p.untaught, p.untaught_newer), (later_bits([LATER[0]]), 512));
    p.untaught &= !later_bits([LATER[0]]);
    let saved = p.to_text();
    assert!(saved.contains("\nuntaught 512 note\n"), "{saved}");
    // A later row decides alone, theirs included; a damaged one is as if taught.
    let p = Profile::parse("pulsefire-profile 1\nuntaught 512\nuntaught 3\n").unwrap();
    assert_eq!((p.untaught, p.untaught_newer), (3, 0));
    let p = Profile::parse("pulsefire-profile 1\nuntaught 512\nuntaught x\n").unwrap();
    assert_eq!((p.untaught, p.untaught_newer), (0, 0));
    assert!(!p.to_text().contains("untaught"));
}
