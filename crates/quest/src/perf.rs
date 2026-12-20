//! Performance meter (GAME_DESIGN §10): rolling p50/p99 windows for frame
//! interval, CPU frame time and trigger-edge-to-display latency, judgement
//! error ticks, and a once-per-second snapshot that feeds both the logcat
//! stats line and the in-game HUD panel.
//!
//! Device-free and allocation-free on the per-frame path: samples go into
//! fixed rings, percentiles are taken once per second into a fixed scratch
//! buffer.

/// About 5 s at 120 Hz.
const WINDOW: usize = 600;
/// Judgement error ticks shown on the HUD.
pub const ERR_TICKS: usize = 16;

/// Fixed ring of the most recent `WINDOW` samples.
#[derive(Clone)]
pub struct Window {
    buf: [f32; WINDOW],
    len: usize,
    next: usize,
    /// Samples ever pushed, through clears.
    total: u32,
}

impl Default for Window {
    fn default() -> Self {
        Window { buf: [0.0; WINDOW], len: 0, next: 0, total: 0 }
    }
}

impl Window {
    pub fn push(&mut self, v: f32) {
        self.buf[self.next] = v;
        self.next = (self.next + 1) % WINDOW;
        self.len = (self.len + 1).min(WINDOW);
        self.total = self.total.wrapping_add(1);
    }

    /// Samples ever pushed, and the newest two (newest first).
    pub fn newest(&self) -> (u32, [f32; 2]) {
        (self.total, [1, 2].map(|k| self.buf[(self.next + WINDOW - k) % WINDOW]))
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.next = 0;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The window's samples, newest first.
    pub fn recent(&self) -> impl Iterator<Item = f32> + '_ {
        (1..=self.len).map(|k| self.buf[(self.next + WINDOW - k) % WINDOW])
    }

    /// (p50, p99, max) over the window; zeros when empty. Nearest-rank.
    pub fn percentiles(&self, scratch: &mut [f32; WINDOW]) -> Pct {
        if self.len == 0 {
            return Pct::default();
        }
        let s = &mut scratch[..self.len];
        s.copy_from_slice(&self.buf[..self.len]);
        s.sort_unstable_by(f32::total_cmp);
        let rank = |p: f32| s[(((p * self.len as f32).ceil() as usize).max(1) - 1).min(self.len - 1)];
        Pct { p50: rank(0.50), p99: rank(0.99), max: s[self.len - 1] }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pct {
    pub p50: f32,
    pub p99: f32,
    pub max: f32,
}

/// Audio stream facts the host samples once per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioFacts {
    pub rate: u32,
    pub burst: i32,
    pub buffer: i32,
    pub exclusive: bool,
    pub xruns: i32,
    pub sfx_dropped: u32,
    pub voice_drops: u32,
    /// Write-to-speaker estimate.
    pub latency_ms: Option<f32>,
    /// Age of the presentation anchor when sampled.
    pub anchor_age_ms: Option<f32>,
    /// Data callback durations since the last sample.
    pub callback: CallbackSnap,
}

/// Bin width of the callback-duration histogram.
const CB_BIN_NS: i64 = 25_000;
/// 25 µs bins up to 5 ms; the last bin collects everything slower.
const CB_BINS: usize = 200;

/// Lock-free AAudio data-callback timing: the callback records how long
/// each render took (wait-free, no allocation), the control thread takes
/// a p99/max summary once per second and resets the histogram.
pub struct CallbackStats {
    bins: [std::sync::atomic::AtomicU32; CB_BINS],
    max_ns: std::sync::atomic::AtomicI64,
    over: std::sync::atomic::AtomicU32,
}

/// One sampling period of callback timing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CallbackSnap {
    pub n: u32,
    /// Nearest-rank p99 (upper edge of its 25 µs bin) and exact max, ms.
    pub p99_ms: f32,
    pub max_ms: f32,
    /// Callbacks that took longer than their own buffer's playback time.
    pub over_budget: u32,
}

impl Default for CallbackStats {
    fn default() -> Self {
        CallbackStats {
            bins: std::array::from_fn(|_| std::sync::atomic::AtomicU32::new(0)),
            max_ns: std::sync::atomic::AtomicI64::new(0),
            over: std::sync::atomic::AtomicU32::new(0),
        }
    }
}

