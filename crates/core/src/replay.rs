//! Replays (`.pfr`, GAME_DESIGN §10): the ordered input records of one run,
//! enough to reproduce its outcomes and score bit for bit.
//!
//! Layout (little-endian):
//! ```text
//! "PFR1"            magic
//! u16               format version (9 for checksummed saves, 4 while rules remain unknown, 8 with dodge timing markers, 7 with obstacles or head inputs, 6 for lean or a modifier, otherwise 5; v1 lacks the speed field, v1/v2 the pose track,
//!                   v3 the head slot in each pose sample, v1-v4 the rules field)
//! [u8; 32]          chart hash (SHA-256 of canonical chart text)
//! u32               sample rate (song frames per second)
//! i32, i32          input and visual offsets, ms (informational)
//! u32               flags: bit 0 No-Fail, bit 1 seated, bit 2 assist,
//!                   bits 3/4 Easy lane bias left/right (`Arena::lean`),
//!                   bits 5-8 modifier, bits 9/10 obstacles low/full (v7+)
//! f32 x 3           arena head position (stage space, metres)
//! u16               note speed, percent (v2+; v1 reads as 100)
//! u16               judgement rules version (`judge::RULES`; v5+, older files
//!                   read as 0 = unknown, see `Replay::resolve_rules`)
//! u32               record count
//! records, 34 bytes each:
//!   i64 frame, u8 hand (0 L, 1 R), u8 kind (0 release, 1 aim, 2 press,
//!   3 sync: v3+, the live judge's frame at a pause; ray unused,
//!   4 head: v7+, its position in the ray origin while an obstacle passes,
//!   5/6 dodge wait/ready: v8+, window end in frame, ray unused,
//!   7 Overdrive: v10+, the live judge's frame at the press, ray unused),
//!   f32 x 3 ray origin, f32 x 3 ray direction
//! u32               pose sample count (v3+)
//! pose samples, 53 bytes each (v3: 38, no head; display only, never judged):
//!   i64 frame, then per slot (L hand, R hand, head): u8 valid,
//!   i16 x 3 position (mm), i16 x 4 rotation quaternion x, y, z, w (/ 32767)
//! u32               Adler-32 of all preceding bytes including magic and version (v9+)
//! ```
//! The pose track (both hands and the head about every 20 ms) lets a
//! watched replay draw ghost blasters, laser sights and the player's gaze; it is quantised when recorded, so a
//! saved file reads back identical to the run in memory.
//! Records hold corrected song frames, so offsets are not re-applied on
//! playback. Playback feeds each record at its own frame, which gives the
//! same outcome sequence as live play for any sync cadence whose delivery
//! delay stayed within the late-arrival allowance.
//!
//! Judgement rules: a replay is re-judged, so it reproduces its run only
//! under the rules it was recorded with. v5+ files store `judge::RULES`;
//! playback and watching judge under those rules (the judge keeps older
//! variants selectable down to `judge::RULES_MIN`; files older than that are
//! refused). v1-v4 files do not say: v4 files were written both before and
//! after the Easy/Normal pip change (rules 1 to 2), so the host resolves
//! them against the saved record's score before watching.

use crate::chart::{Chart, Hand};
use crate::geom::{Ray, Vec3};
use crate::judge::{Arena, Input, InputKind, Judge, Outcome, DODGE_SYNC_RULES, OVERDRIVE_RULES, RULES, RULES_LEGACY_MAX, RULES_MIN};
use crate::obstacle::Level;
use crate::score::ScoreState;

pub const MAGIC: &[u8; 4] = b"PFR1";
pub const VERSION: u16 = 10;
pub const FLAG_NO_FAIL: u32 = 1;
pub const FLAG_SEATED: u32 = 2;
pub const FLAG_ASSIST: u32 = 4;
pub const FLAG_LEAN_LEFT: u32 = 8;
pub const FLAG_LEAN_RIGHT: u32 = 16;
/// Run modifiers (`modifier::Modifier`), at most one per run. `chart_hash`
/// of a MIRROR run is the mirrored chart's.
pub const FLAG_MIRROR: u32 = 32;
pub const FLAG_FADE: u32 = 64;
pub const FLAG_ONE_LIFE: u32 = 128;
/// `chart_hash` tells which hand the chart was made for.
pub const FLAG_ONE_HAND: u32 = 256;
/// Walls and beams (`Arena::obstacles`), at most one of the two.
pub const FLAG_OBSTACLES_LOW: u32 = 512;
pub const FLAG_OBSTACLES_FULL: u32 = 1024;
const OBSTACLE_MASK: u32 = FLAG_OBSTACLES_LOW | FLAG_OBSTACLES_FULL;
const MOD_MASK: u32 = FLAG_MIRROR | FLAG_FADE | FLAG_ONE_LIFE | FLAG_ONE_HAND;
const LEAN_MASK: u32 = FLAG_LEAN_LEFT | FLAG_LEAN_RIGHT;
const KNOWN_FLAGS: u32 = FLAG_NO_FAIL | FLAG_SEATED | FLAG_ASSIST | LEAN_MASK | MOD_MASK | OBSTACLE_MASK;
/// Per-file load budget. Even 10 minutes at 600 inputs/s and 50 poses/s
/// takes under 14 MiB. WATCH and pace may each hold raw and decoded tracks.
pub const MAX_REPLAY_BYTES: usize = 16 * 1024 * 1024;
const RECORD_BYTES: usize = 34;
/// Largest song frame, either sign, a file may hold. It leaves room for
/// signed differences between samples and for the judge's grace window at
/// a pause. Negative count-in frames are valid. Recording keeps to it, so a
/// run that met a wild (capped) clock stamp still saves a readable file.
pub const MAX_FRAME: i64 = i64::MAX / 4;

const HEADER_BYTES: usize = 4 + 2 + 32 + 4 + 4 + 4 + 4 + 12 + 2 + 2 + 4;
const SLOT_BYTES: usize = 1 + 6 + 8;
const POSE_BYTES: usize = 8 + 3 * SLOT_BYTES;
/// v3 pose samples: hands only.
const POSE_BYTES_V3: usize = 8 + 2 * SLOT_BYTES;
/// Pose samples further apart than this (seconds) are not interpolated.
const POSE_MAX_GAP_SECS: f64 = 0.25;

/// One hand's pose in stage space (position in metres, rotation x, y, z, w).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandSample {
    pub pos: Vec3,
    pub rot: [f32; 4],
}

