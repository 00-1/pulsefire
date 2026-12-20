//! Danger cues (GAME_DESIGN §8): a run close to failing sounds muffled and
//! beats in the hands, so the end never comes as a surprise.
//!
//! Pure bookkeeping on the game thread: `update` runs once per frame of a
//! playing run and only speaks up when something changes.

use crate::game::Cue;
use pulsefire_audio::synth::Sfx;
use pulsefire_audio::SfxCmd;
use pulsefire_core::clock::Anchor;
use pulsefire_core::knobs::{self, Knob};
use pulsefire_core::score::ScoreState;

/// Life below which the bar turns red and the music closes in.
pub const LOW: f32 = 25.0;
/// Life below which every beat is felt.
pub const CRITICAL: f32 = 20.0;
/// Music low-pass when open, at the danger line and with no life left.
const OPEN_HZ: f32 = 20_000.0;
const LOW_HZ: f32 = 18_000.0;
const EMPTY_HZ: f32 = 2_500.0;
/// Sweep time of each change (ms).
pub const SWEEP_MS: f32 = 200.0;
/// A streak of 25 or more just lost takes the top off the music this long.
const DIP_HZ: f32 = 6_000.0;
const DIP_SECS: f64 = 0.2;
/// Changes smaller than this part of the cutoff are not sent.
const STEP: f32 = 0.05;
/// A beat heard longer ago than this is not felt any more.
const LATE_NS: i64 = 25_000_000;

/// Music cutoff for `health` (0..=100).
fn cutoff(health: f32) -> f32 {
    if health >= LOW {
        return OPEN_HZ;
    }
    let h = (health / LOW).max(0.0);
    EMPTY_HZ + (LOW_HZ - EMPTY_HZ) * h * h
}

/// Stands in for the life of a run that cannot fail.
const SAFE: f32 = 100.0;

/// One run's danger state. A new run starts with the music open.
pub struct Danger {
    /// The cutoff last sent.
    hz: f32,
    /// Life has closed the music in, whatever a dip does to it.
    closed: bool,
    /// The streak at the last update, and until when its loss is heard.
    combo: u32,
    dip: f64,
    /// Life went below [`CRITICAL`] and has not been back over [`LOW`].
    critical: bool,
    /// The beat last heard.
    beat: i64,
    /// Until when (display-clock seconds) each hand still feels another cue.
    busy: [f64; 2],
    /// Furthest beat presented, including attacks too late to play.
    cursor: i64,
    /// This poll reached a fresh attack, shared by heartbeat and drop.
    onset: bool,
    /// When that attack is heard (monotonic).
    at_ns: i64,
}

impl Default for Danger {
    fn default() -> Self {
        Danger { hz: OPEN_HZ, closed: false, combo: 0, dip: f64::MIN, critical: false, beat: -1, busy: [0.0; 2], cursor: -1, onset: false, at_ns: 0 }
    }
}

impl Danger {
    /// Advance once per presented beat, consuming missed attacks too. Keep
    /// the last audible beat through stalls and the rewind count-in so a
    /// heartbeat cannot fire halfway through a beat or repeat on resume.
    ///
    /// A beat due within `ahead_ns` counts already: the pulse has to be on
    /// its way to the controller before the beat is heard.
    pub(crate) fn presented_beat(&mut self, song: &crate::songbank::Prepared, anchor: &Anchor, now_ns: i64, ahead_ns: i64) -> i64 {
        let rate = anchor.rate;
        let frame = anchor.song_frame(now_ns + ahead_ns);
        let beat = song.beat_index(frame, rate);
        if frame < 0 || beat <= self.cursor {
            return self.beat;
        }
        self.cursor = beat;
        let at_ns = anchor.ns_for_song_frame(song.beat_frame(beat, rate));
        if now_ns - at_ns > LATE_NS {
            return self.beat;
        }
        self.at_ns = at_ns;
        beat
    }

