//! Replays (`.pfr`, GAME_DESIGN §10): the ordered input records of one run,
//! enough to reproduce its outcomes and score bit for bit.
//!
//! Layout (little-endian):
//! ```text
//! "PFR1"            magic
//! u16               format version (2; version 1 files lack the speed field)
//! [u8; 32]          chart hash (SHA-256 of canonical chart text)
//! u32               sample rate (song frames per second)
//! i32, i32          input and visual offsets, ms (informational)
//! u32               flags: bit 0 No-Fail, bit 1 seated, bit 2 assist
//! f32 x 3           arena head position (stage space, metres)
//! u16               note speed, percent (v2+; v1 reads as 100)
//! u32               record count
//! records, 34 bytes each:
//!   i64 frame, u8 hand (0 L, 1 R), u8 kind (0 release, 1 aim, 2 press),
//!   f32 x 3 ray origin, f32 x 3 ray direction
//! ```
//! Records hold corrected song frames, so offsets are not re-applied on
//! playback. Playback feeds each record at its own frame, which gives the
//! same outcome sequence as live play for any sync cadence whose delivery
//! delay stayed within the late-arrival allowance.

use crate::chart::{Chart, Hand};
use crate::geom::{Ray, Vec3};
use crate::judge::{Arena, Input, InputKind, Judge, Outcome};
use crate::score::ScoreState;

