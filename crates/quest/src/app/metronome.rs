//! Beat-aligned clicks for play, resume, practice and chart preview.
use super::Prepared;
use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::synth::{Patch, Sfx};
use std::sync::Arc;

/// Beats of count-in before song frame 0 and before a resume point.
pub(super) const COUNT_IN_BEATS: i64 = 4;
/// Count-in click loudness: clear over the music without masking it.
const COUNT_IN_CLICK_VEL: f32 = 0.7;
/// Chart preview metronome level (AUTOPLAY), under the count-in clicks.
pub(super) const PREVIEW_CLICK_VEL: f32 = 0.45;

fn click(k: usize, frame: i64, vel: f32) -> FrameEvent {
    FrameEvent {
        frame,
        patch: Patch::Sfx(Sfx::Metronome),
        freq: 0.0,
        vel,
        gate: 0.0,
        pan: 0.0,
        var: if k % 4 == 0 { 1.0 } else { 0.0 },
        layer: 0,
    }
}

/// Merge sorted cues after all song events on the same frame.
/// Simultaneous notes must keep their order because it seeds the synth.
fn merge(song: &[FrameEvent], cues: impl IntoIterator<Item = FrameEvent>, estimate: usize) -> Vec<FrameEvent> {
    let mut out = Vec::with_capacity(song.len() + estimate);
    let mut notes = song.iter().peekable();
    for cue in cues {
        while let Some(note) = notes.next_if(|e| e.frame <= cue.frame) {
            out.push(*note);
        }
        out.push(cue);
    }
    out.extend(notes);
    out
}

/// Chart preview (GAME_DESIGN §10, AUTOPLAY): `prep`'s schedule with a
/// metronome click on every beat from tick 0 to the end of the music (bar
/// downbeats accented, 4/4), merged in frame order. Built on the game
/// thread at the watch start, like the count-in merge.
pub(super) fn with_metronome(prep: &Prepared, rate: u32) -> Vec<FrameEvent> {
    let ppq = u64::from(pulsefire_core::tempo::PPQ);
    let estimate = (prep.end_frame.max(0) / prep.beat_frames(rate).max(1)) as usize + 1;
    let clicks = (0u64..)
        .map(|k| prep.tempo.tick_to_frame(k * ppq, rate))
        .take_while(|&frame| frame < prep.end_frame)
        .enumerate()
        .map(|(k, frame)| click(k, frame, PREVIEW_CLICK_VEL));
    merge(&prep.events, clicks, estimate)
}

/// Most beats a count-in lasts (four bars: section practice).
const MAX_COUNT_IN: usize = 16;

/// A count-in (GAME_DESIGN §10): a metronome click on each of `beats` beats,
/// the first accented. The beats are the song's own, so clicks stay on the
/// music across a tempo change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CountIn {
    /// Song frame of every beat, then of the one play starts on.
    at: [i64; MAX_COUNT_IN + 1],
    pub(super) beats: usize,
}

impl CountIn {
    /// `beats` beats of `prep` from beat `first` (negative: before the song).
    pub(super) fn new(prep: &Prepared, first: i64, beats: usize, rate: u32) -> CountIn {
        let beats = beats.min(MAX_COUNT_IN);
        CountIn { at: std::array::from_fn(|i| prep.beat_frame(first + i.min(beats) as i64, rate)), beats }
    }

    /// The song start's: four beats into frame 0.
    pub(super) fn opening(prep: &Prepared, rate: u32) -> CountIn {
        CountIn::new(prep, -COUNT_IN_BEATS, COUNT_IN_BEATS as usize, rate)
    }

    pub(super) fn start(&self) -> i64 {
        self.at[0]
    }

    pub(super) fn end(&self) -> i64 {
        self.at[self.beats]
    }

    /// Elapsed beats when `frame` is inside the count-in.
    pub(super) fn at(&self, frame: i64) -> Option<f64> {
        if frame < self.start() || frame >= self.end() {
            return None;
        }
        let i = self.at[..self.beats].partition_point(|&b| b <= frame) - 1;
        Some(i as f64 + (frame - self.at[i]) as f64 / (self.at[i + 1] - self.at[i]).max(1) as f64)
    }

    pub(super) fn schedule(&self, song: &[FrameEvent]) -> Arc<[FrameEvent]> {
        self.schedule_with(song, [])
    }

    /// Only the short list of clicks and warnings needs sorting.
    pub(super) fn schedule_with(&self, song: &[FrameEvent], warnings: impl IntoIterator<Item = FrameEvent>) -> Arc<[FrameEvent]> {
        let mut cues: Vec<_> = self.at[..self.beats].iter().enumerate()
            .map(|(k, &frame)| click(k, frame, COUNT_IN_CLICK_VEL))
            .collect();
        cues.extend(warnings);
        cues.sort_by_key(|e| e.frame);
        let len = cues.len();
        merge(song, cues, len).into()
    }
}