    /// `beat` is the beat sounding now and `t` the display clock; `cues`
    /// holds this frame's other feedback. `key` is the song's chord
    /// (`SfxCmd::milestone_key`). Returns a new music cutoff to sweep to.
    ///
    /// Runs that cannot fail (NO FAIL, lessons, section practice) have no
    /// danger. A failed run belongs to the fail sweep.
    pub fn update(&mut self, score: &ScoreState, beat: i64, t: f64, key: u32, cues: &mut Vec<Cue>) -> Option<f32> {
        for c in cues.iter() {
            let (hand, ms) = match *c {
                Cue::Hold { hand, ms, .. } | Cue::Haptic { hand, ms, .. } => (hand, ms),
                // A replacement even in the gaps cancels the remaining taps.
                Cue::Accent { hand, .. } => (hand, 2 * pulsefire_audio::synth::MILESTONE_STEP_MS + 12),
                _ => continue,
            };
            self.busy[hand] = self.busy[hand].max(t + f64::from(ms) / 1000.0);
        }
        if score.failed {
            return None;
        }
        let health = if score.no_fail { SAFE } else { score.health };
        self.onset = beat != self.beat;
        self.beat = beat;
        if health < CRITICAL {
            self.critical = true;
            if self.onset {
                // A new one-shot replaces what the hand is playing: a hit is
                // worth more than the heartbeat.
                for hand in (0..2).filter(|&h| t >= self.busy[h]) {
                    cues.push(Cue::Pulse { hand, amplitude: knobs::get(Knob::HeartBeat), ms: crate::haptics::HEART_MS, at_ns: self.at_ns });
                }
            }
        } else if health >= LOW && std::mem::take(&mut self.critical) && !score.no_fail {
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Recover, pan: 0.0, gain: 0.5, variant: key }));
        }
        if std::mem::replace(&mut self.combo, score.combo) >= crate::game::COMBO_LOSS && score.combo == 0 {
            self.dip = t + DIP_SECS;
        }
        let life = cutoff(health);
        self.closed = life != OPEN_HZ;
        let hz = if t < self.dip { life.min(DIP_HZ) } else { life };
        let open = hz == OPEN_HZ && self.hz != OPEN_HZ;
        (open || (hz - self.hz).abs() > STEP * self.hz).then(|| {
            self.hz = hz;
            hz
        })
    }

    /// After update, give idle hands the last bar of the lighting build.
    pub(crate) fn drop_pulse(&self, song: &crate::songbank::Prepared, t: f64, cues: &mut Vec<Cue>) {
        if !self.onset || self.closed {
            return;
        }
        let beat = self.beat;
        let show = &song.pulses.show;
        let opening = show.at(beat as f64);
        let (amplitude, ms) = if opening.drop == Some(0.0) {
            // Low landing, a little heavier with the final drop's brighter beams.
            (0.28 * opening.beams, 42)
        } else {
            // Look one bar ahead. Three rising ticks, then silence in the blackout.
            match show.at(beat as f64 + 4.0).drop {
                Some(0.0) => (0.10, 12),
                Some(1.0) => (0.15, 12),
                Some(2.0) => (0.20, 12),
                _ => return,
            }
        };
        for hand in (0..2).filter(|&h| t >= self.busy[h]) {
            cues.push(Cue::Pulse { hand, amplitude, ms, at_ns: self.at_ns });
        }
    }

    /// Let the victory tail ring out even on a last sliver of life.
    /// Only sweep once and leave the recovery chime to live play.
    pub(crate) fn clear_song(&mut self) -> Option<f32> {
        (std::mem::replace(&mut self.hz, OPEN_HZ) != OPEN_HZ).then_some(OPEN_HZ)
    }

    /// The music filter was reset behind our back (a new audio stream).
    pub fn reopened(&mut self) {
        self.hz = OPEN_HZ;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::chart::Difficulty;

    const ANCHOR: Anchor = Anchor { epoch: 1, frame: 1_000, ns: 7_000_000_000, origin: 400, rate: 48_000 };

    fn score(health: f32) -> ScoreState {
        let mut s = ScoreState::new(Difficulty::Normal, false);
        s.health = health;
        s
    }

    fn buzzes(cues: &[Cue]) -> usize {
        cues.iter().filter(|c| matches!(c, Cue::Pulse { amplitude, .. } if *amplitude == knobs::get(Knob::HeartBeat))).count()
    }

    #[test]
    fn the_music_closes_in_with_the_life_left_and_opens_again() {
        let (mut d, mut cues) = (Danger::default(), Vec::new());
        assert_eq!(d.update(&score(60.0), 0, 0.0, 0, &mut cues), None);
        let mut last = OPEN_HZ;
        for h in [24.0, 18.0, 12.0, 6.0, 1.0] {
            let hz = d.update(&score(h), 0, 0.0, 0, &mut cues).expect("a step down");
            assert!(hz < last, "{h}: {hz}");
            last = hz;
        }
        assert!((2_500.0..2_600.0).contains(&last), "{last}");
        assert_eq!(d.update(&score(1.2), 0, 0.0, 0, &mut cues), None, "too small a change to send");
        assert_eq!(d.update(&score(40.0), 0, 0.0, 0, &mut cues), Some(OPEN_HZ));
        assert_eq!(d.update(&score(41.0), 0, 0.0, 0, &mut cues), None);
        // From just under the line it still opens all the way.
        assert!(d.update(&score(24.9), 0, 0.0, 0, &mut cues).is_some());
        assert_eq!(d.update(&score(25.0), 0, 0.0, 0, &mut cues), Some(OPEN_HZ));
    }

    #[test]
    fn a_long_streak_lost_dulls_the_music_for_a_moment() {
        let (mut d, mut cues) = (Danger::default(), Vec::new());
        let mut at = |combo: u32, health: f32, t: f64| {
            let mut s = score(health);
            s.combo = combo;
            d.update(&s, 0, t, 0, &mut cues)
        };
        assert_eq!(at(24, 60.0, 0.0), None);
        assert_eq!(at(0, 60.0, 0.1), None, "a short one is not worth it");
        at(25, 60.0, 1.0);
        assert_eq!(at(0, 60.0, 1.1), Some(DIP_HZ));
        assert_eq!(at(1, 60.0, 1.2), None, "once");
        assert_eq!(at(2, 60.0, 1.31), Some(OPEN_HZ));
        // Low on life the music is duller already, and stays so after.
        at(30, 5.0, 2.0).expect("closes in");
        assert_eq!(at(0, 5.0, 2.1), None);
        assert_eq!(at(0, 5.0, 2.5), None);
        assert!(cues.is_empty() || buzzes(&cues) == cues.len());
    }

    #[test]
    fn a_heartbeat_on_each_beat_gives_way_to_hits() {
        let mut d = Danger::default();
        let mut cues = Vec::new();
        d.update(&score(22.0), 1, 0.0, 0, &mut cues);
        assert_eq!(buzzes(&cues), 0, "not critical yet");
        d.update(&score(15.0), 2, 1.0, 0, &mut cues);
        assert_eq!(buzzes(&cues), 2);
        cues.clear();
        d.update(&score(15.0), 2, 1.01, 0, &mut cues);
        assert_eq!(buzzes(&cues), 0, "once a beat");
        // The right hand hits just before the next beat.
        cues.push(Cue::Haptic { hand: 1, amplitude: 0.9, ms: 25 });
        d.update(&score(15.0), 2, 1.49, 0, &mut cues);
        cues.clear();
        d.update(&score(15.0), 3, 1.50, 0, &mut cues);
        assert!(matches!(cues[..], [Cue::Pulse { hand: 0, .. }]), "the hit plays out");
    }

    #[test]
    fn heartbeat_leaves_room_for_the_whole_milestone() {
        let mut d = Danger::default();
        for delay in [0.0, 0.08, 0.13, 0.14] {
            let mut cues = vec![Cue::Accent { hand: 1, amplitude: 0.6 }];
            d.update(&score(15.0), 1, 0.0, 0, &mut cues);
            assert_eq!(buzzes(&cues), 1);
            cues.clear();
            d.update(&score(15.0), 2, delay, 0, &mut cues);
            assert_eq!(buzzes(&cues), if delay < 0.132 { 1 } else { 2 });
        }
    }

    #[test]
    fn a_beat_is_announced_once_before_it_is_heard() {
        let song = crate::songbank::Prepared::build(pulsefire_audio::song::CATALOGUE[1], 48_000);
        for hz in [72, 90, 120] {
            let step = 1_000_000_000 / hz;
            let ahead = step + crate::haptics::ahead_ns();
            let mut d = Danger::default();
            let mut sent = Vec::new();
            for n in -hz..8 * hz {
                let now = ANCHOR.ns_for_song_frame(0) + n * step;
                let mut cues = Vec::new();
                let beat = d.presented_beat(&song, &ANCHOR, now, ahead);
                d.update(&score(15.0), beat, now as f64 / 1e9, 0, &mut cues);
                for c in cues {
                    let Cue::Pulse { hand: 0, at_ns, .. } = c else { continue };
                    // Due after this frame's submission and before the next.
                    assert!((0..=step).contains(&(at_ns - crate::haptics::ahead_ns() - now)), "{hz} Hz");
                    sent.push(at_ns);
                }
            }
            let beats: Vec<i64> = (0..sent.len() as i64).map(|b| ANCHOR.ns_for_song_frame(song.beat_frame(b, 48_000))).collect();
            assert!(sent.len() > 8);
            assert_eq!(sent, beats, "every beat, each once");
        }
    }

    #[test]
    fn drop_build_tracks_song_frames_and_yields_to_gameplay() {
        let rate = 48_000;
        let song = crate::songbank::Prepared::build(pulsefire_audio::song::CATALOGUE[1], rate);
        let drop = song.beat_index(song.preview_frame, rate);
        let mut d = Danger::default();
        let frame = |d: &mut Danger, offset, late, health, mut cues: Vec<Cue>| {
            let now = song.beat_frame(drop + offset, rate) + late;
            let t = now as f64 / f64::from(rate);
            let now_ns = ANCHOR.ns_for_song_frame(now);
            let beat = d.presented_beat(&song, &ANCHOR, now_ns, 0);
            d.update(&score(health), beat, t, 0, &mut cues);
            d.drop_pulse(&song, t, &mut cues);
            cues
        };
        let both = |beat, amplitude| {
            let at_ns = ANCHOR.ns_for_song_frame(song.beat_frame(drop + beat, rate));
            [0, 1].map(|hand| Cue::Pulse { hand, amplitude, ms: 12, at_ns })
        };
        assert_eq!(frame(&mut d, -4, 500, 90.0, vec![]), both(-4, 0.10));
        assert!(frame(&mut d, -4, 800, 90.0, vec![]).is_empty());
        let hit = Cue::Haptic { hand: 1, amplitude: 0.9, ms: 25 };
        assert_eq!(frame(&mut d, -3, 0, 90.0, vec![hit]), [hit, both(-3, 0.15)[0]]);
        assert_eq!(frame(&mut d, -2, 0, 90.0, vec![]), both(-2, 0.20));
        assert!(frame(&mut d, -1, 0, 90.0, vec![]).is_empty());
        assert!(matches!(frame(&mut d, 0, 0, 90.0, vec![])[..], [Cue::Pulse { ms: 42, .. }, Cue::Pulse { ms: 42, .. }]));
        assert!(frame(&mut d, -2, 0, 90.0, vec![]).is_empty(), "resume");

        let mut quiet = Danger::default();
        assert!(frame(&mut quiet, -4, 1_201, 90.0, vec![]).is_empty(), "late");
        assert!(frame(&mut quiet, -3, 0, 22.0, vec![]).is_empty(), "low life");
        let warning = frame(&mut quiet, -2, 0, 15.0, vec![]);
        assert_eq!((warning.len(), buzzes(&warning)), (2, 2));

        // A missed heartbeat cannot be resurrected by an anchor correction
        // or by playing back across the pause point. The next beat is live.
        assert!(frame(&mut quiet, -1, 1_201, 15.0, vec![]).is_empty());
        assert!(frame(&mut quiet, -1, 1_100, 15.0, vec![]).is_empty());
        assert!(frame(&mut quiet, -2, 0, 15.0, vec![]).is_empty());
        assert!(frame(&mut quiet, -1, 0, 15.0, vec![]).is_empty());
        assert_eq!(buzzes(&frame(&mut quiet, 0, 1_200, 15.0, vec![])), 2);
    }

    #[test]
    fn recovery_chimes_once_and_not_for_wobbles_at_the_line() {
        let chimes = |cues: &[Cue]| cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Recover)).count();
        let (mut d, mut cues) = (Danger::default(), Vec::new());
        for h in [24.0, 26.0, 24.0, 26.0] {
            d.update(&score(h), 0, 0.0, 0, &mut cues);
        }
        assert_eq!(chimes(&cues), 0);
        for h in [19.0, 24.0, 25.0, 30.0, 24.0, 26.0] {
            d.update(&score(h), 0, 0.0, 0, &mut cues);
        }
        assert_eq!(chimes(&cues), 1);
    }

    #[test]
    fn no_danger_without_failing_or_after_it() {
        let (mut d, mut cues) = (Danger::default(), Vec::new());
        let mut s = score(1.0);
        s.no_fail = true;
        assert_eq!(d.update(&s, 1, 0.0, 0, &mut cues), None);
        let mut s = score(0.0);
        s.failed = true;
        assert_eq!(d.update(&s, 2, 0.0, 0, &mut cues), None);
        assert_eq!(cues.len(), 0);
    }
}
