//! One press per hand per frame. Only a successful enqueue replaces
//! the normal shot cue. The grade and haptics still go through App.
use super::*;
use crate::input_poll::Press;

#[derive(Default)]
pub struct EarlyClicks([bool; 2]);

impl EarlyClicks {
    pub fn consumed(&mut self, cmd: SfxCmd) -> bool {
        cmd.sfx == Sfx::Shot && std::mem::take(&mut self.0[usize::from(cmd.pan > 0.0)])
    }
}

impl App {
    pub fn early_clicks(
        &self,
        presses: [Option<Press>; 2],
        menu: bool,
        clock: Option<(Anchor, u32)>,
        mut play: impl FnMut(SfxCmd) -> bool,
    ) -> EarlyClicks {
        EarlyClicks([0, 1].map(|hand| {
            let Some(p) = presses[hand] else { return false };
            if p.clicked {
                return true;
            }
            if menu || !self.shot_live() {
                return false;
            }
            let run = self.run.as_ref().unwrap();
            let ns = p.mono_ns();
            if run.gap.armed_ns.is_none_or(|armed| ns <= armed) {
                return false;
            }
            // Match trigger_feedback's timbre even on the first missing anchor.
            let seed = clock.filter(|(_, g)| *g == run.gen).map_or(ns, |(a, _)| {
                a.song_frame(ns) - self.ms_frames(self.fe.profile.settings.get(Key::InputOffset))
            });
            play(game::shot_click(hand, seed))
        }))
    }
}
