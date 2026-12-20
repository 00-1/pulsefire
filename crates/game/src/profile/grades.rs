//! A newer build's grade label on a `best` row ("SS", "A+") is not damage:
//! this build plays the record at the nearest grade it has, keeps its
//! stars, score and unlocks, and writes the label back while the best
//! result is unchanged. Before, the row was dropped and the save moved
//! to a `.bad` backup.

use super::*;
use crate::progress::{
    difficulty_unlocked, record_result,
    tests::{run, songs},
};

const HEAD: &str = "pulsefire-profile 1\n";
/// Hard and Expert of one song, each at a grade this build does not have.
const NEWER: &str = "pulsefire-profile 1\n\
    best glasswork hard 00000000000000aa 990000 9910 SS 1 0 4 3 0 tag 7\n\
    best glasswork easy 00000000000000ab 400000 7200 C- 0 0 1 1 0\n";

fn hard(p: &Profile) -> Record {
    *p.record("glasswork", Difficulty::Hard).unwrap()
}

#[test]
fn a_newer_grade_label_plays_as_ours_and_survives_our_save() {
    let p = Profile::parse(NEWER).unwrap();
    let r = hard(&p);
    assert_eq!((r.grade, r.score, r.stars, r.plays), (Grade::SPlus, 990_000, 3, 4), "an FC at 99.1 % plays as S+");
    assert_eq!(p.record("glasswork", Difficulty::Easy).unwrap().grade, Grade::C);
    assert_eq!(p.total_stars(), 4, "its stars still count");
    assert!(difficulty_unlocked(&p, &songs()[1], Difficulty::Expert), "Hard at a high grade still opens Expert");
    assert!(p.extra.is_empty(), "a known chart, not another build's row: {:?}", p.extra);
    let saved = p.to_text();
    for row in ["best glasswork hard 00000000000000aa 990000 9910 SS 1 0 4 3 0 tag 7", "best glasswork easy 00000000000000ab 400000 7200 C- 0 0 1 1 0"] {
        assert!(saved.lines().any(|l| l == row), "{row}\n{saved}");
    }
    let again = Profile::parse(&saved).unwrap();
    assert_eq!(again, p);
    assert_eq!(again.to_text(), saved, "a second save changes no byte");
}

#[test]
fn a_newer_grade_label_no_longer_costs_the_row_on_disk() {
    let dir = std::env::temp_dir().join(format!("pulsefire-grades-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("profile.txt");
    std::fs::write(&path, NEWER).unwrap();
    let (p, note) = load(&path);
    assert!(matches!(note, LoadNote::Loaded), "{note:?}");
    assert_eq!(hard(&p).score, 990_000);
    assert!(!path.with_extension("bad").exists(), "no backup: nothing was damaged");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_label_stays_through_plays_and_goes_with_a_better_run() {
    let songs = songs();
    let mut p = Profile::parse(NEWER).unwrap();
    // A worse run counts a play and changes no best: theirs is kept.
    record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::B, 500_000, false));
    assert_eq!(hard(&p).plays, 5);
    let saved = p.to_text();
    assert!(saved.contains("best glasswork hard 00000000000000aa 990000 9910 SS 1 0 5 3 0 tag 7"), "{saved}");
    assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved);
    // A higher score is ours: our grade is written.
    record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::A, 995_000, false));
    let saved = p.to_text();
    let row = saved.lines().find(|l| l.starts_with("best glasswork hard ")).unwrap();
    assert!(!row.contains(" SS "), "{row}");
    assert_eq!(Profile::parse(&saved).unwrap().grades.len(), 1, "only Easy keeps its label");
}

#[test]
fn duplicate_rows_keep_the_label_of_the_row_that_stands() {
    let theirs = "best glasswork hard 00000000000000aa 990000 9910 SS 1 0 4 3 0";
    let ours_better = "best glasswork hard 00000000000000bb 999000 9950 S+ 1 0 6 3 0";
    let ours_worse = "best glasswork hard 00000000000000bb 900000 9000 A 0 0 6 2 0";
    for (rows, label) in [
        ([theirs, ours_better], None),
        ([ours_better, theirs], None),
        ([theirs, ours_worse], Some("SS")),
        ([ours_worse, theirs], Some("SS")),
    ] {
        let p = Profile::parse(&format!("{HEAD}{}\n{}\n", rows[0], rows[1])).unwrap();
        let saved = p.to_text();
        assert_eq!(saved.contains(" SS "), label.is_some(), "{rows:?}\n{saved}");
        let again = Profile::parse(&saved).unwrap();
        assert_eq!(again, p, "{rows:?}");
        assert_eq!(again.to_text(), saved, "{rows:?}: a second save changes no byte");
    }
    // Theirs stands without an FC, an earlier row brings one: the label
    // would read as S+ next time, so ours (S) is written.
    let fc_from_ours = "best glasswork hard 00000000000000bb 900000 9612 S 1 0 4 3 0\nbest glasswork hard 00000000000000aa 990000 9910 SS 0 0 4 3 0\n";
    let p = Profile::parse(&format!("{HEAD}{fc_from_ours}")).unwrap();
    assert_eq!((hard(&p).score, hard(&p).grade, hard(&p).full_combo), (990_000, Grade::S, true));
    assert!(p.grades.is_empty() && !p.to_text().contains(" SS "));
    assert_eq!(Profile::parse(&p.to_text()).unwrap(), p);
    // A losing row that still lifts the stars changes the best: ours is written.
    let lifted = "best glasswork hard 00000000000000aa 990000 9910 SS 0 0 4 2 0\nbest glasswork hard 00000000000000bb 100000 7100 C 1 0 1 3 0\n";
    let p = Profile::parse(&format!("{HEAD}{lifted}")).unwrap();
    assert_eq!((hard(&p).score, hard(&p).stars), (990_000, 3));
    assert!(p.grades.is_empty() && !p.to_text().contains(" SS "));
}