impl HandSample {
    /// Round to the file's precision (1 mm, 1/32767 per quaternion component).
    pub fn quantised(self) -> HandSample {
        let (p, r) = self.encode();
        HandSample::decode(p, r)
    }
    fn encode(self) -> ([i16; 3], [i16; 4]) {
        let mm = |m: f32| (m * 1000.0).round().clamp(-32767.0, 32767.0) as i16;
        let len = self.rot.iter().map(|c| c * c).sum::<f32>().sqrt();
        let n = if len.is_finite() && len > 1e-6 { 1.0 / len } else { 0.0 };
        let q = |c: f32| (c * n * 32767.0).round().clamp(-32767.0, 32767.0) as i16;
        let rot = if n == 0.0 { [0, 0, 0, 32767] } else { [q(self.rot[0]), q(self.rot[1]), q(self.rot[2]), q(self.rot[3])] };
        let finite = |m: f32| if m.is_finite() { mm(m) } else { 0 };
        ([finite(self.pos.x), finite(self.pos.y), finite(self.pos.z)], rot)
    }
    fn decode(p: [i16; 3], r: [i16; 4]) -> HandSample {
        let m = |q: i16| f32::from(q) / 1000.0;
        let c = |q: i16| f32::from(q) / 32767.0;
        HandSample { pos: Vec3 { x: m(p[0]), y: m(p[1]), z: m(p[2]) }, rot: [c(r[0]), c(r[1]), c(r[2]), c(r[3])] }
    }
    /// Position lerp and normalised quaternion lerp (shortest arc).
    pub fn lerp(self, b: HandSample, t: f32) -> HandSample {
        let pos = self.pos + (b.pos - self.pos) * t;
        let d: f32 = (0..4).map(|i| self.rot[i] * b.rot[i]).sum();
        let s = if d < 0.0 { -1.0 } else { 1.0 };
        let mut rot = [0.0; 4];
        for i in 0..4 {
            rot[i] = self.rot[i] * (1.0 - t) + b.rot[i] * s * t;
        }
        let len = rot.iter().map(|c| c * c).sum::<f32>().sqrt();
        if len > 1e-6 {
            for c in &mut rot {
                *c /= len;
            }
        } else {
            rot = b.rot;
        }
        HandSample { pos, rot }
    }
}

/// Both hands and the head at one corrected song frame (`None`: not
/// tracked; the head is always `None` in v3 files).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseSample {
    pub frame: i64,
    pub hands: [Option<HandSample>; 2],
    pub head: Option<HandSample>,
}

impl PoseSample {
    fn slots(&self) -> [Option<HandSample>; 3] {
        [self.hands[0], self.hands[1], self.head]
    }
}

/// Hands at `frame` from a pose track sorted by frame: interpolated between
/// the neighbouring samples, the nearer one when a hand is missing from one
/// side or the samples are far apart, `None` well outside the track (also
/// at a wild display frame).
pub fn pose_at(track: &[PoseSample], frame: i64, rate: u32) -> [Option<HandSample>; 2] {
    let s = slots_at(track, frame, rate);
    [s[0], s[1]]
}

/// The recorded head at `frame`, interpolated like [`pose_at`]; `None`
/// outside the track and for v3 files (no head slot).
pub fn head_at(track: &[PoseSample], frame: i64, rate: u32) -> Option<HandSample> {
    slots_at(track, frame, rate)[2]
}

fn slots_at(track: &[PoseSample], frame: i64, rate: u32) -> [Option<HandSample>; 3] {
    let gap = (POSE_MAX_GAP_SECS * f64::from(rate)) as i64;
    let i = track.partition_point(|s| s.frame <= frame);
    match (i.checked_sub(1).map(|j| track[j]), track.get(i).copied()) {
        (None, None) => [None; 3],
        (Some(a), None) => if frame.saturating_sub(a.frame) <= gap { a.slots() } else { [None; 3] },
        (None, Some(b)) => if b.frame.saturating_sub(frame) <= gap { b.slots() } else { [None; 3] },
        (Some(a), Some(b)) => {
            let span = b.frame - a.frame;
            let t = if span > 0 { (frame - a.frame) as f32 / span as f32 } else { 1.0 };
            let nearer = if t < 0.5 { a } else { b };
            if span > gap {
                return if (frame - a.frame).min(b.frame - frame) <= gap { nearer.slots() } else { [None; 3] };
            }
            let (sa, sb, sn) = (a.slots(), b.slots(), nearer.slots());
            let mut out = [None; 3];
            for k in 0..3 {
                out[k] = match (sa[k], sb[k]) {
                    (Some(x), Some(y)) => Some(x.lerp(y, t)),
                    _ => sn[k],
                };
            }
            out
        }
    }
}

impl ReplayHeader {
    /// The arena the run was played in (head, seated grid, note speed,
    /// judgement rules; unknown rules (a v1-v4 file not yet resolved) judge
    /// under the newest rules those formats can have: `RULES_LEGACY_MAX`).
    pub fn arena(&self) -> Arena {
        let rules = if self.rules == 0 { RULES_LEGACY_MAX } else { self.rules };
        Arena {
            head: self.head,
            seated: self.flags & FLAG_SEATED != 0,
            speed_pct: self.speed_pct,
            rules,
            assist: self.flags & FLAG_ASSIST != 0,
            lean: if self.flags & FLAG_LEAN_LEFT != 0 {
                Some(Hand::Left)
            } else if self.flags & FLAG_LEAN_RIGHT != 0 {
                Some(Hand::Right)
            } else {
                None
            },
            obstacles: match self.flags & OBSTACLE_MASK {
                0 => Level::Off,
                FLAG_OBSTACLES_LOW => Level::Low,
                _ => Level::Full,
            },
            ..Arena::default()
        }
    }
}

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
    /// Judgement rules the run was judged under (`judge::RULES`); 0 = not
    /// recorded (v1-v4 file).
    pub rules: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Replay {
    pub header: ReplayHeader,
    pub inputs: Vec<Input>,
    /// Hand and head poses for watching (sorted by frame); empty before v3.
    pub poses: Vec<PoseSample>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    TooLarge,
    BadMagic,
    ChecksumMismatch,
    UnsupportedVersion(u16),
    Truncated,
    BadRecord(usize),
    BadPose(usize),
    ChartMismatch,
    BadRate,
    BadHead,
    BadFlags(u32),
    /// Recorded under judgement rules this build cannot reproduce.
    UnsupportedRules(u16),
    /// A v1-v4 file that plays back to the expected score under no rules
    /// this build knows.
    RulesUnresolved,
    ScoreMismatch,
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
    fn frame(&mut self, error: ReplayError) -> Result<i64, ReplayError> {
        let frame = i64::from_le_bytes(self.arr()?);
        if frame.unsigned_abs() > MAX_FRAME as u64 {
            return Err(error);
        }
        Ok(frame)
    }
    fn f32(&mut self) -> Result<f32, ReplayError> {
        Ok(f32::from_le_bytes(self.arr()?))
    }
    fn vec3(&mut self) -> Result<Vec3, ReplayError> {
        Ok(Vec3 { x: self.f32()?, y: self.f32()?, z: self.f32()? })
    }
}

