//! PCM haptic one-shots for controllers that take them (XR_FB_haptic_pcm).
//!
//! On Touch Plus the PCM samples drive the voice-coil motor directly
//! (research claude-w2 18:05), so a 10 ms shot can be one sharp tick instead
//! of the shortest buzz the amplitude/duration path makes. Each frame's
//! haptic cues for a hand are mixed into one buffer and sent once with
//! `append = false` after the frame, so a shot click and its Perfect thump
//! land together instead of the later one replacing the earlier.
//!
//! Pure and allocation-free: buffers are fixed arrays, filled on the XR
//! thread. The host (`xr_app`) owns the runtime calls.

use pulsefire_core::knobs::{self, Knob};

/// Longest one-shot, in samples. 4000 is the runtime's documented maximum;
/// the longest cue (the fail, 120 ms) needs 240 at 2 kHz and 960 at 8 kHz.
pub const MAX_SAMPLES: usize = 1024;

// Keep single cues capped as before. Allow the full 132 ms accent at 8 kHz.
const BUFFER: usize = 1056;

// These durations also select the PCM contour. Reserve them for setbacks.
pub const HEART_MS: u32 = 30;
pub const BREAK_MS: u32 = 35;
pub const LOSS_MS: u32 = 45;
pub const FAIL_MS: u32 = 120;

/// How far before the heard beat a pulse on the beat should be felt. Touch
/// just ahead of sound passes as together; touch behind it is noticed first
/// (docs/research/cloud-20261219-1311.md §2).
const EARLY_NS: i64 = 5_000_000;
/// How long before a beat is heard to submit its pulse.
pub fn ahead_ns() -> i64 {
    EARLY_NS + (knobs::get(Knob::MotorMs) * 1e6) as i64
}
/// Longest wait inside a buffer: one frame at 72 Hz and some.
const MAX_WAIT_NS: i64 = 18_000_000;
const PROBE_NS: i64 = 1_000_000_000;

/// Controllers may report no PCM rate until they are picked up, and a hand
/// can lose PCM to refusals. Ask again once a second while one is without.
#[derive(Default)]
pub struct RateProbe(i64);

impl RateProbe {
    pub fn due(&mut self, rates: [f32; 2], now_ns: i64) -> bool {
        let due = rates.contains(&0.0) && now_ns - self.0 >= PROBE_NS;
        if due {
            self.0 = now_ns;
        }
        due
    }
}

/// Initial carrier frequency for a cue of `ms`: short cues are a high tick, hit
/// thumps sit in the middle, long ones (mine) are a low thud.
pub fn carrier_hz(ms: u32) -> f32 {
    match ms {
        HEART_MS => 85.0,
        BREAK_MS => 180.0,
        LOSS_MS => 200.0,
        FAIL_MS => 240.0,
        // Keep compressed impacts distinct from the 10 ms trigger click.
        11 | 25 => 210.0,
        9 => 170.0,
        7 | 15 => 130.0,
        // Multi-hit enemies, in grade order (Play::feedback).
        18 | 23 | 28 => 135.0, // plate
        24 | 29 | 34 => 105.0, // exposed core
        13 | 16 | 19 => 230.0, // shard
        0..=12 => 250.0,
        13..=30 => 170.0,
        _ => 90.0,
    }
}

/// Refused one-shots in a row before a hand falls back to vibration. One or
/// two can come from a focus change: the runtime then takes no samples but
/// reports success.
pub const MAX_REFUSALS: u8 = 3;
/// Errors before a hand keeps to vibration until a controller is bound again.
const MAX_ERRORS: u8 = 3;

/// Number of samples a cue of `ms` takes at `rate`.
pub fn len(ms: u32, rate: f32) -> usize {
    ((ms as f32 * rate / 1000.0).ceil() as usize).min(MAX_SAMPLES)
}

/// Sample `i` of a one-shot: a cosine carrier (so it starts at full
/// amplitude: the transient is the point) under an exponential decay that
/// is tapered linearly to zero over the last fifth, so the motor is not
/// left mid-swing. The carrier stays at or below a quarter of the rate.
pub fn sample(amplitude: f32, ms: u32, rate: f32, i: usize) -> f32 {
    let n = len(ms, rate);
    if rate <= 0.0 || i >= n {
        return 0.0;
    }
    // Split the lost streak into two falling knocks with a silent third
    // between. Work in the actual buffer so even capped pulses taper.
    let (i, n, amplitude, hz) = if ms == LOSS_MS && n >= 3 {
        let third = n / 3;
        if i < third {
            (i, third, amplitude, carrier_hz(ms))
        } else if i >= n - third {
            (i - (n - third), third, amplitude * 0.7, 100.0)
        } else {
            return 0.0;
        }
    } else {
        (i, n, amplitude, carrier_hz(ms))
    };
    let t = i as f32 / rate;
    let dur = n as f32 / rate;
    let tau = if ms > 30 { dur / 2.0 } else { dur / 3.0 };
    // Integrate a linear pitch slide using its mean frequency so far.
    // Follow the sound down one octave on a break and two on failure.
    let start = hz.min(rate / 4.0);
    let f = match ms {
        BREAK_MS => start * (1.0 - 0.25 * t / dur),
        FAIL_MS => start * (1.0 - 0.375 * t / dur),
        _ => start,
    };
    let end = if matches!(ms, HEART_MS | BREAK_MS | LOSS_MS | FAIL_MS) && n > 1 { n - 1 } else { n };
    let taper = ((end - i) as f32 / (0.2 * n as f32)).min(1.0);
    amplitude * (-t / tau).exp() * taper * (core::f32::consts::TAU * f * t).cos()
}

/// Sample totals for partially accepted one-shots in one reporting interval.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PartialWrites {
    pub count: u64,
    pub requested: u64,
    pub accepted: u64,
}

/// A pulse on the beat, from its cue until it has played out.
#[derive(Clone, Copy, Debug)]
struct Pulse {
    amplitude: f32,
    ms: u32,
    /// When it should start (monotonic). Once sent, when it did.
    at_ns: i64,
    /// When the cue asked for it: lateness counts from here.
    due_ns: i64,
    sent: bool,
}

