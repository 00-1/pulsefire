//! Background song preparation: every catalogue song's schedule, tempo map,
//! charts and preview point are generated on a worker thread at start-up so
//! menus and song starts never hitch the XR frame loop. Prepared songs are
//! kept for the whole session, which also guarantees the audio callback never
//! drops the last reference to a schedule (see `transport`).

use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::song::{Section, Song, SongSpec, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty};
use pulsefire_core::tempo::PPQ;
use pulsefire_core::TempoMap;

pub struct Prepared {
    pub spec: SongSpec,
    pub tempo: TempoMap,
    pub bpm: f64,
    pub events: Arc<[FrameEvent]>,
    /// Indexed by `Difficulty as usize` (Easy..Expert).
    pub charts: Vec<Chart>,
    /// Song frame where the music ends.
    pub end_frame: i64,
    /// Song frame of the first drop (menu preview loop point).
    pub preview_frame: i64,
    pub preview_end: i64,
    /// Mixer echo delay time (a dotted eighth at the song's tempo).
    pub delay_secs: f32,
}

impl Prepared {
    pub fn build(spec: SongSpec, rate: u32) -> Prepared {
        let song = Song::generate(spec);
        let events: Arc<[FrameEvent]> = Arc::from(song.compile(rate));
        let charts = Difficulty::ALL.iter().map(|&d| song.chart(d)).collect();
        let bar = song.bar_sections.iter().position(|s| *s == Section::Drop).unwrap_or(0) as u64;
        Prepared {
            spec,
            bpm: f64::from(spec.bpm_milli) / 1000.0,
            preview_frame: song.tempo.tick_to_frame(bar * 4 * u64::from(PPQ), rate),
            preview_end: song.tempo.tick_to_frame((bar + 8) * 4 * u64::from(PPQ), rate),
            end_frame: song.tempo.tick_to_frame(song.end_tick(), rate),
            delay_secs: song.delay_secs(),
            tempo: song.tempo.clone(),
            events,
            charts,
        }
    }

    pub fn chart(&self, d: Difficulty) -> &Chart {
        &self.charts[d as usize]
    }

    /// Frames in one beat at the song's base tempo.
    pub fn beat_frames(&self, rate: u32) -> i64 {
        (60.0 / self.bpm * f64::from(rate)) as i64
    }
}

pub struct SongBank {
    rx: Receiver<(usize, Prepared)>,
    songs: Vec<Option<Arc<Prepared>>>,
    /// Songs the worker has not started yet, next first. The XR thread
    /// reorders it ([`SongBank::prioritise`]); the worker only pops the
    /// front, so either side holds the lock for a few instructions.
    queue: Arc<Mutex<VecDeque<usize>>>,
}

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
fn build_order(first: usize, practice_early: bool) -> VecDeque<usize> {
    let n = CATALOGUE.len();
    let first = first.min(n - 1);
    let mut q: VecDeque<usize> = std::iter::once(first).chain((0..n).filter(|&i| i != first)).collect();
    if practice_early {
        q.insert(1, PRACTICE);
    } else {
        q.push_back(PRACTICE);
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
                let Some(i) = next else { return };
                if tx.send((i, Prepared::build(spec_at(i), rate))).is_err() {
                    return;
                }
            })
            .expect("spawn songbank");
        SongBank { rx, songs: vec![None; CATALOGUE.len() + 1], queue }
    }

    /// A bank with no worker: the test feeds prepared songs through the
    /// returned sender (deterministic "not ready yet" states).
    #[cfg(test)]
    pub fn manual(first: usize, practice_early: bool) -> (SongBank, std::sync::mpsc::Sender<(usize, Prepared)>) {
        let (tx, rx) = channel();
        let queue = Arc::new(Mutex::new(build_order(first, practice_early)));
        (SongBank { rx, songs: vec![None; CATALOGUE.len() + 1], queue }, tx)
    }

    /// Collect finished songs (non-blocking).
    pub fn poll(&mut self) {
        while let Ok((i, p)) = self.rx.try_recv() {
            if let Some(s) = self.songs.get_mut(i) {
                *s = Some(Arc::new(p));
            }
        }
    }

    pub fn get(&self, i: usize) -> Option<Arc<Prepared>> {
        self.songs.get(i).cloned().flatten()
    }

    /// Build song `i` next if the worker has not started it (the player
    /// asked for it). Never blocks on the build itself.
    pub fn prioritise(&self, i: usize) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = q.iter().position(|&j| j == i) {
            q.remove(pos);
            q.push_front(i);
        }
    }

    /// Songs not started yet, next first.
    #[cfg(test)]
    pub fn queued(&self) -> Vec<usize> {
        self.queue.lock().unwrap().iter().copied().collect()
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
                Ok((j, p)) => self.songs[j] = Some(Arc::new(p)),
                Err(_) => panic!("songbank worker ended without song {i}"),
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
            assert!(p.events.last().unwrap().frame <= p.end_frame + 48_000);
            assert!(!p.chart(Difficulty::Normal).notes.is_empty());
        }
        let p = bank.wait(PRACTICE);
        assert_eq!(p.spec.id, "first-light-practice");
        assert_eq!(p.end_frame, p.tempo.tick_to_frame(pulsefire_game::tutorial::practice_bars() * pulsefire_game::tutorial::BAR + pulsefire_game::tutorial::BAR, 48_000));
        bank.poll();
        assert_eq!(bank.ready(), CATALOGUE.len() + 1);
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
