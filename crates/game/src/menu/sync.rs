//! Calibration step 2 (GAME_DESIGN §7): a ring closes on every click, and
//! the player moves the picture in 2 ms steps until the two meet. Tapping to
//! silent flashes, as it was before, measured the player's anticipation.

use super::guide::LATE_OUTPUT_MS;
use super::*;

/// Middle of the ring on the panel, and its frame's side.
const RING_Y: f32 = 0.13;
const FRAME: f32 = 0.16;
/// Side of the ring as it starts to close.
const OPEN: f32 = 0.38;
const LINE: f32 = 0.012;

/// Four bars round a square of this side: (x, y, w, h).
fn bars(side: f32) -> [(f32, f32, f32, f32); 4] {
    let at = (side - LINE) / 2.0;
    [(0.0, at, side, LINE), (0.0, -at, side, LINE), (-at, 0.0, LINE, side), (at, 0.0, LINE, side)]
}

impl FrontEnd {
    /// Step 2's clicks are playing.
    pub fn syncing(&self) -> bool {
        self.sync_offset().is_some()
    }

    /// The offset tried in a running step 2, ms.
    pub fn sync_offset(&self) -> Option<i32> {
        match self.cal.as_ref().map(|c| &c.step) {
            Some(Step::Sync { visual, playing: true }) if self.screen == Screen::Calibrate => Some(*visual),
            _ => None,
        }
    }

    /// ACCEPT on the taps: INPUT is measured, and step 2 starts by itself.
    pub(super) fn accept_taps(&mut self, median_ms: f32, cmds: &mut Vec<Command>) {
        let s = &mut self.profile.settings;
        let was = s.get(Key::InputOffset);
        let input = s.set(Key::InputOffset, median_ms.round() as i32);
        cmds.push(Command::SettingChanged(Key::InputOffset));
        // Where the picture starts from. A new output changes only how late
        // the sound is, and with nothing set a late one holds it back.
        let start = if self.profile.calibrated {
            self.profile.route_guess.map(|_| s.get(Key::VisualOffset) + was - input)
        } else {
            (input.abs() > LATE_OUTPUT_MS && s.get(Key::VisualOffset) == 0).then_some(-input)
        };
        if let Some(v) = start {
            s.set(Key::VisualOffset, v);
            cmds.push(Command::SettingChanged(Key::VisualOffset));
        }
        let visual = s.get(Key::VisualOffset);
        if let Some(c) = &mut self.cal {
            cmds.push(Command::Calibration(c.start_sync(visual)));
        }
        self.settings_dirty = true;
        self.dirty = true;
    }

    /// ACCEPT on the ring: VISUAL is what the player found.
    pub(super) fn accept_sync(&mut self, cmds: &mut Vec<Command>) {
        let Some(visual) = self.sync_offset() else { return };
        self.profile.settings.set(Key::VisualOffset, visual);
        self.profile.calibrated = true;
        cmds.push(Command::SettingChanged(Key::VisualOffset));
        cmds.push(Command::Calibration(CalCommand::Stop));
        if let Some(c) = &mut self.cal {
            c.step = Step::VerifyIntro;
        }
        self.settings_dirty = true;
        self.dirty = true;
    }

    /// One 2 ms step of the picture; false outside step 2.
    pub(super) fn sync_nudge(&mut self, dir: i32) -> bool {
        let Some(Step::Sync { visual, .. }) = self.cal.as_mut().map(|c| &mut c.step) else { return false };
        let v = pulsefire_core::calibration::nudge(*visual as f32, dir.signum());
        let v = Key::VisualOffset.clamp_value(v.round() as i32);
        self.dirty |= v != *visual;
        *visual = v;
        true
    }

    /// The stick sideways moves the picture, not the focus. Without a tick:
    /// the player is listening to the clicks.
    pub(super) fn sync_stick(&mut self, dx: f32) -> bool {
        dx != 0.0 && self.syncing() && self.sync_nudge(dx as i32)
    }

    pub(super) fn pause_sync(&mut self) {
        if let Some(Step::Sync { playing, .. }) = self.cal.as_mut().map(|c| &mut c.step) {
            *playing = false;
        }
    }

    /// A player who takes longer than the clicks last gets more of them.
    pub(super) fn keep_syncing(&mut self, cmds: &mut Vec<Command>) {
        let Some(visual) = self.sync_offset() else { return };
        if let Some(c) = self.cal.as_mut().filter(|c| c.sync_over()) {
            cmds.push(Command::Calibration(c.start_sync(visual)));
        }
    }

    pub(super) fn sync_layout(l: &mut Layout<Act>, visual: i32, playing: bool) {
        l.label("2/3  RING = CLICK", 0.0, 0.42, 0.0105, Align::Centre, ui::ACCENT);
        for (x, y, w, h) in bars(FRAME) {
            l.fill(Rect::new(x, RING_Y + y, w, h), ui::DIM, 0.8);
        }
        if playing {
            let (min, max, _, _) = Key::VisualOffset.range();
            l.button(Act::CalNudge(-1), Rect::new(-0.43, -0.15, 0.12, 0.08), "-", visual > min, ButtonLook::Normal);
            l.label(format!("VISUAL {visual:+} MS"), 0.0, -0.12, ui::BODY_PX, Align::Centre, ui::GOLD);
            l.button(Act::CalNudge(1), Rect::new(0.43, -0.15, 0.12, 0.08), "+", visual < max, ButtonLook::Normal);
            l.icon_button(Act::CalAccept, Rect::new(0.0, -0.27, 0.54, 0.1), Icon::Check, "ACCEPT", true, ButtonLook::Primary);
        } else {
            l.icon_button(Act::CalStart, Rect::new(0.0, -0.27, 0.54, 0.1), Icon::Play, "START", true, ButtonLook::Primary);
        }
        l.icon_button(Act::CalSkip, Rect::new(0.0, -0.39, 0.36, 0.08), Icon::Skip, "SKIP", true, ButtonLook::Normal);
    }

