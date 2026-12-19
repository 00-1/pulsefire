//! Background song preparation: every catalogue song's schedule, tempo map,
//! charts and preview point are generated on a worker thread at start-up so
//! menus and song starts never hitch the XR frame loop. Prepared songs are
//! kept for the whole session; practice-tempo builds (on demand, at most
//! two) may be dropped, which is safe because `transport` keeps every
//! schedule the mixer holds and frees it on the game thread.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::song::{HitNotes, Section, Song, SongSpec, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, Hand};
use pulsefire_core::modifier::Modifier;
use pulsefire_core::replay::ReplayHeader;
use pulsefire_core::tempo::{TempoChange, TempoMap, PPQ};
use pulsefire_game::progress::ChartStats;

pub struct Prepared {
    /// Song card numbers per difficulty, worked out here on the worker:
    /// the charts as written, then their 1 HAND versions (both hands' are
    /// within a few notes of each other).
    pub stats: [[ChartStats; 4]; 2],
    pub spec: SongSpec,
    pub tempo: TempoMap,
    pub bpm: f64,
    pub events: Arc<[FrameEvent]>,
    /// Indexed by `Difficulty as usize` (Easy..Expert).
    charts: Vec<Chart>,
    // Plain chart identities for records, computed after practice scaling.
    hashes: [[u8; 32]; 4],
    /// Song frame where the music ends.
    pub end_frame: i64,
    /// Song frame of the first drop (menu preview loop point).
    pub preview_frame: i64,
    pub preview_end: i64,
    /// The break, the song at its calmest: what the title plays.
    pub calm: (i64, i64),
    /// Mixer echo delay time (a dotted eighth at the song's tempo).
    pub delay_secs: f32,
    /// Music level trim (`SongSpec::music_trim`).
    pub music_trim: f32,
    /// Tempo in percent of the catalogue tempo (below 100 = practice).
    pub speed_pct: u32,
    /// Arena flashes: accents and kicks in beats (ticks, so practice tempo
    /// keeps them on the music).
    pub pulses: crate::game::PulseTrack,
    /// Pitch of the hit sounds through the song.
    pub hit_notes: Arc<HitNotes>,
}

/// `tempo` with every segment at `pct` percent of its bpm (ticks unchanged).
pub fn scaled_tempo(tempo: &TempoMap, pct: u32) -> TempoMap {
    let changes: Vec<TempoChange> = tempo
        .changes()
        .map(|c| TempoChange { tick: c.tick, bpm_milli: (u64::from(c.bpm_milli) * u64::from(pct) / 100) as u32 })
        .collect();
    TempoMap::new(&changes).expect("a scaled valid tempo map is valid")
}

impl Prepared {
    pub fn build(spec: SongSpec, rate: u32) -> Prepared {
        Self::build_at(spec, rate, 100)
    }