impl CallbackStats {
    /// Audio thread: one callback took `ns` to render `budget_ns` of audio.
    pub fn record(&self, ns: i64, budget_ns: i64) {
        use std::sync::atomic::Ordering::Relaxed;
        let bin = ((ns.max(0) / CB_BIN_NS) as usize).min(CB_BINS - 1);
        self.bins[bin].fetch_add(1, Relaxed);
        self.max_ns.fetch_max(ns, Relaxed);
        if ns > budget_ns {
            self.over.fetch_add(1, Relaxed);
        }
    }

    /// Control thread: summarise and reset (a callback racing the reset
    /// lands in one period or the next, never lost twice).
    pub fn take(&self) -> CallbackSnap {
        use std::sync::atomic::Ordering::Relaxed;
        let counts: [u32; CB_BINS] = std::array::from_fn(|i| self.bins[i].swap(0, Relaxed));
        let max_ns = self.max_ns.swap(0, Relaxed);
        let over_budget = self.over.swap(0, Relaxed);
        let n: u32 = counts.iter().sum();
        if n == 0 {
            return CallbackSnap::default();
        }
        let rank = ((n as f32 * 0.99).ceil() as u32).max(1);
        let mut seen = 0;
        let mut p99_bin = CB_BINS - 1;
        for (i, &c) in counts.iter().enumerate() {
            seen += c;
            if seen >= rank {
                p99_bin = i;
                break;
            }
        }
        let max_ms = max_ns as f32 / 1e6;
        let p99_ms = (((p99_bin + 1) as i64 * CB_BIN_NS) as f32 / 1e6).min(max_ms);
        CallbackSnap { n, p99_ms, max_ms, over_budget }
    }
}

/// One second's summary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub hz: f32,
    /// Display interval between frames (ms).
    pub frame: Pct,
    /// CPU time from frame wait to submit (ms).
    pub cpu: Pct,
    /// GPU time of the frame's command buffer (timestamp queries, ms).
    pub gpu: Pct,
    /// Predicted display time minus trigger edge time (ms).
    pub edge: Pct,
    /// Time from the trigger edge until the app saw it after
    /// `xrSyncActions` (ms): input polling delay, before any game work.
    pub sync: Pct,
    /// Predicted display time minus the start of the frame's work, for the
    /// frames that showed a trigger edge (ms): the runtime's part of `edge`.
    pub lead: Pct,
    /// Trigger to start of its showing frame, clamped at zero (ms).
    pub frame_wait: Pct,
    /// Age of the frame's poses when its picture was recorded (ms), and how
    /// far reading them again turned the faster hand's aim (degrees, 0 if
    /// they were fresh enough). See `latch.rs`.
    pub latch: Pct,
    pub latch_aim: Pct,
    /// Frames over 1.5x the display period, since start.
    pub missed: u32,
    pub frames: u32,
    pub audio: Option<AudioFacts>,
    /// Most recent judgement errors (ms, +late), oldest first; `n_err` valid.
    pub errs: [f32; ERR_TICKS],
    pub n_err: usize,
    pub err_mean: f32,
    pub err_sd: f32,
    /// Latest XR_EXT_performance_settings notification level per domain
    /// [cpu, gpu]: 0 normal, 25 warning, 75 impaired.
    pub notif: [i32; 2],
    /// Fixed foveation level applied (0 off, 1 low, 2 medium, 3 high).
    pub fov_level: u8,
    /// What has given way to hold the frame rate (`quality::Quality::step`).
    pub quality: u8,
    /// Trigger edge times moved into their sync interval since start
    /// (`trigger::sane_time`: unset or stale `lastChangeTime`).
    pub clamped: u32,
    /// Instances left out of the picture since start (`Renderer::dropped`).
    pub cut: u32,
    /// Snapshot sequence number (bumps every `tick`).
    pub seq: u32,
}

