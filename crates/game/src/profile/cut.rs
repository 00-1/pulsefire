//! A save cut off mid-row, as a power cut leaves it on a file system that
//! ignores fsync and rename. The game ends every save with a line break,
//! so text after the last one is a row the cut reached. It may still parse
//! as a smaller number ("set music_pct 4" for 40), so `load` drops it,
//! backs the file up as found and writes the repair back.

use super::*;
use std::fs;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pulsefire-cut-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn played() -> Profile {
    let mut p = Profile { tutorial_done: true, ..Profile::default() };
    let music = if Key::MusicVolume.range().3 == 40 { 60 } else { 40 };
    p.settings.set(Key::MusicVolume, music);
    p.career = Career { hits: 4321, combo: 87, secs: 3600 };
    p
}

#[test]
fn a_row_cut_at_any_byte_is_dropped_never_read_short() {
    let d = dir("any");
    let p = played();
    let text = p.to_text();
    let last = text.trim_end_matches('\n').rfind('\n').unwrap() + 1;
    let body = text.find('\n').unwrap() + 1;
    // Every cut inside a row after the header, up to a missing final break.
    for end in body..text.len() {
        let cut = &text[..end];
        if cut.ends_with('\n') {
            continue;
        }
        let path = d.join(format!("p{end}.txt"));
        fs::write(&path, cut).unwrap();
        let (q, note) = load(&path);
        // Every whole row stands; the cut one reads as if never written.
        let whole = &cut[..cut.rfind('\n').unwrap() + 1];
        let expected = Profile::parse(whole).unwrap();
        assert_eq!(q, expected, "cut at {end}: {cut:?}");
        let LoadNote::Recovered(backup, _) = note else { panic!("cut at {end}: {note:?}") };
        assert_eq!(fs::read(&backup).unwrap(), cut.as_bytes(), "cut at {end}: the backup is the file as found");
        assert_eq!(fs::read_to_string(&path).unwrap(), whole, "cut at {end}: the repair is written back");
        assert!(matches!(load(&path), (r, LoadNote::Loaded) if r == expected), "cut at {end}");
        if end >= last {
            // The career row was the one cut: never a smaller count.
            assert_eq!(q.career, Career::default(), "cut at {end}");
        }
    }
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_cut_setting_reads_as_the_default_not_a_tenth() {
    let d = dir("setting");
    let path = d.join("profile.txt");
    let p = played();
    let want = p.settings.get(Key::MusicVolume);
    let text = format!("pulsefire-profile {PROFILE_VERSION}\ntutorial 1\nset music_pct {want}");
    // The row as it was cut: one digit short.
    fs::write(&path, &text[..text.len() - 1]).unwrap();
    let (q, note) = load(&path);
    assert!(matches!(note, LoadNote::Recovered(..)), "{note:?}");
    assert!(q.tutorial_done, "the whole rows stand");
    assert_eq!(q.settings.get(Key::MusicVolume), Key::MusicVolume.range().3);
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn whole_files_load_untouched() {
    let d = dir("whole");
    let p = played();
    let crlf = p.to_text().replace('\n', "\r\n");
    let header = format!("pulsefire-profile {PROFILE_VERSION}");
    let cases = [
        (p.to_text(), p.clone()),
        (crlf, p.clone()),
        // Only the header, as a hand edit might leave it: nothing to cut.
        (header.clone(), Profile::default()),
        (format!("{header}\n  "), Profile::default()),
        (format!("\n{header}"), Profile::default()),
    ];
    for (i, (text, want)) in cases.into_iter().enumerate() {
        let path = d.join(format!("p{i}.txt"));
        fs::write(&path, &text).unwrap();
        let (q, note) = load(&path);
        assert!(matches!(note, LoadNote::Loaded), "{text:?}: {note:?}");
        assert_eq!(q, want, "{text:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text, "{text:?}: not rewritten");
    }
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_newer_version_cut_short_is_left_alone() {
    let d = dir("newer");
    let path = d.join("profile.txt");
    let text = format!("pulsefire-profile {}\ntutorial 1\nset music_pct 4", PROFILE_VERSION + 1);
    fs::write(&path, &text).unwrap();
    let (q, note) = load(&path);
    assert!(matches!(note, LoadNote::Kept(_)), "{note:?}");
    assert_eq!(q, Profile::default());
    assert_eq!(fs::read_to_string(&path).unwrap(), text, "a downgrade must not touch it");
    assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "no backup either");
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_cut_file_with_a_damaged_byte_loses_both_rows() {
    let d = dir("byte");
    let path = d.join("profile.txt");
    let mut bytes = format!("pulsefire-profile {PROFILE_VERSION}\ntutorial 1\ncalibrated 1\ncareer 4321 87 36").into_bytes();
    let at = bytes.iter().position(|&b| b == b'c').unwrap() + 2;
    bytes[at] = 0x80;
    fs::write(&path, &bytes).unwrap();
    let (q, note) = load(&path);
    let LoadNote::Recovered(backup, _) = note else { panic!("{note:?}") };
    assert_eq!(fs::read(&backup).unwrap(), bytes);
    assert!(q.tutorial_done);
    assert!(!q.calibrated, "the damaged row goes");
    assert_eq!(q.career, Career::default(), "the cut row goes");
    fs::remove_dir_all(&d).unwrap();
}
