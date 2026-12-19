//! Player slots on disk (`pulsefire_game::menu::players`): read once at
//! start-up, then written on workers, never on the XR thread.
mod clear;
use crate::save_order::SaveOrder;
use pulsefire_core::replay::MAX_REPLAY_BYTES;
use pulsefire_game::menu::players::{player_file, PLAYERS};
use pulsefire_game::{profile, Profile};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;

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
    /// One identity per version. Absent after clear, pending while encoding,
    /// then true only if this version reached disk.
    latest: Mutex<HashMap<String, Version>>,
    /// Spans each write, so a stale worker cannot land after a newer one.
    writing: Mutex<()>,
    failed: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Version {
    ready: Arc<OnceLock<bool>>,
}

// A replaced or cleared best can never satisfy its readers. Release
// them immediately, even if its encoder is still running.
impl Drop for Version {
    fn drop(&mut self) {
        let _ = self.ready.set(false);
    }
}

/// Wake readers even if the worker exits early or unwinds.
struct Pending(Arc<OnceLock<bool>>, Arc<Replays>);

impl Drop for Pending {
    fn drop(&mut self) {
        if self.0.set(false).is_ok() {
            self.1.failed.store(true, Ordering::Release);
        }
    }
}

impl Replays {
    fn current(&self, name: &str, version: &Arc<OnceLock<bool>>) -> bool {
        lock(&self.latest).get(name).is_some_and(|v| Arc::ptr_eq(&v.ready, version))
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
fn archive(order: &SaveOrder, ticket: u64, path: &Path, files: &Replays) -> std::io::Result<bool> {
    order.clear(ticket, || {
        // Wait out a pre-clear writer already past its identity check.
        let _w = lock(&files.writing);
        clear::finish(path)
    })
}

// Android may kill the process without running Drop. Only reclaim our
// own staging names, before any save worker can be using them. Even a
// complete temp file may belong to a best superseded by a slot clear.
fn staged_replay(name: &str) -> bool {
    use pulsefire_core::chart::Difficulty;
    let Some(stem) = name.strip_suffix(".tmp") else { return false };
    pulsefire_audio::song::CATALOGUE.iter().any(|song| {
        Difficulty::ALL.into_iter().any(|d| Path::new(&profile::replay_file(song.id, d)).file_stem() == Some(stem.as_ref()))
    })
}

impl Slots {
    pub fn open(dir: PathBuf) -> (Slots, Loaded) {
        let mut writable = [true; PLAYERS];
        let mut hidden = [false; PLAYERS];
        let profiles = std::array::from_fn(|n| {
            let path = dir.join(player_file(n, "profile.txt"));
            match clear::resume(&path) {
                Ok(false) => {
                    let (p, note) = profile::load(&path);
                    log::info!("profile {}: {note:?}", path.display());
                    writable[n] = note.saves_allowed();
                    if !writable[n] {
                        log::warn!("profile kept as is; progress this session will not be saved");
                    }
                    p
                }
                Ok(true) => Profile::default(),
                Err(e) => {
                    log::error!("player {} clear pending: {e}", n + 1);
                    hidden[n] = true;
                    writable[n] = false;
                    Profile::default()
                }
            }
        });
        let last = std::fs::read_to_string(dir.join(PLAYER_FILE)).ok().and_then(|s| s.trim().parse::<usize>().ok());
        let player = last.filter(|n| (1..=PLAYERS).contains(n)).map_or(0, |n| n - 1);
        let mut replays = Vec::new();
        for (n, &allowed) in writable.iter().enumerate() {
            if hidden[n] { continue; }
            let sub = player_file(n, "replays");
            for e in std::fs::read_dir(dir.join(&sub)).into_iter().flatten().flatten() {
                let file = e.file_name();
                let Some(f) = file.to_str() else { continue };
                if f.ends_with(".pfr") && e.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_REPLAY_BYTES as u64) {
                    replays.push(format!("{sub}/{f}"));
                } else if allowed && staged_replay(f) && e.file_type().is_ok_and(|t| t.is_file()) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let files = Replays::default();
        for name in &replays {
            lock(&files.latest).insert(name.clone(), Version {
                ready: Arc::new(OnceLock::from(true)),
            });
        }
        let slots = Slots { dir, writable, clears: [const { AtomicU64::new(0) }; PLAYERS], profiles: Arc::new([const { SaveOrder::new() }; PLAYERS]), last: Arc::new(SaveOrder::new()), replays: Arc::new(files), workers: Mutex::default() };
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
        let files = self.replays.clone();
        worker(move || match archive(&order[player], clear, &path, &files).and_then(|_| order[player].write(ticket, || profile::save(&path, &p))) {
            Ok(true) => log::info!("profile saved"),
            Ok(false) => log::debug!("skipped stale profile save"),
            Err(e) => log::error!("profile save failed: {e}"),
        })
    }

    /// WATCH and crown pace can request a best before its save worker
    /// even starts. Capture its identity now, wait only on the load worker,
    /// and discard bytes if a clear or another best overtook the read.
    pub fn replay_reader(&self, name: &str) -> crate::app::ReplayReader {
        let version = lock(&self.replays.latest).get(name).map(|v| v.ready.clone());
        let (order, name, path) = (self.replays.clone(), name.to_string(), self.path(name));
        Box::new(move || {
            let version = version?;
            if !*version.wait() || !order.current(&name, &version) {
                return None;
            }
            let bytes = read_replay(&path).map_err(|e| log::warn!("replay {name}: {e}")).ok()?;
            order.current(&name, &version).then_some(bytes)
        })
    }

    /// Song select advertises a pending save so WATCH can wait for it.
    /// Withdraw only failed versions still current when the menu returns.
    pub fn take_failed_replays(&self, mut withdraw: impl FnMut(&str)) {
        if self.replays.failed.swap(false, Ordering::Acquire) {
            lock(&self.replays.latest).retain(|name, v| {
                if v.ready.get() == Some(&false) {
                    withdraw(name);
                    return false;
                }
                true
            });
        }
    }

    /// Write a best-run replay. It is encoded on the worker, not on the XR
    /// thread in the frame the song ended.
    pub fn save_replay(&self, name: &str, encode: crate::app::ReplayWriter) -> Option<JoinHandle<()>> {
        let pending = Pending(Arc::default(), self.replays.clone());
        lock(&self.replays.latest).insert(name.to_string(), Version { ready: pending.0.clone() });
        let player = (1..PLAYERS).find(|&n| name.starts_with(&player_file(n, "replays/"))).unwrap_or(0);
        let clear = self.clears[player].load(Ordering::Relaxed);
        let profiles = self.profiles.clone();
        let profile_path = self.path(&player_file(player, "profile.txt"));
        let (order, name, path) = (self.replays.clone(), name.to_string(), self.path(name));
        worker(move || {
            if !order.current(&name, &pending.0) {
                return;
            }
            let t0 = std::time::Instant::now();
            let bytes = encode();
            // Never replace a usable recording with one WATCH cannot read.
            if bytes.len() > MAX_REPLAY_BYTES {
                log::error!("replay too large: {name}");
                return;
            }
            log::debug!("replay encoded: {name} in {:.2} ms", t0.elapsed().as_secs_f64() * 1e3);
            if let Err(e) = archive(&profiles[player], clear, &profile_path, &order) {
                log::error!("replay {name} waiting for clear: {e}");
                return;
            }
            let _w = lock(&order.writing);
            if !order.current(&name, &pending.0) {
                return;
            }
            match profile::write_atomic(&path, &bytes) {
                Ok(()) => {
                    let _ = pending.0.set(true);
                    log::info!("replay saved: {name} ({} bytes)", bytes.len());
                }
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
        lock(&self.replays.latest).retain(|name, _| !name.starts_with(&replays));
        let (order, files) = (self.profiles.clone(), self.replays.clone());
        let path = self.path(&player_file(player, "profile.txt"));
        worker(move || {
            if let Err(e) = archive(&order[player], ticket, &path, &files) {
                log::error!("player {} not cleared: {e}", player + 1);
                return;
            }
            log::info!("player {} cleared", player + 1);
        })
    }

    /// Holds on to a worker from here until it is done: see `drop`.
    pub fn keep(&self, worker: Option<JoinHandle<()>>) {
        let mut w = lock(&self.workers);
        w.retain(|h| !h.is_finished());
        w.extend(worker);
    }

    /// Start with `player` next time.
    pub fn save_player(&self, player: usize) -> Option<JoinHandle<()>> {
        let ticket = self.last.ticket();
        let (order, path) = (self.last.clone(), self.path(PLAYER_FILE));
        worker(move || {
            let text = format!("{}\n", player + 1);
            if let Err(e) = order.write(ticket, || profile::write_atomic(&path, text.as_bytes())) {
                log::error!("player save failed: {e}");
            }
        })
    }
}

/// Start a save worker. A full system refuses new threads; losing one save
/// then beats ending the song.
fn worker(work: impl FnOnce() + Send + 'static) -> Option<JoinHandle<()>> {
    std::thread::Builder::new().name("save".into()).spawn(work).map_err(|e| log::error!("save worker: {e}")).ok()
}

/// Read one bounded snapshot. A concurrent atomic replacement leaves
/// this handle intact. Reject in-place growth instead of reading a prefix.
fn read_replay(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind, Read};

    // The entry can change after startup. A FIFO blocks in open itself,
    // before we can inspect its type, and a link can alias another slot.
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let mut file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(Error::new(ErrorKind::InvalidData, "not a replay file"));
    }
    let len = meta.len();
    if len > MAX_REPLAY_BYTES as u64 {
        return Err(Error::new(ErrorKind::InvalidData, "oversized replay"));
    }
    let mut bytes = vec![0; len as usize];
    file.read_exact(&mut bytes)?;
    if file.read(&mut [0])? != 0 {
        return Err(Error::new(ErrorKind::InvalidData, "replay grew during read"));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::spawn;
    use pulsefire_game::Key;

    #[test]
    fn restart_reclaims_interrupted_bests_only_in_writable_slots() {
        let dir = std::env::temp_dir().join(format!("pulsefire-interrupted-{}", std::process::id()));
        let name = "p2/replays/glasswork-easy.pfr";
        profile::write_atomic(&dir.join(name), b"best").unwrap();
        profile::write_atomic(&dir.join("p4/profile.txt"), b"pulsefire-profile 99\n").unwrap();
        let keep = ["p2/replays/other-easy.tmp", "p4/replays/glasswork-easy.tmp"];
        let discard = ["p2/replays/glasswork-easy.tmp", "replays/first-light-hard.tmp"];
        for file in keep.into_iter().chain(discard) {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"partial").unwrap();
        }
        let (slots, loaded) = Slots::open(dir.clone());
        assert_eq!(loaded.replays, [name]);
        assert_eq!(slots.replay_reader(name)().unwrap(), b"best");
        assert!(keep.iter().all(|f| dir.join(f).exists()));
        assert!(discard.iter().all(|f| !dir.join(f).exists()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn only_regular_replays_survive_discovery_and_late_replacement() {
        let dir = std::env::temp_dir().join(format!("pulsefire-types-{}", std::process::id()));
        let name = "p2/replays/a-easy.pfr";
        let path = dir.join(name);
        let other = dir.join("replays/a-easy.pfr");
        profile::write_atomic(&other, b"first").unwrap();
        profile::write_atomic(&path, b"second").unwrap();
        let (slots, _) = Slots::open(dir.clone());
        let watch = slots.replay_reader(name);
        let pace = slots.replay_reader(name);
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(watch().is_none());

        let fifo = path.with_extension("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        std::fs::rename(&fifo, &path).unwrap();
        let (send, recv) = std::sync::mpsc::channel();
        let reader = spawn(move || send.send(pace()).unwrap());
        assert_eq!(recv.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), None);
        reader.join().unwrap();

        std::fs::create_dir(path.with_file_name("folder.pfr")).unwrap();
        std::os::unix::fs::symlink(&other, path.with_file_name("link.pfr")).unwrap();
        assert_eq!(Slots::open(dir.clone()).1.replays, ["replays/a-easy.pfr"]);
        slots.save_replay(name, Box::new(|| vec![3])).unwrap().join().unwrap();
        assert_eq!(slots.replay_reader(name)().unwrap(), [3]);
        assert_eq!(std::fs::read(other).unwrap(), b"first");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn oversized_rival_file_is_unavailable_until_replaced() {
        let dir = std::env::temp_dir().join(format!("pulsefire-large-{}", std::process::id()));
        let name = "p4/replays/a-easy.pfr";
        let path = dir.join(name);
        profile::write_atomic(&path, b"").unwrap();
        let limit = MAX_REPLAY_BYTES as u64;
        std::fs::File::create(&path).unwrap().set_len(limit + 1).unwrap();
        let (slots, loaded) = Slots::open(dir.clone());
        assert!(loaded.replays.is_empty());
        assert_eq!(read_replay(&path).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        assert!(slots.replay_reader(name)().is_none());
        assert_eq!(path.metadata().unwrap().len(), limit + 1);
        slots.save_replay(name, Box::new(|| vec![42])).unwrap().join().unwrap();
        assert_eq!(slots.replay_reader(name)().unwrap(), [42]);
        slots.save_replay(name, Box::new(|| vec![0; MAX_REPLAY_BYTES + 1])).unwrap().join().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [42]);
        assert!(slots.replay_reader(name)().is_none());
        slots.save_replay(name, Box::new(|| vec![43])).unwrap().join().unwrap();
        slots.take_failed_replays(|_| panic!("late failure hid the replacement"));
        assert_eq!(slots.replay_reader(name)().unwrap(), [43]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn leaving_waits_for_the_last_write() {
        let dir = std::env::temp_dir().join(format!("pulsefire-slots-leave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("replays")).unwrap();
        let (slots, _) = Slots::open(dir.clone());
        slots.keep(slots.save_replay("replays/a-easy.pfr", Box::new(|| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            b"late".to_vec()
        })));
        slots.keep(None);
        drop(slots);
        assert_eq!(std::fs::read(dir.join("replays/a-easy.pfr")).unwrap(), b"late");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn watch_and_pace_follow_the_requested_best_across_worker_reordering() {
        let dir = std::env::temp_dir().join(format!("pulsefire-watch-{}", std::process::id()));
        let name = "p2/replays/a-easy.pfr";
        profile::write_atomic(&dir.join(name), b"old").unwrap();
        let (slots, _) = Slots::open(dir.clone());
        let stale = slots.replay_reader(name);
        assert_eq!(slots.replay_reader(name)().unwrap(), b"old");

        // Defer the clear worker until both replacement attempts finish.
        let ticket = slots.profiles[1].ticket();
        slots.clears[1].store(ticket, Ordering::Relaxed);
        let (go, wait) = std::sync::mpsc::channel();
        let save = slots.save_replay(name, Box::new(move || wait.recv().unwrap()));
        let watch = spawn(slots.replay_reader(name));
        let pace = spawn(slots.replay_reader(name));
        go.send(b"new".to_vec()).unwrap();
        save.unwrap().join().unwrap();
        assert_eq!(watch.join().unwrap().unwrap(), b"new");
        assert_eq!(pace.join().unwrap().unwrap(), b"new");
        assert!(stale().is_none());

        let replaced = slots.replay_reader(name);
        // Fail before rename, leaving the previous replay on disk.
        let tmp = dir.join(name).with_extension("tmp");
        std::fs::create_dir(&tmp).unwrap();
        slots.save_replay(name, Box::new(|| vec![1])).unwrap().join().unwrap();
        assert_eq!(std::fs::read(dir.join(name)).unwrap(), b"new");
        assert!(slots.replay_reader(name)().is_none());
        assert!(replaced().is_none());
        let mut withdrawn = Vec::new();
        slots.take_failed_replays(|n| withdrawn.push(n.to_owned()));
        assert_eq!(withdrawn, [name]);
        slots.take_failed_replays(|_| panic!("failure delivered twice"));
        assert!(!archive(&slots.profiles[1], ticket, &dir.join("p2/profile.txt"), &slots.replays).unwrap());
        assert_eq!(std::fs::read(dir.join(name)).unwrap(), b"new", "a delayed clear must keep the successful save");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clear_can_finish_during_encoding_without_reviving_the_old_run() {
        let dir = std::env::temp_dir().join(format!("pulsefire-encode-{}", std::process::id()));
        let name = "replays/a-easy.pfr";
        let (slots, _) = Slots::open(dir.clone());
        let (go, wait) = std::sync::mpsc::channel();
        let (began, encoding) = std::sync::mpsc::channel();
        let old = slots.save_replay(name, Box::new(move || {
            began.send(()).unwrap();
            wait.recv_timeout(std::time::Duration::from_secs(60)).unwrap() // a busy disk is slow
        }));
        encoding.recv().unwrap();
        let stale = slots.replay_reader(name);
        let waiting = spawn(slots.replay_reader(name));
        slots.clear(0).unwrap().join().unwrap();
        assert!(!dir.join(name).exists() && slots.replay_reader(name)().is_none());
        assert!(waiting.join().unwrap().is_none());
        slots.save_replay(name, Box::new(|| vec![2])).unwrap().join().unwrap();
        go.send(vec![1]).unwrap();
        old.unwrap().join().unwrap();
        assert!(stale().is_none());
        assert_eq!(slots.replay_reader(name)().unwrap(), [2]);
        std::fs::remove_dir_all(dir).unwrap();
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
        assert!(!archive(&slots.profiles[0], ticket, &path, &slots.replays).unwrap());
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
        [slow, queued, Some(saving), Some(clear), fresh].into_iter().for_each(|w| w.unwrap().join().unwrap());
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
        let saves = [slots.save(1, &second), slots.save(0, &old), slots.save_player(1)];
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
