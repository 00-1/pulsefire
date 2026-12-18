//! Background song preparation: every catalogue song's schedule, tempo map,
//! charts and preview point are generated on a worker thread at start-up so
//! menus and song starts never hitch the XR frame loop. Prepared songs are
//! kept for the whole session, which also guarantees the audio callback never
//! drops the last reference to a schedule (see `transport`).

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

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

impl SongBank {
    /// Start preparing every catalogue song, `first` before the others, then
    /// the tutorial practice track at index [`PRACTICE`].
    pub fn spawn(rate: u32, first: usize) -> SongBank {
        let (tx, rx) = channel();
        let n = CATALOGUE.len();
        let first = first.min(n - 1);
        std::thread::Builder::new()
            .name("songbank".into())
            .spawn(move || {
                let order = std::iter::once(first).chain((0..n).filter(|&i| i != first)).chain(std::iter::once(PRACTICE));
                for i in order {
                    if tx.send((i, Prepared::build(spec_at(i), rate))).is_err() {
                        return;
                    }
                }
            })
            .expect("spawn songbank");
        SongBank { rx, songs: vec![None; n + 1] }
    }

    /// Collect finished songs (non-blocking).
    pub fn poll(&mut self) {
        while let Ok((i, p)) = self.rx.try_recv() {
            self.songs[i] = Some(Arc::new(p));
        }
    }

    pub fn get(&self, i: usize) -> Option<Arc<Prepared>> {
        self.songs.get(i).cloned().flatten()
    }

    /// Block until song `i` is ready (only if the player outruns the worker).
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
        let mut bank = SongBank::spawn(48_000, 2);
        let first = bank.wait(2);
        assert_eq!(first.spec.id, CATALOGUE[2].id);
        for i in 0..CATALOGUE.len() {
            let p = bank.wait(i);
            assert_eq!(p.charts.len(), 4);
            assert!(p.preview_frame >= 0 && p.preview_frame < p.end_frame, "{}", p.spec.id);
            assert!(p.events.last().unwrap().frame <= p.end_frame + 48_000);
            assert!(!p.chart(Difficulty::Normal).notes.is_empty());
        }
        let p = bank.wait(PRACTICE);
        assert_eq!(p.spec.id, "first-light-practice");
        assert_eq!(p.end_frame, p.tempo.tick_to_frame(pulsefire_game::tutorial::practice_bars() * pulsefire_game::tutorial::BAR + pulsefire_game::tutorial::BAR, 48_000));
        bank.poll();
        assert_eq!(bank.ready(), CATALOGUE.len() + 1);
    }
}