#[cfg(test)]
/// A count-in at a steady tempo.
pub(super) fn even(start: i64, beat: i64, beats: usize) -> CountIn {
    CountIn { at: std::array::from_fn(|i| start + i.min(beats) as i64 * beat), beats }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    #[test]
    fn simultaneous_notes_precede_the_click_then_warnings() {
        use pulsefire_audio::synth::ObstacleCue;
        let notes = [click(1, 0, 0.2), click(2, 0, 0.3)];
        let left = FrameEvent::obstacle(0, ObstacleCue::Left);
        let duck = FrameEvent::obstacle(0, ObstacleCue::Duck);
        let out = even(0, 300, 1).schedule_with(&notes, [left, duck]);
        assert_eq!(&*out, &[notes[0], notes[1], click(0, 0, COUNT_IN_CLICK_VEL), left, duck]);
    }

    #[test]
    fn count_ins_follow_the_songs_beats_through_tempo_changes_and_swing() {
        use pulsefire_audio::song::find;
        let wind = Prepared::build(find("second-wind").unwrap(), RATE);
        // Last drop: bar 40, beat 160. Two beats either side of it.
        let ci = CountIn::new(&wind, 158, 4, RATE);
        let gaps: Vec<i64> = ci.at.windows(2).take(4).map(|w| w[1] - w[0]).collect();
        let (slow, fast) = (60 * i64::from(RATE) / 105, 60 * i64::from(RATE) / 140);
        for (g, want) in gaps.iter().zip([slow, slow, fast, fast]) {
            assert!((g - want).abs() <= 1, "{gaps:?}");
        }
        assert_eq!(ci.at(ci.at[2]), Some(2.0));
        assert_eq!(ci.at(ci.end()), None);
        let clicks: Vec<i64> = ci.schedule(&[]).iter().map(|e| e.frame).collect();
        assert_eq!(clicks, ci.at[..4]);
        // A shuffled song's beats are even, and every beat finds itself.
        let moth = Prepared::build(find("moth-parade").unwrap(), RATE);
        for p in [&wind, &moth] {
            for b in [0, 1, 33, 159, 160, 161, 280] {
                let f = p.beat_frame(b, RATE);
                assert_eq!((p.beat_index(f, RATE), p.beat_index(f + 5, RATE), p.beat_index(f - 5, RATE)), (b, b, (b - 1).max(0)), "{} beat {b}", p.spec.id);
            }
        }
        assert!((moth.beat_frame(281, RATE) - moth.beat_frame(280, RATE) - moth.beat_frames(RATE)).abs() <= 1);
        assert_eq!(wind.beat_frame(-4, RATE), -4 * wind.beat_frames(RATE));
    }

    #[test]
    fn count_in_schedule_merges_clicks_in_frame_order() {
        use pulsefire_audio::synth::{ObstacleCue, Patch, Sfx};
        let song: Vec<FrameEvent> = pulsefire_audio::song::click_track(-1000, 250, 40, 0).into_iter().map(|mut e| { e.vel = 0.1; e }).collect();
        let ci = even(-600, 300, 4);
        let out = ci.schedule(&song);
        assert_eq!(out.len(), song.len() + 4);
        assert!(out.windows(2).all(|w| w[0].frame <= w[1].frame), "sorted");
        let clicks: Vec<_> = out.iter().filter(|e| e.vel == COUNT_IN_CLICK_VEL).collect();
        assert_eq!(clicks.iter().map(|e| e.frame).collect::<Vec<_>>(), [-600, -300, 0, 300]);
        assert!(clicks.iter().all(|e| e.patch == Patch::Sfx(Sfx::Metronome)));
        assert_eq!(clicks.iter().map(|e| e.var).collect::<Vec<_>>(), [1.0, 0.0, 0.0, 0.0], "first click accented");
        // Song events keep their order around the clicks.
        let rest: Vec<_> = out.iter().filter(|e| e.vel != COUNT_IN_CLICK_VEL).copied().collect();
        assert_eq!(rest, song);
        // A count-in past the last event (empty tail) still lands.
        assert_eq!(even(50_000, 10, 2).schedule(&song).len(), song.len() + 2);

        // A warning in a resume count-in, another on a later music note.
        let warnings = [FrameEvent::obstacle(-300, ObstacleCue::Left), FrameEvent::obstacle(6000, ObstacleCue::Duck)];
        let merged = ci.schedule_with(&song, warnings);
        assert!(merged.windows(2).all(|w| w[0].frame <= w[1].frame));
        let (alerts, rest): (Vec<_>, Vec<_>) = merged.iter().copied().partition(|e| matches!(e.patch, Patch::Sfx(Sfx::Obstacle(_))));
        assert_eq!(alerts, warnings);
        assert_eq!(rest.as_slice(), &*out);
    }
}