/// Per-hand PCM rates and this frame's mixed one-shots.
pub struct PcmHaptics {
    limit: f32,
    rate: [f32; 2],
    buf: [[f32; BUFFER]; 2],
    len: [usize; 2],
    holding: [bool; 2],
    peak: [f32; 2],
    buzz_ms: [u32; 2],
    partial: [PartialWrites; 2],
    /// One-shots refused in a row.
    refused: [u8; 2],
    /// Submissions that failed outright since the controller was bound.
    errors: [u8; 2],
    /// Sent a little before its beat, so a shot on the beat arrives while it
    /// waits or plays. Every submission replaces the one before: the rest of
    /// the pulse has to go out again with it.
    pulse: [Option<Pulse>; 2],
}

impl Default for PcmHaptics {
    fn default() -> Self {
        PcmHaptics { limit: 1.0, rate: [0.0; 2], buf: [[0.0; BUFFER]; 2], len: [0; 2], holding: [false; 2], peak: [0.0; 2], buzz_ms: [0; 2], partial: Default::default(), refused: [0; 2], errors: [0; 2], pulse: [None; 2] }
    }
}

impl PcmHaptics {
    /// The runtime's PCM rate for a hand (0: no PCM, use vibration).
    pub fn set_rate(&mut self, hand: usize, rate: f32) {
        self.rate[hand] = if rate.is_finite() && rate > 0.0 { rate } else { 0.0 };
        self.clear(hand);
        self.pulse[hand] = None;
        self.refused[hand] = 0;
    }

    /// A controller was bound to the hand: what the last one did is forgotten.
    pub fn bind(&mut self, hand: usize, rate: f32) {
        self.errors[hand] = 0;
        self.set_rate(hand, rate);
    }

    /// Worth asking for the hand's rate again. Not after repeated errors:
    /// the hand would swap between samples and vibration once a second.
    pub fn may_ask(&self, hand: usize) -> bool {
        self.rate[hand] <= 0.0 && self.errors[hand] < MAX_ERRORS
    }

    pub fn rate(&self, hand: usize) -> f32 {
        self.rate[hand]
    }

    /// Bounds both PCM and vibration. Set before adding this frame's scaled cues.
    pub fn set_limit(&mut self, peak: f32) {
        self.limit = peak.clamp(0.0, 1.0);
    }

    /// Always prepare a vibration, even when PCM is available but might
    /// be refused. Returns true if we also mixed PCM samples.
    pub fn add(&mut self, hand: usize, amplitude: f32, ms: u32) -> bool {
        let rate = self.rate[hand];
        if self.holding[hand] {
            self.clear(hand);
        }
        // Preserve grade differences under the trigger click. Summing
        // amplitudes would saturate both Great and Perfect for the entire buzz.
        self.peak[hand] = self.peak[hand].max(amplitude.min(self.limit));
        self.buzz_ms[hand] = self.buzz_ms[hand].max(ms);
        if rate <= 0.0 {
            return false;
        }
        let n = len(ms, rate);
        let buf = &mut self.buf[hand];
        for (i, s) in buf[..n].iter_mut().enumerate() {
            let v = sample(amplitude, ms, rate, i);
            // Fresh samples past the current end start from 0.
            let mixed = if i < self.len[hand] { *s + v } else { v };
            *s = mixed.clamp(-self.limit, self.limit);
        }
        self.len[hand] = self.len[hand].max(n);
        true
    }

    /// A cue to start at `at_ns` (monotonic). The wait becomes silence in
    /// front of it when the frame is sent ([`PcmHaptics::dispatch`]), so it
    /// lands on time between two frames whatever the frame still has to do.
    /// Vibration cannot wait and plays at once. Over [`ahead_ns`] late, it is
    /// dropped.
    pub fn pulse(&mut self, hand: usize, amplitude: f32, ms: u32, at_ns: i64) {
        self.pulse[hand] = Some(Pulse { amplitude, ms, at_ns, due_ns: at_ns, sent: false });
    }

    /// Put the hand's pulse into this frame's buffer: a new one after its
    /// wait, or what is left of one already sent if another cue is about to
    /// replace it.
    fn mix_pulse(&mut self, hand: usize, now_ns: i64) {
        let Some(mut p) = self.pulse[hand] else { return };
        let rate = self.rate[hand];
        if !p.sent {
            // The frame stalled meanwhile: a knock off its beat is worse than none.
            if now_ns - p.due_ns > ahead_ns() {
                self.pulse[hand] = None;
                return;
            }
            if self.holding[hand] {
                self.clear(hand);
            }
            let alone = self.buzz_ms[hand] == 0;
            self.peak[hand] = self.peak[hand].max(p.amplitude.min(self.limit));
            self.buzz_ms[hand] = self.buzz_ms[hand].max(p.ms);
            p.at_ns = p.due_ns.clamp(now_ns, now_ns + MAX_WAIT_NS);
            if rate > 0.0 {
                // As `mix` does: one that would not fit waits less.
                let room = BUFFER.saturating_sub(len(p.ms, rate)) as f64 / f64::from(rate);
                p.at_ns = p.at_ns.min(now_ns + (room * 1e9) as i64);
            }
            p.sent = true;
            self.pulse[hand] = (rate > 0.0).then_some(p);
            if rate <= 0.0 {
                return;
            }
            let wait = ((p.at_ns - now_ns) as f32 / 1e9 * rate).round() as isize;
            self.mix(hand, p.amplitude, p.ms, wait);
            if alone && p.ms == HEART_MS {
                // The second heart sound. A later shot cuts it off.
                self.mix(hand, 0.6 * p.amplitude.min(self.limit), 20, wait + (rate * 0.09).round() as isize);
            }
        } else if now_ns - p.at_ns >= i64::from(p.ms) * 1_000_000 {
            self.pulse[hand] = None;
        } else if self.len[hand] > 0 {
            let wait = ((p.at_ns - now_ns) as f32 / 1e9 * rate).round() as isize;
            self.mix(hand, p.amplitude, p.ms, wait);
        }
    }

