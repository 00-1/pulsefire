//! Android can kill a cached process without onDestroy. Commit the intent
//! before moving the profile, and remove it before publishing ANY new save.
//! Each step can run again, including after a partial directory sweep.
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

const INTENT: &[u8] = b"pulsefire clear 1\n";

fn pending(path: &Path) -> io::Result<bool> {
    let marker = path.with_extension("clearing");
    match fs::symlink_metadata(&marker) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(m) if m.is_file() && m.len() == INTENT.len() as u64 && fs::read(marker)? == INTENT => Ok(true),
        Ok(_) => Err(io::Error::other("invalid player clear marker")),
    }
}

pub(super) fn finish(path: &Path) -> io::Result<()> {
    let marker = path.with_extension("clearing");
    if !pending(path)? {
        pulsefire_game::profile::write_atomic(&marker, INTENT)?;
    }
    if let Err(e) = fs::rename(path, path.with_extension("cleared")) {
        if e.kind() != ErrorKind::NotFound {
            return Err(e);
        }
    }
    match fs::read_dir(path.with_file_name("replays")) {
        Ok(entries) => {
            for entry in entries {
                let file = entry?.path();
                if file.extension().is_some_and(|ext| ext == "pfr") {
                    fs::remove_file(file)?;
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    fs::remove_file(marker)
}

pub(super) fn resume(path: &Path) -> io::Result<bool> {
    let interrupted = pending(path)?;
    if interrupted {
        finish(path)?;
    }
    Ok(interrupted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slots::Slots;
    use pulsefire_game::{profile, Profile};

    #[test]
    fn resume_before_or_after_archive_only_in_the_requested_slot() {
        let dir = std::env::temp_dir().join(format!("pf-resume-{}", std::process::id()));
        let path = dir.join("p2/profile.txt");
        let old = Profile { tutorial_done: true, ..Default::default() };
        profile::write_atomic(&dir.join("replays/a.pfr"), b"keep").unwrap();
        for moved in [false, true] {
            profile::save(&path, &old).unwrap();
            profile::write_atomic(&dir.join("p2/replays/a.pfr"), b"old").unwrap();
            profile::write_atomic(&path.with_extension("clearing"), INTENT).unwrap();
            if moved {
                fs::rename(&path, path.with_extension("cleared")).unwrap();
            }
            let (slots, loaded) = Slots::open(dir.clone());
            assert!(slots.writable(1));
            assert_eq!(loaded.profiles[1], Profile::default());
            assert_eq!(loaded.replays, ["replays/a.pfr"]);
            assert!(!path.exists() && !pending(&path).unwrap());
            assert_eq!(profile::load(&path.with_extension("cleared")).0, old);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_sweep_blocks_stale_workers_and_retries_on_restart() {
        let dir = std::env::temp_dir().join(format!("pf-sweep-{}", std::process::id()));
        let blocker = dir.join("replays/a.pfr");
        fs::create_dir_all(&blocker).unwrap();
        let (slots, _) = Slots::open(dir.clone());
        let order = &slots.profiles[0];
        let stale = order.ticket();
        slots.clear(0).unwrap().join().unwrap();
        assert!(!order.write(stale, || panic!("stale profile")).unwrap());
        slots.save_replay("replays/b.pfr", Box::new(|| vec![1])).join().unwrap();
        assert!(!dir.join("replays/b.pfr").exists());
        let (blocked, loaded) = Slots::open(dir.clone());
        assert!(!blocked.writable(0) && loaded.replays.is_empty());
        fs::remove_dir(blocker).unwrap();
        let (ready, _) = Slots::open(dir.clone());
        assert!(ready.writable(0));
        assert!(!pending(&dir.join("profile.txt")).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }
}
