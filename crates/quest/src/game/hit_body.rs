//! Perfect hits that ring on the beat (`pulsefire_audio::body`).
//!
//! Sounded when judged, a hit note is late by the whole way to the ear: the
//! frame, the audio buffer and the headset. So the note of every target
//! about to fall due is filed with the mixer, armed while a hand that may
//! shoot it is on it. A Perfect keeps that note in place of its own cue.
//! Anything else cuts it and sounds as ever. The click, the haptics and
//! everything drawn stay with the trigger.

use super::{Cue, HandPose, Play};
use pulsefire_audio::body::{HitBodies, State, SLOTS};
use pulsefire_audio::synth::Impact;
use pulsefire_audio::{synth::Sfx, SfxCmd};
use pulsefire_core::chart::{Hand, NoteKind};
use pulsefire_core::geom::Vec3;
use pulsefire_core::judge::{Form, Input, InputKind, Judgement, Part, Role, Target, TargetState};

/// How long before its beat a note is filed. It must cover the way from the
/// mixer to the ear, Bluetooth and INPUT OFFSET included.
const LEAD_SECS: f64 = 0.35;

/// One target's note.
#[derive(Clone, Copy, Debug)]
struct Filed {
    slot: usize,
    id: u32,
    at: i64,
    cmd: SfxCmd,
    /// Where the hit sounds from: the head may turn before it does.
    pos: Vec3,
    /// The hands last seen on it.
    on: Hands,
    /// Judged Perfect, not yet seen to play.
    sure: bool,
}

/// A set of hands, a bit each.
type Hands = u8;

fn bit(h: Hand) -> Hands {
    1 << h as u8
}

/// A note that rang and was cut, until the judge says whether its shot came.
#[derive(Clone, Copy, Debug)]
struct Unshot {
    id: u32,
    at: i64,
    on: Hands,
}

/// What became of the hits that could ring on the beat, over a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Perfects on their beat.
    pub on_beat: u32,
    /// Perfects that sounded when they were judged.
    pub late: u32,
    /// Notes that started and were cut: no Perfect came.
    pub cut: u32,
}

impl Tally {
    pub fn line(self) -> String {
        format!("hit notes on_beat={} late={} cut={}", self.on_beat, self.late, self.cut)
    }
}

#[derive(Debug, Default)]
pub struct HitPlanner {
    filed: Vec<Filed>,
    /// Targets before this index have had their turn.
    next: usize,
    /// The audio stream and request the notes were filed for.
    key: (u32, u32),
    last: i64,
    /// Hands whose last note rang for no shot: they only rest on their
    /// targets. No more notes for them until they shoot something.
    resting: Hands,
    unshot: Vec<Unshot>,
    /// The beat of the last target each hand shot.
    shot: [i64; 2],
    pub tally: Tally,
}

/// What says whether a target is about to be hit.
#[derive(Clone, Copy)]
pub enum Aim<'a> {
    /// Where the hands point. In 1 HAND only one of them shoots.
    Hands(&'a [HandPose; 2], Option<Hand>),
    /// WATCH knows the shots to come.
    Recorded(&'a [Input]),
}

/// One frame of a run: judged up to song frame `now`.
pub struct Frame<'a> {
    pub key: (u32, u32),
    pub now: i64,
    pub aim: Aim<'a>,
    /// HIT VOLUME.
    pub gain: f32,
}

impl HitPlanner {
    pub fn new() -> Self {
        HitPlanner { filed: Vec::with_capacity(SLOTS), unshot: Vec::with_capacity(SLOTS), ..Default::default() }
    }

