//! Buffer display-time aim until trigger edges have had time to arrive.

use super::{v, HandPose, Play};
use pulsefire_core::chart::Hand;
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::{Input, InputKind};

/// Aim samples buffered per hand. Samples are stamped at the display frame
/// plus the visual offset and drained at the poll frame minus the input
/// offset and `late_grace`, so the queue spans display lead + input offset
/// + visual offset + 50 ms: up to ~500 ms (+250 / +150 ms offsets), 60 polls
/// at 120 Hz. Calibrated offsets nearly cancel out on a late audio output.
const AIM_QUEUE: usize = 64;

/// Held-trigger aim rays per hand with the song frame they were sampled at,
/// oldest first. Fixed size: never allocates on the XR thread.
#[derive(Clone, Copy)]
pub(super) struct AimQueue {
    buf: [(i64, Ray); AIM_QUEUE],
    len: usize,
}

impl Default for AimQueue {
    fn default() -> Self {
        AimQueue { buf: [(0, Ray { origin: Vec3::ZERO, dir: Vec3::ZERO }); AIM_QUEUE], len: 0 }
    }
}

impl AimQueue {
    fn keep_through(&mut self, frame: i64) {
        if self.len > 0 && frame < self.buf[self.len - 1].0 {
            self.len = self.buf[..self.len].partition_point(|&(f, _)| f <= frame);
        }
    }

    pub(super) fn push(&mut self, frame: i64, ray: Ray) {
        // After a clock correction the first remapped poll can overlap
        // queued predictions. Earlier, still-undelivered aim stays valid.
        if self.len > 0 && frame < self.buf[self.len - 1].0 {
            self.len = self.buf[..self.len].partition_point(|&(f, _)| f < frame);
        }
        if self.len == AIM_QUEUE {
            // Full: replace the newest sample. Dropping the oldest would drop
            // the next one due every poll, and none would ever be judged.
            self.len -= 1;
        }
        self.buf[self.len] = (frame, ray);
        self.len += 1;
    }

    /// Remove and return (via `out`) every sample at or before `upto`.
    pub(super) fn drain_to(&mut self, upto: i64, hand: Hand, kind: InputKind, out: &mut Vec<Input>) {
        let n = self.buf[..self.len].iter().take_while(|s| s.0 <= upto).count();
        for &(frame, ray) in &self.buf[..n] {
            out.push(Input { frame, hand, kind, ray });
        }
        self.buf.copy_within(n..self.len, 0);
        self.len -= n;
    }
}

impl Play {
    /// A press during the count-in reacquires a paused hold. Keep its last
    /// trigger state so an empty hand at re-entry still releases the hold.
    pub(crate) fn resume_holds(&mut self, from: i64) {
        self.regrip_until = [i64::MIN; 2];
        self.awaiting_regrip = [false; 2];
        for hand in [Hand::Left, Hand::Right] {
            if let Some(i) = self.judge.active_hold(hand) {
                if self.judge.holds()[i].state == (super::HoldState::Active { hand, released: false }) {
                    let h = hand as usize;
                    self.regrip_until[h] = from;
                    self.awaiting_regrip[h] = true;
                    // Keep pending history, discard display predictions from
                    // the old timeline beyond the point we are resuming.
                    self.aims[h].keep_through(from);
                }
            }
        }
    }

