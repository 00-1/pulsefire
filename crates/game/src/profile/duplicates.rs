//! Duplicate rows in a hand-edited file: a pasted `best` row folds in as
//! another run would (stars and FC never drop), and repeated `seen` rows
//! settle to one. Whatever the kind, the row that stands keeps its own
//! trailing fields: the better `best`, `tour` or `practice` row, the first
//! `offsets`, `medal` or `mission` row.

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

#[test]
fn the_tour_row_that_stands_keeps_its_own_trailing_fields() {
    // Better run first: the worse pasted row changes nothing, nor its field.
    let text = format!("{HEAD}tour glasswork,undertow hard 2 500000 0 a\ntour glasswork,undertow hard 1 100 0 b\n");
    let p = Profile::parse(&text).unwrap();
    assert_eq!((p.tours.len(), p.tours[0].cleared, p.tours[0].score), (1, 2, 500_000));
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == "tour glasswork,undertow hard 2 500000 0 a"), "{saved}");
    assert!(!saved.contains(" b\n"), "{saved}");
    // Better run second: it takes the row, and the loser's field goes.
    let text = format!("{HEAD}tour glasswork,undertow hard 1 100 0 a\ntour glasswork,undertow hard 2 500000 0\n");
    let saved = Profile::parse(&text).unwrap().to_text();
    assert!(saved.lines().any(|l| l == "tour glasswork,undertow hard 2 500000 0"), "{saved}");
    assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved, "a second save changes no byte");
}

#[test]
fn the_practice_row_that_stands_keeps_its_own_trailing_fields() {
    let text = format!("{HEAD}practice glasswork hard 8 9500 1 4 a\npractice glasswork hard 8 7000 0 4 b\n");
    let p = Profile::parse(&text).unwrap();
    assert_eq!(p.practice_best("glasswork", Difficulty::Hard, 8, 4), Some((9500, true)));
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == "practice glasswork hard 8 9500 1 4 a"), "{saved}");
    assert!(!saved.contains(" b\n"), "{saved}");
    // A better pasted row takes the row; a loser's field does not ride on it.
    let text = format!("{HEAD}practice glasswork hard 8 7000 0 4 a\npractice glasswork hard 8 9500 1 4\n");
    let saved = Profile::parse(&text).unwrap().to_text();
    assert!(saved.lines().any(|l| l == "practice glasswork hard 8 9500 1 4"), "{saved}");
    assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved, "a second save changes no byte");
}

#[test]
fn medal_and_mission_rows_join_and_the_first_keeps_its_fields() {
    let text = format!("{HEAD}medal glasswork hard 1 a\nmedal glasswork hard 2 b\nmission glasswork hard 4 c\nmission glasswork hard 1 d\n");
    let p = Profile::parse(&text).unwrap();
    assert_eq!((p.medals("glasswork", Difficulty::Hard), p.missions("glasswork", Difficulty::Hard)), (3, 5), "bits join");
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == "medal glasswork hard 3 a") && saved.lines().any(|l| l == "mission glasswork hard 5 c"), "{saved}");
    assert!(!saved.contains(" b\n") && !saved.contains(" d\n"), "{saved}");
    assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved, "a second save changes no byte");
}

#[test]
fn a_later_row_of_a_kind_held_once_takes_the_earlier_rows_fields_with_it() {
    // Each later row replaces the earlier one; the earlier one's newer
    // fields must not linger unsaved (the next load would differ).
    let text = format!("{HEAD}route wired old\nroute bluetooth\ntutorial 1 old\ntutorial 0\nset seated 1 old\nset seated 0\ncareer 5 2 9 old\ncareer 6 3 9\n");
    let p = Profile::parse(&text).unwrap();
    assert!(p.tails.is_empty(), "{:?}", p.tails);
    // An unknown route reads as none: its fields go with it.
    let p = Profile::parse(&format!("{HEAD}route theremin old\n")).unwrap();
    assert_eq!((p.route, p.tails.is_empty()), (None, true));
    let saved = p.to_text();
    assert_eq!(Profile::parse(&saved).unwrap(), p);
}

#[test]
fn an_old_hit_sounds_off_row_after_a_newer_volume_wins() {
    // A newer build's volume past our range, then the old OFF toggle:
    // the toggle decides, and the newer volume is not written back.
    let p = Profile::parse(&format!("{HEAD}set hit_pct 99999\nset hit_sounds 0 old\n")).unwrap();
    assert_eq!((p.settings.get(Key::HitVolume), p.beyond.is_empty(), p.tails.is_empty()), (0, true, true));
    assert_eq!(Profile::parse(&p.to_text()).unwrap(), p);
}