    /// Perfects judged before their beat, still to ring on it.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.filed.iter().filter(|f| f.sure).count()
    }

    /// Nothing is played, or not for now: forget every note. A Perfect still
    /// waiting for its beat sounds at once instead.
    pub fn clear(&mut self, bodies: Option<&HitBodies>, cues: &mut Vec<Cue>) {
        for f in self.filed.drain(..) {
            let sounds = f.sure && bodies.is_some_and(|b| b.state(f.slot) == State::Playing);
            if let Some(b) = bodies {
                if sounds {
                    b.release(f.slot);
                } else {
                    b.cancel(f.slot);
                }
            }
            if f.sure {
                self.tally.on_beat += u32::from(sounds);
                self.tally.late += u32::from(!sounds);
                if !sounds {
                    cues.push(Cue::Sfx(f.cmd));
                }
            }
        }
        self.next = 0;
        self.resting = 0;
        self.unshot.clear();
        self.shot = [i64::MIN; 2];
    }

    /// Note `u` rang for no shot at all: the hands on it only rest there. One
    /// that has shot its half of a twin, or a later target, does not.
    fn rest(&mut self, u: Unshot) {
        for h in [Hand::Left, Hand::Right] {
            if u.on & bit(h) != 0 && self.shot[h as usize] < u.at {
                self.resting |= bit(h);
            }
        }
    }

    /// Settle the notes of this frame's outcomes, taking the cue of each
    /// Perfect that rings on its beat out of `cues[from..]`. Then aim and
    /// file the ones to come.
    pub fn update(&mut self, bodies: &HitBodies, play: &Play, frame: &Frame, cues: &mut Vec<Cue>, from: usize) {
        let now = frame.now;
        // Another stream, a resume, or the next pass of a section. The
        // smoothed clock may step back a little, which is none of these.
        let wrapped = now < self.last - i64::from(play.rate) / 4;
        if self.key != frame.key || wrapped || play.score.failed {
            self.clear(Some(bodies), cues);
            self.key = frame.key;
        }
        self.last = now;
        if play.score.failed {
            return;
        }
        for o in play.outcomes.iter().filter(|o| matches!(o.part, Part::Note | Part::TwinHalf | Part::Pip(_))) {
            let perfect = o.judgement == Judgement::Perfect;
            if o.part != Part::TwinHalf && matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good) {
                bodies.earn(o.target_frame);
            }
            if let Some(h) = o.hand {
                self.resting &= !bit(h);
                self.shot[h as usize] = self.shot[h as usize].max(o.target_frame);
            }
            // The verdict on a note already cut: late, or never shot.
            if let Some(k) = self.unshot.iter().position(|u| Some(u.id) == o.note_id && u.at == o.target_frame) {
                if o.part != Part::TwinHalf {
                    let u = self.unshot.swap_remove(k);
                    if o.judgement == Judgement::Miss {
                        self.rest(u);
                    }
                }
            }
            if o.part == Part::TwinHalf && perfect {
                // The chord of the pair may sound already. Its first half
                // then needs no sound of its own.
                let sounds = |f: &Filed| Some(f.id) == o.note_id && f.at == o.target_frame && bodies.state(f.slot) == State::Playing;
                if self.filed.iter().any(sounds) {
                    take(cues, from, Sfx::HitGreat, o.note_id);
                }
                continue;
            }
            let Some(k) = self.filed.iter().position(|f| Some(f.id) == o.note_id && f.at == o.target_frame && !f.sure) else {
                let scheduled = o.part != Part::TwinHalf && o.note_id.is_some();
                self.tally.late += u32::from(perfect && scheduled);
                continue;
            };
            let f = &mut self.filed[k];
            if perfect && bodies.confirm(f.slot) {
                f.sure = true;
                take(cues, from, Sfx::HitPerfect, o.note_id);
            } else {
                self.tally.late += u32::from(perfect);
                let cut = bodies.cancel(f.slot);
                self.tally.cut += u32::from(cut);
                let f = self.filed.swap_remove(k);
                if cut && o.judgement == Judgement::Miss {
                    self.rest(Unshot { id: f.id, at: f.at, on: f.on });
                }
            }
        }
        let (tally, unshot, resting) = (&mut self.tally, &mut self.unshot, self.resting);
        self.filed.retain_mut(|f| {
            if f.sure {
                match bodies.state(f.slot) {
                    State::Playing => {
                        tally.on_beat += 1;
                        bodies.release(f.slot);
                    }
                    // Judged in the same instant as the mixer passed it by.
                    State::Skipped => {
                        tally.late += 1;
                        bodies.release(f.slot);
                        cues.push(Cue::Sfx(f.cmd));
                    }
                    _ => return true,
                }
                return false;
            }
            if now > f.at + play.judge.windows.perfect {
                let cut = bodies.cancel(f.slot);
                tally.cut += u32::from(cut);
                if cut && unshot.len() < SLOTS {
                    unshot.push(Unshot { id: f.id, at: f.at, on: f.on });
                }
                return false;
            }
            // Once it has started, its hands are settled and so is its place.
            if bodies.state(f.slot).waiting() {
                let on = play.aimed(f.id, f.at, frame, resting);
                bodies.arm(f.slot, on != 0);
                if on != 0 {
                    f.on = on;
                }
                f.cmd.pan = play.listener.pan(f.pos);
                bodies.set_pan(f.slot, f.cmd.pan);
            }
            true
        });
        let lead = (LEAD_SECS * f64::from(play.rate)) as i64;
        self.next = self.next.max(play.judge.visible_range(now).start);
        while let Some(t) = play.judge.targets().get(self.next).filter(|t| t.frame <= now + lead) {
            if frame.gain > 0.0 && t.frame > now && play.judge.state(self.next) == TargetState::Pending && t.kind != NoteKind::Mine && !second_half(t) {
                let pos = play.heard_at(t);
                let cmd = play.perfect_note(self.next, pos);
                let on = play.aimed(t.id, t.frame, frame, self.resting);
                let Some(slot) = bodies.publish(t.frame, SfxCmd { gain: cmd.gain * frame.gain, ..cmd }, on != 0) else { break };
                self.filed.push(Filed { slot, id: t.id, at: t.frame, cmd, pos, on, sure: false });
            }
            self.next += 1;
        }
    }
}

