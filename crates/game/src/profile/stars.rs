//! A newer build's star tier above our 3 on a `best` row (a 4th star):
//! before, it read as 3 and the next save wrote 3 over it, so going back to
//! the newer build lost the tier. Now it plays as 3 and is held with the
//! row's other levels (`Profile::flags`): written back while the best reads
//! as it did at load, ours once a better run changes the row.

use super::*;
use crate::progress::{
    record_result,
    tests::{run, songs},
};

const ROW: &str = "best glasswork hard 00000000000000aa 990000 9910 S+ 1 0 4 4 0";

fn hard(p: &Profile) -> &Record {
    p.record("glasswork", Difficulty::Hard).unwrap()
}

#[test]
fn a_newer_star_tier_plays_as_three_and_survives_our_save() {
    let p = Profile::parse(&format!("pulsefire-profile 1\n{ROW} tag\n")).unwrap();
    assert_eq!((hard(&p).stars, hard(&p).grade, hard(&p).plays), (3, Grade::SPlus, 4));
    assert_eq!(p.total_stars(), 3, "the tier counts as our top");
    assert!(p.extra.is_empty(), "{:?}", p.extra);
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == format!("{ROW} tag")), "{saved}");
    let again = Profile::parse(&saved).unwrap();
    assert_eq!(again, p);
    assert_eq!(again.to_text(), saved, "a second save changes no byte");
}

#[test]
fn more_plays_keep_the_tier_and_a_better_run_writes_ours() {
    let mut p = Profile::parse(&format!("pulsefire-profile 1\n{ROW}\n")).unwrap();
    let mut worse = run(1, Difficulty::Hard, Grade::B, 1_000, false);
    worse.chart_hash = 0xaa;
    record_result(&mut p, &songs(), &worse);
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == "best glasswork hard 00000000000000aa 990000 9910 S+ 1 0 5 4 0"), "{saved}");
    let mut better = run(1, Difficulty::Hard, Grade::SPlus, 995_000, false);
    (better.chart_hash, better.full_combo) = (0xaa, true);
    record_result(&mut p, &songs(), &better);
    let saved = p.to_text();
    let row = saved.lines().find(|l| l.starts_with("best glasswork hard")).unwrap();
    assert!(row.starts_with("best glasswork hard 00000000000000aa 995000 ") && row.ends_with(" 6 3 0"), "{row}");
    assert!(Profile::parse(&saved).unwrap().flags.is_empty());
}

#[test]
fn a_duplicate_row_takes_or_leaves_the_tier_with_its_row() {
    let low = "best glasswork hard 00000000000000aa 500000 9000 A 0 0 2 2 0";
    for rows in [[low, ROW], [ROW, low]] {
        let p = Profile::parse(&format!("pulsefire-profile 1\n{}\n{}\n", rows[0], rows[1])).unwrap();
        assert_eq!(hard(&p).score, 990_000, "{rows:?}");
        let saved = p.to_text();
        assert!(saved.lines().any(|l| l == ROW), "{rows:?}\n{saved}");
        assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved, "{rows:?}");
    }
    // The better row has no tier: the losing row's tier goes with it.
    let high = "best glasswork hard 00000000000000aa 999000 9990 S+ 1 0 9 3 0";
    let p = Profile::parse(&format!("pulsefire-profile 1\n{ROW}\n{high}\n")).unwrap();
    assert!(p.flags.is_empty() && p.to_text().contains(high));
}

#[test]
fn stars_up_to_three_and_damage_read_as_before() {
    for v in ["0", "1", "3", "03"] {
        let p = Profile::parse(&format!("pulsefire-profile 1\nbest glasswork hard 00000000000000aa 990000 9910 S+ 1 0 4 {v} 0\n")).unwrap();
        assert!(p.flags.is_empty(), "{v} is not held");
    }
    for v in ["x", "-1", "4294967296"] {
        let text = format!("pulsefire-profile 1\nbest glasswork hard 00000000000000aa 990000 9910 S+ 1 0 4 {v} 0\n");
        assert_eq!(Profile::parse(&text), Err(ProfileError::Syntax { line: 2 }), "{v}");
    }
}