    /// Practice tempo: the same song and charts with every tempo segment at
    /// `speed_pct` percent. The synth re-renders the schedule from the
    /// scaled tempo map, so pitch and timbre are unchanged and notes keep
    /// their ticks (the charter runs at full tempo first, so its spacing
    /// rules pick the very same notes).
    pub fn build_at(spec: SongSpec, rate: u32, speed_pct: u32) -> Prepared {
        let mut song = Song::generate(spec);
        // Authored overrides (assets/charts, GAME_DESIGN §5) before any
        // practice scaling, so a slowed song slows its authored chart too.
        let mut charts: Vec<Chart> = Difficulty::ALL
            .iter()
            .map(|&d| {
                let p = pulsefire_game::authored::chart(&song, d);
                if let Some(r) = &p.rejected {
                    log::warn!("authored chart {}/{} refused, auto chart plays: {r:?}", spec.id, d.name());
                } else if p.authored && speed_pct == 100 {
                    log::info!("authored chart {}/{}: {} notes", spec.id, d.name(), p.chart.notes.len());
                }
                p.chart
            })
            .collect();
        let full_delay = song.delay_secs();
        if speed_pct != 100 {
            song.tempo = scaled_tempo(&song.tempo, speed_pct);
            for c in &mut charts {
                c.tempo = song.tempo.clone();
            }
        }
        let events: Arc<[FrameEvent]> = Arc::from(pulsefire_audio::heat::schedule(&song, rate));
        let breaks = song.bar_sections.iter().position(|s| *s == Section::Break).unwrap_or(0);
        let calm_bars = song.bar_sections[breaks..].iter().take_while(|s| **s == Section::Break).count().max(1);
        let calm = [breaks, breaks + calm_bars].map(|b| song.tempo.tick_to_frame(b as u64 * 4 * u64::from(PPQ), rate));
        let stats = [
            Difficulty::ALL.map(|d| ChartStats::of(&charts[d as usize])),
            Difficulty::ALL.map(|d| ChartStats::of(&charts[d as usize].one_handed(Hand::Right))),
        ];
        let bar = song.bar_sections.iter().position(|s| *s == Section::Drop).unwrap_or(0) as u64;
        Prepared {
            stats,
            spec,
            bpm: f64::from(spec.bpm_milli) / 1000.0 * f64::from(speed_pct) / 100.0,
            preview_frame: song.tempo.tick_to_frame(bar * 4 * u64::from(PPQ), rate),
            preview_end: song.tempo.tick_to_frame((bar + 8) * 4 * u64::from(PPQ), rate),
            calm: calm.into(),
            end_frame: song.tempo.tick_to_frame(song.end_tick(), rate),
            delay_secs: full_delay * 100.0 / speed_pct as f32,
            music_trim: spec.music_trim(),
            speed_pct,
            pulses: crate::game::PulseTrack::from_song(&song),
            hit_notes: Arc::new(song.hit_notes(rate)),
            tempo: song.tempo.clone(),
            events,
            hashes: Difficulty::ALL.map(|d| charts[d as usize].hash()),
            charts,
        }
    }

    pub fn chart(&self, d: Difficulty) -> &Chart {
        &self.charts[d as usize]
    }

    pub fn chart_hash(&self, d: Difficulty) -> [u8; 32] {
        self.hashes[d as usize]
    }

    /// The chart a run with modifier `m` plays: mirrored for MIRROR, for
    /// `hand` (the dominant one) alone for 1 HAND.
    pub fn run_chart(&self, d: Difficulty, m: Modifier, hand: Hand) -> Cow<'_, Chart> {
        match m {
            Modifier::Mirror => Cow::Owned(self.chart(d).mirrored()),
            Modifier::OneHand => Cow::Owned(self.chart(d).one_handed(hand)),
            _ => Cow::Borrowed(self.chart(d)),
        }
    }

    /// The chart a replay was played on, whichever hand a 1 HAND run was
    /// for. The caller still checks the hash: the chart may have changed.
    pub fn replay_chart(&self, d: Difficulty, h: &ReplayHeader) -> Cow<'_, Chart> {
        let m = Modifier::from_flags(h.flags);
        let right = self.run_chart(d, m, Hand::Right);
        if m == Modifier::OneHand && right.hash() != h.chart_hash {
            return self.run_chart(d, m, Hand::Left);
        }
        right
    }

    pub fn matches_replay(&self, d: Difficulty, h: &ReplayHeader) -> bool {
        h.chart_hash == match self.replay_chart(d, h) {
            Cow::Borrowed(_) => self.chart_hash(d),
            Cow::Owned(chart) => chart.hash(),
        }
    }

    /// Song frame of beat `b`. Beats before the song keep its opening tempo.
    pub fn beat_frame(&self, b: i64, rate: u32) -> i64 {
        if b >= 0 {
            self.tempo.tick_to_frame(b as u64 * u64::from(PPQ), rate)
        } else {
            b * self.beat_frames(rate)
        }
    }

    /// The beat sounding at song frame `frame` (0 before the song).
    pub fn beat_index(&self, frame: i64, rate: u32) -> i64 {
        let mut b = self.tempo.beat_at_seconds(frame.max(0) as f64 / f64::from(rate)) as i64 + 1;
        // Beat frames are rounded: settle on the last one at or before.
        while b > 0 && self.beat_frame(b, rate) > frame {
            b -= 1;
        }
        b
    }

    /// Frames in one beat at the song's base tempo.
    pub fn beat_frames(&self, rate: u32) -> i64 {
        (60.0 / self.bpm * f64::from(rate)) as i64
    }
}

