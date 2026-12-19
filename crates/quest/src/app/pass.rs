//! Map the frame's live and buffered polls onto one pass of the song.
//! The same polls can straddle a practice wrap. Choose the pass in raw
//! presentation time, before applying either calibration offset.

use super::{drawn_frame, Anchor, Cue, Gap, Hand, HandPose, Input, Play, SectionLoop, Shot};

pub(super) struct Polls<'a> {
    pub input: &'a Input<'a>,
    pub head: HandPose,
    pub armed: i64,
    pub input_off: i64,
    pub visual_off: i64,
    /// When A or X went down in this frame's poll, if Overdrive listens.
    pub confirm: Option<i64>,
}

pub(super) enum Pass<'a> {
    Current(Option<&'a SectionLoop>),
    Ending(&'a SectionLoop),
}

impl Polls<'_> {
    pub fn judge(&self, play: &mut Play, gap: &Gap, mut anchor: Anchor, pass: Pass<'_>, cues: &mut Vec<Cue>) {
        let (section, ending) = match pass {
            Pass::Current(section) => (section, false),
            Pass::Ending(l) => {
                // Deck::mark put loop_start at the new origin. Move the
                // origin back one loop so the very same ns map to the tail.
                anchor.origin -= l.loop_end - l.loop_start;
                (Some(l), true)
            }
        };
        let span = section.map(|l| anchor.ns_for_song_frame(l.loop_start)..anchor.ns_for_song_frame(l.loop_end));
        let in_pass = |ns: &i64| span.as_ref().map_or(true, |s| s.contains(ns));
        let corrected = |ns| anchor.song_frame(ns) - self.input_off;
        let input = self.input;
        if self.confirm.is_some() {
            play.press_overdrive(corrected(input.now_ns));
        }
        let mut tail_releases = [None; 2];
        // A later press would clamp an earlier release past the next hold
        // head. Keep each poll separate, in delivery order.
        let mut poll = |ns, display_ns, held, hands: &[HandPose; 2], releases: [Option<i64>; 2], edges: &[Shot], head: &HandPose, confirm: Option<i64>| {
            let inside = in_pass(&ns);
            if !inside && !ending {
                return;
            }
            for s in edges.iter().filter(|s| s.mono_ns > self.armed && in_pass(&s.mono_ns)) {
                let hand = if s.hand == 0 { Hand::Left } else { Hand::Right };
                play.queue_shot(corrected(s.mono_ns), hand, s.pose, input.t);
            }
            let releases = releases.map(|edge| edge.filter(in_pass).map(corrected));
            if !inside {
                // An edge can arrive in a poll from the next count-in.
                // Keep the edge but never infer a release or a dodge from
                // the new pass's hands or head.
                for h in 0..2 {
                    tail_releases[h] = tail_releases[h].or(releases[h]);
                }
                return;
            }
            let frame = corrected(ns);
            let aim_frame = drawn_frame(anchor.song_frame(display_ns), self.visual_off);
            play.hold_input(frame, aim_frame, held, hands, releases);
            play.head_input(frame, aim_frame, head.valid.then_some(head.pos), input.t, cues);
            // App::frame clears the outcomes once before any of these polls.
            // Overdrive is spent at its button's time, within its own poll:
            // a press at this frame would settle the shots of earlier polls
            // that are still to come, and miss their targets.
            let spend = confirm.filter(|ns| *ns > self.armed && in_pass(ns)).map(corrected);
            let press = |play: &mut Play| spend.is_some_and(|at| play.press_overdrive(at.max(play.judge.settled()).min(frame)));
            let charged = play.score.charged();
            if charged {
                press(play);
            }
            play.continue_update(frame, input.t, cues);
            // One of these shots may have filled the charge.
            if !charged && press(play) {
                play.continue_update(frame, input.t, cues);
            }
            play.record_pose(aim_frame, hands, head);
        };
        for p in &gap.polls {
            poll(p.ns, p.display_ns, p.held, &p.hands, p.releases, &gap.shots[p.shots.clone()], &p.head, None);
        }
        poll(input.now_ns, input.display_ns, input.held, &input.hands, input.releases, input.shots, &self.head, None);
        if let Pass::Ending(l) = pass {
            play.finish_section(l.loop_end, tail_releases, input.t, cues);
        }
    }
}