// RFC 1950. Reduce every 5552 bytes so both sums fit u32 even
// for all-255 input, without a remainder operation on every byte.
fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for block in bytes.chunks(5552) {
        for &byte in block {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

fn put_vec3(out: &mut Vec<u8>, v: Vec3) {
    out.extend_from_slice([v.x, v.y, v.z].map(f32::to_le_bytes).as_flattened());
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
        if arena.assist {
            flags |= FLAG_ASSIST;
        }
        flags |= match arena.obstacles {
            Level::Off => 0,
            Level::Low => FLAG_OBSTACLES_LOW,
            Level::Full => FLAG_OBSTACLES_FULL,
        };
        // Lean moves targets on Easy only. Off Easy it changes nothing, so
        // it is not recorded: those files stay v5 for pre-lean readers.
        let lean = if crate::judge::lean_deg(chart.difficulty, arena.lean) != 0.0 { arena.lean } else { None };
        match lean {
            Some(Hand::Left) => flags |= FLAG_LEAN_LEFT,
            Some(Hand::Right) => flags |= FLAG_LEAN_RIGHT,
            None => {}
        }
        Replay {
            header: ReplayHeader { chart_hash: chart.hash(), rate, input_offset_ms: 0, visual_offset_ms: 0, flags, head: arena.head, speed_pct: arena.speed_pct, rules: arena.rules },
            inputs: Vec::with_capacity(4096),
            poses: Vec::new(),
        }
    }

    /// Append a pose sample if at least `interval` frames passed since the
    /// last one. After a pause rewind the frames repeat: the samples from
    /// before the pause are kept (watches play straight through, and the
    /// judged shots in that window are the pre-pause ones), so recording
    /// resumes once the frame passes the last sample again.
    /// A sample at a frame no file can hold (a wild clock stamp) is dropped:
    /// poses are only drawn.
    pub fn record_pose(&mut self, frame: i64, hands: [Option<HandSample>; 2], head: Option<HandSample>, interval: i64) {
        if frame.unsigned_abs() > MAX_FRAME as u64 || self.poses.last().is_some_and(|l| frame - l.frame < interval) {
            return;
        }
        let q = |h: Option<HandSample>| h.map(HandSample::quantised);
        self.poses.push(PoseSample { frame, hands: hands.map(q), head: q(head) });
    }

    /// Append inputs as they are handed to the judge. A frame past
    /// [`MAX_FRAME`] (a wild clock stamp) is kept at that limit: so far
    /// before or after the song, the judge treats both alike.
    pub fn record(&mut self, inputs: &[Input]) {
        self.inputs.extend(inputs.iter().map(|&e| Input { frame: e.frame.clamp(-MAX_FRAME, MAX_FRAME), ..e }));
    }

    pub fn arena(&self) -> Arena {
        self.header.arena()
    }

    /// Compatibility export using the oldest suitable layout (no checksum).
    /// Use [`Self::encode`] for new saves.
    pub fn to_bytes(&self) -> Vec<u8> {
        let (h, inputs) = (&self.header, &self.inputs);
        // Pre-lean v5 readers silently ignore the direction (and modifiers)
        // and misjudge the run; v6 readers refuse flags they do not know.
        // Keep unresolved legacy files readable without guessing their
        // rules. A v4 track can represent every v1-v4 input and pose.
        let version = if h.rules == 0 {
            4
        } else if inputs.iter().any(|e| e.kind == InputKind::Overdrive) {
            10
        } else if inputs.iter().any(|e| matches!(e.kind, InputKind::DodgeWait | InputKind::DodgeReady)) {
            8
        } else if h.flags & OBSTACLE_MASK != 0 || inputs.iter().any(|e| e.kind == InputKind::Head) {
            7
        } else if h.flags & (LEAN_MASK | MOD_MASK) != 0 {
            6
        } else {
            5
        };
        Self::write_tracks(h, inputs, &self.poses, version)
    }

    /// Encode shared tracks on the save worker. The digest detects file
    /// damage even when the score survives. It does not authenticate a run.
    pub fn encode(h: &ReplayHeader, inputs: &[Input], poses: &[PoseSample]) -> Vec<u8> {
        // Never invent a rules field for an unresolved legacy run.
        Self::write_tracks(h, inputs, poses, if h.rules == 0 { 4 } else { VERSION })
    }

    fn write_tracks(h: &ReplayHeader, inputs: &[Input], poses: &[PoseSample], version: u16) -> Vec<u8> {
        let trailer = if version >= 9 { 4 } else { 0 };
        let mut out = Vec::with_capacity(HEADER_BYTES + inputs.len() * RECORD_BYTES + 4 + poses.len() * POSE_BYTES + trailer);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&h.chart_hash);
        out.extend_from_slice(&h.rate.to_le_bytes());
        out.extend_from_slice(&h.input_offset_ms.to_le_bytes());
        out.extend_from_slice(&h.visual_offset_ms.to_le_bytes());
        out.extend_from_slice(&h.flags.to_le_bytes());
        put_vec3(&mut out, h.head);
        out.extend_from_slice(&h.speed_pct.to_le_bytes());
        if version >= 5 {
            out.extend_from_slice(&h.rules.to_le_bytes());
        }
        out.extend_from_slice(&(inputs.len() as u32).to_le_bytes());
        for e in inputs {
            out.extend_from_slice(&e.frame.to_le_bytes());
            out.extend_from_slice(&[e.hand as u8, e.kind as u8]);
            put_vec3(&mut out, e.ray.origin);
            put_vec3(&mut out, e.ray.dir);
        }
        out.extend_from_slice(&(poses.len() as u32).to_le_bytes());
        for s in poses {
            out.extend_from_slice(&s.frame.to_le_bytes());
            for h in s.slots() {
                let ([x, y, z], [i, j, k, w]) = h.map(HandSample::encode).unwrap_or(([0; 3], [0, 0, 0, 32767]));
                out.push(h.is_some() as u8);
                out.extend_from_slice([x, y, z, i, j, k, w].map(i16::to_le_bytes).as_flattened());
            }
        }
        if version >= 9 {
            out.extend_from_slice(&adler32(&out).to_le_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Replay, ReplayError> {
        if bytes.len() > MAX_REPLAY_BYTES {
            return Err(ReplayError::TooLarge);
        }
        let mut r = Reader { b: bytes };
        if r.take(4)? != MAGIC {
            return Err(ReplayError::BadMagic);
        }
        let v = r.u16()?;
        if !(1..=VERSION).contains(&v) {
            return Err(ReplayError::UnsupportedVersion(v));
        }
        if v >= 9 {
            // Check before trusting counts or allocating either decoded track.
            let (payload, digest) = bytes.split_last_chunk::<4>().ok_or(ReplayError::Truncated)?;
            if adler32(payload).to_le_bytes() != *digest {
                return Err(ReplayError::ChecksumMismatch);
            }
            r.b = payload.get(6..).ok_or(ReplayError::Truncated)?;
        }
        let header = ReplayHeader {
            chart_hash: r.arr()?,
            rate: r.u32()?,
            input_offset_ms: r.i32()?,
            visual_offset_ms: r.i32()?,
            flags: r.u32()?,
            head: r.vec3()?,
            speed_pct: if v >= 2 { r.u16()? } else { 100 },
            rules: if v >= 5 { r.u16()? } else { 0 },
        };
        let known = if v >= 7 { KNOWN_FLAGS } else { KNOWN_FLAGS & !OBSTACLE_MASK };
        if header.flags & !known != 0 || header.flags & OBSTACLE_MASK == OBSTACLE_MASK || header.flags & LEAN_MASK == LEAN_MASK || (header.flags & MOD_MASK).count_ones() > 1 {
            return Err(ReplayError::BadFlags(header.flags));
        }
        if !header.head.dot(header.head).is_finite() {
            return Err(ReplayError::BadHead);
        }
        if header.rate == 0 {
            return Err(ReplayError::BadRate);
        }
        if v >= 5 && !(RULES_MIN..=RULES).contains(&header.rules) {
            return Err(ReplayError::UnsupportedRules(header.rules));
        }
        let n = r.u32()? as usize;
        let need = n.checked_mul(RECORD_BYTES).ok_or(ReplayError::Truncated)?;
        // Check both tracks before reserving either. A damaged input
        // count can otherwise consume the pose track as plausible inputs.
        let records = r.take(need)?;
        let m = if v >= 3 { r.u32()? as usize } else { 0 };
        let (size, n_slots) = if v >= 4 { (POSE_BYTES, 3) } else { (POSE_BYTES_V3, 2) };
        if r.b.len() != m.checked_mul(size).ok_or(ReplayError::Truncated)? {
            return Err(ReplayError::Truncated);
        }
        let mut poses_reader = r;
        let mut r = Reader { b: records };
        let mut inputs = Vec::with_capacity(n);
        for i in 0..n {
            let frame = r.frame(ReplayError::BadRecord(i))?;
            let hand = match r.u8()? {
                0 => Hand::Left,
                1 => Hand::Right,
                _ => return Err(ReplayError::BadRecord(i)),
            };
            let kind = match r.u8()? {
                0 => InputKind::Release,
                1 => InputKind::Aim,
                2 => InputKind::Press,
                3 if v >= 3 => InputKind::Sync,
                4 if v >= 7 => InputKind::Head,
                5 if v >= 8 && header.rules >= DODGE_SYNC_RULES => InputKind::DodgeWait,
                6 if v >= 8 && header.rules >= DODGE_SYNC_RULES => InputKind::DodgeReady,
                7 if v >= 10 && header.rules >= OVERDRIVE_RULES => InputKind::Overdrive,
                _ => return Err(ReplayError::BadRecord(i)),
            };
            let ray = Ray { origin: r.vec3()?, dir: r.vec3()? };
            // Reject overflow in normalisation too. Release and Sync
            // can carry a zero placeholder direction.
            let d2 = ray.dir.dot(ray.dir);
            if !ray.origin.dot(ray.origin).is_finite() || !d2.is_finite()
                || (matches!(kind, InputKind::Press | InputKind::Aim) && !d2.is_normal())
            {
                return Err(ReplayError::BadRecord(i));
            }
            inputs.push(Input { frame, hand, kind, ray });
        }
        let mut poses = Vec::new();
        if v >= 3 {
            let r = &mut poses_reader;
            poses.reserve_exact(m);
            for i in 0..m {
                let frame = r.frame(ReplayError::BadPose(i))?;
                let mut slots = [None; 3];
                for h in &mut slots[..n_slots] {
                    let valid = r.u8()?;
                    let mut p = [0i16; 3];
                    let mut q = [0i16; 4];
                    for c in p.iter_mut().chain(q.iter_mut()) {
                        *c = i16::from_le_bytes(r.arr()?);
                    }
                    *h = match valid {
                        0 => None,
                        1 => {
                            // Rounding four unit quaternion components to
                            // i16 moves the length by at most one unit.
                            let len2: i64 = q.iter().map(|&c| i64::from(c).pow(2)).sum();
                            if !(32765_i64.pow(2)..=32769_i64.pow(2)).contains(&len2) {
                                return Err(ReplayError::BadPose(i));
                            }
                            Some(HandSample::decode(p, q))
                        }
                        _ => return Err(ReplayError::BadPose(i)),
                    };
                }
                if poses.last().is_some_and(|l: &PoseSample| l.frame >= frame) {
                    return Err(ReplayError::BadPose(i));
                }
                poses.push(PoseSample { frame, hands: [slots[0], slots[1]], head: slots[2] });
            }
        }
        Ok(Replay { header, inputs, poses })
    }

    /// Mark a pause: the live judge was last updated at `frame`. Inputs
    /// recorded after the resume rewind may have earlier frames; playback
    /// settles the judge to `frame` before feeding them, as live play did.
    pub fn record_pause(&mut self, frame: i64) {
        let ray = Ray { origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, dir: Vec3 { x: 0.0, y: 0.0, z: -1.0 } };
        self.record(&[Input { frame, hand: Hand::Left, kind: InputKind::Sync, ray }]);
    }

    /// Settle unknown rules (a v1-v4 file) to the newest ones under which the
    /// replay plays back to `score`, the saved record it was written with.
    /// Files that store their rules are left alone. Runs a full playback
    /// per candidate: call it off the frame thread.
    pub fn resolve_rules(&mut self, chart: &Chart, score: u64) -> Result<u16, ReplayError> {
        if self.header.rules != 0 {
            return Ok(self.header.rules);
        }
        self.verify_best(chart, score)?;
        Ok(self.header.rules)
    }

    /// Check a saved record on a worker. Return the matching outcomes for
    /// pace without judging twice. Only commit a legacy rule on success.
    pub fn verify_best(&mut self, chart: &Chart, best: u64) -> Result<Vec<Outcome>, ReplayError> {
        self.verify_saved(chart, Some(best))
    }

    /// WATCH can find a file without a profile record. It still needs a
    /// complete track, and cannot guess legacy rules without a score.
    pub fn verify_saved(&mut self, chart: &Chart, best: Option<u64>) -> Result<Vec<Outcome>, ReplayError> {
        let recorded = self.header.rules;
        if recorded == 0 && best.is_none() {
            return Err(ReplayError::RulesUnresolved);
        }
        let candidates = if recorded == 0 { RULES_MIN..=RULES_LEGACY_MAX } else { recorded..=recorded };
        for rules in candidates.rev() {
            let (score, outcomes) = self.play_in(chart, Arena { rules, ..self.arena() }, true)?;
            if best.is_none_or(|b| score.score == b) {
                self.header.rules = rules;
                return Ok(outcomes);
            }
        }
        Err(if recorded == 0 { ReplayError::RulesUnresolved } else { ReplayError::ScoreMismatch })
    }

    /// Re-run the replay against `chart`. Fails if the chart differs.
    pub fn play_back(&self, chart: &Chart) -> Result<(ScoreState, Vec<Outcome>), ReplayError> {
        self.play_in(chart, self.arena(), false)
    }

    fn play_in(&self, chart: &Chart, arena: Arena, saved: bool) -> Result<(ScoreState, Vec<Outcome>), ReplayError> {
        if chart.hash() != self.header.chart_hash {
            return Err(ReplayError::ChartMismatch);
        }
        let mut judge = Judge::new(chart, self.header.rate, arena);
        let mut score = ScoreState::new(chart.difficulty, self.header.flags & FLAG_NO_FAIL != 0);
        score.one_life = self.header.flags & FLAG_ONE_LIFE != 0;
        // As in play: no charge for runs that could not spend it.
        score.charges = arena.rules >= OVERDRIVE_RULES;
        let mut out = Vec::new();
        // A wait suppresses every subsequent obstacle until its matching
        // ready. Check in file order against the actual chart cursor:
        // even a balanced pair can refer to a wall already settled.
        let mut waiting = None;
        let mut answered = None;
        for (i, e) in self.inputs.iter().enumerate() {
            if matches!(e.kind, InputKind::DodgeWait | InputKind::DodgeReady) {
                let ready = e.kind == InputKind::DodgeReady;
                if waiting.is_some() != ready || answered == Some(e.frame) || judge.obstacles().closes() != Some(e.frame) {
                    return Err(ReplayError::BadRecord(i));
                }
                if ready {
                    answered = Some(e.frame);
                }
                waiting = (!ready).then_some(i);
            }
            judge.update_inputs(core::slice::from_ref(e), e.frame, &mut out);
        }
        // Instant playback can end mid-wait on failure. Saved clears cannot.
        if let Some(i) = waiting.filter(|_| saved) {
            return Err(ReplayError::BadRecord(i));
        }
        let end = judge.last_frame() + i64::from(self.header.rate) * 2;
        judge.update_inputs(&[], end, &mut out);
        for o in &out {
            score.apply(o);
            // Draining the judge also resolves the unplayed chart. Keep its
            // outcome stream for pace, but stop the run statistics here.
            if score.failed {
                break;
            }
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
            obstacles: Vec::new(),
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
        assert_eq!(b.len(), HEADER_BYTES + 3 * RECORD_BYTES + 4);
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
    fn saved_tracks_detect_damage_even_outside_scoring_inputs() {
        assert_eq!(adler32(b"Wikipedia"), 0x11e60398);
        assert_eq!(adler32(&[255; 11105]), 0x37a33825);
        let mut r = Replay::new(&chart(), 48_000, &Arena::default(), false);
        r.record_pause(42);
        r.record_pose(42, [None; 2], Some(hand(0.0, 0.5)), 1);
        let mut b = Replay::encode(&r.header, &r.inputs, &r.poses);
        assert_eq!(b.len(), r.to_bytes().len() + 4);
        assert_eq!(Replay::from_bytes(&b).unwrap(), r);
        for end in 0..b.len() {
            assert!(Replay::from_bytes(&b[..end]).is_err());
        }
        for i in 0..b.len() {
            b[i] ^= 1;
            assert!(Replay::from_bytes(&b).is_err(), "byte {i}");
            b[i] ^= 1;
        }
        r.header.rules = 0;
        assert_eq!(Replay::encode(&r.header, &r.inputs, &r.poses), r.to_bytes());
    }

    #[test]
    fn check_the_whole_layout_before_decoding_records() {
        let mut r = Replay::new(&chart(), 48_000, &Arena::default(), false);
        r.record_pause(42);
        r.record_pose(42, [None; 2], Some(hand(0.0, 0.5)), 1);
        let mut b = r.to_bytes();
        for end in 0..b.len() {
            assert_eq!(Replay::from_bytes(&b[..end]), Err(ReplayError::Truncated));
        }
        b[HEADER_BYTES + 8] = 2; // invalid hand, reached only with a complete layout
        for at in [HEADER_BYTES - 4, HEADER_BYTES + RECORD_BYTES] {
            b[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            assert_eq!(Replay::from_bytes(&b), Err(ReplayError::Truncated));
            b[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
        }
        assert_eq!(Replay::from_bytes(&b), Err(ReplayError::BadRecord(0)));
        assert_eq!(Replay::from_bytes(&vec![0; MAX_REPLAY_BYTES + 1]), Err(ReplayError::TooLarge));
    }

    #[test]
    fn reject_invalid_geometry_before_judging_or_drawing() {
        let mut r = Replay::new(&chart(), 48_000, &Arena::default(), false);
        r.record_pause(0);
        r.record_pose(0, [None; 2], Some(hand(0.0, 0.5)), 1);
        let mut bytes = r.to_bytes();
        let rot = bytes.len() - 8;
        for c in [0, 127] {
            bytes[rot..].fill(c);
            assert_eq!(Replay::from_bytes(&bytes).unwrap_err(), ReplayError::BadPose(0));
        }
        for bad in [f32::NAN, f32::INFINITY, f32::MAX] {
            let mut file = r.clone();
            file.header.head.y = bad;
            assert_eq!(Replay::from_bytes(&file.to_bytes()).unwrap_err(), ReplayError::BadHead);
            file.header.head.y = 1.6;
            file.inputs[0].ray.origin.x = bad;
            assert_eq!(Replay::from_bytes(&file.to_bytes()).unwrap_err(), ReplayError::BadRecord(0));
        }
        r.inputs[0].ray.dir = Vec3::ZERO;
        assert_eq!(Replay::from_bytes(&r.to_bytes()).unwrap(), r);
        for kind in [InputKind::Press, InputKind::Aim] {
            r.inputs[0].kind = kind;
            assert_eq!(Replay::from_bytes(&r.to_bytes()).unwrap_err(), ReplayError::BadRecord(0));
        }
    }

    #[test]
    fn reject_overflowing_timestamps_before_playback() {
        for frame in [i64::MIN, -MAX_FRAME - 1, MAX_FRAME + 1, i64::MAX] {
            let mut r = Replay::new(&chart(), 48_000, &Arena::default(), false);
            r.record_pause(-480);
            r.record_pause(frame);
            assert_eq!(r.inputs[1].frame, frame.clamp(-MAX_FRAME, MAX_FRAME), "recording keeps to the readable range");
            r.inputs[1].frame = frame;
            assert_eq!(Replay::from_bytes(&r.to_bytes()).unwrap_err(), ReplayError::BadRecord(1));

            r.inputs.pop();
            r.record_pose(frame, [None; 2], None, 1);
            assert!(r.poses.is_empty(), "a pose no file can hold is not recorded");
            r.poses.push(PoseSample { frame, hands: [None; 2], head: None });
            assert_eq!(Replay::from_bytes(&r.to_bytes()).unwrap_err(), ReplayError::BadPose(0));
        }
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
        assert!(score.bullseyes > 0 && s2.bullseyes == score.bullseyes, "{score:?}");
    }

    #[test]
    fn only_lean_requires_v6_and_legacy_v5_lean_still_loads() {
        let c = chart();
        let mut r = Replay::new(&c, 48_000, &Arena::default(), false);
        assert_eq!(&r.to_bytes()[4..6], &5u16.to_le_bytes());
        // The host passes DOMINANT HAND on every difficulty; off Easy it
        // moves nothing, so the file stays v5 with no lean.
        let hard = Replay::new(&c, 48_000, &Arena { lean: Some(Hand::Left), ..Arena::default() }, false);
        assert_eq!((&hard.to_bytes()[4..6], hard.arena().lean), (&5u16.to_le_bytes()[..], None));
        let easy = Chart { difficulty: crate::chart::Difficulty::Easy, ..chart() };
        let leaned = Replay::new(&easy, 48_000, &Arena { lean: Some(Hand::Left), ..Arena::default() }, false);
        assert_eq!((&leaned.to_bytes()[4..6], leaned.arena().lean), (&6u16.to_le_bytes()[..], Some(Hand::Left)));
        for (flag, hand) in [(FLAG_LEAN_LEFT, Hand::Left), (FLAG_LEAN_RIGHT, Hand::Right)] {
            r.header.flags = flag;
            let mut bytes = r.to_bytes();
            assert_eq!(&bytes[4..6], &6u16.to_le_bytes());
            assert_eq!(Replay::from_bytes(&bytes).unwrap().arena().lean, Some(hand));
            bytes[4..6].copy_from_slice(&5u16.to_le_bytes());
            let old = Replay::from_bytes(&bytes).unwrap();
            assert_eq!(old.arena().lean, Some(hand));
            assert_eq!(old.to_bytes(), r.to_bytes());
        }
        for m in crate::modifier::Modifier::MEDALS {
            r.header.flags = m.flag();
            let bytes = r.to_bytes();
            assert_eq!(&bytes[4..6], &6u16.to_le_bytes(), "v5 readers would misjudge {m:?}");
            assert_eq!(crate::modifier::Modifier::from_flags(Replay::from_bytes(&bytes).unwrap().header.flags), m);
        }
        for flags in [LEAN_MASK, FLAG_FADE | FLAG_MIRROR, 1 << 31] {
            r.header.flags = flags;
            assert_eq!(Replay::from_bytes(&r.to_bytes()).unwrap_err(), ReplayError::BadFlags(flags));
        }
    }

    #[test]
    fn speed_is_stored_and_v1_files_read_as_default_speed() {
        // Easy: the only difficulty that records lean.
        let c = Chart { difficulty: crate::chart::Difficulty::Easy, ..chart() };
        let arena = Arena { speed_pct: 130, seated: true, assist: true, lean: Some(Hand::Left), ..Arena::default() };
        let mut r = Replay::new(&c, 48_000, &arena, false);
        assert_eq!(r.header.flags, FLAG_SEATED | FLAG_ASSIST | FLAG_LEAN_LEFT);
        let ray = Ray { origin: v3(0.0, 1.6, 0.0), dir: v3(0.0, 0.0, -1.0) };
        r.record(&[Input { frame: 100, hand: Hand::Right, kind: InputKind::Press, ray }]);
        let b = r.to_bytes();
        let back = Replay::from_bytes(&b).unwrap();
        assert_eq!(back.header.speed_pct, 130);
        assert_eq!(back.arena().speed_pct, 130);
        assert!(back.arena().seated);
        assert!(back.arena().assist);
        assert_eq!(back.arena().lean, Some(Hand::Left));
        assert!(!Replay::new(&c, 48_000, &Arena::default(), false).arena().assist);
        assert_eq!(Replay::new(&c, 48_000, &Arena::default(), false).arena().lean, None);
        assert_eq!(Replay::new(&c, 48_000, &Arena { lean: Some(Hand::Right), ..Arena::default() }, false).arena().lean, Some(Hand::Right));
        // Version 1 layout: no speed field.
        let speed_at = 4 + 2 + 32 + 4 + 4 + 4 + 4 + 12;
        let mut v1 = b[..speed_at].to_vec();
        v1[4..6].copy_from_slice(&1u16.to_le_bytes());
        v1.extend_from_slice(&b[speed_at + 4..b.len() - 4]); // no rules or pose count either
        let old = Replay::from_bytes(&v1).unwrap();
        assert_eq!(old.header.speed_pct, 100);
        assert_eq!(old.inputs, r.inputs);
        assert_eq!(Replay::from_bytes(&old.to_bytes()).unwrap(), old);
        let mut v9 = b.clone();
        v9[4..6].copy_from_slice(&9u16.to_le_bytes());
        assert_eq!(Replay::from_bytes(&v9).unwrap_err(), ReplayError::ChecksumMismatch);
        let mut future = b;
        future[4..6].copy_from_slice(&(VERSION + 1).to_le_bytes());
        assert_eq!(Replay::from_bytes(&future).unwrap_err(), ReplayError::UnsupportedVersion(VERSION + 1));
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

    fn hand(x: f32, yaw: f32) -> HandSample {
        let (s, c) = (yaw / 2.0).sin_cos();
        HandSample { pos: v3(x, 1.2, -0.3), rot: [0.0, s, 0.0, c] }
    }

    #[test]
    fn pose_track_round_trips_quantised_and_survives_rewinds() {
        let c = chart();
        let mut r = Replay::new(&c, 48_000, &Arena::default(), false);
        let iv = 960; // 20 ms
        for k in 0..10 {
            let f = k * 500 - 1000;
            r.record_pose(f, [Some(hand(-0.2 + 0.0101 * k as f32, 0.1 * k as f32)), (k % 3 != 0).then(|| hand(0.2, -0.3))], (k % 2 == 0).then(|| hand(0.0, 0.05 * k as f32)), iv);
        }
        // 500-frame steps at a 960-frame interval keep every other sample.
        assert_eq!(r.poses.iter().map(|s| s.frame).collect::<Vec<_>>(), vec![-1000, 0, 1000, 2000, 3000]);
        // Pause rewind to 1500: the pre-pause samples stay (the watch plays
        // straight through); recording resumes an interval after the last one.
        let before = r.poses[3];
        for f in [1500, 2000, 2500, 3000, 3500, 3959, 3960] {
            r.record_pose(f, [Some(hand(0.0, 0.0)), None], None, iv);
        }
        assert_eq!(r.poses.iter().map(|s| s.frame).collect::<Vec<_>>(), vec![-1000, 0, 1000, 2000, 3000, 3960]);
        assert_eq!(r.poses[3], before, "pre-pause pose at 2000 kept");
        // Quantised on record: 1 mm.
        let p = r.poses[0].hands[0].unwrap().pos;
        assert_eq!((p.x * 1000.0).round() / 1000.0, p.x);
        let b = r.to_bytes();
        assert_eq!(b.len(), HEADER_BYTES + 4 + 6 * POSE_BYTES);
        let back = Replay::from_bytes(&b).unwrap();
        assert_eq!(back, r, "bytes round trip exactly");
        assert_eq!(Replay::from_bytes(&b[..b.len() - 1]).unwrap_err(), ReplayError::Truncated);
        let mut bad = b.clone();
        bad[HEADER_BYTES + 4 + POSE_BYTES + 8] = 2; // left valid flag of sample 1
        assert_eq!(Replay::from_bytes(&bad).unwrap_err(), ReplayError::BadPose(1));
        let mut bad = b.clone();
        bad[HEADER_BYTES + 4 + POSE_BYTES..HEADER_BYTES + 4 + POSE_BYTES + 8].copy_from_slice(&(-1000i64).to_le_bytes());
        assert_eq!(Replay::from_bytes(&bad).unwrap_err(), ReplayError::BadPose(1), "frames must rise");
        // Poses never reach the judge.
        let (s, _) = back.play_back(&c).unwrap();
        assert_eq!(s.miss, 8);
        // Non-finite input does not poison the file.
        let mut r2 = Replay::new(&c, 48_000, &Arena::default(), false);
        r2.record_pose(0, [Some(HandSample { pos: v3(f32::NAN, 99.0, 0.0), rot: [0.0; 4] }), None], None, iv);
        let h = Replay::from_bytes(&r2.to_bytes()).unwrap().poses[0].hands[0].unwrap();
        assert_eq!((h.pos.x, h.pos.y, h.rot), (0.0, 32.767, [0.0, 0.0, 0.0, 1.0]));
    }

    #[test]
    fn head_slot_round_trips_and_v3_files_read_without_it() {
        let c = chart();
        let mut r = Replay::new(&c, 48_000, &Arena::default(), false);
        for k in 0..4i64 {
            r.record_pose(k * 960, [Some(hand(-0.2, 0.0)), Some(hand(0.2, 0.0))], (k != 2).then(|| hand(0.0, 0.1 * k as f32)), 960);
        }
        let b = r.to_bytes();
        let back = Replay::from_bytes(&b).unwrap();
        assert_eq!(back, r);
        assert_eq!(back.poses[2].head, None);
        assert!(back.poses[3].head.is_some());
        // The same file as v3: version 3, two slots per sample.
        let poses_at = b.len() - 4 * POSE_BYTES;
        let mut old_bytes = without_rules(&b[..poses_at], 3);
        for k in 0..4 {
            let s = poses_at + k * POSE_BYTES;
            old_bytes.extend_from_slice(&b[s..s + POSE_BYTES_V3]);
        }
        let old = Replay::from_bytes(&old_bytes).unwrap();
        assert_eq!(old.inputs, r.inputs);
        assert_eq!(Replay::from_bytes(&old.to_bytes()).unwrap(), old);
        assert_eq!(old.poses.len(), 4);
        for (o, n) in old.poses.iter().zip(&r.poses) {
            assert_eq!((o.frame, o.hands, o.head), (n.frame, n.hands, None));
        }
        assert_eq!(Replay::from_bytes(&old_bytes[..old_bytes.len() - 1]).unwrap_err(), ReplayError::Truncated);
        // A v4 reader does not take v3-sized samples as v4.
        old_bytes[4..6].copy_from_slice(&4u16.to_le_bytes());
        assert_eq!(Replay::from_bytes(&old_bytes).unwrap_err(), ReplayError::Truncated);
        let mut future = b.clone();
        future[4..6].copy_from_slice(&(VERSION + 1).to_le_bytes());
        assert_eq!(Replay::from_bytes(&future).unwrap_err(), ReplayError::UnsupportedVersion(VERSION + 1));
    }

    /// Offset of the v5 rules field.
    const RULES_AT: usize = 4 + 2 + 32 + 4 + 4 + 4 + 4 + 12 + 2;

    /// `b` (a v5 file) rewritten as version `v` (< 5): no rules field.
    fn without_rules(b: &[u8], v: u16) -> Vec<u8> {
        let mut out = b[..RULES_AT].to_vec();
        out[4..6].copy_from_slice(&v.to_le_bytes());
        out.extend_from_slice(&b[RULES_AT + 2..]);
        out
    }

    /// Replay compatibility fixture: a Normal burst whose second pip is shot
    /// 0.85 head radii off-centre. Under rules 1 (pips 0.8x on every
    /// difficulty, before 1648801) that shot misses; under rules 2 (Easy and
    /// Normal pips 0.9x) it hits. Every other target is hit dead centre.
    fn pip_fixture() -> (Chart, Replay) {
        use crate::chart::Shape;
        let c = Chart {
            difficulty: crate::chart::Difficulty::Normal,
            notes: vec![
                Note { shape: Shape::Burst { n: 3, step: 120, dir: (1.0, 0.0) }, ..Note::tap(1, 480, NoteKind::Any, 2, 2.0) },
                Note::tap(2, 1920, NoteKind::Any, 4, 2.0),
            ],
            ..chart()
        };
        let rate = 48_000;
        let arena = Arena::default();
        let judge = Judge::new(&c, rate, arena);
        assert_eq!(judge.targets().len(), 5);
        let mut rec = Replay::new(&c, rate, &arena, false);
        for (k, t) in judge.targets().iter().enumerate() {
            let mut aim = judge.position(t, t.frame);
            if t.role == crate::judge::Role::Pip(2) {
                aim = aim + v3(0.0, 0.85 * judge.radius, 0.0);
            }
            let hand = if k % 2 == 0 { Hand::Left } else { Hand::Right };
            rec.record(&[Input { frame: t.frame, hand, kind: InputKind::Press, ray: Ray { origin: arena.head, dir: aim - arena.head } }]);
        }
        (c, rec)
    }

    #[test]
    fn rules_are_recorded_and_old_rules_reproduce_old_outcomes() {
        use crate::judge::Judgement;
        let (c, rec) = pip_fixture();
        assert_eq!(rec.header.rules, RULES);
        let b = rec.to_bytes();
        let now = Replay::from_bytes(&b).unwrap();
        assert_eq!(now, rec);
        let (s2, out2) = now.play_back(&c).unwrap();
        assert_eq!((s2.miss, out2.iter().filter(|o| o.judgement == Judgement::Perfect).count()), (0, 5), "{out2:?}");
        // The same file recorded under rules 1: the off-centre pip misses.
        let mut b1 = b.clone();
        b1[RULES_AT..RULES_AT + 2].copy_from_slice(&1u16.to_le_bytes());
        let old = Replay::from_bytes(&b1).unwrap();
        assert_eq!(old.arena().rules, 1);
        let (s1, _) = old.play_back(&c).unwrap();
        assert_eq!(s1.miss, 1);
        assert!(s1.score < s2.score);
        // Rules outside what this build reproduces are refused.
        for bad in [0u16, RULES + 1] {
            let mut x = b.clone();
            x[RULES_AT..RULES_AT + 2].copy_from_slice(&bad.to_le_bytes());
            assert_eq!(Replay::from_bytes(&x).unwrap_err(), ReplayError::UnsupportedRules(bad));
        }
    }

    #[test]
    fn an_overdrive_press_needs_the_rules_and_the_format_that_know_it() {
        let (_, mut r) = pip_fixture();
        let ray = r.inputs[0].ray;
        r.record(&[Input { frame: r.inputs.last().unwrap().frame + 1, hand: Hand::Left, kind: InputKind::Overdrive, ray }]);
        let at = r.inputs.len() - 1;
        let b = r.to_bytes();
        assert_eq!(b[4..6], 10u16.to_le_bytes());
        assert_eq!(Replay::from_bytes(&b).unwrap().inputs, r.inputs);
        r.header.rules = OVERDRIVE_RULES - 1;
        assert_eq!(Replay::from_bytes(&r.to_bytes()).unwrap_err(), ReplayError::BadRecord(at));
        // Format 8 has the same layout but for the checksum, and no such press.
        let mut v8 = b[..b.len() - 4].to_vec();
        v8[4..6].copy_from_slice(&8u16.to_le_bytes());
        assert_eq!(Replay::from_bytes(&v8).unwrap_err(), ReplayError::BadRecord(at));
    }

    #[test]
    fn reencoding_preserves_the_required_track_format() {
        let (c, mut rec) = pip_fixture();
        rec.record_pause(48_000);
        rec.record_pose(48_000, [None, None], Some(hand(0.1, 0.5)), 1);
        let v4 = without_rules(&rec.to_bytes(), 4);
        let old = Replay::from_bytes(&v4).unwrap();
        assert_eq!(old.to_bytes(), v4);

        // A v7 file may contain head samples even with obstacles off.
        rec.record(&[Input::head(47_000, rec.header.head)]);
        let back = Replay::from_bytes(&rec.to_bytes()).unwrap();
        assert_eq!(back, rec);
        assert_eq!(back.play_back(&c).unwrap().1, rec.play_back(&c).unwrap().1);
    }

    #[test]
    fn failed_best_checks_never_pin_a_guess_or_replace_recorded_rules() {
        let (c, mut rec) = pip_fixture();
        let mut old = Replay::from_bytes(&without_rules(&rec.to_bytes(), 4)).unwrap();
        rec.header.rules = 1;
        let (score, outcomes) = rec.play_back(&c).unwrap();
        assert_eq!(old.resolve_rules(&chart(), score.score), Err(ReplayError::ChartMismatch));
        assert_eq!(old.header.rules, 0);
        assert_eq!(old.verify_best(&c, score.score).unwrap(), outcomes);
        assert_eq!(old.header.rules, 1);
        rec.header.rules = 2;
        let other = rec.play_back(&c).unwrap().0.score;
        assert_eq!(old.verify_best(&c, other), Err(ReplayError::ScoreMismatch));
        assert_eq!(old.header.rules, 1);
    }

    #[test]
    fn legacy_pace_matches_the_watched_run_for_each_possible_best() {
        use crate::pace::PaceLine;
        let (c, mut rec) = pip_fixture();
        let bytes = without_rules(&rec.to_bytes(), 4);
        for rules in [1, 2] {
            rec.header.rules = rules;
            let expected = PaceLine::of(&rec, &c).unwrap();
            let mut old = Replay::from_bytes(&bytes).unwrap();
            assert_eq!(PaceLine::verified(&mut old, &c, expected.total()).unwrap(), expected);
            assert_eq!(old.header.rules, rules);
            assert_eq!(PaceLine::verified(&mut old, &c, expected.total() + 1), Err(ReplayError::ScoreMismatch));
        }
    }

    #[test]
    fn v4_files_resolve_their_rules_from_the_saved_score() {
        let (c, rec) = pip_fixture();
        let b = rec.to_bytes();
        let mut r2 = rec.clone();
        r2.header.rules = 2;
        let (s2, _) = r2.play_back(&c).unwrap();
        let mut r1 = rec.clone();
        r1.header.rules = 1;
        let (s1, _) = r1.play_back(&c).unwrap();
        assert_ne!(s1.score, s2.score);
        let v4 = without_rules(&b, 4);
        let legacy = Replay::from_bytes(&v4).unwrap();
        assert_eq!(legacy.header.rules, 0);
        assert_eq!(legacy.inputs, rec.inputs);
        assert_eq!(legacy.arena().rules, RULES_LEGACY_MAX, "unknown rules judge as the newest legacy rules until resolved");
        // A v4 best saved after 1648801 plays back under rules 2 ...
        let mut a = legacy.clone();
        assert_eq!(a.resolve_rules(&c, s2.score), Ok(2));
        assert_eq!(a.play_back(&c).unwrap().0.score, s2.score);
        // ... one saved before it, from the same inputs, under rules 1.
        let mut b_ = legacy.clone();
        assert_eq!(b_.resolve_rules(&c, s1.score), Ok(1));
        assert_eq!(b_.play_back(&c).unwrap().0.score, s1.score);
        // A score no known rules reproduce (older judge changes, or a stale
        // file beside a newer record) is refused, and stays unresolved.
        let mut z = legacy.clone();
        assert_eq!(z.resolve_rules(&c, s2.score + 1), Err(ReplayError::RulesUnresolved));
        assert_eq!(z.header.rules, 0);
        // v5 files keep their recorded rules whatever score is given.
        let mut v5 = Replay::from_bytes(&b).unwrap();
        assert_eq!(v5.resolve_rules(&c, 0), Ok(RULES));
        // Re-saving a resolved v4 file writes v5 with its rules.
        assert_eq!(Replay::from_bytes(&b_.to_bytes()).unwrap().header.rules, 1);
    }

    #[test]
    fn pose_at_interpolates_and_stays_quiet_outside_the_track() {
        let rate = 48_000;
        let a = HandSample { pos: v3(0.0, 1.0, 0.0), rot: [0.0, 0.0, 0.0, 1.0] };
        let b = HandSample { pos: v3(0.2, 1.0, 0.0), rot: [0.0, (0.25f32).sin(), 0.0, (0.25f32).cos()] };
        let track = [
            PoseSample { frame: 0, hands: [Some(a), Some(a)], head: Some(a) },
            PoseSample { frame: 960, hands: [Some(b), None], head: Some(b) },
            PoseSample { frame: 960 + 48_000, hands: [Some(a), Some(a)], head: None }, // 1 s gap
        ];
        let mid = pose_at(&track, 480, rate);
        let l = mid[0].unwrap();
        assert!((l.pos.x - 0.1).abs() < 1e-6);
        let half = (0.125f32).sin();
        assert!((l.rot[1] - half).abs() < 1e-4, "{:?}", l.rot);
        assert!((l.rot.iter().map(|c| c * c).sum::<f32>() - 1.0).abs() < 1e-5);
        // The head interpolates like a hand.
        let hd = head_at(&track, 480, rate).unwrap();
        assert!((hd.pos.x - l.pos.x).abs() < 1e-6 && (hd.rot[1] - l.rot[1]).abs() < 1e-6);
        assert_eq!(head_at(&track, 960 + 48_000 + 100, rate), None);
        // Right hand lost at 960: nearer sample.
        assert_eq!(mid[1], None, "halfway picks the later sample, where the hand is lost");
        assert_eq!(pose_at(&track, 400, rate)[1], Some(a));
        assert_eq!(pose_at(&track, 700, rate)[1], None);
        // Inside a long gap: held near the ends, nothing in the middle.
        assert_eq!(pose_at(&track, 960 + 1000, rate)[0], Some(b));
        assert_eq!(pose_at(&track, 960 + 24_000, rate), [None; 2]);
        // Before and after the track.
        assert_eq!(pose_at(&track, -100, rate)[0], Some(a));
        assert_eq!(pose_at(&track, -100_000, rate), [None; 2]);
        assert_eq!(pose_at(&track, 960 + 48_000 + 100, rate)[1], Some(a));
        assert_eq!(pose_at(&[], 0, rate), [None; 2]);
        // Shortest arc: a flipped-sign quaternion is the same rotation.
        let neg = HandSample { rot: [-0.0, -0.0, -0.0, -1.0], ..a };
        let m = a.lerp(neg, 0.5);
        assert!((m.rot[3].abs() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn pause_sync_keeps_playback_equal_to_live_across_a_rewind() {
        let c = chart();
        let rate = 48_000;
        let arena = Arena::default();
        let mut judge = Judge::new(&c, rate, arena);
        let t = judge.targets().to_vec();
        let shot = |i: usize, judge: &Judge| {
            let frame = t[i].frame;
            Input { frame, hand: Hand::Left, kind: InputKind::Press, ray: Ray { origin: arena.head, dir: judge.position(&t[i], frame) - arena.head } }
        };
        // Live: hit note 0, then play on (no input) to just past note 3 and pause.
        let mut live = Vec::new();
        let mut rec = Replay::new(&c, rate, &arena, false);
        let s0 = [shot(0, &judge)];
        judge.update_inputs(&s0, s0[0].frame + 533, &mut live);
        rec.record(&s0);
        let pause = t[3].frame + 2 * 48_000 / 10; // notes 1-3 expire before the pause
        let mut now = s0[0].frame + 533;
        while now < pause {
            now = (now + 533).min(pause);
            judge.update_inputs(&[], now, &mut live);
        }
        rec.record_pause(pause);
        // Resume rewinds two beats: the player shoots at note 3's spot again
        // (a stray now), then hits notes 4 and 5.
        for i in [3, 4, 5] {
            let s = [shot(i, &judge)];
            judge.update_inputs(&s, s[0].frame + 533, &mut live);
            rec.record(&s);
        }
        let end = judge.last_frame() + 2 * i64::from(rate);
        judge.update_inputs(&[], end, &mut live);
        let back = Replay::from_bytes(&rec.to_bytes()).unwrap();
        let (_, out) = back.play_back(&c).unwrap();
        assert_eq!(out, live);
        let hits = live.iter().filter(|o| o.judgement == crate::judge::Judgement::Perfect).count();
        assert_eq!(hits, 3, "{live:?}");
        // Without the sync the rewound shot would hit note 3 on playback.
        let mut nosync = back.clone();
        nosync.inputs.retain(|e| e.kind != InputKind::Sync);
        let (_, out2) = nosync.play_back(&c).unwrap();
        assert_ne!(out2, live);
        // Version 2 files cannot hold a sync record.
        let mut v2 = without_rules(&rec.to_bytes(), 2);
        v2.truncate(v2.len() - 4);
        assert_eq!(Replay::from_bytes(&v2).unwrap_err(), ReplayError::BadRecord(1));
    }
}