    /// Add a one-shot to the hand's buffer, its first sample at `at`. One
    /// that began before the buffer joins part way through.
    fn mix(&mut self, hand: usize, amplitude: f32, ms: u32, at: isize) {
        let rate = self.rate[hand];
        // One that would not fit waits less: early is better than lost.
        let at = at.min(BUFFER as isize - len(ms, rate) as isize);
        let end = at + len(ms, rate) as isize;
        if end <= 0 {
            return;
        }
        let (start, end) = (at.max(0) as usize, end as usize);
        let buf = &mut self.buf[hand];
        if self.len[hand] < end {
            buf[self.len[hand]..end].fill(0.0);
            self.len[hand] = end;
        }
        for (i, s) in buf[..end].iter_mut().enumerate().skip(start) {
            *s = (*s + sample(amplitude, ms, rate, (i as isize - at) as usize)).clamp(-self.limit, self.limit);
        }
    }

    /// A tick followed by a soft hum rising a fifth over the hold. Keep
    /// only the newest tick on catch-up. Any impact wins in either order.
    pub fn hold(&mut self, hand: usize, amplitude: f32, ms: u32, progress: u8) {
        if self.buzz_ms[hand] != 0 && !self.holding[hand] {
            return;
        }
        let pcm = self.add(hand, amplitude, 8);
        self.holding[hand] = true;
        if !pcm || ms < 32 {
            return;
        }
        let rate = self.rate[hand];
        let end = len(ms.min(96), rate);
        let start = self.len[hand];
        let hz = (90.0 + 45.0 * f32::from(progress) / 255.0).min(rate / 4.0);
        let step = core::f32::consts::TAU * hz / rate;
        let ramp = len(8, rate) as f32;
        for i in start..end {
            let fade = ((i - start).min(end - 1 - i) as f32 / ramp).min(1.0);
            self.buf[hand][i] = amplitude.min(self.limit) * 0.3 * fade * (step * (i - start) as f32).sin();
        }
        self.len[hand] = end;
    }

    /// Submit all three attacks together. A newer shot can interrupt the
    /// tail. Never queue a delayed tap behind the next trigger.
    pub fn milestone(&mut self, hand: usize, amplitude: f32) -> bool {
        use pulsefire_audio::synth::MILESTONE_STEP_MS;
        let rate = self.rate[hand];
        let step = (rate * MILESTONE_STEP_MS as f32 / 1000.0).round() as usize;
        let n = len(12, rate);
        if rate == 0.0 || step < n || step > (BUFFER - n) / 2 {
            // Unusual rate: keep the original thump instead of clipping a tap.
            return self.add(hand, amplitude, 36);
        }
        if !self.add(hand, amplitude, 12) {
            return false;
        }
        self.buzz_ms[hand] = self.buzz_ms[hand].max(36);
        let end = 2 * step + n;
        let buf = &mut self.buf[hand];
        let old = self.len[hand];
        if old < end {
            buf[old..end].fill(0.0);
            self.len[hand] = end;
        }
        for i in 0..n {
            let v = sample(amplitude, 12, rate, i);
            for j in [step + i, 2 * step + i] {
                buf[j] = (buf[j] + v).clamp(-self.limit, self.limit);
            }
        }
        true
    }

    /// One vibration per hand and frame, only sent if PCM didn't play.
    pub fn vibration(&self, hand: usize) -> Option<(f32, u32)> {
        let peak = self.peak[hand];
        (peak > 0.0 && self.buzz_ms[hand] > 0).then(|| (peak, self.fallback_ms(hand)))
    }

    /// If PCM is refused, never turn the gaps into continuous vibration.
    pub fn fallback_ms(&self, hand: usize) -> u32 {
        self.buzz_ms[hand]
    }

    /// The hand's mixed one-shot, if any cue came this frame, with its rate.
    pub fn pending(&self, hand: usize) -> Option<(&[f32], f32)> {
        (self.len[hand] > 0).then(|| (&self.buf[hand][..self.len[hand]], self.rate[hand]))
    }

    /// Consume one frame, sent at `now_ns`. Any accepted samples own the motor, even a
    /// partial write. A vibration would immediately cancel those samples.
    pub fn dispatch<E: core::fmt::Debug>(&mut self, hand: usize, live: bool, now_ns: i64, submit: impl FnOnce(&[f32], f32) -> (Result<(), E>, u32)) -> Option<(f32, u32)> {
        if live {
            self.mix_pulse(hand, now_ns);
        } else {
            self.pulse[hand] = None;
        }
        // Snapshot before a refusal or error can reset the hand's profile.
        let mut buzz = if live { self.vibration(hand) } else { None };
        if let Some((buf, rate)) = self.pending(hand).filter(|_| live) {
            let (result, consumed) = submit(buf, rate);
            if result.is_ok() && consumed > 0 {
                self.record_write(hand, consumed);
                buzz = None;
                // Only the silence in front of a pulse was taken: the next
                // frame sends it again.
                if let Some(p) = self.pulse[hand].as_mut().filter(|p| p.sent) {
                    let wait = ((p.at_ns - now_ns) as f32 / 1e9 * rate).round();
                    p.sent = wait < consumed as f32;
                }
            } else {
                // Buzzed instead, or not at all: nothing is left to play on.
                self.pulse[hand] = None;
                let give_up = if result.is_err() {
                    self.errors[hand] = self.errors[hand].saturating_add(1);
                    self.set_rate(hand, 0.0);
                    true
                } else {
                    self.refuse(hand)
                };
                if give_up {
                    // Parsed by tools/headset_log.py.
                    let h = hand;
                    log::warn!("haptic pcm hand {h}: {result:?}, consumed {consumed}, switching to buzz");
                } else {
                    log::info!("haptic pcm hand {hand}: no samples taken, buzzed once");
                }
            }
        }
        self.clear(hand);
        buzz
    }