    /// The ring `close` of its way in, and the square it lands on. The
    /// square is the same small, dim one as in the taps with REDUCE MOTION.
    pub(super) fn sync_ring(&self, out: &mut Vec<Quad>, close: f32, lit: bool) {
        let calm = self.profile.settings.flag(Key::ReduceMotion);
        let mut quad = |x: f32, y: f32, w: f32, h: f32, c: [f32; 3]| {
            let p = self.pose.to_world(pulsefire_core::geom::v3(x, RING_Y + y, 0.012));
            out.push(Quad { pos: [p.x, p.y, p.z], size: [w, h, 0.004], rot: self.pose.quat(), colour: [c[0], c[1], c[2], 1.0] });
        };
        for (x, y, w, h) in bars(OPEN + (FRAME - OPEN) * close) {
            quad(x, y, w, h, ui::ACCENT);
        }
        let (side, on) = if calm { (0.06, 0.65) } else { (0.10, 1.0) };
        let c = if lit { [on; 3] } else { [0.06, 0.07, 0.10] };
        quad(0.0, 0.0, side, side, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::tests::{assert_no_collisions, run_step, Driver};

    fn at_the_ring(input_ms: i64) -> Driver {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, input_ms, 0);
        d.cmds.clear();
        d.click(Act::CalAccept);
        d
    }

    fn started(d: &Driver) -> usize {
        d.cmds.iter().filter(|c| matches!(c, Command::Calibration(CalCommand::Start { .. }))).count()
    }

    /// The sides of the bright ring drawn now.
    fn ring(d: &Driver) -> Option<f32> {
        let mut out = Vec::new();
        d.fe.build(&mut out);
        let c = ui::ACCENT;
        out.iter().filter(|q| q.size[1] == LINE && q.size[2] == 0.004 && q.colour[..3] == c).map(|q| q.size[0]).next()
    }

    #[test]
    fn the_stick_slides_the_picture_and_only_accept_keeps_it() {
        let mut d = at_the_ring(0);
        assert_eq!(started(&d), 1, "the ring starts by itself");
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "ring");
        d.cmds.clear();
        let hold = |d: &mut Driver, x: f32, frames: usize| {
            for _ in 0..frames {
                d.frame(MenuInput { stick: [x, 0.0], ..Default::default() });
            }
            d.frame(MenuInput::default());
        };
        hold(&mut d, 1.0, 1);
        assert_eq!(d.fe.sync_offset(), Some(2));
        hold(&mut d, -1.0, 1);
        hold(&mut d, -1.0, 1);
        assert_eq!(d.fe.sync_offset(), Some(-2));
        hold(&mut d, 1.0, 400);
        assert!(d.fe.sync_offset().unwrap() > 8, "a held stick repeats");
        assert!(d.cmds.is_empty(), "no ticks among the clicks");
        assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), 0, "not before ACCEPT");
        // Down still reaches SKIP, and B/Y leaves the setting alone.
        d.frame(MenuInput { stick: [0.0, -1.0], ..Default::default() });
        d.frame(MenuInput { back: true, ..Default::default() });
        assert!(d.cmds.contains(&Command::Calibration(CalCommand::Stop)));
        assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), 0);
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn the_ring_closes_on_the_frame_as_its_beat_is_shown() {
        for calm in [0, 1] {
            let mut d = at_the_ring(0);
            d.fe.profile.settings.set(Key::ReduceMotion, calm);
            assert_eq!(ring(&d), None, "no clock yet");
            let show = |d: &mut Driver, display: i64| {
                d.fe.calibration_frame(Some(display), Some(display), &mut Vec::new());
                ring(d)
            };
            let beat = 72_000 + 5 * 28_800;
            let before = show(&mut d, beat - 1).unwrap();
            assert!((before - FRAME).abs() < 1e-3, "on the frame: {before}");
            assert!((show(&mut d, beat).unwrap() - OPEN).abs() < 1e-3, "the next one opens");
            // A picture 20 ms ahead lands 20 ms sooner.
            for _ in 0..10 {
                d.click(Act::CalNudge(1));
            }
            assert!((show(&mut d, beat - 961).unwrap() - FRAME).abs() < 1e-3);
        }
    }

    #[test]
    fn an_interruption_keeps_the_place_and_the_clicks_never_run_out() {
        let mut d = at_the_ring(100);
        assert_eq!(d.fe.sync_offset(), Some(-100), "a late output holds the picture back");
        d.click(Act::CalNudge(1));
        d.cmds.clear();
        let end = 72_000 + calib::SYNC_CLICKS as i64 * 28_800;
        d.fe.calibration_frame(Some(end - 1), Some(end), &mut d.cmds);
        assert!(d.cmds.is_empty());
        d.fe.calibration_frame(Some(end), Some(end), &mut d.cmds);
        assert_eq!((started(&d), d.fe.sync_offset()), (1, Some(-98)));
        d.cmds.clear();
        d.fe.interrupt_calibration(&mut d.cmds);
        assert_eq!(d.cmds, [Command::Calibration(CalCommand::Stop)]);
        assert!(!d.fe.syncing());
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "ring paused");
        d.click(Act::CalStart);
        assert_eq!((started(&d), d.fe.sync_offset()), (1, Some(-98)));
        d.cmds.clear();
        d.click(Act::CalSkip);
        assert!(d.cmds.contains(&Command::Calibration(CalCommand::Stop)));
        assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), -100, "SKIP keeps the estimate");
        d.click(Act::CalStart);
        assert!(d.fe.verifying());
    }
}
