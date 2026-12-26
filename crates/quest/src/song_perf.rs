//! Whole-song frame timing for the first headset sessions: one logcat line
//! when a run ends (grep `perf song`), so a song's slow tail is not lost
//! between the once-a-second `perf` lines, whose windows cover 5 s.
//!
//! Only frames of live play count (no menus, pause, WATCH or ending). Per
//! song it keeps fixed histograms of the display interval, CPU and GPU frame
//! time; percentiles, the mean of the worst 1 % and the maximum come from
//! them. A frame is late when its display came over 1.5 periods after the
//! one before; the periods it skipped count as dropped.
//!
//! A GPU time is read back one or two frames after its frame was drawn, so
//! each sample carries the run its frame was drawn in: a menu frame's GPU
//! time read in a song's first frames, or a song's last ones read after it
//! has ended, count for no run.
//!
//! The runtime's own count of dropped frames (`perfmeta` `comp dropped`)
//! is sampled once a second during live play and goes on the end of the
//! line, so the game's `late` count can be set beside the compositor's.
//! Whether that counter is a running total or a count per second is not
//! known before a headset session, so both readings are kept: `rise` (gains
//! between live samples of a running total) and `sum` (right for a
//! count per second).
//!
//! Allocation-free per frame: the histograms are boxed once; only the
//! summary line at the end of a run allocates.

use pulsefire_core::chart::Difficulty;

/// Histogram bin width.
const BIN_NS: i64 = 100_000;
/// 0.1 ms bins up to 51.2 ms; the last bin collects everything slower.
const BINS: usize = 512;

/// A run, told apart from the next (RESTART keeps song and difficulty).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunKey {
    pub song: &'static str,
    pub diff: Difficulty,
    pub gen: u32,
}

/// Fixed histogram with an exact maximum, and the exact sum of the samples
/// in its last bin (stalls past 51.2 ms are rare and matter most).
struct Hist {
    bins: [u32; BINS],
    n: u32,
    max_ns: i64,
    over_ns: i64,
}

impl Hist {
    fn push(&mut self, ns: i64) {
        let ns = ns.max(0);
        let bin = ((ns / BIN_NS) as usize).min(BINS - 1);
        self.bins[bin] += 1;
        if bin == BINS - 1 {
            self.over_ns = self.over_ns.saturating_add(ns);
        }
        self.n += 1;
        self.max_ns = self.max_ns.max(ns);
    }

    fn clear(&mut self) {
        self.bins = [0; BINS];
        self.n = 0;
        self.max_ns = 0;
        self.over_ns = 0;
    }

    /// Upper edge of the bin holding the nearest-rank `p` sample, ms (at
    /// most the maximum).
    fn pct(&self, p: f64) -> f32 {
        if self.n == 0 {
            return 0.0;
        }
        let rank = ((f64::from(self.n) * p).ceil() as u32).max(1);
        let mut seen = 0;
        let mut at = BINS - 1;
        for (i, &c) in self.bins.iter().enumerate() {
            seen += c;
            if seen >= rank {
                at = i;
                break;
            }
        }
        if at == BINS - 1 {
            return ms(self.max_ns);
        }
        ms(((at as i64 + 1) * BIN_NS).min(self.max_ns))
    }

    /// Mean of the slowest 1 % (at least one sample), ms: bin middles,
    /// except the slowest sample, which is exact, and the last bin's, which
    /// count at the mean of its other samples.
    fn worst_1pct(&self) -> f32 {
        if self.n == 0 {
            return 0.0;
        }
        let want = self.n.div_ceil(100);
        let mut left = want - 1;
        let mut sum = self.max_ns as f64;
        let mut first = true;
        for (i, &c) in self.bins.iter().enumerate().rev() {
            // The maximum is already counted, once, from its own bin.
            let c = if first && c > 0 {
                first = false;
                c - 1
            } else {
                c
            };
            let take = c.min(left);
            let mid = if i == BINS - 1 && c > 0 {
                // `c` here leaves out the maximum, which is in this bin.
                (self.over_ns - self.max_ns) as f64 / f64::from(c)
            } else {
                ((i as i64 * BIN_NS + BIN_NS / 2) as f64).min(self.max_ns as f64)
            };
            sum += f64::from(take) * mid;
            left -= take;
            if left == 0 {
                break;
            }
        }
        (sum / f64::from(want) / 1e6) as f32
    }
}

