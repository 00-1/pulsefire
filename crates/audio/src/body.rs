//! Hit notes scheduled on the song clock, before the press that earns them.
//!
//! A hit sound queued when the shot is judged reaches the ear a whole output
//! delay after the beat it was aimed at. So the game files the note each
//! target would ring ([`HitBodies::publish`]) and says every frame whether a
//! hand is on it. The mixer starts the note on the target's exact sample if
//! one is, and cuts it when the game cancels it.
//!
//! One writer on each side: the game thread files, arms and settles, the
//! audio callback starts and skips. No locks, no allocation.

use crate::queue::SfxCmd;
use crate::synth::Sfx;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

/// Notes on file at once: about a third of a second of the busiest chart.
pub const SLOTS: usize = 16;

/// Where a filed note stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum State {
    /// Nothing filed.
    Free,
    /// Starts on its frame, unless the hand leaves the target first.
    Armed,
    /// No hand on the target: passes in silence.
    Off,
    /// The shot has landed already: starts on its frame.
    Sure,
    /// The mixer has started it.
    Playing,
    /// Its frame went by without it.
    Skipped,
    /// To be cut while it sounds; the mixer then frees it.
    Cancelled,
    /// Dropped before it started. The mixer may be about to start it, so only
    /// the mixer frees it: another note filed here in the same callback would
    /// ring on this one's frame.
    Dropped,
}

impl State {
    fn from_bits(v: u32) -> State {
        use State::*;
        [Free, Armed, Off, Sure, Playing, Skipped, Cancelled, Dropped].get(v as usize).copied().unwrap_or(Free)
    }
    /// Still waiting for its frame.
    pub fn waiting(self) -> bool {
        matches!(self, State::Armed | State::Off | State::Sure)
    }
}

#[derive(Default)]
struct Slot {
    state: AtomicU32,
    /// Song frame it belongs on.
    at: AtomicI64,
    pan: AtomicU32,
    gain: AtomicU32,
    variant: AtomicU32,
}

impl Slot {
    fn state(&self) -> State {
        State::from_bits(self.state.load(Ordering::Acquire))
    }
    /// Moves on from `from`, or returns the state the other side left.
    fn step(&self, from: State, to: State) -> Result<(), State> {
        self.state
            .compare_exchange(from as u32, to as u32, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(State::from_bits)
    }
}

/// No frame of any song.
const NO_FRAME: i64 = i64::MIN;

pub struct HitBodies {
    slots: [Slot; SLOTS],
    /// Frames of the last targets hit, at whatever grade ([`HitBodies::earn`]).
    earned: [AtomicI64; SLOTS],
    /// Where the next of them goes. Only the game uses it.
    turn: AtomicU32,
}

impl Default for HitBodies {
    fn default() -> Self {
        HitBodies { slots: Default::default(), earned: std::array::from_fn(|_| AtomicI64::new(NO_FRAME)), turn: AtomicU32::new(0) }
    }
}

impl HitBodies {
    /// Game: file the Perfect note `cmd` for song frame `at`. None while
    /// every slot is taken (the hit then sounds when it is judged).
    pub fn publish(&self, at: i64, cmd: SfxCmd, armed: bool) -> Option<usize> {
        debug_assert_eq!(cmd.sfx, Sfx::HitPerfect);
        let i = self.slots.iter().position(|s| s.state() == State::Free)?;
        // From an earlier pass over the same bars.
        for e in self.earned.iter().filter(|e| e.load(Ordering::Relaxed) == at) {
            e.store(NO_FRAME, Ordering::Relaxed);
        }
        let s = &self.slots[i];
        // The mixer leaves a free slot alone, and sees these with the state.
        s.at.store(at, Ordering::Relaxed);
        s.pan.store(cmd.pan.to_bits(), Ordering::Relaxed);
        s.gain.store(cmd.gain.to_bits(), Ordering::Relaxed);
        s.variant.store(cmd.variant, Ordering::Relaxed);
        s.state.store(if armed { State::Armed } else { State::Off } as u32, Ordering::Release);
        Some(i)
    }

    pub fn state(&self, i: usize) -> State {
        self.slots[i].state()
    }

    /// Game: whether a hand is on the target now. Too late once it started.
    pub fn arm(&self, i: usize, on: bool) {
        let (from, to) = if on { (State::Off, State::Armed) } else { (State::Armed, State::Off) };
        let _ = self.slots[i].step(from, to);
    }

    /// Game: where the note will sound from, as the head turns. Once it has
    /// started it stays where it is.
    pub fn set_pan(&self, i: usize, pan: f32) {
        self.slots[i].pan.store(pan.to_bits(), Ordering::Relaxed);
    }