pub struct SongBank {
    rx: Receiver<(usize, Prepared)>,
    songs: Vec<Option<Arc<Prepared>>>,
    /// Practice-tempo builds, newest last (at most [`PRACTICE_KEEP`]).
    practice: Vec<Arc<Prepared>>,
    /// (song, tempo %) builds the worker has not started yet, next first.
    /// The XR thread reorders it ([`SongBank::prioritise`],
    /// [`SongBank::request`]); the worker only pops the front, so either
    /// side holds the lock for a few instructions.
    queue: Arc<Mutex<VecDeque<(usize, u32)>>>,
}

/// Practice-tempo builds kept at once (each is one song's schedule).
const PRACTICE_KEEP: usize = 2;

/// Bank index of the tutorial's practice track (after the catalogue).
pub const PRACTICE: usize = CATALOGUE.len();

fn spec_at(i: usize) -> SongSpec {
    if i == PRACTICE {
        pulsefire_game::tutorial::practice_spec()
    } else {
        CATALOGUE[i]
    }
}

/// Build order: `first`, then the practice track if the player has not done
/// the tutorial yet (the title's first button), then the rest.
fn build_order(first: usize, practice_early: bool) -> VecDeque<(usize, u32)> {
    let n = CATALOGUE.len();
    let first = first.min(n - 1);
    let mut q: VecDeque<(usize, u32)> = std::iter::once(first).chain((0..n).filter(|&i| i != first)).map(|i| (i, 100)).collect();
    if practice_early {
        q.insert(1, (PRACTICE, 100));
    } else {
        q.push_back((PRACTICE, 100));
    }
    q
}

impl SongBank {
    /// Start preparing every catalogue song and the tutorial practice track
    /// (index [`PRACTICE`]) on a worker, in [`build_order`].
    pub fn spawn(rate: u32, first: usize, practice_early: bool) -> SongBank {
        let (tx, rx) = channel();
        let queue = Arc::new(Mutex::new(build_order(first, practice_early)));
        let q = queue.clone();
        std::thread::Builder::new()
            .name("songbank".into())
            .spawn(move || loop {
                let next = q.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                let Some((i, pct)) = next else {
                    // Idle: practice builds may still be requested, until
                    // the bank (the queue's other owner) is gone.
                    if Arc::strong_count(&q) == 1 {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    continue;
                };
                if tx.send((i, Prepared::build_at(spec_at(i), rate, pct))).is_err() {
                    return;
                }
            })
            .expect("spawn songbank");
        SongBank { rx, songs: vec![None; CATALOGUE.len() + 1], practice: Vec::new(), queue }
    }

    /// A bank with no worker: the test feeds prepared songs through the
    /// returned sender (deterministic "not ready yet" states).
    #[cfg(test)]
    pub fn manual(first: usize, practice_early: bool) -> (SongBank, std::sync::mpsc::Sender<(usize, Prepared)>) {
        let (tx, rx) = channel();
        let queue = Arc::new(Mutex::new(build_order(first, practice_early)));
        (SongBank { rx, songs: vec![None; CATALOGUE.len() + 1], practice: Vec::new(), queue }, tx)
    }

    /// Collect finished songs (non-blocking).
    pub fn poll(&mut self) {
        while let Ok((i, p)) = self.rx.try_recv() {
            self.store(i, p);
        }
    }

    fn store(&mut self, i: usize, p: Prepared) {
        if p.speed_pct != 100 {
            if self.practice.len() >= PRACTICE_KEEP {
                // A running practice song keeps its own Arc.
                self.practice.remove(0);
            }
            self.practice.push(Arc::new(p));
        } else if let Some(s @ None) = self.songs.get_mut(i) {
            *s = Some(Arc::new(p));
        }
    }

    /// Every song at once, from one copy that all the apps of a test process
    /// share: preparing them takes seconds and always comes out the same.
    /// What the worker has in hand is dropped when it arrives.
    /// Requests at a practice tempo stay queued. The shared copies are never
    /// freed, so no test can watch a full-speed song being dropped.
    #[cfg(any(test, feature = "desktop"))]
    pub fn fill(&mut self, rate: u32) {
        use std::sync::OnceLock;
        static SHARED: Mutex<Vec<(u32, Arc<[OnceLock<Arc<Prepared>>]>)>> = Mutex::new(Vec::new());
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).retain(|&(_, pct)| pct != 100);
        let shared = {
            let mut all = SHARED.lock().unwrap_or_else(|e| e.into_inner());
            let at = all.iter().position(|s| s.0 == rate).unwrap_or_else(|| {
                all.push((rate, self.songs.iter().map(|_| OnceLock::new()).collect()));
                all.len() - 1
            });
            all[at].1.clone()
        };
        for (i, (own, shared)) in self.songs.iter_mut().zip(shared.iter()).enumerate() {
            own.get_or_insert_with(|| shared.get_or_init(|| Arc::new(Prepared::build(spec_at(i), rate))).clone());
        }
    }

