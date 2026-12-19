//! Saves that did not land. The newest one of each slot is kept until it is
//! on disk: full storage, or a system with no thread to spare, must cost
//! neither the progress nor the player's trust in what the title says.
use super::{archive, lock, worker, Slots};
use pulsefire_game::menu::players::PLAYERS;
use pulsefire_game::{profile, Profile};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Between attempts. Each writes and syncs a few kilobytes on a worker.
const RETRY: Duration = Duration::from_secs(10);

struct Owed {
    ticket: u64,
    /// None: the slot is being emptied.
    profile: Option<Arc<Profile>>,
    /// A worker has it.
    trying: bool,
}

#[derive(Default)]
pub(super) struct Debts {
    owed: Mutex<[Option<Owed>; PLAYERS]>,
    /// A bit per slot whose last finished attempt failed. Read every frame.
    failed: AtomicU8,
    last_try: Mutex<Option<Instant>>,
}

impl Debts {
    fn done(&self, player: usize, ticket: u64, landed: bool) {
        let mut owed = lock(&self.owed);
        // A newer save has replaced it, and will report for itself.
        let Some(o) = owed[player].as_mut().filter(|o| o.ticket == ticket) else { return };
        o.trying = false;
        if landed {
            owed[player] = None;
            self.failed.fetch_and(!(1 << player), Ordering::Relaxed);
        } else {
            self.failed.fetch_or(1 << player, Ordering::Relaxed);
        }
    }
}

impl Slots {
    /// Writes `profile` to the slot, or empties it. `ticket` is its place
    /// in the slot's order.
    pub(super) fn put(&self, player: usize, ticket: u64, profile: Option<Arc<Profile>>) -> Option<JoinHandle<()>> {
        lock(&self.debts.owed)[player] = Some(Owed { ticket, profile: profile.clone(), trying: true });
        self.attempt(player, ticket, profile)
    }

    fn attempt(&self, player: usize, ticket: u64, profile: Option<Arc<Profile>>) -> Option<JoinHandle<()>> {
        let path = self.path(&super::player_file(player, "profile.txt"));
        let clear = self.clears[player].load(Ordering::Relaxed);
        let (order, files, debts) = (self.profiles.clone(), self.replays.clone(), self.debts.clone());
        let started = worker(move || {
            let order = &order[player];
            let wrote = archive(order, clear, &path, &files).and_then(|cleared| match &profile {
                Some(p) => order.write(ticket, || profile::save(&path, p)),
                None => Ok(cleared),
            });
            // `tools/headset_log.py` and the emulator script read these lines.
            match (&wrote, profile.is_some()) {
                (Ok(true), true) => log::info!("profile saved"),
                (Ok(true), false) => log::info!("player {} cleared", player + 1),
                (Ok(false), _) => log::debug!("skipped stale profile save"),
                (Err(e), true) => log::error!("profile save failed: {e}"),
                (Err(e), false) => log::error!("player {} not cleared: {e}", player + 1),
            }
            debts.done(player, ticket, wrote.is_ok());
        });
        if started.is_none() {
            self.debts.done(player, ticket, false);
        }
        started
    }

    /// Whether each slot's progress is safe: it may be written, and the
    /// last attempt did not fail.
    pub fn saving(&self) -> [bool; PLAYERS] {
        let failed = self.debts.failed.load(Ordering::Relaxed);
        std::array::from_fn(|n| self.writable[n] && failed & (1 << n) == 0)
    }

    /// Tries failed saves again, every few seconds. Cheap when there are
    /// none; not for play, where a write could disturb a frame.
    pub fn retry(&self, now: Instant) {
        if self.debts.failed.load(Ordering::Relaxed) == 0 {
            return;
        }
        {
            let mut last = lock(&self.debts.last_try);
            if last.is_some_and(|t| now.saturating_duration_since(t) < RETRY) {
                return;
            }
            *last = Some(now);
        }
        self.retry_all();
    }

    fn retry_all(&self) {
        for player in 0..PLAYERS {
            let again = lock(&self.debts.owed)[player].as_mut().filter(|o| !o.trying).map(|o| {
                o.trying = true;
                (o.ticket, o.profile.clone())
            });
            if let Some((ticket, profile)) = again {
                self.keep(self.attempt(player, ticket, profile));
            }
        }
    }