pub const MAGIC: &[u8; 4] = b"PFR1";
pub const VERSION: u16 = 2;
pub const FLAG_NO_FAIL: u32 = 1;
pub const FLAG_SEATED: u32 = 2;
pub const FLAG_ASSIST: u32 = 4;
const RECORD_BYTES: usize = 34;
const HEADER_BYTES: usize = 4 + 2 + 32 + 4 + 4 + 4 + 4 + 12 + 2 + 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplayHeader {
    pub chart_hash: [u8; 32],
    pub rate: u32,
    pub input_offset_ms: i32,
    pub visual_offset_ms: i32,
    pub flags: u32,
    pub head: Vec3,
    /// Note speed (approach time divisor), percent.
    pub speed_pct: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Replay {
    pub header: ReplayHeader,
    pub inputs: Vec<Input>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    BadMagic,
    UnsupportedVersion(u16),
    Truncated,
    BadRecord(usize),
    ChartMismatch,
    BadRate,
}

struct Reader<'a> {
    b: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ReplayError> {
        if self.b.len() < n {
            return Err(ReplayError::Truncated);
        }
        let (h, t) = self.b.split_at(n);
        self.b = t;
        Ok(h)
    }
    fn arr<const N: usize>(&mut self) -> Result<[u8; N], ReplayError> {
        Ok(self.take(N)?.try_into().expect("length checked"))
    }
    fn u8(&mut self) -> Result<u8, ReplayError> {
        Ok(self.arr::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, ReplayError> {
        Ok(u16::from_le_bytes(self.arr()?))
    }
    fn u32(&mut self) -> Result<u32, ReplayError> {
        Ok(u32::from_le_bytes(self.arr()?))
    }
    fn i32(&mut self) -> Result<i32, ReplayError> {
        Ok(i32::from_le_bytes(self.arr()?))
    }
    fn i64(&mut self) -> Result<i64, ReplayError> {
        Ok(i64::from_le_bytes(self.arr()?))
    }
    fn f32(&mut self) -> Result<f32, ReplayError> {
        Ok(f32::from_le_bytes(self.arr()?))
    }
    fn vec3(&mut self) -> Result<Vec3, ReplayError> {
        Ok(Vec3 { x: self.f32()?, y: self.f32()?, z: self.f32()? })
    }
}

fn put_vec3(out: &mut Vec<u8>, v: Vec3) {
    for c in [v.x, v.y, v.z] {
        out.extend_from_slice(&c.to_le_bytes());
    }
}

impl Replay {
    pub fn new(chart: &Chart, rate: u32, arena: &Arena, no_fail: bool) -> Replay {
        let mut flags = 0;
        if no_fail {
            flags |= FLAG_NO_FAIL;
        }
        if arena.seated {
            flags |= FLAG_SEATED;
        }
        Replay {
            header: ReplayHeader { chart_hash: chart.hash(), rate, input_offset_ms: 0, visual_offset_ms: 0, flags, head: arena.head, speed_pct: arena.speed_pct },
            inputs: Vec::with_capacity(4096),
        }
    }

    /// Append inputs as they are handed to the judge.
    pub fn record(&mut self, inputs: &[Input]) {
        self.inputs.extend_from_slice(inputs);
    }

    pub fn arena(&self) -> Arena {
        Arena { head: self.header.head, seated: self.header.flags & FLAG_SEATED != 0, speed_pct: self.header.speed_pct, ..Arena::default() }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let h = &self.header;
        let mut out = Vec::with_capacity(HEADER_BYTES + self.inputs.len() * RECORD_BYTES);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&h.chart_hash);
        out.extend_from_slice(&h.rate.to_le_bytes());
        out.extend_from_slice(&h.input_offset_ms.to_le_bytes());
        out.extend_from_slice(&h.visual_offset_ms.to_le_bytes());
        out.extend_from_slice(&h.flags.to_le_bytes());
        put_vec3(&mut out, h.head);
        out.extend_from_slice(&h.speed_pct.to_le_bytes());
        out.extend_from_slice(&(self.inputs.len() as u32).to_le_bytes());
        for e in &self.inputs {
            out.extend_from_slice(&e.frame.to_le_bytes());
            out.push(e.hand as u8);
            out.push(e.kind as u8);
            put_vec3(&mut out, e.ray.origin);
            put_vec3(&mut out, e.ray.dir);
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Replay, ReplayError> {
        let mut r = Reader { b: bytes };
        if r.take(4)? != MAGIC {
            return Err(ReplayError::BadMagic);
        }
        let v = r.u16()?;
        if v != 1 && v != VERSION {
            return Err(ReplayError::UnsupportedVersion(v));
        }
        let header = ReplayHeader {
            chart_hash: r.arr()?,
            rate: r.u32()?,
            input_offset_ms: r.i32()?,
            visual_offset_ms: r.i32()?,
            flags: r.u32()?,
            head: r.vec3()?,
            speed_pct: if v >= 2 { r.u16()? } else { 100 },
        };
        if header.rate == 0 {
            return Err(ReplayError::BadRate);
        }
        let n = r.u32()? as usize;
        if r.b.len() != n.checked_mul(RECORD_BYTES).ok_or(ReplayError::Truncated)? {
            return Err(ReplayError::Truncated);
        }
        let mut inputs = Vec::with_capacity(n);
        for i in 0..n {
            let frame = r.i64()?;
            let hand = match r.u8()? {
                0 => Hand::Left,
                1 => Hand::Right,
                _ => return Err(ReplayError::BadRecord(i)),
            };
            let kind = match r.u8()? {
                0 => InputKind::Release,
                1 => InputKind::Aim,
                2 => InputKind::Press,
                _ => return Err(ReplayError::BadRecord(i)),
            };
            let ray = Ray { origin: r.vec3()?, dir: r.vec3()? };
            inputs.push(Input { frame, hand, kind, ray });
        }
        Ok(Replay { header, inputs })
    }

    /// Re-run the replay against `chart`. Fails if the chart differs.
    pub fn play_back(&self, chart: &Chart) -> Result<(ScoreState, Vec<Outcome>), ReplayError> {
        if chart.hash() != self.header.chart_hash {
            return Err(ReplayError::ChartMismatch);
        }
        let mut judge = Judge::new(chart, self.header.rate, self.arena());
        let mut score = ScoreState::new(chart.difficulty, self.header.flags & FLAG_NO_FAIL != 0);
        let mut out = Vec::new();
        for e in &self.inputs {
            judge.update_inputs(core::slice::from_ref(e), e.frame, &mut out);
        }
        let end = judge.last_frame() + i64::from(self.header.rate) * 2;
        judge.update_inputs(&[], end, &mut out);
        for o in &out {
            score.apply(o);
        }
        Ok((score, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Note, NoteKind};
    use crate::geom::v3;
    use crate::tempo::TempoMap;

    fn chart() -> Chart {
        Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty: crate::chart::Difficulty::Hard,
            seed: 1,
            tempo: TempoMap::constant(120_000),
            lead: None,
            windows_ms: None,
            radius: None,
            notes: (0..8).map(|i| Note::tap(i + 1, 480 * u64::from(i + 1), NoteKind::Any, (i % 7) as u8, 2.0)).collect(),
        }
    }

    #[test]
    fn bytes_round_trip_and_reject_corruption() {
        let c = chart();
        let mut r = Replay::new(&c, 48_000, &Arena::default(), true);
        r.header.input_offset_ms = -12;
        let ray = Ray { origin: v3(0.1, 1.2, -0.3), dir: v3(0.0, 0.1, -1.0) };
        r.record(&[
            Input { frame: -5, hand: Hand::Left, kind: InputKind::Press, ray },
            Input { frame: 24_000, hand: Hand::Right, kind: InputKind::Aim, ray },
            Input { frame: 24_100, hand: Hand::Right, kind: InputKind::Release, ray },
        ]);
        let b = r.to_bytes();
        assert_eq!(b.len(), HEADER_BYTES + 3 * RECORD_BYTES);
        assert_eq!(Replay::from_bytes(&b).unwrap(), r);
        assert_eq!(Replay::from_bytes(&b[..b.len() - 1]).unwrap_err(), ReplayError::Truncated);
        let mut bad = b.clone();
        bad[0] = b'X';
        assert_eq!(Replay::from_bytes(&bad).unwrap_err(), ReplayError::BadMagic);
        let mut bad = b.clone();
        bad[HEADER_BYTES + 8] = 7; // hand of record 0
        assert_eq!(Replay::from_bytes(&bad).unwrap_err(), ReplayError::BadRecord(0));
        let mut other = c.clone();
        other.notes.pop();
        assert_eq!(r.play_back(&other).unwrap_err(), ReplayError::ChartMismatch);
    }

    #[test]
    fn playback_matches_live_polling() {
        let c = chart();
        let rate = 48_000;
        let arena = Arena::default();
        let mut judge = Judge::new(&c, rate, arena);
        // Hit every other note (left hand, 10 ms late), miss the rest.
        let shots: Vec<Input> = judge
            .targets()
            .iter()
            .step_by(2)
            .map(|t| {
                let frame = t.frame + 480;
                let dir = judge.position(t, frame) - arena.head;
                Input { frame, hand: Hand::Left, kind: InputKind::Press, ray: Ray { origin: arena.head, dir } }
            })
            .collect();
        let mut rec = Replay::new(&c, rate, &arena, false);
        let mut live = Vec::new();
        let mut score = ScoreState::new(c.difficulty, false);
        let mut next = 0;
        let mut now = 0;
        while now < judge.last_frame() + 2 * i64::from(rate) {
            let start = next;
            // ~90 Hz syncs, 15 ms delivery delay.
            while next < shots.len() && shots[next].frame + 720 <= now {
                next += 1;
            }
            rec.record(&shots[start..next]);
            let first = live.len();
            judge.update_inputs(&shots[start..next], now, &mut live);
            for o in &live[first..] {
                score.apply(o);
            }
            now += 533;
        }
        let back = Replay::from_bytes(&rec.to_bytes()).unwrap();
        let (s2, out2) = back.play_back(&c).unwrap();
        assert_eq!(out2, live);
        assert_eq!((s2.score, s2.combo, s2.max_combo, s2.miss), (score.score, score.combo, score.max_combo, score.miss));
        assert_eq!(s2.accuracy().to_bits(), score.accuracy().to_bits());
        assert_eq!(s2.health.to_bits(), score.health.to_bits());
        assert!(score.miss == 4 && score.perfect == 4, "{score:?}");
    }

    #[test]
    fn speed_is_stored_and_v1_files_read_as_default_speed() {
        let c = chart();
        let arena = Arena { speed_pct: 130, seated: true, ..Arena::default() };
        let mut r = Replay::new(&c, 48_000, &arena, false);
        let ray = Ray { origin: v3(0.0, 1.6, 0.0), dir: v3(0.0, 0.0, -1.0) };
        r.record(&[Input { frame: 100, hand: Hand::Right, kind: InputKind::Press, ray }]);
        let b = r.to_bytes();
        let back = Replay::from_bytes(&b).unwrap();
        assert_eq!(back.header.speed_pct, 130);
        assert_eq!(back.arena().speed_pct, 130);
        assert!(back.arena().seated);
        // Version 1 layout: no speed field.
        let speed_at = 4 + 2 + 32 + 4 + 4 + 4 + 4 + 12;
        let mut v1 = b[..speed_at].to_vec();
        v1[4..6].copy_from_slice(&1u16.to_le_bytes());
        v1.extend_from_slice(&b[speed_at + 2..]);
        let old = Replay::from_bytes(&v1).unwrap();
        assert_eq!(old.header.speed_pct, 100);
        assert_eq!(old.inputs, r.inputs);
        let mut v9 = b.clone();
        v9[4..6].copy_from_slice(&9u16.to_le_bytes());
        assert_eq!(Replay::from_bytes(&v9).unwrap_err(), ReplayError::UnsupportedVersion(9));
    }

    #[test]
    fn note_speed_scales_approach_and_replays_reproduce_it() {
        let c = chart();
        let rate = 48_000;
        let base = Judge::new(&c, rate, Arena::default()).approach_frames();
        let fast = Arena { speed_pct: 125, ..Arena::default() };
        let judge = Judge::new(&c, rate, fast);
        assert_eq!(judge.approach_frames(), (f64::from(c.difficulty.approach_secs()) / 1.25 * 48_000.0) as i64);
        assert!(judge.approach_frames() < base);
        assert_eq!(
            Judge::new(&c, rate, Arena { speed_pct: 1, ..Arena::default() }).approach_frames(),
            (f64::from(c.difficulty.approach_secs()) / 0.5 * 48_000.0) as i64
        );
        // 30 ms early shots at the target's position on its approach.
        let shots: Vec<Input> = judge
            .targets()
            .iter()
            .map(|t| {
                let frame = t.frame - 1440;
                let dir = judge.position(t, frame) - fast.head;
                Input { frame, hand: Hand::Right, kind: InputKind::Press, ray: Ray { origin: fast.head, dir } }
            })
            .collect();
        let mut rec = Replay::new(&c, rate, &fast, false);
        rec.record(&shots);
        let (s, out) = Replay::from_bytes(&rec.to_bytes()).unwrap().play_back(&c).unwrap();
        assert_eq!(s.miss, 0, "{out:?}");
        assert_eq!(out.len(), shots.len());
    }
}