    /// Game: the shot landed as a Perfect. True if its note sounds on the
    /// beat, or has; false if it went by, and the hit needs a sound now. A
    /// waiting note can still miss its frame: look again until it plays.
    pub fn confirm(&self, i: usize) -> bool {
        let s = &self.slots[i];
        let mut now = s.state();
        // The mixer moves a waiting note once at most.
        while now.waiting() && now != State::Sure {
            match s.step(now, State::Sure) {
                Ok(()) => return true,
                Err(moved) => now = moved,
            }
        }
        matches!(now, State::Sure | State::Playing)
    }

    /// Game: no Perfect after all. The mixer frees a note that has not
    /// started, and cuts one that sounds. True if it sounds.
    pub fn cancel(&self, i: usize) -> bool {
        let s = &self.slots[i];
        loop {
            let now = s.state();
            let to = match now {
                State::Playing => State::Cancelled,
                State::Armed | State::Off | State::Sure => State::Dropped,
                State::Skipped => State::Free,
                State::Free | State::Cancelled | State::Dropped => return false,
            };
            if s.step(now, to).is_ok() {
                return now == State::Playing;
            }
        }
    }

    /// Game: the target due at song frame `at` was hit, so the song's own note
    /// there sounds in full ([`HitBodies::tune`]). Call it before the
    /// [`HitBodies::cancel`] of a hit that is no Perfect.
    pub fn earn(&self, at: i64) {
        let i = self.turn.fetch_add(1, Ordering::Relaxed) as usize % self.earned.len();
        self.earned[i].store(at, Ordering::Release);
    }

    /// Mixer: whether the target due at `at` has been hit.
    pub fn earned(&self, at: i64) -> bool {
        self.earned.iter().any(|e| e.load(Ordering::Acquire) == at)
    }

    /// Mixer: whether the target due at `at` has been hit, or a note filed
    /// there still rings or will.
    pub(crate) fn answered(&self, at: i64) -> bool {
        let rings = |s: &Slot| matches!(s.state(), State::Armed | State::Sure | State::Playing) && s.at.load(Ordering::Relaxed) == at;
        self.earned(at) || self.slots.iter().any(rings)
    }

    /// Mixer: whether a song note of `hz` at frame `at` is the one a filed hit
    /// rings, in any octave. Then Some(whether it is hit, or looks like being
    /// hit), by any of the targets there.
    pub(crate) fn tune(&self, at: i64, hz: f32) -> Option<bool> {
        let mut hit = None;
        for s in &self.slots {
            let state = s.state();
            if !state.waiting() || s.at.load(Ordering::Relaxed) != at {
                continue;
            }
            let note = Sfx::tuned_hz(s.variant.load(Ordering::Relaxed));
            let octaves = (hz / note).log2();
            if note > 0.0 && (octaves - octaves.round()).abs() < 0.04 {
                hit = Some(hit == Some(true) || state != State::Off || self.earned(at));
            }
        }
        hit
    }

    /// Game: done with a note that played out or went by.
    pub fn release(&self, i: usize) {
        self.slots[i].state.store(State::Free as u32, Ordering::Release);
    }

    /// Mixer: the next note due in `from..to`. Any that are already late
    /// are marked as gone by.
    pub(crate) fn due(&self, from: i64, to: i64) -> Option<(i64, usize)> {
        let mut first: Option<(i64, usize)> = None;
        for (i, s) in self.slots.iter().enumerate() {
            let state = s.state();
            if !state.waiting() {
                continue;
            }
            let at = s.at.load(Ordering::Relaxed);
            if at < from {
                self.skip(i);
            } else if at < to && first.is_none_or(|f| (at, i) < f) {
                first = Some((at, i));
            }
        }
        first
    }

    /// Mixer: whether the note would sound if its frame came now. It is given
    /// a voice before [`HitBodies::start`], as the game may count on the
    /// sound from that moment.
    pub(crate) fn wants_voice(&self, i: usize) -> bool {
        matches!(self.slots[i].state(), State::Armed | State::Sure)
    }

    /// Mixer: the note's frame has come. Returns it if it is to sound.
    pub(crate) fn start(&self, i: usize) -> Option<SfxCmd> {
        let s = &self.slots[i];
        if s.step(State::Armed, State::Playing).is_err() && s.step(State::Sure, State::Playing).is_err() {
            self.skip(i);
            return None;
        }
        let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
        Some(SfxCmd { sfx: Sfx::HitPerfect, pan: f(&s.pan), gain: f(&s.gain), variant: s.variant.load(Ordering::Relaxed) })
    }