    fn join_workers(&self) {
        let workers = std::mem::take(&mut *lock(&self.workers));
        for w in workers {
            let _ = w.join();
        }
    }
}

/// Leaving the game ends the process soon after: the last writes must land
/// first, and those that failed get one more chance.
impl Drop for Slots {
    fn drop(&mut self) {
        self.join_workers();
        self.retry_all();
        self.join_workers();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pulsefire-retry-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn played(plays: u32) -> Profile {
        let mut p = Profile { tutorial_done: true, ..Default::default() };
        p.settings.set(pulsefire_game::Key::MusicVolume, plays as i32);
        p
    }

    /// A folder where the temporary file goes makes every write fail.
    fn block(dir: &std::path::Path) -> PathBuf {
        let tmp = dir.join("profile.tmp");
        std::fs::create_dir(&tmp).unwrap();
        tmp
    }

    #[test]
    fn a_failed_save_is_told_and_lands_once_there_is_room() {
        let dir = folder("room");
        let (slots, _) = Slots::open(dir.clone());
        let t = Instant::now();
        let tmp = block(&dir);
        slots.save(0, &played(30)).unwrap().join().unwrap();
        assert_eq!(slots.saving(), [false, true, true, true]);
        assert!(slots.writable(0), "the slot itself is fine");
        slots.retry(t);
        slots.join_workers();
        assert!(!slots.saving()[0], "still no room");
        std::fs::remove_dir(tmp).unwrap();
        slots.retry(t + RETRY / 2);
        slots.join_workers();
        assert!(!slots.saving()[0], "too soon for another try");
        slots.retry(t + RETRY);
        slots.join_workers();
        assert_eq!(slots.saving(), [true; PLAYERS]);
        assert_eq!(profile::load(&dir.join("profile.txt")).0, played(30));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_retry_never_replaces_a_newer_save_or_undoes_a_clear() {
        let dir = folder("newer");
        let (slots, _) = Slots::open(dir.clone());
        let tmp = block(&dir);
        slots.save(0, &played(30)).unwrap().join().unwrap();
        std::fs::remove_dir(&tmp).unwrap();
        slots.save(0, &played(40)).unwrap().join().unwrap();
        assert!(slots.saving()[0]);
        slots.retry(Instant::now());
        slots.join_workers();
        assert_eq!(profile::load(&dir.join("profile.txt")).0, played(40));

        // Emptied while a save is still owed.
        block(&dir);
        slots.save(0, &played(50)).unwrap().join().unwrap();
        std::fs::remove_dir(&tmp).unwrap();
        slots.clear(0).unwrap().join().unwrap();
        assert!(slots.saving()[0]);
        slots.retry_all();
        slots.join_workers();
        assert!(!dir.join("profile.txt").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_clear_is_finished_later_and_before_a_new_save() {
        for save_first in [false, true] {
            let dir = folder(if save_first { "clear-save" } else { "clear" });
            let path = dir.join("profile.txt");
            profile::save(&path, &played(30)).unwrap();
            let (slots, _) = Slots::open(dir.clone());
            // A folder in a replay's place cannot be unlinked as a file.
            let stuck = dir.join("replays/a-easy.pfr");
            std::fs::create_dir_all(&stuck).unwrap();
            slots.clear(0).unwrap().join().unwrap();
            assert!(!slots.saving()[0]);
            if save_first {
                slots.save(0, &played(40)).unwrap().join().unwrap();
                assert!(!slots.saving()[0] && !path.exists());
            }
            std::fs::remove_dir(&stuck).unwrap();
            slots.retry(Instant::now());
            slots.join_workers();
            assert!(slots.saving()[0]);
            assert_eq!(profile::load(&path).0, if save_first { played(40) } else { Profile::default() });
            assert_eq!(profile::load(&path.with_extension("cleared")).0, played(30));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn leaving_tries_once_more() {
        let dir = folder("leave");
        let (slots, _) = Slots::open(dir.clone());
        let tmp = block(&dir);
        slots.save(0, &played(30)).unwrap().join().unwrap();
        std::fs::remove_dir(tmp).unwrap();
        drop(slots);
        assert_eq!(profile::load(&dir.join("profile.txt")).0, played(30));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