pub struct Perf {
    frame: Window,
    cpu: Window,
    gpu: Window,
    edge: Window,
    sync: Window,
    lead: Window,
    frame_wait: Window,
    latch: Window,
    latch_aim: Window,
    scratch: Box<[f32; WINDOW]>,
    last_display: Option<i64>,
    period_ns: i64,
    missed: u32,
    frames: u32,
    errs: [f32; ERR_TICKS],
    err_next: usize,
    err_len: usize,
    /// Running sums over the whole run (mean/SD).
    err_sum: f64,
    err_sq: f64,
    err_n: u32,
    pub notif: [i32; 2],
    pub fov_level: u8,
    /// See [`Snapshot::quality`].
    pub quality: u8,
    /// See [`Snapshot::clamped`].
    pub clamped: u32,
    /// See [`Snapshot::cut`].
    pub cut: u32,
    pub snap: Snapshot,
}

impl Default for Perf {
    fn default() -> Self {
        Perf {
            frame: Window::default(),
            cpu: Window::default(),
            gpu: Window::default(),
            edge: Window::default(),
            sync: Window::default(),
            lead: Window::default(),
            frame_wait: Window::default(),
            latch: Window::default(),
            latch_aim: Window::default(),
            scratch: Box::new([0.0; WINDOW]),
            last_display: None,
            period_ns: 0,
            missed: 0,
            frames: 0,
            errs: [0.0; ERR_TICKS],
            err_next: 0,
            err_len: 0,
            err_sum: 0.0,
            err_sq: 0.0,
            err_n: 0,
            notif: [0; 2],
            fov_level: 0,
            quality: 0,
            clamped: 0,
            cut: 0,
            snap: Snapshot::default(),
        }
    }
}

impl Perf {
    /// Break frame-interval continuity (pause, no projection layer).
    pub fn gap(&mut self) {
        self.last_display = None;
    }

    /// One rendered frame: predicted display time, runtime period and the
    /// CPU time spent between the frame wait and the submit.
    pub fn frame(&mut self, display_ns: i64, period_ns: i64, cpu_ns: i64) {
        self.period_ns = period_ns;
        if let Some(last) = self.last_display {
            let dt = display_ns - last;
            self.frame.push(dt as f32 / 1e6);
            self.frames += 1;
            if period_ns > 0 && dt * 2 > period_ns * 3 {
                self.missed += 1;
            }
        }
        self.last_display = Some(display_ns);
        self.cpu.push(cpu_ns as f32 / 1e6);
    }