#[test]
fn a_garbled_grade_is_still_damage() {
    for grade in ["s", "SSSS", "+", "S?", "9", "Ä"] {
        let text = format!("{HEAD}best glasswork hard 00000000000000aa 990000 9910 {grade} 1 0 4 3 0\n");
        assert_eq!(Profile::parse(&text), Err(ProfileError::Syntax { line: 2 }), "{grade}");
    }
}

#[test]
fn the_nearest_grade_follows_the_scores_thresholds() {
    for (bp, fc, g) in [
        (10_000, true, Grade::SPlus),
        (9_800, true, Grade::SPlus),
        (9_800, false, Grade::S),
        (9_799, true, Grade::S),
        (9_500, false, Grade::S),
        (9_499, false, Grade::A),
        (9_000, false, Grade::A),
        (8_000, false, Grade::B),
        (7_999, false, Grade::C),
        (7_000, false, Grade::C),
        (6_999, true, Grade::D),
        (0, false, Grade::D),
    ] {
        assert_eq!(grade_near(bp, fc, 1), g, "{bp} {fc}");
        assert_eq!(grade_near(bp, fc, 0), Grade::F, "{bp} {fc}: no stars, no clear");
    }
}

/// A newer build's label for a failed run ("F-", "X"): no stars on the
/// row, so it reads as F however high its accuracy. Before, it read as a
/// clear at C or better and opened Expert and the next songs.
const FAILED: &str = "pulsefire-profile 1\n\
    best glasswork hard 00000000000000aa 300000 8500 X 0 0 2 0 0\n";

#[test]
fn a_newer_fail_label_plays_as_a_fail_and_survives_our_save() {
    let songs = songs();
    let mut p = Profile::parse(FAILED).unwrap();
    let r = hard(&p);
    assert_eq!((r.grade, r.score, r.stars, r.plays), (Grade::F, 300_000, 0, 2), "85 % without a star is a fail");
    assert_eq!(p.total_stars(), 0);
    assert!(!difficulty_unlocked(&p, &songs[1], Difficulty::Expert), "a failed Hard opens no Expert");
    let saved = p.to_text();
    assert!(saved.contains("best glasswork hard 00000000000000aa 300000 8500 X 0 0 2 0 0"), "{saved}");
    assert_eq!(Profile::parse(&saved).unwrap(), p);
    assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved, "a second save changes no byte");
    // Another fail on fewer points counts a play; the label stays.
    record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::F, 200_000, false));
    assert_eq!((hard(&p).grade, hard(&p).plays), (Grade::F, 3));
    assert!(p.to_text().contains(" X 0 0 3 0 0"), "{}", p.to_text());
    // A clear on fewer points still beats the fail: ours is written.
    record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::C, 100_000, false));
    assert_eq!((hard(&p).grade, hard(&p).score, hard(&p).stars), (Grade::C, 100_000, 1));
    let saved = p.to_text();
    assert!(!saved.contains(" X "), "{saved}");
    let again = Profile::parse(&saved).unwrap();
    assert_eq!((again.records, again.grades.len()), (p.records.clone(), 0));
    // A duplicate row that brings a star changes the best: ours is written,
    // and the next load reads the same.
    let lifted = format!("{FAILED}best glasswork hard 00000000000000bb 100000 7100 C 0 0 1 1 0\n");
    let p = Profile::parse(&lifted).unwrap();
    assert_eq!((hard(&p).score, hard(&p).grade, hard(&p).stars), (100_000, Grade::C, 1), "the clear stands");
    assert!(p.grades.is_empty());
    assert_eq!(Profile::parse(&p.to_text()).unwrap(), p);
}