    /// Per-frame hold input: trigger state and release edges (song frames,
    /// when the runtime reported one) polled at song frame `now`, and each
    /// hand's aim at `aim_frame`, the frame the hold cursor is drawn at for
    /// the display time the hands were located at. Releases without an edge
    /// time are stamped `late_grace` before `now`, and aim samples wait until
    /// `now - late_grace` reaches them, so neither overtakes a trigger edge
    /// still in flight. Each aim sample keeps its own frame: the judge
    /// compares it with the cursor as drawn when the hand was there (a player
    /// tracking a fast hold exactly never leaves the tube). Call after
    /// `shoot` and before `update` each frame.
    pub fn hold_input(&mut self, now: i64, aim_frame: i64, held: [bool; 2], hands: &[HandPose; 2], releases: [Option<i64>; 2]) {
        let due = now - self.judge.windows.late_grace;
        for (h, hp) in hands.iter().enumerate() {
            let cut = self.regrip_until[h];
            let ray = Ray { origin: v(hp.pos), dir: v(hp.forward()) };
            if now < cut {
                // The bead may already be past the pause point. Keep its
                // new trail until the trigger clock catches up. Letting go
                // in the count-in abandons only this attempt, never the
                // held state or undelivered samples through the pause.
                if self.awaiting_regrip[h] {
                    if !held[h] || aim_frame <= cut {
                        self.aims[h].keep_through(cut);
                    } else if hp.valid {
                        self.aims[h].push(aim_frame, ray);
                    }
                }
                continue;
            }
            let hand = if h == 0 { Hand::Left } else { Hand::Right };
            let active = self.judge.active_hold(hand).is_some();
            // With no edge, an empty hand on the first poll missed the
            // regrip at the cut, even if a stall skipped a whole tick.
            // Later inferred edges may lag the poll but never predate
            // re-entry. A real release keeps its timestamp.
            let inferred = if std::mem::take(&mut self.awaiting_regrip[h]) {
                cut
            } else {
                due.max(cut)
            };
            let release = releases[h]
                .filter(|&edge| edge >= cut && (self.was_held[h] || active))
                .or_else(|| (self.was_held[h] && !held[h]).then_some(inferred))
                // Even a tap shorter than the stamp lag releases after its press.
                .map(|frame| frame.max(self.last_press[h].saturating_add(1)));
            match release {
                Some(frame) => {
                    // Samples from before the release still count; none after it.
                    self.aims[h].drain_to(frame, hand, InputKind::Aim, &mut self.pending);
                    self.aims[h].len = 0;
                    self.pending.push(Input { frame, hand, kind: InputKind::Release, ray });
                }
                None => {
                    // A delayed display can still show the count-in after
                    // trigger re-entry. Backdating this ray would replace
                    // pending pre-pause aim and could start a break there.
                    if held[h] && active && hp.valid && aim_frame >= cut {
                        self.aims[h].push(aim_frame, ray);
                    }
                    self.aims[h].drain_to(due, hand, InputKind::Aim, &mut self.pending);
                }
            }
            self.was_held[h] = held[h];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backward_correction_keeps_the_start_and_end_of_an_excursion() {
        use pulsefire_core::chart::Chart;
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong t\nseed 1\ndifficulty normal\nppq 480\ntempo 0 120\nhold 960 1 R d2 dur=960 path=d2>f2\n",
        ).unwrap();
        for recover in [true, false] {
            let mut p = Play::new(&chart, 48_000, [0.0, 1.6, 0.0]);
            let mut cues = Vec::new();
            let start = p.judge.holds()[0].start;
            let look = |v: Vec3| HandPose {
                pos: [0.0, 1.6, 0.0],
                rot: crate::math::quat_look([v.x, v.y - 1.6, v.z]),
                valid: true,
            };
            let head = look(p.judge.hold_cursor(&p.judge.holds()[0], start));
            p.shoot(start, Hand::Right, head, 0.0, &mut cues);
            p.update(start, 0.0, &mut cues);
            // Display leads by 200 ms. When the clock moves back 30 ms,
            // aim through +320 ms has reached the judge. The return at
            // +390 (or the slip at +350) must survive in the queue.
            for (poll, ms) in (210..=570).step_by(10).chain((550..=1300).step_by(10)).enumerate() {
                let shown = start + ms * 48;
                let now = shown - 200 * 48;
                let outside = if recover { (300..390).contains(&ms) } else { (350..550).contains(&ms) };
                let pose = if outside {
                    look(Vec3 { x: 7.0, y: 1.6, z: 0.0 })
                } else {
                    look(p.judge.hold_cursor(&p.judge.holds()[0], shown))
                };
                p.hold_input(now, shown, [false, true], &[HandPose::default(), pose], [None; 2]);
                p.update(now, poll as f64 / 100.0, &mut cues);
            }
            let (back, _) = p.replay.play_back(&chart).unwrap();
            assert_eq!(p.score.holds_broken, u32::from(!recover));
            assert_eq!((back.holds_broken, back.score), (p.score.holds_broken, p.score.score));
            let aims = p.replay.inputs.iter().filter(|e| e.kind == InputKind::Aim);
            assert_eq!(aims.filter(|e| e.frame == start + 550 * 48).count(), 1);
        }
    }

    #[test]
    fn aim_queue_keeps_draining_when_the_offsets_exceed_its_span() {
        let ray = |x: f32| Ray { origin: Vec3 { x, y: 0.0, z: 0.0 }, dir: Vec3 { x: 0.0, y: 0.0, z: -1.0 } };
        // Within capacity: 350 ms between stamp and drain at 120 Hz (400 frames a poll).
        let (step, lag) = (400i64, 350 * 48);
        let mut q = AimQueue::default();
        let mut out = Vec::new();
        for k in 0..300i64 {
            q.push(k * step, ray(k as f32));
            q.drain_to(k * step - lag, Hand::Left, InputKind::Aim, &mut out);
        }
        assert!(q.len <= AIM_QUEUE);
        let frames: Vec<i64> = out.iter().map(|i| i.frame).collect();
        // Every sample due by the end was judged, in order.
        let due = (0..300i64).filter(|k| k * step <= 299 * step - lag).count();
        assert_eq!(frames.len(), due, "{} of {due}", frames.len());
        assert!(frames.windows(2).all(|w| w[0] < w[1]));
        // Past capacity (4x the span): still flowing, newest replaced.
        let mut q = AimQueue::default();
        out.clear();
        for k in 0..1000i64 {
            q.push(k * step, ray(k as f32));
            q.drain_to(k * step - 4 * AIM_QUEUE as i64 * step, Hand::Left, InputKind::Aim, &mut out);
        }
        // 64 slots over a 256-poll span: about one sample in four, never none.
        assert!(out.len() > 100, "{}", out.len());
        assert!(out.windows(2).all(|w| w[0].frame < w[1].frame));
        assert_eq!(out[0].frame, 0, "the oldest sample is judged");
    }
}