    /// Bars of the HUD's frame-time graph, newest first (`frame_graph.rs`).
    pub fn graph(&self) -> impl Iterator<Item = crate::frame_graph::Bar> + '_ {
        crate::frame_graph::bars(self.frame.recent(), self.gpu.recent(), self.period_ns)
    }

    /// GPU time of one frame's command buffer (read back a frame or two later).
    pub fn gpu(&mut self, ns: i64) {
        self.gpu.push(ns as f32 / 1e6);
    }

    /// A trigger edge at `edge_ns` first shown at `display_ns` (same clock).
    pub fn edge(&mut self, edge_ns: i64, display_ns: i64) {
        self.edge.push((display_ns - edge_ns).max(0) as f32 / 1e6);
    }

    /// Pair each press with its own frame before taking percentiles (same clock).
    pub fn edge_frame(&mut self, edge_ns: i64, start_ns: i64, display_ns: i64) {
        self.frame_wait.push((start_ns - edge_ns).max(0) as f32 / 1e6);
        self.lead.push((display_ns - start_ns).max(0) as f32 / 1e6);
    }

    /// Trigger edges ever timed, and the display delay of the newest two, ms.
    pub fn newest_edges(&self) -> (u32, [f32; 2]) {
        self.edge.newest()
    }

    /// A trigger edge at `edge_ns` seen by the app at `sync_ns` (same clock).
    pub fn edge_sync(&mut self, edge_ns: i64, sync_ns: i64) {
        self.sync.push((sync_ns - edge_ns).max(0) as f32 / 1e6);
    }

    /// XR_EXT_performance_settings notification (`gpu` domain or CPU).
    pub fn notify(&mut self, gpu: bool, to_level: i32) {
        self.notif[usize::from(gpu)] = to_level;
    }

    /// A judged hit's timing error in ms (positive = late).
    pub fn judgement(&mut self, err_ms: f32) {
        self.errs[self.err_next] = err_ms;
        self.err_next = (self.err_next + 1) % ERR_TICKS;
        self.err_len = (self.err_len + 1).min(ERR_TICKS);
        self.err_sum += f64::from(err_ms);
        self.err_sq += f64::from(err_ms) * f64::from(err_ms);
        self.err_n += 1;
    }

    /// The picture is recorded `ns` after the frame's poses were read;
    /// reading them again moved the aim by `deg`.
    pub fn latched(&mut self, ns: i64, deg: f32) {
        self.latch.push(ns as f32 / 1e6);
        self.latch_aim.push(deg);
    }

    /// Forget judgement errors (new run).
    pub fn reset_judgements(&mut self) {
        self.err_len = 0;
        self.err_next = 0;
        self.err_sum = 0.0;
        self.err_sq = 0.0;
        self.err_n = 0;
    }

    /// Take the once-per-second snapshot. Percentiles cover the rolling
    /// window (about 5 s); `missed` counts since start.
    pub fn tick(&mut self, audio: Option<AudioFacts>) -> &Snapshot {
        let mut errs = [0.0; ERR_TICKS];
        let start = (self.err_next + ERR_TICKS - self.err_len) % ERR_TICKS;
        for (i, e) in errs.iter_mut().take(self.err_len).enumerate() {
            *e = self.errs[(start + i) % ERR_TICKS];
        }
        let n = f64::from(self.err_n.max(1));
        let mean = self.err_sum / n;
        let var = (self.err_sq / n - mean * mean).max(0.0);
        self.snap = Snapshot {
            hz: if self.period_ns > 0 { (1e9 / self.period_ns as f64) as f32 } else { 0.0 },
            frame: self.frame.percentiles(&mut self.scratch),
            cpu: self.cpu.percentiles(&mut self.scratch),
            gpu: self.gpu.percentiles(&mut self.scratch),
            edge: self.edge.percentiles(&mut self.scratch),
            sync: self.sync.percentiles(&mut self.scratch),
            lead: self.lead.percentiles(&mut self.scratch),
            frame_wait: self.frame_wait.percentiles(&mut self.scratch),
            latch: self.latch.percentiles(&mut self.scratch),
            latch_aim: self.latch_aim.percentiles(&mut self.scratch),
            missed: self.missed,
            frames: self.frames,
            audio,
            errs,
            n_err: self.err_len,
            err_mean: if self.err_n > 0 { mean as f32 } else { 0.0 },
            err_sd: if self.err_n > 1 { var.sqrt() as f32 } else { 0.0 },
            notif: self.notif,
            fov_level: self.fov_level,
            quality: self.quality,
            clamped: self.clamped,
            cut: self.cut,
            seq: self.snap.seq.wrapping_add(1),
        };
        &self.snap
    }
}

impl Snapshot {
    /// The one-line logcat summary (grep `perf`).
    pub fn log_line(&self) -> String {
        let mut s = format!(
            "perf {:.0}Hz frame p50 {:.2} p99 {:.2} max {:.2}ms missed {}/{} | cpu p50 {:.2} p99 {:.2}ms | gpu p50 {:.2} p99 {:.2}ms | edge->display p50 {:.1} p99 {:.1}ms",
            self.hz,
            self.frame.p50,
            self.frame.p99,
            self.frame.max,
            self.missed,
            self.frames,
            self.cpu.p50,
            self.cpu.p99,
            self.gpu.p50,
            self.gpu.p99,
            self.edge.p50,
            self.edge.p99
        );
        match &self.audio {
            Some(a) => s.push_str(&format!(
                " | audio {} burst {} buf {} {} xruns {} sfxdrop {} lat {} anchor {} cb p99 {:.2} max {:.2}ms over {}",
                a.rate,
                a.burst,
                a.buffer,
                if a.exclusive { "excl" } else { "shared" },
                a.xruns,
                a.sfx_dropped,
                opt_ms(a.latency_ms),
                opt_ms(a.anchor_age_ms),
                a.callback.p99_ms,
                a.callback.max_ms,
                a.callback.over_budget,
            )),
            None => s.push_str(" | audio off"),
        }
        if self.n_err > 0 {
            s.push_str(&format!(" | err mean {:+.1} sd {:.1}ms", self.err_mean, self.err_sd));
        }
        if self.sync.max > 0.0 {
            s.push_str(&format!(" | edge->sync p50 {:.1} p99 {:.1}ms", self.sync.p50, self.sync.p99));
        }
        if self.latch.max > 0.0 {
            s.push_str(&format!(" | latch p50 {:.2} p99 {:.2}ms aim p99 {:.3}deg", self.latch.p50, self.latch.p99, self.latch_aim.p99));
        }
        s.push_str(&format!(" | fov {}", self.fov_level));
        if self.quality > 0 {
            s.push_str(&format!(" | quality {}", self.quality));
        }
        if self.clamped > 0 {
            s.push_str(&format!(" | edge clamp {}", self.clamped));
        }
        if self.cut > 0 {
            s.push_str(&format!(" | scene cut {}", self.cut));
        }
        if self.notif != [0, 0] {
            s.push_str(&format!(" | notif cpu {} gpu {}", self.notif[0], self.notif[1]));
        }
        s
    }

