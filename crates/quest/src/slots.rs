//! Player slots on disk (`pulsefire_game::menu::players`): read once at
//! start-up, then written on workers, never on the XR thread.
use crate::save_order::SaveOrder;
use pulsefire_game::menu::players::{player_file, PLAYERS};
use pulsefire_game::{profile, Profile};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{spawn, JoinHandle};

/// Number (from 1) of the slot last used.
const PLAYER_FILE: &str = "player.txt";

pub struct Slots {
    dir: PathBuf,
    /// Not so for a profile from a newer build, or one that could not be
    /// read or moved aside: it is played without saving.
    writable: [bool; PLAYERS],
    /// One order per file: a newer save of another slot replaces nothing.
    profiles: Arc<[SaveOrder; PLAYERS]>,
    last: Arc<SaveOrder>,
}

/// What was on disk.
pub struct Loaded {
    pub player: usize,
    pub profiles: [Profile; PLAYERS],
    /// Best-run replays, relative to the directory.
    pub replays: Vec<String>,
}

impl Slots {
    pub fn open(dir: PathBuf) -> (Slots, Loaded) {
        let mut writable = [true; PLAYERS];
        let profiles = std::array::from_fn(|n| {
            let path = dir.join(player_file(n, "profile.txt"));
            let (p, note) = profile::load(&path);
            log::info!("profile {}: {note:?}", path.display());
            writable[n] = note.saves_allowed();
            if !writable[n] {
                log::warn!("profile kept as is; progress this session will not be saved");
            }
            p
        });
        let last = std::fs::read_to_string(dir.join(PLAYER_FILE)).ok().and_then(|s| s.trim().parse::<usize>().ok());
        let player = last.filter(|n| (1..=PLAYERS).contains(n)).map_or(0, |n| n - 1);
        let mut replays = Vec::new();
        for sub in (0..PLAYERS).map(|n| player_file(n, "replays")) {
            for e in std::fs::read_dir(dir.join(&sub)).into_iter().flatten().flatten() {
                if let Some(f) = e.file_name().to_str().filter(|f| f.ends_with(".pfr")) {
                    replays.push(format!("{sub}/{f}"));
                }
            }
        }
        let slots = Slots { dir, writable, profiles: Arc::new([const { SaveOrder::new() }; PLAYERS]), last: Arc::new(SaveOrder::new()) };
        (slots, Loaded { player, profiles, replays })
    }

    pub fn writable(&self, player: usize) -> bool {
        self.writable[player]
    }

    /// Where a replay is kept (`FrontEnd::replay_file` name).
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn save(&self, player: usize, p: &Profile) -> Option<JoinHandle<()>> {
        if !self.writable[player] {
            log::warn!("profile save skipped (the file on disk was kept)");
            return None;
        }
        // Order snapshots before spawning. Workers can start in any order.
        let ticket = self.profiles[player].ticket();
        let (order, p, path) = (self.profiles.clone(), p.clone(), self.path(&player_file(player, "profile.txt")));
        Some(spawn(move || match order[player].write(ticket, || profile::save(&path, &p)) {
            Ok(true) => log::info!("profile saved"),
            Ok(false) => log::debug!("skipped stale profile save"),
            Err(e) => log::error!("profile save failed: {e}"),
        }))
    }

    /// Start with `player` next time.
    pub fn save_player(&self, player: usize) -> JoinHandle<()> {
        let ticket = self.last.ticket();
        let (order, path) = (self.last.clone(), self.path(PLAYER_FILE));
        spawn(move || {
            let text = format!("{}\n", player + 1);
            if let Err(e) = order.write(ticket, || profile::write_atomic(&path, text.as_bytes())) {
                log::error!("player save failed: {e}");
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_game::Key;

    #[test]
    fn slots_survive_a_restart_apart_from_each_other() {
        let dir = std::env::temp_dir().join(format!("pulsefire-slots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A headset from before there were slots: player 1's files as they were.
        let mut old = Profile { tutorial_done: true, ..Default::default() };
        old.settings.set(Key::MusicVolume, 70);
        profile::save(&dir.join("profile.txt"), &old).unwrap();
        profile::write_atomic(&dir.join("replays/glasswork-easy.pfr"), b"1").unwrap();
        profile::write_atomic(&dir.join("p4/profile.txt"), b"pulsefire-profile 99\n").unwrap();
        let (slots, on_disk) = Slots::open(dir.clone());
        assert_eq!((on_disk.player, &on_disk.profiles[0]), (0, &old));
        assert!(!on_disk.profiles[1].tutorial_done);
        assert_eq!((slots.writable(0), slots.writable(3)), (true, false), "a newer build's profile is kept");

        let mut second = Profile::default();
        second.settings.set(Key::MusicVolume, 30);
        // Saves of different slots at once: both land.
        let saves = [slots.save(1, &second), slots.save(0, &old), Some(slots.save_player(1))];
        saves.into_iter().for_each(|s| s.expect("saved").join().unwrap());
        assert!(slots.save(3, &second).is_none());
        profile::write_atomic(&slots.path("p2/replays/glasswork-easy.pfr"), b"2").unwrap();

        let (_, on_disk) = Slots::open(dir.clone());
        assert_eq!((on_disk.player, &on_disk.profiles[0], &on_disk.profiles[1]), (1, &old, &second));
        assert_eq!(on_disk.replays, ["replays/glasswork-easy.pfr", "p2/replays/glasswork-easy.pfr"]);
        assert_eq!(std::fs::read(dir.join("p4/profile.txt")).unwrap(), b"pulsefire-profile 99\n");
        // A damaged number starts on the first player.
        std::fs::write(dir.join(PLAYER_FILE), "9\n").unwrap();
        assert_eq!(Slots::open(dir.clone()).1.player, 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
