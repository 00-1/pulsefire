//! Player slots on disk (`pulsefire_game::menu::players`): read once at
//! start-up, then written on workers, never on the XR thread.
use crate::save_order::SaveOrder;
use pulsefire_game::menu::players::{player_file, PLAYERS};
use pulsefire_game::{profile, Profile};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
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
    // Captured on the XR thread when issuing each save. A later worker
    // may reach disk before the clear worker, but must keep its backup.
    clears: [AtomicU64; PLAYERS],
    last: Arc<SaveOrder>,
    replays: Arc<Replays>,
    /// Writes that may still be running.
    workers: Mutex<Vec<JoinHandle<()>>>,
}

/// Leaving the game ends the process soon after: the last writes must land
/// first.
impl Drop for Slots {
    fn drop(&mut self) {
        for w in std::mem::take(&mut *lock(&self.workers)) {
            let _ = w.join();
        }
    }
}

/// Newest write (or removal) per replay file wins, whatever order the workers
/// run in.
#[derive(Default)]
struct Replays {
    /// Tickets handed out, and the newest per file. Only held briefly: the XR
    /// thread takes it.
    latest: Mutex<(u64, Vec<(String, u64)>)>,
    /// Spans each write, so a stale worker cannot land after a newer one.
    writing: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Replays {
    fn ticket(&self, name: &str) -> u64 {
        let (issued, files) = &mut *lock(&self.latest);
        *issued += 1;
        match files.iter_mut().find(|(n, _)| n == name) {
            Some(e) => e.1 = *issued,
            None => files.push((name.to_string(), *issued)),
        }
        *issued
    }

    /// Supersedes every write asked for so far below `dir`; returns its ticket.
    fn drop_pending(&self, dir: &str) -> u64 {
        let (issued, files) = &mut *lock(&self.latest);
        *issued += 1;
        files.iter_mut().filter(|(n, _)| n.starts_with(dir)).for_each(|e| e.1 = *issued);
        *issued
    }

    fn newer(&self, name: &str, ticket: u64) -> bool {
        lock(&self.latest).1.iter().any(|(n, t)| n == name && *t > ticket)
    }

    fn current(&self, name: &str, ticket: u64) -> bool {
        lock(&self.latest).1.iter().any(|(n, t)| n == name && *t == ticket)
    }
}

/// What was on disk.
pub struct Loaded {
    pub player: usize,
    pub profiles: [Profile; PLAYERS],
    /// Best-run replays, relative to the directory.
    pub replays: Vec<String>,
}

// Ticket zero and already completed clears are skipped by SaveOrder.
// Completing the clear separately also blocks stale saves if the new
// profile write fails after the rename.
fn archive(order: &SaveOrder, ticket: u64, path: &Path) -> std::io::Result<bool> {
    order.write(ticket, || match std::fs::rename(path, path.with_extension("cleared")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    })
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
        let slots = Slots { dir, writable, clears: [const { AtomicU64::new(0) }; PLAYERS], profiles: Arc::new([const { SaveOrder::new() }; PLAYERS]), last: Arc::new(SaveOrder::new()), replays: Arc::default(), workers: Mutex::default() };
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
        let clear = self.clears[player].load(Ordering::Relaxed);
        Some(spawn(move || match archive(&order[player], clear, &path).and_then(|_| order[player].write(ticket, || profile::save(&path, &p))) {
            Ok(true) => log::info!("profile saved"),
            Ok(false) => log::debug!("skipped stale profile save"),
            Err(e) => log::error!("profile save failed: {e}"),
        }))
    }

    /// Write a best-run replay. It is encoded on the worker, not on the XR
    /// thread in the frame the song ended.
    pub fn save_replay(&self, name: &str, encode: crate::app::ReplayWriter) -> JoinHandle<()> {
        let ticket = self.replays.ticket(name);
        let (order, name, path) = (self.replays.clone(), name.to_string(), self.path(name));
        spawn(move || {
            let _w = lock(&order.writing);
            if !order.current(&name, ticket) {
                return;
            }
            let t0 = std::time::Instant::now();
            let bytes = encode();
            log::debug!("replay encoded: {name} in {:.2} ms", t0.elapsed().as_secs_f64() * 1e3);
            match profile::write_atomic(&path, &bytes) {
                Ok(()) => log::info!("replay saved: {name} ({} bytes)", bytes.len()),
                Err(e) => log::error!("replay save failed: {name}: {e}"),
            }
        })
    }