    /// Mixer: the note's frame goes by in silence.
    pub(crate) fn skip(&self, i: usize) {
        let s = &self.slots[i];
        let mut now = s.state();
        while now.waiting() {
            match s.step(now, State::Skipped) {
                Ok(()) => return,
                Err(moved) => now = moved,
            }
        }
    }

    /// Mixer, before the first [`HitBodies::due`] of a callback: frees the
    /// slots the game gave up. Those to cut come back as a bit set, and
    /// `gone` is told the frame each belonged on.
    pub(crate) fn take_cancelled(&self, mut gone: impl FnMut(i64)) -> u32 {
        let mut cut = 0;
        for (i, s) in self.slots.iter().enumerate() {
            // Read first: once free, the slot may be filed again.
            let at = s.at.load(Ordering::Relaxed);
            if s.step(State::Cancelled, State::Free).is_ok() {
                gone(at);
                cut |= 1 << i;
            }
            let _ = s.step(State::Dropped, State::Free);
        }
        cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mixer;
    use std::sync::Arc;

    const RATE: u32 = 48_000;

    fn note() -> SfxCmd {
        SfxCmd { sfx: Sfx::HitPerfect, pan: 0.0, gain: 0.7, variant: Sfx::tuned_variant(81, 7) }
    }

    fn mixer() -> Mixer {
        let mut m = Mixer::new(RATE, Arc::new(crate::SfxQueue::new()));
        m.dry_hits = true;
        m.load(Arc::from([]), 0);
        m.set_playing(true);
        m
    }

    /// Left channel of `frames` frames in blocks of `block`.
    fn run(m: &mut Mixer, frames: usize, block: usize) -> Vec<f32> {
        let mut out = vec![0.0; 2 * frames];
        for b in out.chunks_mut(2 * block) {
            m.render(b);
        }
        out.chunks(2).map(|f| f[0]).collect()
    }

    /// The same note as a live cue drained at the start of a callback.
    fn live() -> Vec<f32> {
        let q = Arc::new(crate::SfxQueue::new());
        q.push(note());
        let mut m = Mixer::new(RATE, q);
        m.dry_hits = true;
        run(&mut m, 12_000, 192)
    }

    #[test]
    fn a_filed_note_sounds_like_a_live_one_on_its_exact_sample() {
        let live = live();
        assert!(live.iter().any(|x| x.abs() > 0.05));
        for block in [1, 48, 192, 960, 1_111] {
            for sure in [false, true] {
                let mut m = mixer();
                let c = m.controls();
                let i = c.bodies().publish(1_111, note(), !sure).unwrap();
                assert!(!sure || c.bodies().confirm(i));
                let out = run(&mut m, 13_111, block);
                assert!(out[..1_111].iter().all(|x| *x == 0.0), "early in blocks of {block}");
                // The high-pass starts from rest either way.
                let off = out[1_111..].iter().zip(&live).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(off < 1e-4, "{off} in blocks of {block}");
                assert_eq!(c.bodies().state(i), State::Playing);
                assert!(c.bodies().confirm(i));
            }
        }
    }

    #[test]
    fn a_note_without_a_hand_on_it_goes_by_in_silence() {
        let mut m = mixer();
        let c = m.controls();
        let i = c.bodies().publish(500, note(), true).unwrap();
        run(&mut m, 480, 48);
        c.bodies().arm(i, false);
        assert!(run(&mut m, 4_800, 48).iter().all(|x| *x == 0.0));
        assert_eq!(c.bodies().state(i), State::Skipped);
        // Too late for this hit: the game has to sound it itself.
        c.bodies().arm(i, true);
        assert!(!c.bodies().confirm(i));
        // Filed behind the mixer's back: never played late.
        let late = c.bodies().publish(600, note(), true).unwrap();
        assert!(c.bodies().confirm(late), "nobody knows yet");
        assert!(run(&mut m, 4_800, 48).iter().all(|x| *x == 0.0));
        assert!(!c.bodies().confirm(late));
    }

    #[test]
    fn a_cancelled_note_stops_within_five_milliseconds_and_never_takes_another_along() {
        let mut m = mixer();
        let c = m.controls();
        let i = c.bodies().publish(0, note(), true).unwrap();
        run(&mut m, 1_440, 48);
        assert!(c.bodies().cancel(i), "it sounds");
        let out = run(&mut m, 4_800, 48);
        assert!(out[1_200..].iter().all(|x| x.abs() < 1e-3));
        assert!(out.windows(2).all(|w| (w[1] - w[0]).abs() < 0.1), "clicks");
        assert_eq!(c.bodies().state(i), State::Free);

        // A freed slot may be filed again while its last note still rings.
        let at = m.frame();
        let i = c.bodies().publish(at, note(), true).unwrap();
        run(&mut m, 480, 48);
        c.bodies().release(i);
        assert_eq!(c.bodies().publish(at + 9_000, note(), true), Some(i));
        assert!(!c.bodies().cancel(i), "this one had not started");
        assert!(run(&mut m, 960, 48).iter().any(|x| x.abs() > 0.02), "cut the wrong note");
    }

    #[test]
    fn notes_and_warnings_share_a_callback_in_order() {
        use crate::mixer::FrameEvent;
        use crate::synth::ObstacleCue;
        let events: Arc<[FrameEvent]> = Arc::from([FrameEvent::obstacle(300, ObstacleCue::Duck), FrameEvent::obstacle(700, ObstacleCue::Duck)]);
        let mut whole = Vec::new();
        for block in [960, 48, 1] {
            let mut m = mixer();
            m.load(events.clone(), 0);
            // Filed out of order, one on a warning's own frame.
            for at in [900, 100, 300, 500] {
                m.controls().bodies().publish(at, note(), true).unwrap();
            }
            let out = run(&mut m, 9_600, block);
            assert!(out[..100].iter().all(|x| *x == 0.0) && out[100..120].iter().any(|x| *x != 0.0));
            assert!((0..4).all(|i| m.controls().bodies().state(i) == State::Playing));
            if whole.is_empty() {
                whole = out;
            } else {
                let off = out.iter().zip(&whole).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(off < 1e-4, "{off} in blocks of {block}");
            }
        }
    }

    #[test]
    fn a_full_table_files_nothing_more() {
        let b = HitBodies::default();
        for k in 0..SLOTS {
            assert_eq!(b.publish(k as i64, note(), true), Some(k));
        }
        assert_eq!(b.publish(99, note(), true), None);
        b.cancel(3);
        assert_eq!(b.publish(99, note(), true), None, "the mixer has not let go of it");
        assert_eq!(b.take_cancelled(|_| ()), 0);
        assert_eq!(b.publish(99, note(), true), Some(3));
    }

    /// The game gives a note up and files another while the mixer is on its
    /// way to it. The new one must wait for its own frame.
    #[test]
    fn a_slot_given_up_under_the_mixer_is_not_filed_again_at_once() {
        let mut m = mixer();
        let c = m.controls();
        let first = c.bodies().publish(1_000, note(), true).unwrap();
        let mut second = None;
        let mut out = vec![0.0; 2 * 1_920];
        // 960 is the last stop before the note: `due` has chosen it by now.
        m.render_block(&mut out, |frame| {
            if frame == 960 {
                assert!(!c.bodies().cancel(first));
                second = c.bodies().publish(5_000, note(), true);
            }
        });
        let second = second.expect("the stop was reached");
        assert!(out.iter().all(|x| *x == 0.0), "rang on the other note's frame");
        assert_eq!(c.bodies().state(second), State::Armed);
        let rest = run(&mut m, 4_800, 192);
        let start = 5_000 - 1_920;
        assert!(rest[..start].iter().all(|x| *x == 0.0));
        assert!(rest[start..start + 20].iter().any(|x| *x != 0.0));
        assert_eq!(c.bodies().state(first), State::Free);
    }

    #[test]
    fn a_note_without_a_voice_counts_as_gone_by() {
        let q = Arc::new(crate::SfxQueue::new());
        let mut m = Mixer::new(RATE, q.clone());
        m.load(Arc::from([]), 0);
        m.set_playing(true);
        // Feedback that gives up none of its voices, in all eight.
        for _ in 0..8 {
            q.push(SfxCmd { sfx: Sfx::Fail, ..note() });
        }
        run(&mut m, 480, 48);
        let c = m.controls();
        let i = c.bodies().publish(960, note(), true).unwrap();
        run(&mut m, 960, 48);
        assert_eq!(c.bodies().state(i), State::Skipped);
        assert!(!c.bodies().confirm(i), "the hit sounds when judged");
    }

    /// The head turns between the filing and the beat.
    #[test]
    fn a_note_sounds_from_where_it_was_last_placed() {
        let mut m = mixer();
        let c = m.controls();
        let i = c.bodies().publish(960, SfxCmd { pan: -0.8, ..note() }, true).unwrap();
        run(&mut m, 480, 48);
        c.bodies().set_pan(i, 0.8);
        let mut out = vec![0.0; 2 * 4_800];
        m.render(&mut out);
        let loud = |ch: usize| out.iter().skip(ch).step_by(2).map(|x| x * x).sum::<f32>();
        assert!(loud(1) > 2.0 * loud(0), "{} {}", loud(0), loud(1));
    }
}