    /// Short HUD rows: numbers and labels only (BRIEF: minimal text).
    pub fn hud_rows(&self) -> [String; 5] {
        let audio = match &self.audio {
            Some(a) => format!(
                "AUD {}/{} {} XR {} LAT {}",
                a.burst,
                a.buffer,
                if a.exclusive { "EX" } else { "SH" },
                a.xruns,
                a.latency_ms.map_or("-".into(), |l| format!("{l:.0}"))
            ),
            None => "AUD OFF".into(),
        };
        let mut errors = if self.n_err > 0 { format!("ERR {:+.0} SD {:.0}", self.err_mean, self.err_sd) } else { "ERR -".into() };
        if let Some(a) = &self.audio {
            errors.push_str(&format!(" SFX DROP {}", a.voice_drops.min(99999)));
        }
        [
            format!("{:.0}HZ MISS {} FRM {:.1}/{:.1}", self.hz, self.missed, self.frame.p50, self.frame.p99),
            format!("CPU {:.1}/{:.1} GPU {:.1}/{:.1}", self.cpu.p50, self.cpu.p99, self.gpu.p50, self.gpu.p99),
            format!("TAP>APP {:.0} EYE {:.0}/{:.0}", self.sync.p99, self.edge.p50, self.edge.p99),
            audio,
            errors,
        ]
    }
}

/// Highest offered rate at or below `want` (0.5 Hz tolerance), else
/// `fallback` if offered, else None (leave the runtime's choice).
pub fn pick_refresh(rates: &[f32], want: f32, fallback: f32) -> Option<f32> {
    rates
        .iter()
        .copied()
        .filter(|r| *r <= want + 0.5)
        .max_by(f32::total_cmp)
        .or_else(|| rates.iter().copied().find(|r| (r - fallback).abs() < 0.5))
}

fn opt_ms(v: Option<f32>) -> String {
    v.map_or_else(|| "n/a".into(), |v| format!("{v:.1}ms"))
}

/// `debug.pulsefire.scale`: eye buffer size in percent of the runtime's
/// recommendation (50-150; anything else is 100).
pub fn eye_scale(property: &[u8]) -> u32 {
    let percent = std::str::from_utf8(property).ok().and_then(|s| s.trim().parse().ok());
    percent.filter(|p| (50..=150).contains(p)).unwrap_or(100)
}

