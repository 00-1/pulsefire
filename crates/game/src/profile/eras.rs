//! One profile holding every older row form a build has written, loaded
//! and saved by today's build: nothing is lost, the old forms mean what they
//! meant, and from the first save on the file is stable byte for byte.

use super::*;

/// Rows from every era: the `hit_sounds` toggle, best rows before the assist
/// field (one with a newer build's extension), a practice row before the
/// length, a daily row before the best streak, a career row before the
/// seconds, and an `untaught 0` row that carries a newer field.
const EVERY_ERA: &str = include_str!("every_era.txt");

#[test]
fn every_older_row_form_loads_as_it_meant() {
    let p = Profile::parse(EVERY_ERA).unwrap();
    assert!(p.extra.is_empty(), "every row is known: {:?}", p.extra);
    assert_eq!((p.settings.get(Key::MusicVolume), p.settings.get(Key::HitVolume)), (70, 0), "hit_sounds 0 is 0 %");
    assert_eq!(p.settings.get(Key::ApproachSpeed), Key::ApproachSpeed.snap(105));
    assert!(p.tutorial_done && p.calibrated && p.untaught == 0);
    assert_eq!(p.seen_unlocks, ["moth-parade", "glasswork"]);
    assert_eq!((p.route, p.route_offsets(AudioRoute::Wired), p.route_guess), (Some(AudioRoute::Bluetooth), Some((5, -2)), Some((0, 0))));

    let easy = p.record("glasswork", Difficulty::Easy).unwrap();
    assert_eq!((easy.score, easy.grade, easy.plays, easy.stars, easy.assist), (412_000, Grade::A, 2, 1, false));
    let hard = p.record("glasswork", Difficulty::Hard).unwrap();
    assert_eq!((hard.full_combo, hard.stars, hard.assist), (true, 3, false), "a newer field after a pre-assist row is not the assist");
    assert!(p.record("moth-parade", Difficulty::Normal).unwrap().assist);
    assert_eq!(p.total_stars(), 6);

    assert_eq!(p.practice_best("glasswork", Difficulty::Hard, 16, 4), Some((9500, true)), "a lengthless best fits any length");
    assert_eq!(p.practice_best("glasswork", Difficulty::Hard, 24, 8), Some((8800, false)));
    assert_eq!((p.medals("glasswork", Difficulty::Hard), p.missions("moth-parade", Difficulty::Normal)), (3, 5));
    assert_eq!(p.tour_best("glasswork,moth-parade", Difficulty::Normal).map(|t| (t.cleared, t.score)), Some((2, 1_067_000)));
    assert!(p.tour_cleared());
    assert_eq!((p.tour_best(ENDLESS_KEY, Difficulty::Hard).map(|t| (t.cleared, t.assist)), p.endless_drops()), (Some((11, true)), 0), "an assisted run earns no drops");

    let d = p.daily.as_ref().unwrap();
    assert_eq!((d.day, d.modifier, d.done, d.streak, d.best), (20806, Modifier::Fade, true, 4, 4), "an old daily's best is its streak");
    assert!(p.drawn.contains("moth-parade"));
    assert_eq!(p.career, Career { hits: 18_234, combo: 211, secs: 0 });
}

#[test]
fn saves_of_every_era_settle_after_one_save() {
    let first = Profile::parse(EVERY_ERA).unwrap().to_text();
    let again = Profile::parse(&first).unwrap();
    assert_eq!(again, Profile::parse(EVERY_ERA).unwrap(), "the rewritten file means the same");
    assert_eq!(again.to_text(), first, "a second save changes no byte");
    // Each old row is now in today's form, its newer fields kept behind it.
    for row in [
        "set hit_pct 0",
        "untaught 0 lesson-note",
        "best glasswork easy 00000000deadbeef 412000 8800 A 0 0 2 1 0",
        "best glasswork hard 00000000deadbeef 900000 9612 S 1 0 4 3 0 tag 7",
        "practice glasswork hard 16 9500 1 0",
        "daily 20806 glasswork 2 1 4 4",
        "career 18234 211 0",
    ] {
        assert!(first.lines().any(|l| l == row), "{row}\n{first}");
    }
    assert!(!first.contains("hit_sounds"), "the old toggle is not written back");
}

#[test]
fn every_era_loads_and_saves_on_disk_without_recovery() {
    let dir = std::env::temp_dir().join(format!("pulsefire-eras-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("profile.txt");
    std::fs::write(&path, EVERY_ERA).unwrap();
    let mut saved = Vec::new();
    for _ in 0..3 {
        let (p, note) = load(&path);
        assert!(matches!(note, LoadNote::Loaded), "{note:?}");
        save(&path, &p).unwrap();
        saved.push(std::fs::read(&path).unwrap());
    }
    assert!(saved.windows(2).all(|w| w[0] == w[1]), "the file settles after the first save");
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["profile.txt"], "no backup and no staging file left");
    std::fs::remove_dir_all(dir).unwrap();
}

/// This build leaves out an `untaught 0` row, but not one carrying a newer
/// build's field: the field would be lost on the next save.
#[test]
fn a_newer_field_keeps_its_untaught_row_at_zero() {
    let p = Profile::parse("pulsefire-profile 1\nuntaught 0 note\n").unwrap();
    assert!(p.to_text().contains("\nuntaught 0 note\n"));
    let mut q = Profile::parse("pulsefire-profile 1\nuntaught 3 note\n").unwrap();
    q.untaught = 0;
    assert!(q.to_text().contains("\nuntaught 0 note\n"), "the last lesson played keeps the field");
    assert!(!Profile::default().to_text().contains("untaught"), "no row without a field");
}
