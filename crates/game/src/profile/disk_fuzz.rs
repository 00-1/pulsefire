//! Saves damaged on disk, as a bad sector or a power cut leaves them: bytes
//! that are no longer text and files cut off mid-row. `load` must keep every
//! row the damage did not reach, back up the file exactly as it found it,
//! write the repair back and leave no temporary file.

use super::round_trip::{build, Rng};
use super::*;
use std::fs;

/// The damaged file and, worked out from the damage alone, the text whose
/// rows `load` should keep: every row with no damaged byte whose line break
/// before it is whole (a broken break joins two rows into one). A row cut
/// off at the end goes even if it still parses: it may be a smaller number.
fn damage(r: &mut Rng, text: &str) -> (Vec<u8>, String) {
    let body = text.find('\n').unwrap() + 1;
    let mut bytes = text.as_bytes().to_vec();
    let kind = r.below(3);
    let mut hit = vec![false; bytes.len()];
    if kind != 1 && bytes.len() > body {
        for _ in 0..=r.below(3) {
            let at = body + r.below((bytes.len() - body) as u64) as usize;
            // A lone continuation byte: never text, however the hits fall.
            bytes[at] = 0x80 | r.below(0x40) as u8;
            hit[at] = true;
        }
    }
    let end = if kind != 0 { body + r.below((bytes.len() - body + 1) as u64) as usize } else { bytes.len() };
    bytes.truncate(end);

    let mut kept = String::new();
    let mut joined = false;
    let mut start = 0;
    for line in text[..end].split_inclusive('\n') {
        let range = start..start + line.len();
        start = range.end;
        let damaged = hit[range.clone()].iter().any(|&h| h);
        if !damaged && !joined && line.ends_with('\n') {
            kept.push_str(line);
        }
        joined = line.ends_with('\n') && hit[range.end - 1];
    }
    (bytes, kept)
}

#[test]
fn damage_on_disk_costs_only_the_rows_it_touches() {
    let dir = std::env::temp_dir().join(format!("pulsefire-disk-fuzz-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    let (mut repaired, mut lost) = (0, 0);
    for seed in 0..300u64 {
        let r = &mut Rng(seed);
        let text = build(r).to_text();
        let (bytes, kept) = damage(r, &text);
        let expected = Profile::parse(&super::repaired(&kept)).unwrap_or_else(|e| panic!("seed {seed}: {e:?}\n{kept}"));
        lost += text.lines().count() - kept.lines().count();

        let path = dir.join(format!("p{seed}.txt"));
        fs::write(&path, &bytes).unwrap();
        let (p, note) = load(&path);
        assert_eq!(p, expected, "seed {seed}: every row the damage missed is kept");
        match note {
            LoadNote::Loaded => assert_eq!(fs::read(&path).unwrap(), bytes, "seed {seed}"),
            LoadNote::Recovered(backup, _) => {
                repaired += 1;
                assert_eq!(fs::read(&backup).unwrap(), bytes, "seed {seed}: the backup is the file as found");
                assert!(matches!(load(&path), (q, LoadNote::Loaded) if q == expected), "seed {seed}: the repair was written back");
            }
            other => panic!("seed {seed}: {other:?}"),
        }
        assert!(!path.with_extension("tmp").exists(), "seed {seed}: no temporary file is left");
        save(&path, &p).unwrap();
        assert!(matches!(load(&path), (q, LoadNote::Loaded) if q == expected), "seed {seed}: the next save loads cleanly");
    }
    fs::remove_dir_all(&dir).unwrap();
    // The guard means little unless most files needed repair and lost rows.
    assert!(repaired > 150 && lost > 300, "{repaired} repaired, {lost} rows lost of 300 files");
}
