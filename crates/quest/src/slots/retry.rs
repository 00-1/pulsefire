//! Saves that did not land. The newest one of each slot is kept until it is
//! on disk: full storage, or a system with no thread to spare, must cost
//! neither the progress nor the player's trust in what the title says.
use super::{archive, lock, worker, Replays, Slots};
use pulsefire_game::menu::players::PLAYERS;
use pulsefire_game::{profile, Profile};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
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

/// Recordings of best runs that could not be written. One each, the newest:
/// another best or a clear drops it.
#[derive(Default)]
pub(super) struct Recordings {
    bytes: Mutex<HashMap<String, Vec<u8>>>,
    /// Some are waiting. Read every frame.
    any: AtomicBool,
    /// Tried again since the menu last asked, landed or not.
    again: Mutex<Vec<String>>,
}

/// More than this many at once are not kept: each can be megabytes.
const MOST: usize = 8;

impl Recordings {
    pub(super) fn forget(&self, gone: impl Fn(&str) -> bool) {
        lock(&self.bytes).retain(|name, _| !gone(name));
    }
}

impl Replays {
    /// Keeps `bytes` for another try, unless a newer best or a clear came.
    /// Those change `latest` before they drop what is kept here, so one of
    /// the two always sees the other.
    pub(super) fn owe(&self, name: &str, version: &Arc<OnceLock<bool>>, bytes: Vec<u8>) {
        let mut owed = lock(&self.owed.bytes);
        if self.current(name, version) && (owed.len() < MOST || owed.contains_key(name)) {
            owed.insert(name.to_string(), bytes);
            self.owed.any.store(true, Ordering::Release);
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
        if !self.owes() {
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

    /// The same at once: the app may be about to lose its process.
    pub fn retry_now(&self) {
        if self.owes() {
            self.retry_all();
        }
    }

    fn owes(&self) -> bool {
        self.debts.failed.load(Ordering::Relaxed) != 0 || self.replays.owed.any.load(Ordering::Acquire)
    }

    /// Best runs whose recording landed at a later try can be watched again.
    pub fn take_landed_replays(&self, mut offer: impl FnMut(&str)) {
        let mut again = lock(&self.replays.owed.again);
        if again.is_empty() {
            return;
        }
        let latest = lock(&self.replays.latest);
        again.retain(|name| match latest.get(name).map(|v| v.ready.get()) {
            Some(Some(true)) => {
                offer(name);
                false
            }
            // Still being written.
            Some(None) => true,
            _ => false,
        });
    }

    fn retry_replays(&self) {
        if !self.replays.owed.any.swap(false, Ordering::AcqRel) {
            return;
        }
        let owed = std::mem::take(&mut *lock(&self.replays.owed.bytes));
        for (name, bytes) in owed {
            self.keep(self.save_replay(&name, Box::new(move || bytes)));
            let mut again = lock(&self.replays.owed.again);
            if !again.contains(&name) {
                again.push(name);
            }
        }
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
        // Progress first: a recording could take the last free blocks.
        if self.debts.failed.load(Ordering::Relaxed) == 0 {
            self.retry_replays();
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
        self.retry_replays();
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
    fn going_to_the_background_does_not_wait_for_the_next_try() {
        let dir = folder("background");
        let (slots, _) = Slots::open(dir.clone());
        let tmp = block(&dir);
        slots.save(0, &played(30)).unwrap().join().unwrap();
        let t = Instant::now();
        slots.retry(t);
        slots.join_workers();
        std::fs::remove_dir(tmp).unwrap();
        slots.retry(t);
        slots.join_workers();
        assert!(!slots.saving()[0], "a frame waits its ten seconds");
        slots.retry_now();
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

    const BEST: &str = "replays/glasswork-easy.pfr";

    /// The menu's view: which recordings it was told to drop and to offer.
    fn told(slots: &Slots) -> (Vec<String>, Vec<String>) {
        let (mut gone, mut back) = (Vec::new(), Vec::new());
        slots.take_failed_replays(|n| gone.push(n.into()));
        slots.take_landed_replays(|n| back.push(n.into()));
        (gone, back)
    }

    /// A folder in the way of the recording's temporary file.
    fn block_best(dir: &std::path::Path) -> PathBuf {
        let tmp = dir.join(BEST).with_extension("tmp");
        std::fs::create_dir_all(&tmp).unwrap();
        tmp
    }

    #[test]
    fn a_best_recording_lands_later_and_can_be_watched_again() {
        let dir = folder("best");
        let (slots, _) = Slots::open(dir.clone());
        let tmp = block_best(&dir);
        slots.save_replay(BEST, Box::new(|| vec![1, 2])).unwrap().join().unwrap();
        assert_eq!(told(&slots), (vec![BEST.into()], vec![]));
        assert!(slots.saving()[0], "the progress itself is safe");
        let t = Instant::now();
        slots.retry(t);
        slots.join_workers();
        assert!(told(&slots).1.is_empty(), "still no room");
        std::fs::remove_dir(tmp).unwrap();
        slots.retry(t + RETRY);
        slots.join_workers();
        assert_eq!(told(&slots), (vec![], vec![BEST.into()]));
        assert_eq!(slots.replay_reader(BEST)().unwrap(), [1, 2]);
        assert_eq!(told(&slots), (vec![], vec![]), "told once");
        assert!(!slots.owes());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_owed_recording_gives_way_to_a_newer_best_and_to_a_clear() {
        for clear in [false, true] {
            let dir = folder(if clear { "best-clear" } else { "best-newer" });
            let (slots, _) = Slots::open(dir.clone());
            let tmp = block_best(&dir);
            slots.save_replay(BEST, Box::new(|| vec![1])).unwrap().join().unwrap();
            std::fs::remove_dir(tmp).unwrap();
            if clear {
                slots.clear(0).unwrap().join().unwrap();
            } else {
                slots.save_replay(BEST, Box::new(|| vec![2])).unwrap().join().unwrap();
            }
            slots.retry_now();
            slots.join_workers();
            assert!(told(&slots).1.is_empty());
            let kept = std::fs::read(dir.join(BEST)).ok();
            assert_eq!(kept, (!clear).then(|| vec![2]));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn leaving_writes_the_owed_recording_too() {
        let dir = folder("best-leave");
        let (slots, _) = Slots::open(dir.clone());
        let (best, tmp) = (block_best(&dir), block(&dir));
        slots.save(0, &played(30)).unwrap().join().unwrap();
        slots.save_replay(BEST, Box::new(|| vec![3])).unwrap().join().unwrap();
        std::fs::remove_dir(best).unwrap();
        std::fs::remove_dir(tmp).unwrap();
        drop(slots);
        assert_eq!(std::fs::read(dir.join(BEST)).unwrap(), [3]);
        assert_eq!(profile::load(&dir.join("profile.txt")).0, played(30));
        std::fs::remove_dir_all(dir).unwrap();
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
