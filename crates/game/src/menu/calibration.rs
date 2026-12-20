//! Host callbacks for tap calibration and the verification round.

use super::{Act, CalCommand, Command, FrontEnd, Screen, Step};
use crate::calib::VerifyResult;

impl FrontEnd {
    fn calibration_step(&self) -> Option<&Step> {
        let cal = self.cal.as_ref()?;
        (self.screen == Screen::Calibrate).then_some(&cal.step)
    }

    fn stop_calibration_stream(&mut self, cmds: &mut Vec<Command>) {
        cmds.push(Command::Calibration(CalCommand::Stop));
        self.dirty = true;
    }

    /// Shows the CALIBRATE entry; the host must then handle
    /// `Command::Calibration` and call `calibration_frame` / `calibration_tap`.
    pub fn set_calibration_enabled(&mut self, on: bool, audio_rate: u32) {
        self.calibration_enabled = on;
        self.rate = audio_rate;
        self.dirty = true;
    }

    /// True while the host runs calibration step 3 (draw gameplay, judge
    /// shots with the current offsets, no menu panel).
    pub fn verifying(&self) -> bool {
        matches!(self.calibration_step(), Some(Step::Verifying))
    }

    /// Host: step 3 ended (every target judged). Stops the stream.
    pub fn verify_finished(&mut self, result: VerifyResult, cmds: &mut Vec<Command>) {
        if !self.verifying() {
            return;
        }
        if let Some(c) = &mut self.cal {
            c.step = Step::VerifyReview { result, shifted: false };
        }
        self.stop_calibration_stream(cmds);
    }

    /// True while trigger edges should go to `calibration_tap`.
    pub fn calibration_running(&self) -> bool {
        matches!(self.calibration_step(), Some(Step::Running(_)))
    }

    /// Song frames of the running step's clicks (tools).
    pub fn calibration_stimuli(&self) -> Vec<i64> {
        match self.calibration_step() {
            Some(Step::Running(s)) => s.stimuli().collect(),
            _ => Vec::new(),
        }
    }

    /// Song frames of the running step's clicks.
    pub fn calibration_clicks(&self) -> impl Iterator<Item = i64> + '_ {
        let session = match self.calibration_step() {
            Some(Step::Running(s)) => Some(s),
            _ => None,
        };
        session.into_iter().flat_map(|s| s.stimuli())
    }

    /// Host, every frame on the calibration screen: song frame at the audio
    /// clock and at the predicted display time (None without a clock).
    pub fn calibration_frame(&mut self, now: Option<i64>, display: Option<i64>, cmds: &mut Vec<Command>) {
        if self.screen == Screen::Calibrate && self.cal.as_mut().is_some_and(|c| c.frame(now, display)) {
            self.stop_calibration_stream(cmds);
            self.plan_steady_taps();
        }
        self.keep_syncing(cmds);
    }

    /// Host: a trigger edge at song frame `frame` during a running step.
    /// Returns true if it counted as a tap.
    pub fn calibration_tap(&mut self, frame: i64) -> bool {
        let t = self.t;
        self.screen == Screen::Calibrate && self.cal.as_mut().is_some_and(|c| c.tap(frame, t))
    }

    /// Discard an interrupted timing sample set. Returning to the title
    /// also persists any offset already accepted in the previous step.
    pub fn interrupt_calibration(&mut self, cmds: &mut Vec<Command>) {
        if self.calibration_running() {
            // Not the player's B/Y: the clicks may be offered again.
            let declined = self.clicks_declined;
            self.activate_quiet(Act::Back, cmds);
            self.clicks_declined = declined;
        } else if self.syncing() {
            // The taps are accepted already: offer step 2 again.
            self.pause_sync();
            self.stop_calibration_stream(cmds);
        } else if self.verifying() {
            // Offsets from steps 1-2 are already live; offer step 3 again.
            if let Some(c) = &mut self.cal {
                c.step = Step::VerifyIntro;
            }
            self.stop_calibration_stream(cmds);
        }
    }
}