fn ms(ns: i64) -> f32 {
    ns as f32 / 1e6
}

pub struct SongPerf {
    run: Option<RunKey>,
    frame: Box<Hist>,
    cpu: Box<Hist>,
    gpu: Box<Hist>,
    last_display: Option<i64>,
    period_ns: i64,
    late: u32,
    dropped: u32,
    comp: Comp,
}

/// Once-a-second samples of the compositor's dropped-frame counter.
#[derive(Clone, Copy, Default)]
struct Comp {
    samples: u32,
    last: Option<u64>,
    rise: u64,
    sum: u64,
}

impl Default for SongPerf {
    fn default() -> Self {
        let hist = || Box::new(Hist { bins: [0; BINS], n: 0, max_ns: 0, over_ns: 0 });
        SongPerf { run: None, frame: hist(), cpu: hist(), gpu: hist(), last_display: None, period_ns: 0, late: 0, dropped: 0, comp: Comp::default() }
    }
}

impl SongPerf {
    /// Once a frame, before its samples: the run on now (`None` outside a
    /// run). The summary of a run that has just ended, if it had frames.
    pub fn follow(&mut self, run: Option<RunKey>) -> Option<String> {
        if run == self.run {
            return None;
        }
        let line = self.run.filter(|_| self.cpu.n > 0).map(|k| self.line(k));
        for h in [&mut self.frame, &mut self.cpu, &mut self.gpu] {
            h.clear();
        }
        (self.last_display, self.late, self.dropped, self.run) = (None, 0, 0, run);
        self.comp = Comp::default();
        line
    }

    /// One rendered frame of live play: predicted display time, the
    /// runtime's display period and the CPU frame time. Call `gap` for
    /// frames that are not live play, so a pause is not an interval.
    pub fn frame(&mut self, display_ns: i64, period_ns: i64, cpu_ns: i64) {
        if self.run.is_none() {
            return;
        }
        self.period_ns = period_ns;
        if let Some(last) = self.last_display.replace(display_ns) {
            let dt = display_ns - last;
            self.frame.push(dt);
            if period_ns > 0 && dt * 2 > period_ns * 3 {
                self.late += 1;
                self.dropped += ((dt + period_ns / 2) / period_ns - 1).max(1) as u32;
            }
        }
        self.cpu.push(cpu_ns);
    }

    /// A frame that is not live play (pause, ending, a display gap).
    pub fn gap(&mut self) {
        self.last_display = None;
        self.comp.last = None;
    }

    /// On the first frame and after a gap, baseline a cumulative counter
    /// without adding an extra reading to the once-a-second sum.
    pub fn comp_start(&mut self, read: impl FnOnce() -> Option<u64>) {
        if self.run.is_some() && self.last_display.is_none() {
            self.comp.last = read();
        }
    }

    /// GPU time of a frame's command buffer, read back later: `drawn_in` is
    /// the run that frame was live play of (`None` if it was not), taken
    /// when it was drawn. It counts only for that run, and only while that
    /// run is still on.
    pub fn gpu(&mut self, ns: i64, drawn_in: Option<RunKey>) {
        if drawn_in.is_some() && drawn_in == self.run {
            self.gpu.push(ns);
        }
    }

    /// The compositor's dropped-frame counter, read once a second; `live`
    /// is the run in live play now (`None` in a menu or pause). Counts only
    /// for the run that is on.
    pub fn comp_dropped(&mut self, count: u64, live: Option<RunKey>) {
        if live.is_none() || live != self.run {
            return;
        }
        let c = &mut self.comp;
        if let Some(last) = c.last.replace(count) {
            c.rise = c.rise.saturating_add(count.saturating_sub(last));
        }
        c.samples += 1;
        c.sum = c.sum.saturating_add(count);
    }

