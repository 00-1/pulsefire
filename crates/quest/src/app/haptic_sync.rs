//! Measures how long a pulse takes to reach the hand
//! (`adb shell setprop debug.pulsefire.haptics sync`, then restart). While
//! CALIBRATE > AUDIO clicks, both controllers get a pulse on every click, by
//! the same road as the pulses on the beat. `tools/haptic_sync.py` reads the
//! gap between the two from a phone recording and corrects the `MOTOR_MS` knob.
use super::*;
use crate::haptics::ahead_ns;

/// The length whose carrier (170 Hz) the tool listens for.
const MS: u32 = 20;

#[derive(Default)]
pub struct HapticSync {
    pub on: bool,
    /// The hands that take PCM. A plain vibration cannot wait for its click,
    /// so one would measure the frame instead of the motor.
    pub pcm: [bool; 2],
    /// The last click pulsed, and the schedule it belongs to.
    sent: Option<(u32, i64)>,
}

impl HapticSync {
    /// Host, every frame: the PCM rates of the hands (0 = none).
    pub fn rates(&mut self, rates: [f32; 2]) {
        let pcm = rates.map(|r| r > 0.0);
        if self.on && pcm != self.pcm {
            log::info!("haptic sync: pulses left {} right {}", pcm[0], pcm[1]);
        }
        self.pcm = pcm;
    }

    /// Pulses for the clicks (song frames `clicks`, ascending) of schedule
    /// `gen` that are due before the next frame can send them.
    pub(super) fn frame(&mut self, clicks: impl Iterator<Item = i64>, gen: u32, anchor: &Anchor, now_ns: i64, frame_ns: i64, cues: &mut Vec<Cue>) {
        if !self.on {
            return;
        }
        let last = self.sent.filter(|s| s.0 == gen).map_or(i64::MIN, |s| s.1);
        let due = |f: i64| anchor.ns_for_song_frame(f) - now_ns;
        // One missed by a stall is gone: late, it would spoil the measurement.
        let Some(click) = { clicks }.find(|&f| f > last && due(f) >= ahead_ns()) else { return };
        if due(click) >= frame_ns + ahead_ns() {
            return;
        }
        self.sent = Some((gen, click));
        let at_ns = anchor.ns_for_song_frame(click);
        cues.extend([0, 1].into_iter().filter(|&h| self.pcm[h]).map(|hand| Cue::Pulse { hand, amplitude: 1.0, ms: MS, at_ns }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_click_gets_one_pulse_just_before_it_is_sent() {
        let anchor = Anchor { epoch: 1, frame: 0, ns: 1_000_000_000, origin: 0, rate: 48_000 };
        let clicks: Vec<i64> = (0..24).map(|i| 72_000 + i * 28_800).collect();
        for hz in [72.0, 90.0, 120.0] {
            let step = (1e9 / hz) as i64;
            let mut sync = HapticSync { on: true, pcm: [true; 2], ..Default::default() };
            let mut sent = Vec::new();
            for gen in [1, 2] {
                for k in 0..(18.0 * hz) as i64 {
                    let now = 1_000_000_000 + k * step;
                    let mut cues = Vec::new();
                    sync.frame(clicks.iter().copied(), gen, &anchor, now, step, &mut cues);
                    for c in cues {
                        let Cue::Pulse { hand, at_ns, .. } = c else { panic!("{c:?}") };
                        assert!((0..step).contains(&(at_ns - ahead_ns() - now)), "{hz} Hz: {}", at_ns - now);
                        sent.push((gen, hand, anchor.song_frame(at_ns)));
                    }
                }
            }
            assert_eq!(sent.len(), 2 * 2 * 24, "{hz} Hz");
            assert!(sent.chunks(2).zip(clicks.iter().cycle()).all(|(s, &c)| s[0].1 == 0 && s[1].1 == 1 && (s[0].2 - c).abs() <= 1));
        }
        let mut cues = Vec::new();
        for (on, rates, pulses) in [(false, [2_000.0; 2], 0), (true, [0.0; 2], 0), (true, [0.0, 2_000.0], 1)] {
            let mut sync = HapticSync { on, ..Default::default() };
            sync.rates(rates);
            sync.frame(clicks.iter().copied(), 1, &anchor, 2_480_000_000, 11_000_000, &mut cues);
            assert_eq!(cues.len(), pulses, "on {on}, rates {rates:?}");
        }
    }
}