/// A twin rings once, filed with its first half.
fn second_half(t: &Target) -> bool {
    matches!(t.role, Role::TwinHalf { .. }) && t.sub > 0
}

/// Takes note `id`'s cue `sfx` out of `cues[from..]`.
fn take(cues: &mut Vec<Cue>, from: usize, sfx: Sfx, id: Option<u32>) {
    let same = |c: &Cue| matches!(c, Cue::Sfx(s) if s.sfx == sfx && id.is_some_and(|id| Sfx::hit_seed(s.variant) == Sfx::hit_seed(id)));
    if let Some(i) = cues[from..].iter().position(same) {
        cues.remove(from + i);
    }
}

impl Play {
    /// Where a hit on `t` is heard from on its beat: a twin's chord from
    /// between its halves.
    fn heard_at(&self, t: &Target) -> Vec3 {
        let pos = self.judge.position(t, t.frame);
        match t.role {
            Role::TwinHalf { partner } => (pos + self.judge.position(&self.judge.targets()[partner], t.frame)) * 0.5,
            _ => pos,
        }
    }

    /// The cue `feedback_at` gives target `i`, at `pos`, for a Perfect.
    fn perfect_note(&self, i: usize, pos: Vec3) -> SfxCmd {
        let t = &self.judge.targets()[i];
        let tuned = self.hit_notes.as_ref().and_then(|n| n.at(t.frame)).map_or(Sfx::hit_seed(t.id), |n| Sfx::tuned_variant(n, t.id));
        let impact = match (t.form, t.role) {
            (_, Role::TwinHalf { .. }) => Impact::TwinPair,
            (Form::Armour { left: 0 }, _) => Impact::Core,
            (Form::Armour { .. }, _) => Impact::Plate,
            (Form::Shard { .. }, _) => Impact::Shard,
            (Form::Plain, Role::Pip(k)) if k % 2 == 1 => Impact::PipOdd,
            (Form::Plain, Role::Pip(_)) => Impact::PipEven,
            _ => Impact::Plain,
        };
        SfxCmd {
            sfx: Sfx::HitPerfect,
            pan: self.listener.pan(pos),
            gain: if matches!(t.role, Role::Pip(_)) { 0.5 } else { 0.7 },
            variant: Sfx::at_tier(impact.variant(tuned), self.tier()),
        }
    }

    /// The hands that may shoot note `id`'s target at song frame `at` and
    /// point where it will be, without those `resting`. A twin needs one on
    /// each half, or it has none.
    fn aimed(&self, id: u32, at: i64, frame: &Frame, resting: Hands) -> Hands {
        let targets = self.judge.targets();
        let first = targets.partition_point(|t| t.frame < at);
        let due = targets[first..].iter().enumerate().take_while(|(_, t)| t.frame == at).filter(|(_, t)| t.id == id);
        // A half already shot needs no hand on it any more.
        due.filter(|(i, _)| self.judge.state(first + i) == TargetState::Pending).try_fold(0, |all, (_, t)| {
            let on = self.aimed_at(t, frame) & !resting;
            (on != 0).then_some(all | on)
        }).unwrap_or(0)
    }