    fn line(&self, k: RunKey) -> String {
        let hz = if self.period_ns > 0 { 1e9 / self.period_ns as f64 } else { 0.0 };
        let part = |name: &str, h: &Hist| {
            format!(
                "{name} p50 {:.2} p99 {:.2} worst1% {:.2} max {:.2}ms",
                h.pct(0.50),
                h.pct(0.99),
                h.worst_1pct(),
                ms(h.max_ns)
            )
        };
        let c = &self.comp;
        let comp = if c.samples > 0 {
            format!(" | comp dropped samples {} rise {} sum {}", c.samples, c.rise, c.sum)
        } else {
            String::new()
        };
        format!(
            "perf song {} {:?} run {} {:.0}Hz frames {} late {} dropped {} | {} | {} | {}{comp}",
            k.song,
            k.diff,
            k.gen,
            hz,
            self.cpu.n,
            self.late,
            self.dropped,
            part("frame", &self.frame),
            part("cpu", &self.cpu),
            part("gpu", &self.gpu)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P90: i64 = 11_111_111;

    fn key(gen: u32) -> Option<RunKey> {
        Some(RunKey { song: "glasswork", diff: Difficulty::Normal, gen })
    }

    #[test]
    fn a_run_reports_once_when_it_ends_with_late_and_dropped_frames() {
        let mut p = SongPerf::default();
        assert_eq!(p.follow(None), None);
        assert_eq!(p.follow(key(1)), None);
        let mut t = 0;
        for i in 0..200 {
            assert_eq!(p.follow(key(1)), None);
            // Frame 100 is shown two periods late: one late, two dropped.
            t += if i == 100 { 3 * P90 } else { P90 };
            p.frame(t, P90, 4_030_000 + if i == 150 { 20_000_000 } else { 0 });
            p.gpu(6_000_000, key(1));
        }
        let line = p.follow(None).expect("summary at the end of the run");
        assert!(line.starts_with("perf song glasswork Normal run 1 90Hz frames 200 late 1 dropped 2 | frame p50 11.20"), "{line}");
        assert!(line.contains("max 33.33ms"), "{line}");
        // Percentiles are bin upper edges. The worst 1 % of 200 CPU frames
        // are two: 24.03 ms (exact) and 4.05 ms (its bin's middle).
        assert!(line.contains("| cpu p50 4.10 p99 4.10 worst1% 14.04 max 24.03ms"), "{line}");
        assert!(line.contains("| gpu p50 6.00 p99 6.00 worst1% 6.00 max 6.00ms"), "{line}");
        assert_eq!(p.follow(None), None, "reported once");
    }

    #[test]
    fn restart_and_pause_split_runs_and_intervals() {
        let mut p = SongPerf::default();
        p.follow(key(1));
        p.frame(0, P90, 1_000_000);
        p.frame(P90, P90, 1_000_000);
        // Paused for a second: not an interval, not late.
        p.gap();
        p.frame(P90 * 100, P90, 1_000_000);
        p.frame(P90 * 101, P90, 1_000_000);
        // RESTART: same song and difficulty, a new run.
        let line = p.follow(key(2)).unwrap();
        assert!(line.contains("run 1 90Hz frames 4 late 0 dropped 0"), "{line}");
        // A run without frames (left before its first live frame) says nothing.
        assert_eq!(p.follow(None), None);
        // Outside a run nothing is kept.
        p.frame(0, P90, 1_000_000);
        p.gpu(1, None);
        assert_eq!(p.follow(key(3)), None);
        assert_eq!(p.cpu.n, 0);
        assert_eq!(p.gpu.n, 0);
    }

    #[test]
    fn slow_tail_beyond_the_histogram_is_kept_exactly() {
        let mut h = Hist { bins: [0; BINS], n: 0, max_ns: 0, over_ns: 0 };
        for _ in 0..99 {
            h.push(2_050_000);
        }
        h.push(250_000_000);
        assert_eq!(h.pct(0.5), 2.1);
        assert_eq!(h.pct(1.0), 250.0);
        assert_eq!(h.worst_1pct(), 250.0);
        h.clear();
        assert_eq!((h.pct(0.99), h.worst_1pct()), (0.0, 0.0));
    }

    #[test]
    fn stalls_past_the_last_bin_count_at_their_own_length() {
        let mut h = Hist { bins: [0; BINS], n: 0, max_ns: 0, over_ns: 0 };
        for _ in 0..198 {
            h.push(11_000_000);
        }
        // Two stalls, both past the last bin: the worst 1 % of 200 frames
        // is their mean, not one stall and a bin edge at 51.15 ms.
        h.push(150_000_000);
        h.push(250_000_000);
        assert_eq!(h.worst_1pct(), 200.0);
        // A third, shorter stall falls out of the worst two; the rest still
        // count at their mean past the maximum.
        for _ in 0..98 {
            h.push(11_000_000);
        }
        h.push(90_000_000);
        h.push(130_000_000);
        // 300 frames: the worst 3 are 250 (exact) and two at (150+90+130)/3.
        let want = (250.0 + 2.0 * (370.0 / 3.0)) / 3.0;
        assert!((h.worst_1pct() - want).abs() < 1e-3, "{}", h.worst_1pct());
        h.clear();
        assert_eq!(h.over_ns, 0);
    }

    #[test]
    fn compositor_counts_the_first_second_and_skips_pauses_and_resets() {
        let mut p = SongPerf::default();
        p.follow(key(1));
        p.comp_start(|| Some(20));
        p.frame(0, P90, 1_000_000);
        p.comp_start(|| panic!("already playing"));
        p.comp_dropped(23, key(1));
        p.gap();
        p.comp_start(|| Some(50));
        p.frame(100 * P90, P90, 1_000_000);
        for n in [52, 1, 2] {
            p.comp_dropped(n, key(1));
        }
        assert!(p.follow(None).unwrap().ends_with("samples 4 rise 6 sum 78"));
    }

    #[test]
    fn the_compositors_dropped_frames_go_on_the_end_of_the_run_they_were_read_in() {
        let mut p = SongPerf::default();
        // Read in the menu: no run takes it.
        p.comp_dropped(40, None);
        p.follow(key(1));
        p.frame(0, P90, 1_000_000);
        // Paused (not live) and another run's reading do not count.
        p.comp_dropped(41, None);
        p.comp_dropped(41, key(7));
        for n in [42, 42, 45, 46] {
            p.comp_dropped(n, key(1));
        }
        let line = p.follow(key(2)).unwrap();
        assert!(line.ends_with(" | comp dropped samples 4 rise 4 sum 175"), "{line}");
        // The next run starts again; without samples the part is left out.
        p.frame(0, P90, 1_000_000);
        let line = p.follow(None).unwrap();
        assert!(line.ends_with("max 0.00ms"), "{line}");
        assert!(!line.contains("comp"), "{line}");
        // A counter that went back (a new session) rises by nothing.
        p.follow(key(3));
        p.frame(0, P90, 1_000_000);
        p.comp_dropped(9, key(3));
        p.comp_dropped(2, key(3));
        assert!(p.follow(None).unwrap().ends_with("samples 2 rise 0 sum 11"));
    }

    #[test]
    fn gpu_times_count_for_the_run_their_frame_was_drawn_in() {
        let mut p = SongPerf::default();
        // A menu frame's GPU time read back in the song's first frame.
        p.follow(key(1));
        p.gpu(40_000_000, None);
        p.frame(0, P90, 1_000_000);
        p.gpu(5_000_000, key(1));
        p.frame(P90, P90, 1_000_000);
        // The last live frame's time, read after RESTART: no run takes it.
        let line = p.follow(key(2)).unwrap();
        p.gpu(60_000_000, key(1));
        assert!(line.contains("| gpu p50 5.00 p99 5.00 worst1% 5.00 max 5.00ms"), "{line}");
        assert_eq!(p.gpu.n, 0);
        // A paused frame of this run (drawn_in None) is not live play.
        p.gpu(7_000_000, None);
        p.gpu(6_000_000, key(2));
        assert_eq!((p.gpu.n, p.gpu.max_ns), (1, 6_000_000));
    }
}