    /// Empties a slot. The last profile cleared stays beside the new one as
    /// `profile.cleared` (nothing in the game reads it); its replays go.
    /// Saves asked for before this cannot bring anything back.
    pub fn clear(&self, player: usize) -> Option<JoinHandle<()>> {
        if !self.writable[player] {
            return None;
        }
        let ticket = self.profiles[player].ticket();
        self.clears[player].store(ticket, Ordering::Relaxed);
        let replays = player_file(player, "replays/");
        let dropped = self.replays.drop_pending(&replays);
        let (order, files) = (self.profiles.clone(), self.replays.clone());
        let (path, dir) = (self.path(&player_file(player, "profile.txt")), self.path(&replays));
        Some(spawn(move || {
            if let Err(e) = archive(&order[player], ticket, &path) {
                log::error!("player {} not cleared: {e}", player + 1);
                return;
            }
            let _w = lock(&files.writing);
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                // A new best played since the clear is kept.
                let name = format!("{replays}{}", e.file_name().to_string_lossy());
                if name.ends_with(".pfr") && !files.newer(&name, dropped) {
                    if let Err(e) = std::fs::remove_file(e.path()) {
                        log::error!("replay {name} not removed: {e}");
                    }
                }
            }
            log::info!("player {} cleared", player + 1);
        }))
    }

    /// Holds on to a worker from here until it is done: see `drop`.
    pub fn keep(&self, worker: Option<JoinHandle<()>>) {
        let mut w = lock(&self.workers);
        w.retain(|h| !h.is_finished());
        w.extend(worker);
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
    fn leaving_waits_for_the_last_write() {
        let dir = std::env::temp_dir().join(format!("pulsefire-slots-leave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("replays")).unwrap();
        let (slots, _) = Slots::open(dir.clone());
        slots.keep(Some(slots.save_replay("replays/a-easy.pfr", Box::new(|| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            b"late".to_vec()
        }))));
        slots.keep(None);
        drop(slots);
        assert_eq!(std::fs::read(dir.join("replays/a-easy.pfr")).unwrap(), b"late");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn route_save_before_clear_worker_preserves_the_backup() {
        let dir = std::env::temp_dir().join(format!("pulsefire-route-clear-{}", std::process::id()));
        let path = dir.join("profile.txt");
        let old = Profile { tutorial_done: true, ..Default::default() };
        profile::save(&path, &old).unwrap();
        let (slots, _) = Slots::open(dir.clone());
        // Issue the clear but defer its worker until the replacement lands.
        let ticket = slots.profiles[0].ticket();
        slots.clears[0].store(ticket, Ordering::Relaxed);
        slots.save(0, &Profile::default()).unwrap().join().unwrap();
        assert!(!archive(&slots.profiles[0], ticket, &path).unwrap());
        assert!(path.exists());
        assert_eq!(profile::load(&path).0, Profile::default());
        assert_eq!(profile::load(&path.with_extension("cleared")).0, old);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_cleared_slot_stays_empty_whatever_was_still_being_saved() {
        let dir = std::env::temp_dir().join(format!("pulsefire-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let played = Profile { tutorial_done: true, ..Default::default() };
        for n in 0..2 {
            profile::save(&dir.join(player_file(n, "profile.txt")), &played).unwrap();
            profile::write_atomic(&dir.join(player_file(n, "replays/a-easy.pfr")), b"old").unwrap();
        }
        profile::write_atomic(&dir.join("p4/profile.txt"), b"pulsefire-profile 99\n").unwrap();
        let (slots, _) = Slots::open(dir.clone());
        // A replay still being encoded when its slot is cleared.
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let (began, encoding) = std::sync::mpsc::channel::<()>();
        let slow = slots.save_replay("replays/b-easy.pfr", Box::new(move || {
            began.send(()).unwrap();
            wait.recv().unwrap();
            b"late".to_vec()
        }));
        encoding.recv().unwrap();
        let queued = slots.save_replay("replays/c-easy.pfr", Box::new(|| b"queued".to_vec()));
        let saving = slots.save(0, &played).unwrap();
        let clear = slots.clear(0).unwrap();
        // A best on the emptied slot, before the clear has run.
        let fresh = slots.save_replay("replays/a-easy.pfr", Box::new(|| b"new".to_vec()));
        go.send(()).unwrap();
        [slow, queued, saving, clear, fresh].into_iter().for_each(|w| w.join().unwrap());
        assert!(slots.clear(3).is_none(), "a newer build's profile is kept");

        let (_, on_disk) = Slots::open(dir.clone());
        assert_eq!((&on_disk.profiles[0], &on_disk.profiles[1]), (&Profile::default(), &played));
        assert_eq!(on_disk.replays, ["replays/a-easy.pfr", "p2/replays/a-easy.pfr"]);
        assert_eq!(std::fs::read(dir.join("replays/a-easy.pfr")).unwrap(), b"new");
        assert_eq!(profile::load(&dir.join("profile.cleared")).0, played, "the last one cleared can be put back by hand");
        std::fs::remove_dir_all(&dir).unwrap();
    }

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
