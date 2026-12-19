//! Duplicate rows in a hand-edited file: a pasted `best` row folds in as
//! another run would (stars and FC never drop), the row that stands keeps
//! its own trailing fields, and repeated `seen` rows settle to one.

use super::*;

const HEAD: &str = "pulsefire-profile 1\n";

fn best(p: &Profile) -> Record {
    *p.record("glasswork", Difficulty::Hard).unwrap()
}

#[test]
fn a_second_best_row_with_fewer_stars_cannot_take_them_away() {
    // Earlier row: S, 3 stars, FC. Later row: more points at a lower grade.
    let text = format!(
        "{HEAD}best glasswork hard 00000000000000aa 900000 9800 S 1 0 4 3 0\nbest glasswork hard 00000000000000bb 950000 9100 A 0 0 7 2 0\n"
    );
    let p = Profile::parse(&text).unwrap();
    let r = best(&p);
    assert_eq!((r.stars, r.full_combo), (3, true), "stars and FC never drop");
    assert_eq!((r.score, r.chart_hash), (950_000, 0xbb), "the better score keeps its chart");
    assert_eq!((r.grade, r.acc_bp), (Grade::S, 9800), "between clears the best grade stays");
    assert_eq!(r.plays, 7, "plays are not summed: a pasted row is not another run");
    assert_eq!(p.records.len(), 1);
    // Either order means the same.
    let swapped = format!(
        "{HEAD}best glasswork hard 00000000000000bb 950000 9100 A 0 0 7 2 0\nbest glasswork hard 00000000000000aa 900000 9800 S 1 0 4 3 0\n"
    );
    assert_eq!(best(&Profile::parse(&swapped).unwrap()), r);
    // The save writes one row and settles.
    let saved = p.to_text();
    assert_eq!(saved.lines().filter(|l| l.starts_with("best ")).count(), 1, "{saved}");
    assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved);
}

#[test]
fn an_assisted_duplicate_cannot_displace_a_plain_clear() {
    let text = format!(
        "{HEAD}best glasswork hard 0000000000000001 500000 8000 B 0 0 2 1 0\nbest glasswork hard 0000000000000002 990000 9900 S 0 0 2 1 1\n"
    );
    let r = best(&Profile::parse(&text).unwrap());
    assert_eq!((r.score, r.assist, r.chart_hash), (500_000, false, 1));
}

#[test]
fn the_winning_best_row_keeps_its_own_trailing_fields() {
    // A newer build's field rides on each row; it belongs to that score.
    let text = format!(
        "{HEAD}best glasswork hard 00000000000000aa 900000 9800 S 1 0 4 3 0 rules=4\nbest glasswork hard 00000000000000bb 100 1000 F 0 0 5 0 0 rules=5\n"
    );
    let saved = Profile::parse(&text).unwrap().to_text();
    assert!(saved.contains(" 900000 ") && saved.contains(" rules=4\n") && !saved.contains("rules=5"), "{saved}");
    // The later row wins: its field goes with it, and a winner without one leaves none.
    let text = format!(
        "{HEAD}best glasswork hard 00000000000000aa 100 1000 F 0 0 5 0 0 rules=4\nbest glasswork hard 00000000000000bb 900000 9800 S 1 0 4 3 0 rules=5\n"
    );
    let saved = Profile::parse(&text).unwrap().to_text();
    assert!(saved.contains(" rules=5\n") && !saved.contains("rules=4"), "{saved}");
    let text = format!(
        "{HEAD}best glasswork hard 00000000000000aa 100 1000 F 0 0 5 0 0 rules=4\nbest glasswork hard 00000000000000bb 900000 9800 S 1 0 4 3 0\n"
    );
    assert!(!Profile::parse(&text).unwrap().to_text().contains("rules="));
}

#[test]
fn the_first_offsets_row_stands_with_its_own_trailing_fields() {
    let text = format!("{HEAD}offsets wired 10 -20 a\noffsets wired 30 40 b\n");
    let p = Profile::parse(&text).unwrap();
    assert_eq!(p.route_offsets, [(AudioRoute::Wired, 10, -20)]);
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == "offsets wired 10 -20 a"), "{saved}");
    assert!(!saved.contains(" b\n"), "the dropped row's field went with it\n{saved}");
}

#[test]
fn repeated_seen_and_drawn_rows_settle_to_one() {
    let text = format!("{HEAD}seen moth-parade x\nseen glasswork\nseen moth-parade y\ndrawn undertow 1\ndrawn undertow 2\n");
    let p = Profile::parse(&text).unwrap();
    assert_eq!(p.seen_unlocks, ["moth-parade", "glasswork"]);
    let saved = p.to_text();
    assert_eq!(saved.lines().filter(|l| l.starts_with("seen ")).collect::<Vec<_>>(), ["seen moth-parade x", "seen glasswork"]);
    assert_eq!(saved.lines().filter(|l| l.starts_with("drawn ")).collect::<Vec<_>>(), ["drawn undertow 1"]);
    assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved, "a second save changes no byte");
}