    pub fn get(&self, i: usize) -> Option<Arc<Prepared>> {
        self.songs.get(i).cloned().flatten()
    }

    /// Song `i` at `speed_pct` (100 = [`SongBank::get`]).
    pub fn get_at(&self, i: usize, speed_pct: u32) -> Option<Arc<Prepared>> {
        if speed_pct == 100 {
            return self.get(i);
        }
        if i >= self.songs.len() {
            return None;
        }
        let id = spec_at(i).id;
        self.practice.iter().find(|p| p.speed_pct == speed_pct && p.spec.id == id).cloned()
    }

    /// Build song `i` at `speed_pct` next (practice tempos are built on
    /// demand; 100 = [`SongBank::prioritise`]). Never blocks on the build.
    pub fn request(&self, i: usize, speed_pct: u32) {
        if speed_pct == 100 {
            return self.prioritise(i);
        }
        if i >= self.songs.len() || self.get_at(i, speed_pct).is_some() {
            return;
        }
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = q.iter().position(|&j| j == (i, speed_pct)) {
            q.remove(pos);
        }
        q.push_front((i, speed_pct));
    }

    /// Build song `i` next if the worker has not started it (the player
    /// asked for it). Never blocks on the build itself.
    pub fn prioritise(&self, i: usize) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = q.iter().position(|&j| j == (i, 100)) {
            q.remove(pos);
            q.push_front((i, 100));
        }
    }

    /// Songs not started yet, next first.
    #[cfg(test)]
    pub fn queued(&self) -> Vec<usize> {
        self.queue.lock().unwrap().iter().map(|&(i, _)| i).collect()
    }

    /// Block until song `i` is ready. Tests and the desktop harness only: the XR thread never waits
    /// (`App` defers a start until [`SongBank::get`] has the song).
    #[cfg(any(test, feature = "desktop"))]
    pub fn wait(&mut self, i: usize) -> Arc<Prepared> {
        loop {
            if let Some(p) = self.get(i) {
                return p;
            }
            match self.rx.recv() {
                Ok((j, p)) => self.store(j, p),
                Err(_) => panic!("songbank worker ended without song {i}"),
            }
        }
    }

    /// Block until song `i` at `speed_pct` is ready (tests only).
    #[cfg(test)]
    pub fn wait_at(&mut self, i: usize, speed_pct: u32) -> Arc<Prepared> {
        loop {
            if let Some(p) = self.get_at(i, speed_pct) {
                return p;
            }
            match self.rx.recv() {
                Ok((j, p)) => self.store(j, p),
                Err(_) => panic!("songbank worker ended without song {i} at {speed_pct}%"),
            }
        }
    }

    pub fn ready(&self) -> usize {
        self.songs.iter().filter(|s| s.is_some()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepares_every_song_with_charts_and_preview_inside_the_song() {
        let mut bank = SongBank::spawn(48_000, 2, false);
        let first = bank.wait(2);
        assert_eq!(first.spec.id, CATALOGUE[2].id);
        for i in 0..CATALOGUE.len() {
            let p = bank.wait(i);
            assert_eq!(p.charts.len(), 4);
            assert!(p.preview_frame >= 0 && p.preview_frame < p.end_frame, "{}", p.spec.id);
            let expected = 32.0 * 60.0 * 48_000.0 / p.bpm;
            assert!(((p.preview_end - p.preview_frame) as f64 - expected).abs() <= 1.0);
            assert!(p.preview_end <= p.end_frame, "{}", p.spec.id);
            let calm_secs = (p.calm.1 - p.calm.0) as f64 / 48_000.0;
            assert!(p.calm.0 > 0 && p.calm.1 < p.end_frame && calm_secs > 8.0, "{}: {calm_secs} s", p.spec.id);
            assert!(p.events.last().unwrap().frame <= p.end_frame + 48_000);
            assert!(!p.chart(Difficulty::Normal).notes.is_empty());
        }
        let p = bank.wait(PRACTICE);
        assert_eq!(p.spec.id, "first-light-practice");
        assert_eq!(p.end_frame, p.tempo.tick_to_frame(pulsefire_game::tutorial::practice_bars() * pulsefire_game::tutorial::BAR + pulsefire_game::tutorial::BAR, 48_000));
        bank.poll();
        assert_eq!(bank.ready(), CATALOGUE.len() + 1);
    }

    /// Most app tests play the shared songs, so they must be the worker's.
    #[test]
    fn shared_songs_are_the_ones_the_worker_prepares() {
        let mut worker = SongBank::spawn(48_000, 0, false);
        let [mut a, mut b] = [0, 5].map(|first| SongBank::manual(first, false).0);
        b.request(3, 90);
        a.fill(48_000);
        b.fill(48_000);
        assert!(a.queued().is_empty());
        assert_eq!(b.queued(), [3], "a practice tempo is still to be built");
        for i in 0..=PRACTICE {
            let (w, s) = (worker.wait(i), a.get(i).unwrap());
            assert!(Arc::ptr_eq(&s, &b.get(i).unwrap()));
            assert_eq!((w.spec.id, w.hashes, w.end_frame, w.calm), (s.spec.id, s.hashes, s.end_frame, s.calm));
            assert_eq!(w.events, s.events);
        }
    }

    #[test]
    fn build_order_puts_practice_second_until_the_tutorial_is_done_and_requests_jump_the_queue() {
        let n = CATALOGUE.len();
        let (bank, _tx) = SongBank::manual(3, true);
        let q = bank.queued();
        assert_eq!(&q[..2], &[3, PRACTICE]);
        assert_eq!(q.len(), n + 1);
        bank.prioritise(6);
        assert_eq!(&bank.queued()[..3], &[6, 3, PRACTICE]);
        bank.prioritise(PRACTICE);
        assert_eq!(&bank.queued()[..3], &[PRACTICE, 6, 3]);
        assert_eq!(bank.queued().len(), n + 1, "reordered, nothing lost or duplicated");
        let (late, _tx) = SongBank::manual(0, false);
        assert_eq!(late.queued()[0], 0);
        assert_eq!(*late.queued().last().unwrap(), PRACTICE);
        // Out-of-range first song is clamped, unknown requests are ignored.
        let (b, _tx) = SongBank::manual(99, false);
        assert_eq!(b.queued()[0], n - 1);
        b.prioritise(99);
        assert_eq!(b.queued().len(), n + 1);
    }

    #[test]
    fn practice_tempo_keeps_ticks_and_pitch_and_stretches_time() {
        let spec = CATALOGUE[1];
        let full = Prepared::build(spec, 48_000);
        let slow = Prepared::build_at(spec, 48_000, 75);
        assert_eq!(slow.speed_pct, 75);
        assert!((slow.bpm - full.bpm * 0.75).abs() < 1e-9);
        assert_eq!(full.events.len(), slow.events.len());
        for (a, b) in full.events.iter().zip(slow.events.iter()).step_by(97) {
            assert_eq!(a.freq, b.freq, "same pitch");
            assert!((b.frame as f64 - a.frame as f64 / 0.75).abs() <= 2.0, "{} vs {}", a.frame, b.frame);
            assert!((b.gate - a.gate / 0.75).abs() < 1e-3);
        }
        for d in Difficulty::ALL {
            let (a, b) = (full.chart(d), slow.chart(d));
            let ticks = |c: &Chart| c.notes.iter().map(|n| (n.tick, n.col, n.kind)).collect::<Vec<_>>();
            assert_eq!(ticks(a), ticks(b), "{d:?}: the same notes");
            assert_eq!(full.chart_hash(d), a.hash());
            assert_eq!(slow.chart_hash(d), b.hash());
            assert_ne!(a.hash(), b.hash(), "a practice chart is a different chart");
            let last = b.notes.last().unwrap().tick;
            let (fa, fb) = (a.tempo.tick_to_frame(last, 48_000), b.tempo.tick_to_frame(last, 48_000));
            assert!((fb as f64 - fa as f64 / 0.75).abs() <= 2.0);
        }
        assert!((slow.end_frame as f64 - full.end_frame as f64 / 0.75).abs() <= 2.0);
        assert!((slow.delay_secs - full.delay_secs / 0.75).abs() < 1e-4);
        // Songs with tempo changes scale every segment.
        if let Some(i) = CATALOGUE.iter().position(|s| !s.tempo_changes.is_empty()) {
            let full = Prepared::build(CATALOGUE[i], 48_000);
            let slow = Prepared::build_at(CATALOGUE[i], 48_000, 90);
            let (a, b): (Vec<_>, Vec<_>) = (full.tempo.changes().collect(), slow.tempo.changes().collect());
            assert_eq!(a.len(), b.len());
            for (x, y) in a.iter().zip(&b) {
                assert_eq!(x.tick, y.tick);
                assert_eq!(y.bpm_milli, x.bpm_milli * 9 / 10);
            }
        }
    }

    #[test]
    fn practice_builds_are_requested_on_demand_and_kept_two_at_a_time() {
        let mut bank = SongBank::spawn(48_000, 1, false);
        assert!(bank.get_at(1, 75).is_none());
        bank.request(1, 75);
        let p = bank.wait_at(1, 75);
        assert_eq!((p.spec.id, p.speed_pct), (CATALOGUE[1].id, 75));
        bank.request(1, 75); // already built: nothing queued
        assert!(!bank.queue.lock().unwrap().contains(&(1, 75)));
        bank.request(2, 90);
        bank.wait_at(2, 90);
        bank.request(3, 75);
        bank.wait_at(3, 75);
        assert!(bank.get_at(1, 75).is_none(), "oldest practice build dropped");
        assert!(bank.get_at(2, 90).is_some() && bank.get_at(3, 75).is_some());
        assert!(bank.get_at(1, 90).is_none(), "keyed by tempo too");
        assert_eq!(bank.get_at(1, 100).map(|p| p.speed_pct), bank.get(1).map(|p| p.speed_pct));
    }

    #[test]
    fn a_requested_song_arrives_before_the_rest_of_the_queue() {
        // Ask for the last catalogue song right away: it should be at most
        // second (the worker may already have started the first).
        let mut bank = SongBank::spawn(48_000, 0, false);
        let want = CATALOGUE.len() - 1;
        bank.prioritise(want);
        bank.wait(want);
        bank.poll();
        assert!(bank.ready() <= 2, "{} songs built before the requested one", bank.ready());
    }
}
