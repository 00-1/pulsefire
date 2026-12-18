//! Rolling frame-pacing and input-latency statistics, logged periodically on
//! device. Kept allocation-free after construction.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub frames: u32,
    pub mean_ms: f64,
    pub max_ms: f64,
    /// Frames whose interval exceeded 1.5x the runtime's display period.
    pub missed: u32,
    pub edges: u32,
    /// Mean of (predicted display time - trigger edge time) for edges seen.
    pub edge_to_display_ms: f64,
    pub edge_to_display_max_ms: f64,
}

#[derive(Debug, Default)]
pub struct FrameStats {
    last_ns: Option<i64>,
    frames: u32,
    sum_ns: i64,
    max_ns: i64,
    missed: u32,
    edges: u32,
    edge_sum_ns: i64,
    edge_max_ns: i64,
}

impl FrameStats {
    /// Break interval continuity across pauses and frames without projections.
    pub fn gap(&mut self) {
        self.last_ns = None;
    }

    /// Record one frame's predicted display time and the runtime's period.
    pub fn frame(&mut self, display_ns: i64, period_ns: i64) {
        if let Some(last) = self.last_ns {
            let dt = display_ns - last;
            self.frames += 1;
            self.sum_ns += dt;
            self.max_ns = self.max_ns.max(dt);
            if period_ns > 0 && dt * 2 > period_ns * 3 {
                self.missed += 1;
            }
        }
        self.last_ns = Some(display_ns);
    }

    /// Record a trigger edge drawn at `display_ns` that happened at `edge_ns`.
    pub fn edge(&mut self, edge_ns: i64, display_ns: i64) {
        let d = (display_ns - edge_ns).max(0);
        self.edges += 1;
        self.edge_sum_ns += d;
        self.edge_max_ns = self.edge_max_ns.max(d);
    }

    /// Return the summary since the last take and reset counters (keeps the
    /// last timestamp so intervals stay continuous).
    pub fn take(&mut self) -> Summary {
        let ms = |ns: i64| ns as f64 / 1e6;
        let s = Summary {
            frames: self.frames,
            mean_ms: if self.frames > 0 { ms(self.sum_ns) / self.frames as f64 } else { 0.0 },
            max_ms: ms(self.max_ns),
            missed: self.missed,
            edges: self.edges,
            edge_to_display_ms: if self.edges > 0 { ms(self.edge_sum_ns) / self.edges as f64 } else { 0.0 },
            edge_to_display_max_ms: ms(self.edge_max_ns),
        };
        *self = FrameStats { last_ns: self.last_ns, ..Default::default() };
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_keeps_samples_but_excludes_suspension() {
        let mut s = FrameStats::default();
        for t in [0, 10] { s.frame(t, 10); }
        s.gap();
        for t in [1000, 1010] { s.frame(t, 10); }
        let summary = s.take();
        assert_eq!((summary.frames, summary.missed), (2, 0));
    }

    #[test]
    fn counts_missed_frames_at_90hz() {
        let p = 11_111_111;
        let mut s = FrameStats::default();
        let mut t = 0;
        for i in 0..10 {
            t += if i == 5 { 2 * p } else { p };
            s.frame(t, p);
        }
        s.edge(t - 30_000_000, t);
        let sum = s.take();
        assert_eq!(sum.frames, 9);
        assert_eq!(sum.missed, 1);
        assert!((sum.max_ms - 22.222).abs() < 0.01);
        assert_eq!(sum.edges, 1);
        assert!((sum.edge_to_display_ms - 30.0).abs() < 1e-9);
        let next = s.take();
        assert_eq!(next.frames, 0);
        s.frame(t + p, p);
        assert_eq!(s.take().frames, 1);
    }
}
