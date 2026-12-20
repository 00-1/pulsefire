//! The `.bad` backups a damaged profile is moved to. A file that comes back
//! damaged in the same way (a cloud restore or a copied slot putting the
//! same old file back on each launch) used to take a new name every time,
//! until all 1000 were used and every later repair stopped saves for good.
//! A backup that already holds exactly these bytes is used again instead.

use std::fs;
use std::path::{Path, PathBuf};

/// Every backup name for `path`, in the order they are taken.
pub(super) fn names(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    std::iter::once(path.with_extension("bad")).chain((1..1000).map(|n| path.with_extension(format!("bad{n}"))))
}

/// The backup that already holds exactly `original`, if one does. Only
/// files of the same length are read, so a full set costs a stat each.
pub(super) fn same(path: &Path, original: &[u8]) -> Option<PathBuf> {
    names(path).find(|bad| {
        fs::metadata(bad).is_ok_and(|m| m.is_file() && m.len() == original.len() as u64)
            && fs::read(bad).is_ok_and(|b| b == original)
    })
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::names;
    use std::fs;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pulsefire-backups-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn backups(dir: &Path) -> usize {
        fs::read_dir(dir).unwrap().filter(|e| e.as_ref().unwrap().path().extension().unwrap().to_string_lossy().starts_with("bad")).count()
    }

    #[test]
    fn the_same_damaged_file_again_reuses_its_backup() {
        let d = dir("repair");
        let path = d.join("profile.txt");
        let damaged = "pulsefire-profile 1\ncareer 12 9 30\nbest x\n";
        for round in 0..5 {
            fs::write(&path, damaged).unwrap();
            let (p, note) = load(&path);
            assert_eq!(p.career.hits, 12, "round {round}");
            let LoadNote::Recovered(b, _) = note else { panic!("{note:?}") };
            assert_eq!(b, path.with_extension("bad"), "round {round}");
            assert_eq!(fs::read_to_string(&b).unwrap(), damaged);
            assert!(matches!(load(&path).1, LoadNote::Loaded), "the repair is written back");
        }
        assert_eq!(backups(&d), 1);
        // Different damage still gets its own backup, and the first stays.
        let other = "pulsefire-profile 1\ncareer 12 9 30\nbest y\n";
        fs::write(&path, other).unwrap();
        assert!(matches!(load(&path).1, LoadNote::Recovered(b, _) if b == path.with_extension("bad1")));
        assert_eq!(fs::read_to_string(path.with_extension("bad")).unwrap(), damaged);
        // A cut-off copy of the same file is other bytes: its own backup.
        fs::write(&path, damaged.trim_end()).unwrap();
        assert!(matches!(load(&path).1, LoadNote::Recovered(b, _) if b == path.with_extension("bad2")));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn an_unreadable_file_seen_before_is_removed_not_kept_twice() {
        let d = dir("whole");
        let path = d.join("profile.txt");
        for _ in 0..3 {
            fs::write(&path, "not a profile").unwrap();
            let (p, note) = load(&path);
            assert_eq!(p, Profile::default());
            assert!(matches!(note, LoadNote::Recovered(ref b, _) if *b == path.with_extension("bad")), "{note:?}");
            assert!(note.saves_allowed() && !path.exists());
        }
        assert_eq!(backups(&d), 1);
        assert_eq!(fs::read_to_string(path.with_extension("bad")).unwrap(), "not a profile");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_full_backup_set_still_takes_a_file_it_already_holds() {
        let d = dir("full");
        let path = d.join("profile.txt");
        let damaged = "pulsefire-profile 1\ntutorial 1\nbest x\n";
        for bad in names(&path) {
            fs::write(bad, "older").unwrap();
        }
        // Same length as the damaged file, other bytes: not a match.
        fs::write(path.with_extension("bad7"), damaged.replace('x', "y")).unwrap();
        fs::write(&path, damaged).unwrap();
        assert!(!load(&path).1.saves_allowed(), "no name is free and none matches");
        assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
        fs::write(path.with_extension("bad500"), damaged).unwrap();
        let (p, note) = load(&path);
        assert!(p.tutorial_done);
        assert!(matches!(note, LoadNote::Recovered(ref b, _) if *b == path.with_extension("bad500")), "{note:?}");
        assert!(matches!(load(&path).1, LoadNote::Loaded));
        assert_eq!(fs::read_to_string(path.with_extension("bad7")).unwrap(), damaged.replace('x', "y"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_failed_repair_leaves_the_matching_backup_and_the_file_alone() {
        let d = dir("fail");
        let path = d.join("profile.txt");
        let damaged = "pulsefire-profile 1\ncareer 3 2 1\nbest x\n";
        fs::write(path.with_extension("bad"), damaged).unwrap();
        fs::write(&path, damaged).unwrap();
        fs::create_dir(path.with_extension("tmp")).unwrap();
        assert!(!load(&path).1.saves_allowed());
        assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
        assert_eq!(fs::read_to_string(path.with_extension("bad")).unwrap(), damaged);
        fs::remove_dir(path.with_extension("tmp")).unwrap();
        assert!(matches!(load(&path).1, LoadNote::Recovered(b, _) if b == path.with_extension("bad")));
        assert_eq!(backups(&d), 1);
        fs::remove_dir_all(d).unwrap();
    }
}