    fn aimed_at(&self, t: &Target, frame: &Frame) -> Hands {
        let r = self.judge.hit_radius(t);
        let (hands, only) = match frame.aim {
            Aim::Hands(hands, only) => (hands, only),
            Aim::Recorded(inputs) => {
                let window = self.judge.windows.perfect;
                return inputs.iter().take_while(|i| i.frame <= t.frame + window).filter(|i| {
                    i.kind == InputKind::Press && i.frame >= t.frame - window && t.kind.accepts(i.hand)
                        && super::ray_sphere(i.ray, self.judge.position(t, i.frame), r).is_some()
                }).fold(0, |on, i| on | bit(i.hand));
            }
        };
        let c = self.judge.position(t, t.frame);
        [Hand::Left, Hand::Right].into_iter().filter(|&hand| {
            let pose = &hands[hand as usize];
            let busy = self.judge.active_hold(hand).is_some_and(|h| self.judge.holds()[h].end > t.frame);
            pose.valid && !busy && t.kind.accepts(hand) && only.is_none_or(|h| h == hand) && {
                let ray = super::Ray { origin: super::v(pose.pos), dir: super::v(pose.forward()) };
                super::ray_sphere(ray, c, r).is_some()
            }
        }).fold(0, |on, hand| on | bit(hand))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::chart::Chart;

    #[test]
    fn a_clock_that_steps_back_keeps_its_notes_and_a_wrap_drops_them() {
        let chart = Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 960 1 any d2").unwrap();
        let play = Play::new(&chart, 48_000, [0.0, 1.6, 0.0]);
        let (bodies, mut hits, mut cues) = (HitBodies::default(), HitPlanner::new(), Vec::new());
        let hands = [HandPose { pos: [0.0; 3], rot: super::super::QUAT_ID, valid: false }; 2];
        let mut at = |now, filed| {
            let frame = Frame { key: (1, 1), now, aim: Aim::Hands(&hands, None), gain: 1.0 };
            hits.update(&bodies, &play, &frame, &mut cues, 0);
            assert_eq!((0..SLOTS).any(|i| bodies.state(i).waiting()), filed, "at {now}");
        };
        // The beat is at frame 48 000, filed 16 800 ahead.
        at(30_000, false);
        at(40_000, true);
        at(39_900, true);
        at(5_000, false);
        // The next pass files it again.
        at(40_000, true);
    }

    #[test]
    fn a_hit_of_any_grade_earns_its_note_of_the_tune_and_a_miss_does_not() {
        use super::super::{a, math, v};
        let chart = Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 960 1 any d2").unwrap();
        let head = [0.0, 1.6, 0.0];
        let windows = Play::new(&chart, 48_000, head).judge.windows;
        for (late, earned) in [(Some(0), true), (Some(windows.perfect + 48), true), (Some(windows.great + 48), true), (None, false)] {
            let mut play = Play::new(&chart, 48_000, head);
            let (bodies, mut hits, mut cues) = (HitBodies::default(), HitPlanner::new(), Vec::new());
            let t = play.judge.targets()[0];
            let pose = HandPose { pos: head, rot: math::quat_look(a(play.judge.position(&t, t.frame) - v(head))), valid: true };
            for now in (t.frame - 9_600..t.frame + 24_000).step_by(480) {
                if let Some(at) = late.map(|l| t.frame + l).filter(|at| (now - 480..now).contains(at)) {
                    play.shoot(at, Hand::Left, pose, 0.0, &mut cues);
                }
                play.update(now, 0.0, &mut cues);
                let frame = Frame { key: (1, 1), now, aim: Aim::Hands(&[pose; 2], None), gain: 1.0 };
                hits.update(&bodies, &play, &frame, &mut cues, 0);
            }
            assert_eq!(bodies.earned(t.frame), earned, "{late:?}");
        }
    }
}
