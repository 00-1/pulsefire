//! Tempo map: musical ticks -> song frames, exactly.
//!
//! Each segment start is kept as an exact rational number of seconds so tempo
//! changes never accumulate rounding drift; each event is rounded to the
//! nearest frame exactly once.

/// Ticks per quarter note used by all charts.
pub const PPQ: u32 = 480;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TempoChange {
    pub tick: u64,
    /// Beats per minute * 1000 (e.g. 128.5 BPM = 128_500).
    pub bpm_milli: u32,
}

#[derive(Clone, Copy, Debug)]
struct Seg {
    tick: u64,
    bpm_milli: u32,
    /// Start time in seconds as num/den (reduced).
    num: i128,
    den: i128,
}

#[derive(Clone, Debug)]
pub struct TempoMap {
    segs: Vec<Seg>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TempoError {
    Empty,
    FirstNotAtZero,
    NotIncreasing(u64),
    BadBpm(u32),
    /// Too many distinct tempi for exact arithmetic (denominator overflow guard).
    TooComplex,
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

fn add(n1: i128, d1: i128, n2: i128, d2: i128) -> (i128, i128) {
    let g = gcd(d1, d2);
    let den = d1 / g * d2;
    let num = n1 * (den / d1) + n2 * (den / d2);
    let r = gcd(num, den);
    (num / r, den / r)
}

/// Rounds num/den (den > 0) to the nearest integer, ties away from zero.
fn round_div(num: i128, den: i128) -> i128 {
    if num >= 0 {
        (2 * num + den).div_euclid(2 * den)
    } else {
        -((-2 * num + den).div_euclid(2 * den))
    }
}

impl TempoMap {
    pub fn new(changes: &[TempoChange]) -> Result<Self, TempoError> {
        let first = changes.first().ok_or(TempoError::Empty)?;
        if first.tick != 0 {
            return Err(TempoError::FirstNotAtZero);
        }
        let mut segs: Vec<Seg> = Vec::with_capacity(changes.len());
        for c in changes {
            // 1 BPM .. 1000 BPM
            if !(1_000..=1_000_000).contains(&c.bpm_milli) {
                return Err(TempoError::BadBpm(c.bpm_milli));
            }
            let (num, den) = match segs.last() {
                None => (0, 1),
                Some(p) => {
                    if c.tick <= p.tick {
                        return Err(TempoError::NotIncreasing(c.tick));
                    }
                    let (dn, dd) = Self::seg_seconds(p.bpm_milli, c.tick - p.tick);
                    add(p.num, p.den, dn, dd)
                }
            };
            if den > 1_000_000_000_000_000 {
                return Err(TempoError::TooComplex);
            }
            segs.push(Seg { tick: c.tick, bpm_milli: c.bpm_milli, num, den });
        }
        Ok(Self { segs })
    }

    pub fn constant(bpm_milli: u32) -> Self {
        Self::new(&[TempoChange { tick: 0, bpm_milli }]).expect("valid bpm")
    }

    /// Seconds spanned by `dticks` at `bpm_milli`, as a reduced fraction.
    fn seg_seconds(bpm_milli: u32, dticks: u64) -> (i128, i128) {
        // ticks / PPQ beats; beats * 60 / (bpm_milli/1000) seconds
        let num = i128::from(dticks) * 60_000;
        let den = i128::from(PPQ) * i128::from(bpm_milli);
        let g = gcd(num, den);
        (num / g, den / g)
    }

    fn seg_for(&self, tick: u64) -> &Seg {
        let i = self.segs.partition_point(|s| s.tick <= tick);
        &self.segs[i.saturating_sub(1)]
    }

    /// Exact time of `tick` in seconds as (num, den).
    pub fn seconds_exact(&self, tick: u64) -> (i128, i128) {
        let s = self.seg_for(tick);
        let (dn, dd) = Self::seg_seconds(s.bpm_milli, tick - s.tick);
        add(s.num, s.den, dn, dd)
    }

    /// Song frame of `tick` at `rate` Hz, rounded once to nearest. A tick
    /// too far for an `i64` frame gives `i64::MAX`, never a wrapped one.
    pub fn tick_to_frame(&self, tick: u64, rate: u32) -> i64 {
        let (n, d) = self.seconds_exact(tick);
        round_div(n * i128::from(rate), d).min(i128::from(i64::MAX)) as i64
    }

    pub fn tick_to_seconds(&self, tick: u64) -> f64 {
        let (n, d) = self.seconds_exact(tick);
        n as f64 / d as f64
    }

    /// Fractional beat position (quarter notes) at a song time in seconds.
    /// For visuals (pulsing to the beat), and rounded to whole beats where
    /// slugs are planned. Never for judgement: it is not exact.
    pub fn beat_at_seconds(&self, secs: f64) -> f64 {
        // Binary search: a shuffled song has hundreds of segments.
        let i = self.segs.partition_point(|s| s.num as f64 / s.den as f64 <= secs);
        let cur = &self.segs[i.saturating_sub(1)];
        let beat_base = cur.tick as f64 / PPQ as f64;
        let start = cur.num as f64 / cur.den as f64;
        beat_base + (secs - start) * (cur.bpm_milli as f64 / 1000.0) / 60.0
    }

    /// [`Self::tick_to_seconds`] in plain floats, for every frame's drawing.
    fn seconds_near(&self, tick: u64) -> f64 {
        let s = self.seg_for(tick);
        s.num as f64 / s.den as f64 + (tick - s.tick) as f64 * 60_000.0 / (f64::from(PPQ) * f64::from(s.bpm_milli))
    }

    /// Beat position for motion the eye follows (the ride): each beat runs at
    /// its own average pace, so a swung map's long and short eighths do not
    /// make the land surge. The same as [`Self::beat_at_seconds`] on every
    /// whole beat, and everywhere while the tempo holds still.
    pub fn even_beat_at_seconds(&self, secs: f64) -> f64 {
        let beat = self.beat_at_seconds(secs);
        // From the first whole beat after the last change the tempo holds,
        // however far on (a wild clock stamp, or infinity).
        let last = self.segs.last().map_or(0, |s| s.tick);
        if beat >= last.div_ceil(u64::from(PPQ)) as f64 {
            return beat;
        }
        // The count-in runs at the first beat's pace.
        let whole = beat.max(0.0) as u64;
        let (from, to) = (whole * u64::from(PPQ), (whole + 1) * u64::from(PPQ));
        if self.segs.partition_point(|s| s.tick <= from) == self.segs.partition_point(|s| s.tick < to) {
            return beat;
        }
        let (start, end) = (self.seconds_near(from), self.seconds_near(to));
        whole as f64 + (secs - start) / (end - start)
    }

    pub fn bpm_at(&self, tick: u64) -> f64 {
        self.seg_for(tick).bpm_milli as f64 / 1000.0
    }

    pub fn changes(&self) -> impl Iterator<Item = TempoChange> + '_ {
        self.segs.iter().map(|s| TempoChange { tick: s.tick, bpm_milli: s.bpm_milli })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_tempo_frames() {
        let m = TempoMap::constant(120_000);
        // 120 BPM: a beat is 0.5 s
        assert_eq!(m.tick_to_frame(0, 48_000), 0);
        assert_eq!(m.tick_to_frame(480, 48_000), 24_000);
        assert_eq!(m.tick_to_frame(480 * 1000, 48_000), 24_000_000);
        assert_eq!(m.tick_to_frame(1, 44_100), 46); // 45.9375 -> 46
    }

    #[test]
    fn no_drift_across_many_tempo_changes() {
        // 128.333 BPM has a non-terminating frame length; alternate with 97.
        let mut ch = Vec::new();
        for i in 0..200u64 {
            ch.push(TempoChange { tick: i * 480 * 4, bpm_milli: if i % 2 == 0 { 128_333 } else { 97_000 } });
        }
        let m = TempoMap::new(&ch).unwrap();
        // Exact expectation: 100 bars at each tempo.
        let secs = 100.0 * 4.0 * 60.0 / 128.333 + 100.0 * 4.0 * 60.0 / 97.0;
        let f = m.tick_to_frame(200 * 480 * 4, 48_000);
        assert!((f as f64 - secs * 48_000.0).abs() <= 0.5 + 1e-6, "{f} vs {}", secs * 48_000.0);
    }

    #[test]
    fn rejects_bad_maps() {
        assert_eq!(TempoMap::new(&[]).unwrap_err(), TempoError::Empty);
        assert_eq!(
            TempoMap::new(&[TempoChange { tick: 5, bpm_milli: 120_000 }]).unwrap_err(),
            TempoError::FirstNotAtZero
        );
        let dup = [TempoChange { tick: 0, bpm_milli: 120_000 }, TempoChange { tick: 0, bpm_milli: 90_000 }];
        assert_eq!(TempoMap::new(&dup).unwrap_err(), TempoError::NotIncreasing(0));
    }

    /// 2:1 eighths, as the catalogue's shuffles are mapped.
    fn swung(bpm_milli: u32, eighths: u64) -> TempoMap {
        let eighth = |i: u64| TempoChange { tick: i * 240, bpm_milli: if i % 2 == 0 { bpm_milli * 3 / 4 } else { bpm_milli * 3 / 2 } };
        TempoMap::new(&(0..eighths).map(eighth).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn an_even_beat_does_not_surge_in_a_swung_map() {
        let m = swung(120_000, 128);
        for k in 0..64u64 {
            let s = m.tick_to_seconds(k * 480);
            assert!((m.even_beat_at_seconds(s) - k as f64).abs() < 1e-9, "beat {k}");
        }
        // From the count-in on, two beats a second at any moment.
        for i in -270..2800 {
            let s = f64::from(i) / 90.0;
            assert!((m.even_beat_at_seconds(s) - 2.0 * s).abs() < 1e-9, "{s} s");
        }
        assert!((m.beat_at_seconds(0.25) - 0.375).abs() < 1e-9, "the music's own beat still swings");
    }

    #[test]
    fn an_even_beat_is_the_beat_where_the_tempo_holds() {
        let m = TempoMap::new(&[TempoChange { tick: 0, bpm_milli: 105_000 }, TempoChange { tick: 480 * 4, bpm_milli: 140_000 }]).unwrap();
        for i in -200..2000 {
            let s = f64::from(i) / 90.0;
            assert_eq!(m.even_beat_at_seconds(s), m.beat_at_seconds(s), "{s} s");
        }
    }

    #[test]
    fn beat_position_follows_changes() {
        let m = TempoMap::new(&[
            TempoChange { tick: 0, bpm_milli: 120_000 },
            TempoChange { tick: 480 * 4, bpm_milli: 60_000 },
        ])
        .unwrap();
        assert!((m.beat_at_seconds(1.0) - 2.0).abs() < 1e-9);
        assert!((m.beat_at_seconds(3.0) - 5.0).abs() < 1e-9);
        assert!((m.tick_to_seconds(480 * 5) - 3.0).abs() < 1e-12);
    }
}
