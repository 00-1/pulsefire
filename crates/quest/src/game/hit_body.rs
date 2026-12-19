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
use pulsefire_core::judge::{Form, Input, InputKind, Judgement, Part, Role, TargetState};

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
    /// Judged Perfect, not yet seen to play.
    sure: bool,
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
        HitPlanner { filed: Vec::with_capacity(SLOTS), ..Default::default() }
    }

    /// Nothing is played, or not for now: forget every note.
    pub fn clear(&mut self, bodies: Option<&HitBodies>) {
        for f in self.filed.drain(..) {
            if let Some(b) = bodies {
                b.cancel(f.slot);
            }
        }
        self.next = 0;
    }

    /// Settle the notes of this frame's outcomes, taking the cue of each
    /// Perfect that rings on its beat out of `cues[from..]`. Then aim and
    /// file the ones to come.
    pub fn update(&mut self, bodies: &HitBodies, play: &Play, frame: &Frame, cues: &mut Vec<Cue>, from: usize) {
        let now = frame.now;
        // Another stream, a resume, or the next pass of a section.
        if self.key != frame.key || now < self.last || play.score.failed {
            self.clear(Some(bodies));
            self.key = frame.key;
        }
        self.last = now;
        if play.score.failed {
            return;
        }
        for o in play.outcomes.iter().filter(|o| matches!(o.part, Part::Note | Part::Pip(_))) {
            let perfect = o.judgement == Judgement::Perfect;
            let Some(k) = self.filed.iter().position(|f| Some(f.id) == o.note_id && f.at == o.target_frame && !f.sure) else {
                let scheduled = play.judge.targets().iter().any(|t| Some(t.id) == o.note_id && t.frame == o.target_frame && eligible(t.kind, t.role));
                self.tally.late += u32::from(perfect && scheduled);
                continue;
            };
            let f = &mut self.filed[k];
            if perfect && bodies.confirm(f.slot) {
                f.sure = true;
                let same = |c: &Cue| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::HitPerfect && s.variant == f.cmd.variant);
                if let Some(i) = cues[from..].iter().position(same) {
                    cues.remove(from + i);
                }
            } else {
                self.tally.late += u32::from(perfect);
                self.tally.cut += u32::from(bodies.cancel(f.slot));
                self.filed.swap_remove(k);
            }
        }
        let tally = &mut self.tally;
        self.filed.retain(|f| {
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
                tally.cut += u32::from(bodies.cancel(f.slot));
                return false;
            }
            bodies.arm(f.slot, play.aimed(f.id, f.at, frame));
            true
        });
        let lead = (LEAD_SECS * f64::from(play.rate)) as i64;
        self.next = self.next.max(play.judge.visible_range(now).start);
        while let Some(t) = play.judge.targets().get(self.next).filter(|t| t.frame <= now + lead) {
            if frame.gain > 0.0 && t.frame > now && play.judge.state(self.next) == TargetState::Pending && eligible(t.kind, t.role) {
                let cmd = play.perfect_note(self.next);
                let aimed = play.aimed(t.id, t.frame, frame);
                let Some(slot) = bodies.publish(t.frame, SfxCmd { gain: cmd.gain * frame.gain, ..cmd }, aimed) else { break };
                self.filed.push(Filed { slot, id: t.id, at: t.frame, cmd, sure: false });
            }
            self.next += 1;
        }
    }
}

/// Mines are silent when all goes well, and a twin's note waits for both hands.
fn eligible(kind: NoteKind, role: Role) -> bool {
    kind != NoteKind::Mine && !matches!(role, Role::TwinHalf { .. })
}

impl Play {
    /// The cue `feedback_at` gives target `i` for a Perfect.
    fn perfect_note(&self, i: usize) -> SfxCmd {
        let t = &self.judge.targets()[i];
        let tuned = self.hit_notes.as_ref().and_then(|n| n.at(t.frame)).map_or(Sfx::hit_seed(t.id), |n| Sfx::tuned_variant(n, t.id));
        let impact = match (t.form, t.role) {
            (Form::Armour { left: 0 }, _) => Impact::Core,
            (Form::Armour { .. }, _) => Impact::Plate,
            (Form::Shard { .. }, _) => Impact::Shard,
            (Form::Plain, Role::Pip(k)) if k % 2 == 1 => Impact::PipOdd,
            (Form::Plain, Role::Pip(_)) => Impact::PipEven,
            _ => Impact::Plain,
        };
        SfxCmd {
            sfx: Sfx::HitPerfect,
            pan: self.listener.pan(self.judge.position(t, t.frame)),
            gain: if matches!(t.role, Role::Pip(_)) { 0.5 } else { 0.7 },
            variant: impact.variant(tuned),
        }
    }

    /// Whether a hand that may shoot the target of note `id` at song frame
    /// `at` points where it will be.
    fn aimed(&self, id: u32, at: i64, frame: &Frame) -> bool {
        let targets = self.judge.targets();
        let first = targets.partition_point(|t| t.frame < at);
        let Some(t) = targets[first..].iter().take_while(|t| t.frame == at).find(|t| t.id == id) else { return false };
        let r = self.judge.hit_radius(t);
        let (hands, only) = match frame.aim {
            Aim::Hands(hands, only) => (hands, only),
            Aim::Recorded(inputs) => {
                let window = self.judge.windows.perfect;
                return inputs.iter().take_while(|i| i.frame <= at + window).any(|i| {
                    i.kind == InputKind::Press && i.frame >= at - window && t.kind.accepts(i.hand)
                        && super::ray_sphere(i.ray, self.judge.position(t, i.frame), r).is_some()
                });
            }
        };
        let c = self.judge.position(t, at);
        [Hand::Left, Hand::Right].into_iter().any(|hand| {
            let pose = &hands[hand as usize];
            let busy = self.judge.active_hold(hand).is_some_and(|h| self.judge.holds()[h].end > at);
            pose.valid && !busy && t.kind.accepts(hand) && only.is_none_or(|h| h == hand) && {
                let ray = super::Ray { origin: super::v(pose.pos), dir: super::v(pose.forward()) };
                super::ray_sphere(ray, c, r).is_some()
            }
        })
    }
}