    /// Record a successful submission before clearing the mixed buffer.
    pub fn record_write(&mut self, hand: usize, consumed: u32) {
        let requested = self.len[hand];
        if consumed > 0 {
            self.refused[hand] = 0;
        }
        if consumed > 0 && (consumed as usize) < requested {
            let stats = &mut self.partial[hand];
            stats.count += 1;
            stats.requested += requested as u64;
            stats.accepted += u64::from(consumed);
        }
    }

    /// The runtime took none of the hand's one-shot. True if the hand now
    /// falls back to vibration, until the next [`PcmHaptics::set_rate`].
    pub fn refuse(&mut self, hand: usize) -> bool {
        self.refused[hand] += 1;
        let give_up = self.refused[hand] >= MAX_REFUSALS;
        if give_up {
            self.set_rate(hand, 0.0);
        }
        give_up
    }

    pub fn take_partial(&mut self, hand: usize) -> PartialWrites {
        std::mem::take(&mut self.partial[hand])
    }

    /// Call after sending (or dropping) the hand's one-shot.
    pub fn clear(&mut self, hand: usize) {
        self.holding[hand] = false;
        self.len[hand] = 0;
        self.buzz_ms[hand] = 0;
        self.peak[hand] = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What one frame sends to a hand at `now_ns`, if anything.
    fn sent(p: &mut PcmHaptics, now_ns: i64) -> Vec<f32> {
        let mut out = Vec::new();
        p.dispatch(0, true, now_ns, |b, _| {
            out.extend_from_slice(b);
            (Ok::<_, ()>(()), b.len() as u32)
        });
        out
    }

    /// The samples of one cue alone.
    fn plain(rate: f32, amplitude: f32, ms: u32) -> Vec<f32> {
        (0..len(ms, rate)).map(|i| sample(amplitude, ms, rate, i)).collect()
    }

    #[test]
    fn a_pulse_waits_in_silence_and_keeps_its_shape() {
        let mut p = PcmHaptics::default();
        for rate in [1000.0, 2000.0, 8000.0] {
            p.set_rate(0, rate);
            for ms in [12, 42, HEART_MS] {
                // Longer waits than a frame are cut short, late ones start now.
                for (wait_ns, ms_waited) in [(-3_000_000, 0.0), (0, 0.0), (11_000_000, 11.0), (90_000_000, 18.0)] {
                    p.add(0, 1.0, FAIL_MS);
                    p.clear(0);
                    let now = 7_000_000_000;
                    p.pulse(0, 0.25, ms, now + wait_ns);
                    let b = sent(&mut p, now);
                    let wait = (ms_waited * rate / 1000.0f32).round() as usize;
                    assert!(b[..wait].iter().all(|&x| x == 0.0));
                    assert_eq!(b[wait..][..len(ms, rate)], plain(rate, 0.25, ms), "{rate} Hz, {ms} ms, {wait_ns}");
                    // Nothing is sent twice, and it is forgotten once played.
                    assert!(sent(&mut p, now + 11_000_000).is_empty());
                    assert!(sent(&mut p, now + 90_000_000).is_empty());
                    assert!(p.pulse[0].is_none());
                }
            }
        }
    }

    /// The wait counts from the moment of sending, not from the cue.
    #[test]
    fn work_between_the_cue_and_the_send_does_not_delay_a_pulse() {
        let mut p = PcmHaptics::default();
        p.set_rate(0, 2000.0);
        let onset = |b: &[f32]| b.iter().position(|&x| x != 0.0).unwrap();
        for late_ms in [0, 3, 6] {
            p.pulse(0, 0.25, 12, 10_000_000);
            assert_eq!(onset(&sent(&mut p, late_ms * 1_000_000)), (10 - late_ms as usize) * 2);
            p.set_rate(0, 2000.0);
        }
    }

    /// Each submission replaces the last: a shot on the beat must carry the
    /// pulse that is still waiting or playing, at the same moment.
    #[test]
    fn a_shot_on_the_beat_keeps_the_pulse() {
        let rate = 2000.0;
        for (wait_ms, ms) in [(14, 12), (14, HEART_MS), (5, 12), (0, 42)] {
            let mut p = PcmHaptics::default();
            p.set_rate(0, rate);
            p.pulse(0, 0.2, ms, wait_ms * 1_000_000);
            sent(&mut p, 0);
            p.add(0, 0.3, 10);
            let b = sent(&mut p, 11_000_000);
            let at = (wait_ms - 11) * 2; // the pulse's start in the second buffer
            let shot = plain(rate, 0.3, 10);
            for (i, &x) in b.iter().enumerate() {
                let k = i as i64 - at;
                let pulse = if k >= 0 { sample(0.2, ms, rate, k as usize) } else { 0.0 };
                assert!((x - (shot.get(i).copied().unwrap_or(0.0) + pulse)).abs() < 1e-6, "{wait_ms} {ms} {i}");
            }
            assert_eq!(b.len(), shot.len().max((at + len(ms, rate) as i64) as usize), "no echo of the heart");
        }
        // In the same frame the shot plays at once and the pulse on time.
        let mut p = PcmHaptics::default();
        p.set_rate(0, rate);
        p.add(0, 0.3, 10);
        p.pulse(0, 0.25, 12, 15_000_000);
        let b = sent(&mut p, 0);
        assert_eq!(b[..20], plain(rate, 0.3, 10));
        assert_eq!(b[30..], plain(rate, 0.25, 12));
    }

    #[test]
    fn a_pulse_that_was_not_played_is_not_played_later() {
        let mut p = PcmHaptics::default();
        // No PCM: it buzzes once, at once.
        p.pulse(0, 0.25, 12, 9_000_000);
        let buzz = |p: &mut PcmHaptics, live| p.dispatch(0, live, 0, |_, _| (Ok::<_, ()>(()), 0));
        assert_eq!(buzz(&mut p, true), Some((0.25, 12)));
        assert_eq!(buzz(&mut p, true), None);
        // Refused, or without focus.
        p.set_rate(0, 2000.0);
        p.pulse(0, 0.25, 12, 9_000_000);
        assert_eq!(buzz(&mut p, true), Some((0.25, 12)));
        assert!(p.pulse[0].is_none());
        p.pulse(0, 0.25, 12, 9_000_000);
        assert_eq!(buzz(&mut p, false), None);
        assert!(p.pulse[0].is_none());
    }

    #[test]
    fn a_hand_that_keeps_failing_stays_on_vibration_until_rebound() {
        let mut p = PcmHaptics::default();
        for _ in 0..MAX_ERRORS {
            assert!(p.may_ask(0));
            p.set_rate(0, 2000.0);
            assert!(!p.may_ask(0), "it has samples");
            p.add(0, 0.3, 10);
            p.dispatch(0, true, 0, |_, _| (Err(()), 0));
        }
        assert!(!p.may_ask(0) && p.may_ask(1));
        p.bind(0, 0.0);
        assert!(p.may_ask(0));
    }

    #[test]
    fn a_hand_without_pcm_is_asked_again_once_a_second() {
        let mut probe = RateProbe::default();
        let s = PROBE_NS;
        assert!(!probe.due([2000.0, 2000.0], 5 * s), "both have it");
        assert!(probe.due([2000.0, 0.0], 5 * s));
        assert!(!probe.due([2000.0, 0.0], 6 * s - 1));
        assert!(probe.due([0.0, 0.0], 6 * s));
    }

    #[test]
    fn each_grade_has_its_own_pitch() {
        for [good, great, perfect] in [[15, 20, 25], [7, 9, 11]] {
            assert!(carrier_hz(good) * 1.2 < carrier_hz(great) && carrier_hz(great) * 1.2 < carrier_hz(perfect));
        }
    }

    /// The runtime may take only the first samples of a buffer.
    #[test]
    fn a_pulse_of_which_only_the_silence_was_taken_is_sent_again() {
        let mut p = PcmHaptics::default();
        p.set_rate(0, 2000.0);
        // 10 ms of silence are 20 samples.
        p.pulse(0, 0.5, 20, 10_000_000);
        let mut send = |now: i64, take: u32| {
            let mut first = None;
            p.dispatch(0, true, now, |b, _| {
                first = b.iter().position(|&x| x != 0.0);
                (Ok::<_, ()>(()), take.min(b.len() as u32))
            });
            first
        };
        assert_eq!(send(0, 20), Some(20));
        assert_eq!(send(8_000_000, 5), Some(4), "still on its beat");
        assert_eq!(send(16_000_000, 999), None, "once its knock began it is not repeated");
    }

    #[test]
    fn a_pulse_sent_again_is_not_played_long_after_its_beat() {
        // Its beat is heard `ahead_ns` after it is due.
        for (stall, knocks) in [(10_000_000 + ahead_ns(), true), (200_000_000, false)] {
            let mut p = PcmHaptics::default();
            p.set_rate(0, 2000.0);
            p.pulse(0, 0.5, 20, 10_000_000);
            p.dispatch(0, true, 0, |_, _| (Ok::<_, ()>(()), 5));
            let b = sent(&mut p, stall);
            assert_eq!(b.iter().any(|&x| x != 0.0), knocks, "{stall}");
            assert_eq!(p.pulse[0].is_some(), knocks);
        }
    }

    #[test]
    fn a_pulse_first_sent_long_after_its_beat_is_dropped() {
        for rate in [0.0, 2000.0] {
            for (late, knocks) in [(ahead_ns(), true), (ahead_ns() + 1, false), (50_000_000, false)] {
                let mut p = PcmHaptics::default();
                p.set_rate(0, rate);
                p.pulse(0, 0.5, 20, 10_000_000);
                let mut pcm = false;
                let buzz = p.dispatch(0, true, 10_000_000 + late, |b, _| {
                    pcm = b.iter().any(|&x| x != 0.0);
                    (Ok::<_, ()>(()), b.len() as u32)
                });
                assert_eq!((pcm, buzz.is_some()), (knocks && rate > 0.0, knocks && rate == 0.0), "{rate} Hz, {late}");
                assert_eq!(p.pulse[0].is_some(), pcm);
            }
        }
    }

    /// The first frame cut its wait short. Sent again, it has its own beat.
    #[test]
    fn a_pulse_sent_again_goes_back_to_its_own_beat() {
        let mut p = PcmHaptics::default();
        p.set_rate(0, 2000.0);
        p.pulse(0, 0.5, 20, 30_000_000);
        p.dispatch(0, true, 0, |_, _| (Ok::<_, ()>(()), 5));
        let b = sent(&mut p, 20_000_000);
        assert_eq!(b.iter().position(|&x| x != 0.0), Some(20));
    }

    #[test]
    fn a_pulse_moved_to_fit_the_buffer_knocks_once() {
        let mut p = PcmHaptics::default();
        p.set_rate(0, 8000.0);
        p.pulse(0, 0.5, FAIL_MS, MAX_WAIT_NS);
        let start = BUFFER - len(FAIL_MS, 8000.0);
        let mut first = None;
        p.dispatch(0, true, 0, |b, _| {
            first = b.iter().position(|&x| x != 0.0);
            (Ok::<_, ()>(()), start as u32 + 24)
        });
        assert_eq!(first, Some(start));
        assert!(sent(&mut p, 11_000_000).is_empty(), "it has begun");
    }

    #[test]
    fn a_shot_in_a_resent_pulse_keeps_both_and_a_refusal_buzzes_once() {
        let mut p = PcmHaptics::default();
        p.set_rate(0, 2000.0);
        p.pulse(0, 0.25, 20, 15_000_000);
        p.dispatch(0, true, 0, |_, _| (Ok::<_, ()>(()), 5));
        // The shot's click goes out at once, the pulse still on its beat.
        p.add(0, 0.5, 10);
        let b = sent(&mut p, 5_000_000);
        assert_eq!((b[0], b[20]), (0.5, 0.25));
        // Another shot while it plays carries what is left of it.
        p.add(0, 0.5, 10);
        let b = sent(&mut p, 20_000_000);
        assert_eq!(b.len(), len(20, 2000.0) - 10);

        p.pulse(0, 0.25, 20, 115_000_000);
        p.dispatch(0, true, 100_000_000, |_, _| (Ok::<_, ()>(()), 5));
        assert_eq!(p.dispatch(0, true, 105_000_000, |_, _| (Ok::<_, ()>(()), 0)), Some((0.25, 20)));
        assert!(sent(&mut p, 110_000_000).is_empty());
    }

    #[test]
    fn a_wait_too_long_for_the_buffer_is_cut_short() {
        let mut p = PcmHaptics::default();
        p.set_rate(0, 8000.0);
        p.pulse(0, 0.5, FAIL_MS, MAX_WAIT_NS);
        let b = sent(&mut p, 0);
        assert_eq!(b.len(), BUFFER);
        assert!(b.iter().any(|&x| x != 0.0));
    }

    #[test]
    fn heartbeat_reuses_the_buffer_without_buzzing_through_the_gap() {
        let mut p = PcmHaptics::default();
        for rate in [1000.0, 2000.0, 8000.0] {
            p.set_rate(0, rate);
            p.add(0, 0.8, FAIL_MS);
            p.clear(0);
            p.pulse(0, 0.125, HEART_MS, 0);
            let b = sent(&mut p, 0);
            let second = len(90, rate);
            assert_eq!(b.len(), second + len(20, rate));
            assert_eq!(b[0], 0.125);
            assert!(b[len(6, rate)] < 0.0, "low first knock");
            assert!(b[len(30, rate) - 1..second].iter().all(|&x| x == 0.0));
            assert_eq!(b[second], 0.075);
        }
        p.set_rate(0, 0.0);
        p.pulse(0, 0.125, HEART_MS, 0);
        assert_eq!(p.dispatch(0, true, 0, |_, _| -> (Result<(), ()>, u32) { panic!() }), Some((0.125, 30)));
    }

    #[test]
    fn hold_hum_rises_but_vibration_stays_a_tick() {
        let mut p = PcmHaptics::default();
        for rate in [2000.0, 8000.0] {
            p.set_rate(1, rate);
            for (progress, cycles) in [(0, 7), (255, 11)] {
                p.hold(1, 0.175, 96, progress);
                let (b, _) = p.pending(1).unwrap();
                assert_eq!((b[0], b.len(), b[b.len() - 1]), (0.175, len(96, rate), 0.0));
                let tail = &b[len(8, rate)..];
                assert!(tail.iter().all(|x| x.abs() <= 0.053));
                assert_eq!(tail[..tail.len() - 1].windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count(), cycles);
                assert_eq!(p.vibration(1), Some((0.175, 8)));
            }
            p.hold(1, 0.175, 24, 255);
            assert_eq!(p.pending(1).unwrap().0.len(), len(8, rate));
        }
        p.hold(0, 0.35, 96, 0);
        assert!(p.pending(0).is_none());
        assert_eq!(p.vibration(0), Some((0.35, 8)));
    }

    #[test]
    fn setbacks_fall_in_pitch_without_extending_vibration() {
        let crossings = |b: &[f32]| b.windows(2).filter(|w| w[0].is_sign_positive() != w[1].is_sign_positive()).count();
        let mut p = PcmHaptics::default();
        for rate in [1000.0, 2000.0, 8000.0] {
            for ms in [BREAK_MS, LOSS_MS, FAIL_MS] {
                p.set_rate(0, rate);
                p.add(0, 0.4, ms);
                assert_eq!(p.vibration(0), Some((0.4, ms)));
                let (b, _) = p.pending(0).unwrap();
                assert_eq!(b.len(), len(ms, rate));
                assert_eq!(b[0], 0.4);
                assert!(b.last().unwrap().abs() < 0.01);
                if ms == LOSS_MS {
                    let k = b.len() / 3;
                    assert!(b[k..2 * k].iter().all(|&v| v == 0.0));
                    assert_eq!(b[2 * k], 0.28);
                    assert!(crossings(&b[..k]) > crossings(&b[2 * k..]));
                } else {
                    let (first, last) = b.split_at(b.len() / 2);
                    assert!(crossings(first) > crossings(last), "{rate} Hz, {ms} ms");
                }
            }
        }
    }

    #[test]
    fn a_break_owns_the_motor_even_when_ticks_catch_up() {
        let mut p = PcmHaptics::default();
        for hand in 0..2 {
            p.set_rate(hand, 2000.0);
        }
        p.hold(0, 0.35, 96, 0);
        for hand in 0..2 {
            p.add(hand, 0.4, 35);
        }
        p.hold(0, 0.35, 96, 255);
        assert_eq!(p.pending(0), p.pending(1));
        assert_eq!(p.vibration(0), Some((0.4, 35)));
    }

    #[test]
    fn vibration_keeps_the_grade_under_a_click_and_a_late_stray() {
        for rate in [0.0, 2000.0] {
            let mut h = PcmHaptics::default();
            h.set_rate(0, rate);
            h.set_limit(0.7);
            for (amp, ms) in [(0.5, 15), (0.7, 20), (0.9, 25), (1.0, 80)] {
                for reverse in [false, true] {
                    let mut cues = [(0.3, 10), (amp, ms), (0.2, 8)];
                    if reverse {
                        cues.reverse();
                    }
                    for (a, duration) in cues {
                        h.add(0, a * 0.7, duration);
                    }
                    assert_eq!(h.vibration(0), Some((amp * 0.7, ms)));
                    h.clear(0);
                    assert_eq!(h.vibration(0), None);
                }
            }
        }
    }

    #[test]
    fn vibration_preserves_both_hands_of_an_accent_across_profile_changes() {
        let mut h = PcmHaptics::default();
        h.set_rate(1, 2000.0);
        h.set_limit(0.7);
        h.add(0, 0.9, 25);
        assert!(!h.milestone(0, 0.6));
        assert!(h.milestone(1, 0.6));
        assert_eq!(h.vibration(0), Some((0.7, 36)));
        assert_eq!(h.vibration(1), Some((0.6, 36)));
        h.set_rate(1, 0.0);
        assert_eq!(h.vibration(1), None);
        assert_eq!(h.vibration(0), Some((0.7, 36)));
        h.clear(0);
        h.set_limit(0.0);
        h.add(0, 1.0, 80);
        assert_eq!(h.vibration(0), None);
    }

    #[test]
    fn dispatch_never_overwrites_accepted_samples_or_replays_a_dropped_frame() {
        let mut h = PcmHaptics::default();
        h.set_rate(0, 2000.0);
        for n in [1, 50] {
            h.add(0, 0.9, 25);
            assert_eq!(h.dispatch(0, true, 0, |buf, _| {
                assert_eq!(buf.len(), 50);
                (Ok::<_, ()>(()), n)
            }), None);
        }
        assert_eq!(h.take_partial(0).count, 1);
        h.add(0, 0.9, 25);
        h.milestone(1, 0.6);
        for hand in 0..2 {
            for live in [false, true] {
                assert_eq!(h.dispatch(hand, live, 0, |_, _| -> (Result<(), ()>, u32) { panic!() }), None);
            }
        }
    }

    #[test]
    fn the_last_refused_hit_still_plays_once() {
        let mut h = PcmHaptics::default();
        for error in [false, true] {
            h.set_rate(0, 2000.0);
            for _ in 0..if error { 1 } else { MAX_REFUSALS } {
                h.add(0, 0.3, 10);
                h.add(0, 0.7, 20);
                assert_eq!(h.dispatch(0, true, 0, |_, _| (if error { Err(()) } else { Ok(()) }, 0)), Some((0.7, 20)));
            }
            assert_eq!(h.rate(0), 0.0);
            h.add(0, 0.2, 8);
            assert_eq!(h.dispatch(0, true, 0, |_, _| -> (Result<(), ()>, u32) { panic!() }), Some((0.2, 8)));
        }
    }

    #[test]
    fn accent_gaps_are_silent_even_after_a_mine() {
        let mut p = PcmHaptics::default();
        assert!(!p.milestone(1, 0.6));
        for hz in [1000, 2000, 8000] {
            p.set_rate(0, hz as f32);
            p.add(0, 1.0, 80);
            p.clear(0);
            p.add(0, 0.9, 25);
            assert!(p.milestone(0, 0.3));
            let (b, _) = p.pending(0).unwrap();
            let ms = hz / 1000;
            assert_eq!(p.fallback_ms(0), 36);
            assert_eq!(b.len(), 132 * ms);
            assert_eq!([b[0], b[60 * ms], b[120 * ms]], [1.0, 0.3, 0.3]);
            for gap in [25 * ms..60 * ms, 72 * ms..120 * ms] {
                assert!(b[gap].iter().all(|&v| v == 0.0));
            }
        }
    }

    #[test]
    fn partial_writes_count_mixed_buffers_per_hand_and_interval() {
        let mut pcm = PcmHaptics::default();
        for (hand, accepted) in [(0, 0), (0, 160), (0, 120), (1, 80), (0, 40)] {
            pcm.set_rate(hand, 2000.0);
            pcm.add(hand, 0.3, 10);
            pcm.add(hand, 1.0, 80);
            pcm.record_write(hand, accepted);
            pcm.clear(hand);
        }
        assert_eq!(pcm.take_partial(0), PartialWrites { count: 2, requested: 320, accepted: 160 });
        assert_eq!(pcm.take_partial(0), PartialWrites::default());
        assert_eq!(pcm.take_partial(1), PartialWrites { count: 1, requested: 160, accepted: 80 });
    }

    #[test]
    fn capped_mines_shorten_but_still_taper() {
        let mut pcm = PcmHaptics::default();
        for (rate, duration_ms) in [(12_800.0, 80.0), (16_000.0, 64.0), (48_000.0, 21.333)] {
            pcm.set_rate(0, rate);
            pcm.add(0, 1.0, 80);
            let (buf, hz) = pcm.pending(0).unwrap();
            assert_eq!(buf.len(), 1024);
            assert!((buf.len() as f32 * 1000.0 / hz - duration_ms).abs() < 0.001);
            assert_eq!(buf[0], 1.0);
            assert!(buf.last().unwrap().abs() < 0.001);
        }
    }

    #[test]
    fn enemy_impacts_survive_the_trigger_on_both_paths() {
        for [core, plate, shard] in [[24, 18, 13], [29, 23, 16], [34, 28, 19]] {
            assert!(carrier_hz(core) < carrier_hz(plate) && carrier_hz(plate) < carrier_hz(shard));
            for ms in [core, plate, shard] {
                let mut pcm = PcmHaptics::default();
                pcm.set_rate(0, 2000.0);
                pcm.add(0, 0.3, 10);
                pcm.add(0, 0.5, ms);
                assert_eq!(pcm.vibration(0), Some((0.5, ms)));
                let (buf, rate) = pcm.pending(0).unwrap();
                assert_eq!(buf.len(), len(ms, rate));
                assert!(buf[len(10, rate)..].iter().any(|v| v.abs() > 0.01));
            }
        }
    }

    #[test]
    fn one_shot_starts_at_full_amplitude_and_ends_at_rest() {
        for rate in [1000.0, 2000.0, 8000.0] {
            for (amp, ms) in [(0.3, 10), (0.9, 25), (1.0, 80), (0.2, 8), (0.15, 5)] {
                let n = len(ms, rate);
                assert_eq!(n, (ms as f32 * rate / 1000.0).ceil() as usize);
                assert!((sample(amp, ms, rate, 0) - amp).abs() < 1e-6, "transient at once");
                let peak = (0..n).map(|i| sample(amp, ms, rate, i).abs()).fold(0.0, f32::max);
                assert!(peak <= amp + 1e-6);
                assert!(sample(amp, ms, rate, n - 1).abs() < 0.2 * amp, "tapered: {rate} {ms}");
                assert_eq!(sample(amp, ms, rate, n), 0.0);
            }
        }
        assert_eq!(len(10, 0.0), 0);
        assert_eq!(len(10_000, 8000.0), MAX_SAMPLES);
    }

    #[test]
    fn rapid_grades_remain_distinct_under_the_trigger_click() {
        let mut pcm = PcmHaptics::default();
        pcm.set_rate(0, 2000.0);
        pcm.set_limit(0.7);
        let mut energy = 0.0;
        for (ms, amp) in [(7, 0.5), (9, 0.7), (11, 0.9)] {
            pcm.clear(0);
            assert!(pcm.add(0, 0.21, 10));
            assert!(pcm.add(0, 0.7 * amp, ms));
            let (buf, _) = pcm.pending(0).unwrap();
            assert!(buf.len() < 24 && buf.iter().all(|s| s.abs() <= 0.7));
            let next = buf.iter().map(|s| s * s).sum::<f32>();
            assert!(next > energy);
            energy = next;
        }
    }

    #[test]
    fn carrier_stays_under_a_quarter_of_the_rate() {
        // At 500 Hz a 250 Hz tick would sit on Nyquist (+1 every 2 samples:
        // cos(2pi * 250 * 0.004) = 1); held at 125 Hz, sample 2 is a trough.
        assert!(sample(1.0, 10, 500.0, 2) < -0.2);
        assert!(sample(1.0, 10, 2000.0, 4) < -0.3, "250 Hz at 2 kHz: trough at 2 ms");
        assert!(carrier_hz(10) > carrier_hz(25) && carrier_hz(25) > carrier_hz(80));
    }

    #[test]
    fn failed_hand_falls_back_until_profile_refresh() {
        let mut h = PcmHaptics::default();
        h.set_rate(0, 2000.0);
        h.set_rate(1, 2000.0);
        assert!(h.add(0, 0.9, 25));
        h.set_rate(0, 0.0);
        assert!(h.pending(0).is_none());
        assert!(!h.add(0, 0.3, 10));
        assert!(h.add(1, 0.3, 10));
        h.set_rate(0, 2000.0);
        assert!(h.add(0, 0.3, 10));
        assert_eq!(h.pending(0).unwrap().0[0], 0.3);
    }

    #[test]
    fn only_refusals_in_a_row_drop_a_hand_to_vibration() {
        let mut h = PcmHaptics::default();
        h.set_rate(0, 2000.0);
        h.set_rate(1, 2000.0);
        // A focus change swallows one or two cues, then samples flow again.
        for _ in 0..4 {
            for _ in 1..MAX_REFUSALS {
                assert!(h.add(0, 0.3, 10) && !h.refuse(0));
                h.clear(0);
            }
            assert!(h.add(0, 0.3, 10));
            h.record_write(0, 20);
            h.clear(0);
        }
        for n in 1..=MAX_REFUSALS {
            assert!(h.add(0, 0.3, 10));
            assert_eq!(h.refuse(0), n == MAX_REFUSALS);
        }
        assert!(!h.add(0, 0.3, 10) && h.add(1, 0.3, 10), "the other hand keeps PCM");
        // A newly bound controller starts with a clean count.
        h.set_rate(0, 2000.0);
        assert!(!h.refuse(0) && h.add(0, 0.3, 10));
    }

    #[test]
    fn strength_scales_the_whole_mix_including_fallback_and_tail() {
        let mut pcm = PcmHaptics::default();
        pcm.set_rate(0, 2000.0);
        pcm.set_rate(1, 8000.0);
        for peak in [1.0, 0.7, 0.1, 0.0, 0.4] {
            pcm.set_limit(peak);
            for hand in 0..2 {
                pcm.add(hand, 0.3 * peak, 10);
                pcm.add(hand, 0.9 * peak, 25);
                pcm.add(hand, 0.8 * peak, 60);
                let (buf, rate) = pcm.pending(hand).unwrap();
                assert_eq!(buf[0], peak);
                assert!(buf.iter().all(|v| v.abs() <= peak));
                let i = len(25, rate);
                assert_eq!(buf[i], sample(0.8 * peak, 60, rate, i));
                pcm.clear(hand);

                // Overlap two accents so both delayed attacks hit the limit too.
                for _ in 0..2 {
                    assert!(pcm.milestone(hand, 0.6 * peak));
                }
                let (taps, _) = pcm.pending(hand).unwrap();
                assert!(taps.iter().all(|v| v.abs() <= peak));
                assert_eq!(pcm.fallback_ms(hand), 36);
                pcm.clear(hand);
            }
        }
    }

    #[test]
    fn cues_in_one_frame_mix_and_hands_stay_apart() {
        let mut h = PcmHaptics::default();
        assert!(!h.add(0, 0.3, 10), "no rate: vibration fallback");
        assert!(h.pending(0).is_none());
        h.set_rate(0, 2000.0);
        h.set_rate(1, f32::NAN);
        assert_eq!(h.rate(1), 0.0);
        assert!(h.add(0, 0.3, 10));
        assert!(h.add(0, 0.9, 25));
        let (buf, rate) = h.pending(0).unwrap();
        assert_eq!((buf.len(), rate), (len(25, 2000.0), 2000.0));
        // Shot click + Perfect thump: summed, clamped.
        assert!((buf[0] - 1.0).abs() < 1e-6);
        let i = len(10, 2000.0) + 3;
        assert!((buf[i] - sample(0.9, 25, 2000.0, i)).abs() < 1e-6, "past the click only the thump");
        assert!(h.pending(1).is_none());
        h.clear(0);
        assert!(h.pending(0).is_none());
        // A shorter cue after clearing does not keep the old tail.
        h.add(0, 0.2, 8);
        assert_eq!(h.pending(0).unwrap().0.len(), len(8, 2000.0));
    }
}
