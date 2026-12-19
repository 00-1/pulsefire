//! A newer build's setting beyond this build's range (a 7th arena, a
//! third choice where we have two) survives a save by this build while the
//! player leaves that setting alone, so going back finds it as it was.

use super::*;

/// A newer build's file: more arenas, blasters and shells than ours, a
/// louder hit volume and a third seated choice.
const NEWER: &str = "pulsefire-profile 1\nset arena 9\nset blaster 12 skin\nset shell 7\nset hit_pct 150\nset seated 2\nset haptics_pct 75\ntutorial 1\n";

#[test]
fn a_newer_builds_setting_beyond_our_range_survives_our_save() {
    let p = Profile::parse(NEWER).unwrap();
    // This build plays with the nearest choice it has.
    for k in [Key::Arena, Key::Blaster, Key::Shell, Key::HitVolume, Key::Seated] {
        assert_eq!(p.settings.get(k), k.range().1, "{k:?} at our top");
    }
    let saved = p.to_text();
    for row in ["set arena 9", "set blaster 12 skin", "set shell 7", "set hit_pct 150", "set seated 2"] {
        assert!(saved.lines().any(|l| l == row), "{row}\n{saved}");
    }
    // Off-step but in range is a hand edit: it settles on our step.
    assert!(saved.lines().any(|l| l == "set haptics_pct 80"), "{saved}");
    let again = Profile::parse(&saved).unwrap();
    assert_eq!(again, p);
    assert_eq!(again.to_text(), saved, "a second save changes no byte");
}

#[test]
fn a_changed_setting_writes_our_value_and_forgets_theirs() {
    let mut p = Profile::parse(NEWER).unwrap();
    p.settings.set(Key::Arena, 0);
    p.settings.step(Key::Seated, 1); // 1 -> 0
    let saved = p.to_text();
    assert!(saved.lines().any(|l| l == "set arena 0") && saved.lines().any(|l| l == "set seated 0"), "{saved}");
    assert!(saved.lines().any(|l| l == "set blaster 12 skin"), "an untouched setting keeps theirs");
    let q = Profile::parse(&saved).unwrap();
    assert!(!q.beyond.contains_key(&Key::Arena) && !q.beyond.contains_key(&Key::Seated));
    // Back on our top value later, the old choice does not come back.
    let mut q = q;
    q.settings.set(Key::Arena, Key::Arena.range().1);
    assert!(!q.to_text().contains("set arena 9"));
}

#[test]
fn offsets_and_a_later_row_are_not_held() {
    // Offsets belong to the audio route, so a clamped one is ours from now on.
    let p = Profile::parse("pulsefire-profile 1\nset input_offset_ms 400\nset visual_offset_ms -900\n").unwrap();
    assert!(p.beyond.is_empty());
    assert!(p.to_text().contains("set input_offset_ms 250\nset visual_offset_ms -250\n"));
    // Two rows for one key: the later decides, as for every setting.
    let p = Profile::parse("pulsefire-profile 1\nset arena 9\nset arena 1\n").unwrap();
    assert_eq!((p.settings.get(Key::Arena), p.beyond.len()), (1, 0));
    let p = Profile::parse("pulsefire-profile 1\nset arena 1\nset arena 9\n").unwrap();
    assert!(p.to_text().lines().any(|l| l == "set arena 9"));
}

#[test]
fn a_newer_builds_setting_survives_load_and_save_on_disk() {
    let dir = std::env::temp_dir().join(format!("pulsefire-beyond-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("profile.txt");
    std::fs::write(&path, NEWER).unwrap();
    let (mut p, note) = load(&path);
    assert!(matches!(note, LoadNote::Loaded), "{note:?}");
    p.insert("glasswork", Record { difficulty: Difficulty::Easy, chart_hash: 1, score: 1, acc_bp: 9000, grade: Grade::A, full_combo: false, no_fail: false, plays: 1, stars: 2, assist: false });
    save(&path, &p).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("set arena 9\n") && text.contains("set blaster 12 skin\n"), "{text}");
    assert_eq!(load(&path).0, p);
    std::fs::remove_dir_all(dir).unwrap();
}
