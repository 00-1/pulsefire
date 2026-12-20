//! A newer build's level in an on/off field (an FC tier "2", an assist
//! level "2", a second tutorial pass) is a set flag, not an unset one:
//! before, anything but "1" read as off, so an assisted tour or record
//! passed as a clean run (unlocking what assist must not) and the next save
//! wrote 0 over the newer build's level. Now the flag plays as set and the
//! level is written back while the row reads as it did at load.

use super::*;
use crate::progress::{
    record_result,
    tests::{run, songs},
};

/// A newer build's file with a level above 1 in each kind of on/off field.
const NEWER: &str = "pulsefire-profile 1\n\
    tutorial 2\n\
    calibrated 3\n\
    best glasswork hard 00000000000000aa 900000 9500 S 2 2 4 3 0\n\
    practice glasswork hard 16 9500 2 8 tag\n\
    tour glasswork,moth-parade normal 2 1067000 2\n\
    tour endless hard 12 2400000 2\n\
    daily 20806 glasswork 2 2 4 6\n";

const ROWS: [&str; 7] = [
    "tutorial 2",
    "calibrated 3",
    "best glasswork hard 00000000000000aa 900000 9500 S 2 2 4 3 0",
    "practice glasswork hard 16 9500 2 8 tag",
    "tour glasswork,moth-parade normal 2 1067000 2",
    "tour endless hard 12 2400000 2",
    "daily 20806 glasswork 2 2 4 6",
];

#[test]
fn a_newer_level_plays_as_set_and_survives_our_save() {
    let p = Profile::parse(NEWER).unwrap();
    assert!(p.tutorial_done && p.calibrated, "no second tutorial or calibration");
    let r = p.record("glasswork", Difficulty::Hard).unwrap();
    assert!(r.full_combo && r.no_fail && r.flagged());
    assert!(p.practice[0].full_combo);
    assert!(p.tours.iter().all(|t| t.assist), "both tours stay assisted");
    assert!(!p.tour_cleared() && p.endless_drops() == 0, "an assist level opens no tour goal or shell");
    assert!(p.daily.as_ref().unwrap().done);
    assert!(p.extra.is_empty(), "{:?}", p.extra);
    let saved = p.to_text();
    for row in ROWS {
        assert!(saved.lines().any(|l| l == row), "{row}\n{saved}");
    }
    let again = Profile::parse(&saved).unwrap();
    assert_eq!(again, p);
    assert_eq!(again.to_text(), saved, "a second save changes no byte");
}

#[test]
fn a_changed_row_writes_ours() {
    let mut p = Profile::parse(NEWER).unwrap();
    // More plays of a best that stands (a weaker No-Fail run) keep its levels.
    let mut worse = run(1, Difficulty::Hard, Grade::B, 1_000, true);
    worse.chart_hash = 0xaa;
    record_result(&mut p, &songs(), &worse);
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == "best glasswork hard 00000000000000aa 900000 9500 S 2 2 5 3 0"), "{saved}");
    // A better run of this build is its own row: our flags, no tier.
    let mut better = run(1, Difficulty::Hard, Grade::SPlus, 990_000, false);
    (better.chart_hash, better.full_combo) = (0xaa, true);
    record_result(&mut p, &songs(), &better);
    p.daily.as_mut().unwrap().streak += 1;
    p.tours.iter_mut().find(|t| !t.endless()).unwrap().cleared = 3;
    let saved = p.to_text();
    let row = |kind: &str| saved.lines().find(|l| l.starts_with(kind)).unwrap().to_string();
    assert!(row("best glasswork hard").contains(" 1 0 6 "), "{saved}");
    assert_eq!(row("daily"), "daily 20806 glasswork 2 1 5 6");
    assert_eq!(row("tour glasswork"), "tour glasswork,moth-parade normal 3 1067000 1");
    assert_eq!(row("tour endless"), "tour endless hard 12 2400000 2", "an untouched row keeps its level");
    let again = Profile::parse(&saved).unwrap();
    assert_eq!(again.to_text(), saved);
}

#[test]
fn a_later_duplicate_takes_or_leaves_the_level_with_its_row() {
    // The better row stands and brings its own flags; the loser's level goes.
    let worse = "tour endless hard 9 900000 2";
    let better = "tour endless hard 12 2400000 1";
    for rows in [[worse, better], [better, worse]] {
        let p = Profile::parse(&format!("pulsefire-profile 1\n{}\n{}\n", rows[0], rows[1])).unwrap();
        assert!(p.to_text().lines().any(|l| l == better), "{rows:?}");
        assert!(p.flags.is_empty(), "{rows:?}");
    }
    // A row held once: the later one decides, level and all.
    let p = Profile::parse("pulsefire-profile 1\ntutorial 2\ntutorial 1\n").unwrap();
    assert!(p.tutorial_done && p.to_text().contains("\ntutorial 1\n"));
    let p = Profile::parse("pulsefire-profile 1\ntutorial 1\ntutorial 2\n").unwrap();
    assert!(p.to_text().contains("\ntutorial 2\n"));
}

#[test]
fn what_is_not_a_level_reads_as_before() {
    for (v, on) in [("0", false), ("1", true), ("01", true), ("00", false), ("x", false), ("-1", false), ("4294967296", false)] {
        let p = Profile::parse(&format!("pulsefire-profile 1\ntour endless hard 12 2400000 {v}\n")).unwrap();
        assert_eq!(p.tours[0].assist, on, "{v}");
        assert!(p.flags.is_empty(), "{v} is not held");
    }
}