/// One side of the eye buffer at `percent`: a multiple of 16 no larger than
/// the runtime allows. 100 is the recommendation untouched.
pub fn scaled_side(recommended: u32, max: u32, percent: u32) -> u32 {
    if percent == 100 {
        return recommended;
    }
    let want = (recommended * percent / 100 + 8) / 16 * 16;
    want.min(max.max(recommended)).max(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_wait_uses_paired_samples() {
        let mut perf = Perf::default();
        for (wait, lead) in [(5, 15), (15, 10), (15, 15)] {
            let start = wait * 1_000_000;
            let display = start + lead * 1_000_000;
            perf.edge(0, display);
            perf.edge_frame(0, start, display);
        }
        let p = perf.tick(None);
        assert_eq!(p.edge.p50 - p.lead.p50, 10.0);
        assert_eq!(p.frame_wait.p50, 15.0);
    }

    #[test]
    fn eye_buffer_scale_is_bounded() {
        assert_eq!([&b""[..], b"off", b"123", b"49", b"151", b"-5", b"125\n"].map(eye_scale), [100, 100, 123, 100, 100, 100, 125]);
        // Quest 3: 1680x1760 recommended, 2064x2208 panel.
        assert_eq!([scaled_side(1680, 8192, 123), scaled_side(1760, 8192, 123)], [2064, 2160]);
        assert_eq!(scaled_side(1683, 1683, 100), 1683, "untouched");
        assert_eq!(scaled_side(1680, 1800, 150), 1800, "the runtime's limit");
        assert_eq!(scaled_side(1680, 0, 150), 1680, "a limit below the recommendation is ignored");
    }

    #[test]
    fn graph_reads_the_newest_frames_through_the_ring() {
        let mut w = Window::default();
        assert_eq!(w.recent().count(), 0);
        for i in 0..WINDOW + 3 {
            w.push(i as f32);
        }
        let newest: Vec<f32> = w.recent().take(4).collect();
        assert_eq!(newest, [602.0, 601.0, 600.0, 599.0]);
        assert_eq!(w.recent().count(), WINDOW);
        let mut perf = Perf::default();
        assert_eq!(perf.graph().count(), 0, "nothing before two frames");
        for (i, ms) in [0, 11, 22, 55].into_iter().enumerate() {
            perf.frame(ms * 1_000_000 + i as i64 * 1_000, 11_111_111, 4_000_000);
        }
        perf.gpu(5_000_000);
        let bars: Vec<_> = perf.graph().collect();
        assert_eq!(bars.len(), 3);
        use crate::frame_graph::Tone;
        assert_eq!(bars.iter().map(|b| b.tone).collect::<Vec<_>>(), [Tone::Lost, Tone::Kept, Tone::Kept]);
        assert!(bars[0].gpu.is_some() && bars[1].gpu.is_none());
    }

    #[test]
    fn percentiles_are_nearest_rank_over_the_window() {
        let mut w = Window::default();
        let mut scratch = [0.0; WINDOW];
        assert_eq!(w.percentiles(&mut scratch), Pct::default());
        for i in 1..=100 {
            w.push(i as f32);
        }
        let p = w.percentiles(&mut scratch);
        assert_eq!((p.p50, p.p99, p.max), (50.0, 99.0, 100.0));
        // Old samples roll out once the ring is full.
        for _ in 0..WINDOW {
            w.push(1.0);
        }
        let p = w.percentiles(&mut scratch);
        assert_eq!((p.p50, p.p99, p.max, w.len()), (1.0, 1.0, 1.0, WINDOW));
    }

    #[test]
    fn refresh_pick_prefers_highest_at_or_below_the_setting() {
        let quest3 = [72.0, 80.0, 90.0, 120.0];
        assert_eq!(pick_refresh(&quest3, 120.0, 90.0), Some(120.0));
        assert_eq!(pick_refresh(&quest3, 90.0, 90.0), Some(90.0));
        assert_eq!(pick_refresh(&[72.0, 90.0], 120.0, 90.0), Some(90.0));
        assert_eq!(pick_refresh(&[120.0], 90.0, 90.0), None);
        assert_eq!(pick_refresh(&[], 120.0, 90.0), None);
    }

    #[test]
    fn frames_missed_and_hz_at_90_and_120() {
        for hz in [90.0f64, 120.0] {
            let p = (1e9 / hz) as i64;
            let mut perf = Perf::default();
            let mut t = 0;
            for i in 0..200 {
                t += if i == 100 { 2 * p } else { p };
                perf.frame(t, p, 3_000_000);
            }
            let s = *perf.tick(None);
            assert!((s.hz - hz as f32).abs() < 0.5, "{}", s.hz);
            assert_eq!((s.frames, s.missed), (199, 1));
            assert!((s.frame.p50 - (p as f32 / 1e6)).abs() < 0.01);
            assert!((s.frame.max - 2.0 * p as f32 / 1e6).abs() < 0.01);
            assert!((s.cpu.p99 - 3.0).abs() < 1e-3);
        }
    }

    #[test]
    fn gap_excludes_pause_from_intervals() {
        let mut perf = Perf::default();
        perf.frame(0, 11_111_111, 0);
        perf.frame(11_111_111, 11_111_111, 0);
        perf.gap();
        perf.frame(10_000_000_000, 11_111_111, 0);
        let s = *perf.tick(None);
        assert_eq!((s.frames, s.missed), (1, 0));
    }

    #[test]
    fn judgement_ticks_keep_the_latest_in_order_with_mean_and_sd() {
        let mut perf = Perf::default();
        for i in 0..20 {
            perf.judgement(if i % 2 == 0 { 10.0 } else { -10.0 });
        }
        perf.judgement(5.0);
        let s = *perf.tick(None);
        assert_eq!(s.n_err, ERR_TICKS);
        assert_eq!(s.errs[ERR_TICKS - 1], 5.0);
        assert_eq!(s.errs[ERR_TICKS - 2], -10.0);
        assert!((s.err_mean - 5.0 / 21.0).abs() < 1e-3);
        assert!((s.err_sd - 10.0).abs() < 0.2, "{}", s.err_sd);
        perf.reset_judgements();
        let s = *perf.tick(None);
        assert_eq!((s.n_err, s.err_mean, s.err_sd), (0, 0.0, 0.0));
        assert_eq!(s.seq, 2);
    }

    #[test]
    fn log_line_and_hud_rows_use_only_hud_font_glyphs() {
        let mut perf = Perf::default();
        perf.frame(0, 8_333_333, 2_500_000);
        perf.frame(8_333_333, 8_333_333, 2_500_000);
        perf.edge(0, 25_000_000);
        perf.edge_sync(0, 4_000_000);
        perf.fov_level = 2;
        perf.notify(true, 25);
        perf.gpu(6_400_000);
        perf.judgement(-7.0);
        perf.latched(2_500_000, 0.125);
        let audio = AudioFacts {
            rate: 48_000,
            burst: 96,
            buffer: 192,
            exclusive: true,
            xruns: 0,
            sfx_dropped: 9,
            voice_drops: 7,
            latency_ms: Some(9.5),
            anchor_age_ms: Some(2.0),
            callback: CallbackSnap { n: 500, p99_ms: 0.15, max_ms: 0.4, over_budget: 0 },
        };
        let s = *perf.tick(Some(audio));
        let line = s.log_line();
        assert!(line.starts_with("perf 120Hz"), "{line}");
        assert!(line.contains("edge->display p50 25.0"), "{line}");
        assert!(line.contains("gpu p50 6.40"), "{line}");
        assert!(line.contains("excl") && line.contains("err mean -7.0"), "{line}");
        assert!(line.contains("cb p99 0.15 max 0.40ms over 0"), "{line}");
        assert!(line.contains("edge->sync p50 4.0") && line.contains("fov 2"), "{line}");
        assert!(line.contains("latch p50 2.50 p99 2.50ms aim p99 0.125deg"), "{line}");
        assert!(line.contains("notif cpu 0 gpu 25"), "{line}");
        assert!(s.hud_rows()[2].starts_with("TAP>APP 4 EYE 25/25"), "{:?}", s.hud_rows());
        assert!(s.hud_rows()[4].ends_with("SFX DROP 7"));
        for row in s.hud_rows() {
            assert!(row.len() <= 32, "{row}");
            for c in row.chars() {
                let mut ink = false;
                pulsefire_game::font::for_each_run(&c.to_string(), |_, _, _| ink = true);
                assert!(c == ' ' || ink, "{c:?} has no glyph in {row}");
            }
        }
    }

    #[test]
    fn callback_stats_p99_max_over_budget_and_reset() {
        let cb = CallbackStats::default();
        // 990 fast callbacks (0.1 ms), 10 slow ones (1.2 ms), one 9 ms outlier.
        for _ in 0..990 {
            cb.record(100_000, 2_000_000);
        }
        for _ in 0..10 {
            cb.record(1_200_000, 2_000_000);
        }
        cb.record(9_000_000, 2_000_000);
        let s = cb.take();
        assert_eq!(s.n, 1001);
        assert_eq!(s.over_budget, 1);
        assert!((s.max_ms - 9.0).abs() < 1e-4, "{s:?}");
        // Rank 991 of 1001 falls in the slow bin [1.200, 1.225) ms.
        assert!((s.p99_ms - 1.225).abs() < 1e-4, "{s:?}");
        assert_eq!(cb.take(), CallbackSnap::default());
        cb.record(10_000, 2_000_000);
        let s = cb.take();
        assert_eq!(s.n, 1);
        assert!((s.p99_ms - 0.01).abs() < 1e-6, "p99 capped at max: {s:?}");
    }
}
