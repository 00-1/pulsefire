//! Hand-edited and damaged saves in bulk: rows of every kind, old and new,
//! shuffled, repeated, cut short, extended with a newer build's fields and
//! with odd values. Whatever parses settles after one save: the saved text
//! parses again to the same profile and a second save changes no byte.

use super::round_trip::{build, Rng};
use super::*;

/// Values a hand edit or a newer build might leave in a field.
const ODD: [&str; 15] = ["SS", "0", "1", "2", "-1", "007", "+3", "4294967296", "99999", "x", "expert", "hard", "endless", "glasswork", "ffff"];

/// Rows to draw from: every older form, and what the game itself writes.
fn pool(r: &mut Rng) -> Vec<String> {
    let mut rows: Vec<String> = include_str!("every_era.txt").lines().skip(1).map(str::to_string).collect();
    for _ in 0..3 {
        let seed = r.below(u64::MAX);
        rows.extend(build(&mut Rng(seed)).to_text().lines().skip(1).map(str::to_string));
    }
    rows.extend(["guess 3", "guess x 2", "set future_knob 4", "orbit 1 2 3", "route theremin", "offsets theremin 9 9"].map(String::from));
    // A newer build's grades on known charts.
    rows.extend(["best glasswork hard 00000000000000aa 990000 9910 SS 1 0 4 3 0", "best glasswork normal 0000000000000001 500000 9000 A+ 0 0 2 2 0 tag", "best glasswork hard 00000000000000ac 300000 8500 X 0 0 2 0 0"].map(String::from));
    // A newer build's star tier above our 3.
    rows.extend(["best glasswork hard 00000000000000aa 990000 9910 S+ 1 0 4 4 0", "best moth-parade easy 0000000000000002 700000 9600 S 0 0 3 5 0 tag"].map(String::from));
    // A newer build's levels in on/off fields.
    rows.extend(["tutorial 2", "calibrated 3", "best glasswork hard 00000000000000aa 900000 9500 S 2 2 4 3 0", "tour endless hard 12 2400000 2", "practice glasswork hard 16 9500 2 8", "daily 20806 glasswork 2 2 4 6"].map(String::from));
    // A newer build's lessons beyond ours, some wider than a byte.
    rows.extend(["untaught 200", "untaught 1536 note", "untaught 18446744073709551615"].map(String::from));
    // A newer build's 9th medal or mission beside ours, or alone.
    rows.extend(["medal glasswork hard 258", "medal glasswork hard 3 tag", "medal moth-parade easy 4096", "mission glasswork hard 513", "mission glasswork hard 4294967295"].map(String::from));
    rows
}

/// One row, changed the way a hand edit or a newer build would.
fn mangle(r: &mut Rng, row: &str) -> String {
    let mut f: Vec<&str> = row.split_whitespace().collect();
    // Mostly harmless: too much damage and no file would parse at all.
    match r.below(12) {
        // Cut short (never below the kind itself).
        0 => f.truncate(1 + r.below(f.len() as u64) as usize),
        // A newer build's trailing fields.
        1 | 2 => {
            for _ in 0..=r.below(2) {
                f.push(r.pick(&ODD));
            }
        }
        // An odd value in one field.
        3 if f.len() > 1 => {
            let i = 1 + r.below(f.len() as u64 - 1) as usize;
            f[i] = r.pick(&ODD);
        }
        _ => {}
    }
    f.join(" ")
}

fn text(seed: u64) -> String {
    let r = &mut Rng(seed);
    let pool = pool(r);
    let mut rows = Vec::new();
    for _ in 0..r.below(40) {
        let row = &pool[r.below(pool.len() as u64) as usize];
        rows.push(mangle(r, row));
        // Pasted twice.
        if r.below(5) == 0 {
            rows.push(row.clone());
        }
    }
    let mut s = format!("pulsefire-profile {PROFILE_VERSION}\n");
    for row in rows {
        s.push_str(&row);
        s.push_str(if r.below(8) == 0 { "\r\n" } else { "\n" });
    }
    s
}

/// The profile a file gives and what that says about the save: parsed as
/// it is, or (as `load` does) repaired first.
fn settles(seed: u64, text: &str, p: &Profile) {
    let saved = p.to_text();
    let q = Profile::parse(&saved).unwrap_or_else(|e| panic!("seed {seed}: the save does not parse: {e:?}\n{text}\n---\n{saved}"));
    assert_eq!(&q, p, "seed {seed}: the save means the same\n{text}\n---\n{saved}");
    assert_eq!(q.to_text(), saved, "seed {seed}: a second save changes no byte\n{text}\n---\n{saved}");
}

#[test]
fn any_save_settles_after_one_save_parsed_or_repaired() {
    let (mut parsed, mut repaired) = (0, 0);
    for seed in 0..4000 {
        let text = text(seed);
        match Profile::parse(&text) {
            Ok(p) => {
                parsed += 1;
                settles(seed, &text, &p);
            }
            // `load` keeps the rows that parse alone: never an error again.
            Err(ProfileError::Syntax { .. }) => {
                repaired += 1;
                let clean = super::repaired(&text);
                let p = Profile::parse(&clean).unwrap_or_else(|e| panic!("seed {seed}: the repair does not parse: {e:?}\n{text}\n---\n{clean}"));
                settles(seed, &clean, &p);
            }
            Err(e) => panic!("seed {seed}: the header is ours: {e:?}"),
        }
    }
    // The guard means little unless both paths see plenty of files.
    assert!(parsed > 1000 && repaired > 1000, "{parsed} parsed and {repaired} repaired of 4000");
}
