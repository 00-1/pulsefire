//! The boss (GAME_DESIGN §2): for the last eight bars of a song's last drop
//! the biome's heavy species rises, giant, behind the targets, and they come
//! out of it. They are the chart's own notes on its own beats, and the score
//! knows nothing of the boss: it is drawing, sound and haptics only. Each hit
//! wears it down; with [`TO_KILL`] of them it bursts on its last note.

use crate::enemies::{self, Species, Stance};
use crate::game::{Scene, View};
use crate::math::{self, QUAT_ID};
use crate::mesh::MeshId;
use pulsefire_core::geom::{ray_sphere, v3, Ray};
use pulsefire_core::judge::Judge;

/// Behind the spawn shell, above the land: every target passes in front.
pub const CENTRE: [f32; 3] = [0.0, 5.6, -27.0];
pub const SIZE: f32 = 5.0;
/// Share of its targets that must be hit, and those that bring it half way.
const TO_KILL: f32 = 0.6;
/// Rises out of the valley this long before its first note, and sinks back as
/// long if it lives.
const RISE_SECS: f32 = 1.8;
/// How far below [`CENTRE`] it starts its rise, in metres.
const SUNK: f32 = 18.0;
/// Level of its growl on the way up (`Sfx::BossRise`).
const RISE_GAIN: f32 = 0.6;
const PLATES: u32 = 8;
/// A hit that knocks a plate off (and neither staggers nor kills it, which
/// have their own sounds) rings a shield-sized clang from that plate, under
/// the hit's own sound (`Play::boss_feels`).
pub(crate) const PLATE_CLANG_GAIN: f32 = 0.35;
/// A target leaves the boss and is on its own line after this much of its
/// approach, long before it can be hit.
const THROWN: f32 = 0.4;
const FLASH_SECS: f32 = 0.12;
/// A hit this soon after one that whitened it does not whiten it again, in
/// song frames: it fills ten degrees in the middle of the view, where more
/// than three flashes a second can set off a seizure (WCAG 2.3.1).
const FLASH_GAP: i64 = (crate::game::FLASH_GAP_SECS * 48_000.0) as i64;
/// Every hit squeezes it by this share of its size, for as long as a flash.
const SQUEEZE: f32 = 0.06;
/// A plate knocked off falls away and tumbles this long, so the player sees
/// which hit broke it. It drops at `PLATE_G` m/s² and is thrown to its side.
const FALL_SECS: f32 = 0.9;
const PLATE_G: f32 = 12.0;
const PLATE_OUT: f32 = 3.0;
const PLATE_SPIN: f32 = 7.0;
/// The hit that brings it half way to bursting staggers it: it rears back,
/// top away from the player, by `REEL_RAD` at once, and settles over
/// `REEL_SECS`. The player sees the fight is going their way. It turns on
/// its own centre, where its targets come from, so they still leave it there.
const REEL_SECS: f32 = 0.7;
const REEL_RAD: f32 = 0.3;
/// Both hands feel the stagger, between a hit and the burst (1.0).
pub(crate) const STAGGER_BUZZ: f32 = 0.7;
/// A boss that gets away turns its back on the player over this long as it
/// starts to sink, so fleeing never looks like a burst cut short.
const TURN_SECS: f32 = 0.6;
/// A stray shot that flies into it while it fights rings off its armour:
/// the plates shake to and fro along their circle for `SHIVER_SECS` and their steel
/// brightens. The player sees that only its targets wear it down. A shot
/// counts if it passes within `SHIVER_REACH` of its middle, the circle the
/// plates ride on.
const SHIVER_SECS: f32 = 0.3;
const SHIVER_HZ: f32 = 18.0;
/// Most that a plate swings along its circle, in metres.
const SHIVER_M: f32 = 0.45;
const SHIVER_REACH: f32 = 1.5 * SIZE;
/// Each target it throws, it pitches its top towards the player: at most
/// [`LUNGE_RAD`], a quarter of the way into [`LUNGE_SECS`], then back. On
/// the song clock, so a pause holds it and WATCH shows the same.
const LUNGE_SECS: f32 = 0.3;
const LUNGE_RAD: f32 = 0.14;

#[derive(Clone, Copy, Debug)]
pub struct Boss {
    /// Song frames of its first and last possible note.
    pub from: i64,
    pub to: i64,
    /// Targets still to be decided, and hits it takes to kill it.
    left: u32,
    need: u32,
    hits: u32,
    /// Song frame of its last hit, and of the last that whitened it.
    struck: Option<i64>,
    flash: Option<i64>,
    /// Song frame of the half-way stagger.
    reeled: Option<i64>,
    /// Song frame a stray last rang off its armour.
    rang: Option<i64>,
    /// Song frame each plate was knocked off.
    fell: [Option<i64>; PLATES as usize],
    /// Song frame it was killed, or got away.
    pub killed: Option<i64>,
    escaped: Option<i64>,
}

/// What a decided target did to the boss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blow {
    None,
    Hit,
    /// The hit that brings it half way: it reels.
    Staggered,
    Killed,
    /// The last target went by with its armour on: it gets away.
    Escaped,
}

impl Boss {
    /// For the `targets` (no mines) judged in frames `from..to`; None if there
    /// are too few to make a fight.
    pub fn new(from: i64, to: i64, targets: u32) -> Option<Boss> {
        (targets >= 6).then(|| Boss { from, to, left: targets, need: (targets as f32 * TO_KILL).ceil() as u32, hits: 0, struck: None, flash: None, reeled: None, rang: None, fell: [None; PLATES as usize], killed: None, escaped: None })
    }

    /// Song frame where the rise begins, independent of the display and
    /// trigger offsets. The mixer can start the voice between XR frames.
    pub fn entrance(&self, rate: u32) -> pulsefire_audio::mixer::FrameEvent {
        let frame = self.from - (RISE_SECS * rate as f32).round() as i64;
        pulsefire_audio::mixer::FrameEvent::boss_rise(frame, RISE_GAIN)
    }

    /// The target due at `due` was hit or missed at song frame `t`
    /// (the shot's, or where the miss was called).
    pub fn decided(&mut self, due: i64, hit: bool, t: i64) -> Blow {
        if !(self.from..self.to).contains(&due) || self.left == 0 {
            return Blow::None;
        }
        self.left -= 1;
        if hit {
            let before = self.plates();
            self.hits += 1;
            self.struck = Some(t);
            if self.flash.is_none_or(|last| t - last >= FLASH_GAP) {
                self.flash = Some(t);
            }
            for k in self.plates()..before {
                self.fell[k as usize] = Some(t);
            }
        }
        match (self.left, self.hits >= self.need) {
            (0, true) => {
                self.killed = Some(t);
                Blow::Killed
            }
            (0, false) => {
                self.escaped = Some(t);
                Blow::Escaped
            }
            _ if hit && self.reeled.is_none() && 2 * self.hits >= self.need => {
                self.reeled = Some(t);
                Blow::Staggered
            }
            _ if hit => Blow::Hit,
            _ => Blow::None,
        }
    }

    /// How the fight ended: `Some(true)` if it burst, `Some(false)` if it
    /// got away, None while it is still undecided.
    pub fn outcome(&self) -> Option<bool> {
        self.killed.map(|_| true).or(self.escaped.map(|_| false))
    }

    /// Armour left, 1 to 0.
    pub fn armour(&self) -> f32 {
        1.0 - (self.hits as f32 / self.need as f32).min(1.0)
    }

    /// Plates still on it.
    fn plates(&self) -> u32 {
        (self.armour() * PLATES as f32).ceil() as u32
    }

    /// The first plate a hit at song frame `t` knocked off, if one did.
    pub fn knocked_off(&self, t: i64) -> Option<u32> {
        (0..PLATES).find(|&k| self.fell[k as usize] == Some(t))
    }

    /// Where plate `k` sits on its risen armour at song `beat` (None in
    /// Reduce Motion, where the circle stands still), as [`Boss::scene`]
    /// draws it: so its clang comes from the plate the player sees go.
    pub fn plate_home(k: u32, beat: Option<f64>) -> [f32; 3] {
        let o = on_circle(plate_angle(k, circling(beat.map(|b| b / 2.0))));
        [CENTRE[0] + o[0], CENTRE[1] + o[1], CENTRE[2] + 1.0]
    }

    /// Seconds on the song clock from frame `t0` to `clock`, none before it.
    fn since(t0: i64, clock: i64, rate: u32) -> f32 {
        ((clock - t0) as f32 / rate as f32).max(0.0)
    }

    /// How far it reels at song frame `clock`, 0..=1: all at once, then
    /// settling with an ease so it does not snap back.
    fn reel(&self, clock: i64, rate: u32) -> f32 {
        let Some(t0) = self.reeled else { return 0.0 };
        let s = Self::since(t0, clock, rate) / REEL_SECS;
        if !(0.0..1.0).contains(&s) {
            return 0.0;
        }
        (1.0 - s) * (1.0 - s)
    }

    /// A stray shot along `ray` at song frame `frame`: if it is up, still
    /// fighting, with armour on, and the shot passes through its plates'
    /// circle, the armour rings. True if so.
    /// The score is untouched: it is a stray as any other.
    pub fn stray(&mut self, ray: Ray, frame: i64, rate: u32) -> bool {
        if self.outcome().is_some() || self.plates() == 0 || self.risen(frame, frame, rate) < 1.0 {
            return false;
        }
        if ray_sphere(ray, v3(CENTRE[0], CENTRE[1], CENTRE[2]), SHIVER_REACH).is_none() {
            return false;
        }
        self.rang = Some(frame);
        true
    }

    /// How hard its armour rings at song frame `clock`, 1 at the stray and
    /// falling to 0 over [`SHIVER_SECS`].
    fn ring(&self, clock: i64, rate: u32) -> f32 {
        let Some(t0) = self.rang else { return 0.0 };
        let s = Self::since(t0, clock, rate) / SHIVER_SECS;
        if !(0.0..1.0).contains(&s) {
            return 0.0;
        }
        (1.0 - s) * (1.0 - s)
    }

    /// How far it has turned its back at song frame `clock`, 0..=1: none
    /// until it gets away, then all of it within [`TURN_SECS`], eased at
    /// both ends.
    fn turned(&self, clock: i64, rate: u32) -> f32 {
        let Some(e) = self.escaped else { return 0.0 };
        let s = (Self::since(e, clock, rate) / TURN_SECS).clamp(0.0, 1.0);
        s * s * (3.0 - 2.0 * s)
    }

    /// How far it is up at song frame `frame`, 0..=1: it rises with the
    /// song and sinks, once it gets away, by `clock` ([`Boss::scene`]).
    fn risen(&self, frame: i64, clock: i64, rate: u32) -> f32 {
        if self.killed.is_some() {
            return 0.0;
        }
        let up = self.rise(frame, rate);
        let down = self.escaped.map_or(1.0, |e| 1.0 - Self::since(e, clock, rate) / RISE_SECS);
        up.min(down).clamp(0.0, 1.0)
    }

    /// How far its rise has come at song frame `frame`, 0..=1, whatever
    /// the fight did.
    fn rise(&self, frame: i64, rate: u32) -> f32 {
        (1.0 + (frame - self.from) as f32 / rate as f32 / RISE_SECS).clamp(0.0, 1.0)
    }

    /// Where its centre is when it is `up` (0..=1) out of the valley: it
    /// comes up fast and eases to a stop at [`CENTRE`].
    fn centre(up: f32) -> [f32; 3] {
        let ease = 1.0 - (1.0 - up) * (1.0 - up);
        [CENTRE[0], CENTRE[1] - SUNK * (1.0 - ease), CENTRE[2]]
    }

    /// How far it lunges at song frame `frame`, 0..=1, for the targets
    /// it throws: the strongest of the throws in the last [`LUNGE_SECS`],
    /// each rising fast from where it leaves and settling slowly, so throws
    /// close together never snap it back.
    pub fn lunge(&self, judge: &Judge, frame: i64, rate: u32) -> f32 {
        let targets = judge.targets();
        judge
            .visible_range(frame)
            .map(|i| &targets[i])
            .filter(|tg| self.throws(tg.frame))
            .map(|tg| {
                let s = (frame - (tg.arrive - judge.lead_frames(tg))) as f32 / rate as f32 / LUNGE_SECS;
                if (0.0..1.0).contains(&s) {
                    (std::f32::consts::PI * s.sqrt()).sin()
                } else {
                    0.0
                }
            })
            .fold(0.0, f32::max)
    }

    /// A target due at `due` comes out of the boss.
    pub fn throws(&self, due: i64) -> bool {
        self.killed.is_none() && (self.from..self.to).contains(&due)
    }

    /// Where a target due at `due` is drawn at song frame `frame`, `near`
    /// 0..=1 of its approach, when the judge has it at `p`: it comes out of
    /// the boss's centre where it is drawn then. The first targets of a
    /// fight leave while it is still rising (it starts [`RISE_SECS`] before
    /// its first beat, longer than any approach), so they come up with it
    /// out of the valley rather than out of the air above it.
    pub fn thrown(&self, due: i64, frame: i64, rate: u32, near: f32, p: [f32; 3]) -> [f32; 3] {
        if !self.throws(due) || near >= THROWN {
            return p;
        }
        let from = Self::centre(self.rise(frame, rate));
        let k = 1.0 - near / THROWN;
        let k = k * k * (3.0 - 2.0 * k);
        [0, 1, 2].map(|i| p[i] + (from[i] - p[i]) * k)
    }

    pub fn species(view: &View) -> Species {
        enemies::heavy(view.theme)
    }

    /// Body and second colour: the two brightest the biome has free.
    pub fn colours(view: &View) -> [[f32; 3]; 2] {
        let s = Self::species(view);
        let body = enemies::trim(view.theme, s, [0.85, 0.75, 1.0], &view.hands);
        // The last armoured trim that differs.
        let other = enemies::ALL.into_iter().map(|s| enemies::trim(view.theme, s, [0.85, 0.75, 1.0], &view.hands)).find(|c| *c != body);
        [body, other.unwrap_or([0.9; 3])]
    }

    /// Draw it at song frame `frame`, lunging by `lunge` ([`Boss::lunge`]),
    /// when play has been updated up to frame `judged` (the furthest frame
    /// played, not the judge's settled frame plus its late grace, which runs
    /// ahead of play for a grace after every shot and held the stagger
    /// still there). What the fight does to it (flash, stagger,
    /// ring, falling plates, turn and sink) runs from the frame that set it
    /// off to the later of the two. So a pause holds it with the targets,
    /// WATCH shows it as it was played, and through a resume's count-in,
    /// which goes back over beats already judged, it waits where the pause
    /// left it instead of playing again.
    pub fn scene(&self, frame: i64, judged: i64, rate: u32, beat: f64, view: &View, live: f32, lunge: f32, scene: &mut Scene) {
        let clock = frame.max(judged);
        let up = self.risen(frame, clock, rate);
        if up <= 0.0 || live <= 0.0 {
            return;
        }
        // In Reduce Motion, light a stationary silhouette over the growl
        // and dim it on escape. The armour must stay attached throughout.
        let (pos, light) = if view.reduce_motion {
            (CENTRE, up * up * (3.0 - 2.0 * up))
        } else {
            (Self::centre(up), 1.0)
        };
        // Reduce Motion keeps it still: the flash, the pulse and the dimming
        // still say it.
        let (reel, turn, lunge) = if view.reduce_motion { (0.0, 0.0, 0.0) } else { (self.reel(clock, rate), self.turned(clock, rate), lunge) };
        let pitch = LUNGE_RAD * lunge - REEL_RAD * reel;
        let mut face = if pitch != 0.0 { math::quat_axis_angle([1.0, 0.0, 0.0], pitch) } else { QUAT_ID };
        if turn > 0.0 {
            face = math::quat_mul(math::quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::PI * turn), face);
        }
        let (whiten, flash) = match self.flash {
            Some(t0) if !view.reduce_motion => flash_tones(Self::since(t0, clock, rate) / FLASH_SECS),
            _ => (0.0, 0.0),
        };
        let squeeze = match self.struck {
            Some(t0) if !view.reduce_motion => SQUEEZE * (1.0 - Self::since(t0, clock, rate) / FLASH_SECS).max(0.0).powi(2),
            _ => 0.0,
        };
        let [body, trim] = Self::colours(view).map(|rgb| rgb.map(|c| c * light));
        let beat = (!view.reduce_motion).then_some(beat / 2.0);
        enemies::draw(scene, Self::species(view), &Stance {
            pos,
            face,
            size: SIZE * live * (1.0 - squeeze),
            body: body.map(|v| v + (1.0 - v) * 0.6 * whiten),
            trim,
            glow: 0.35 + 0.65 * flash,
            beat,
            id: 0,
        });
        // Its armour circles it, and goes piece by piece.
        let turn = circling(beat);
        let on = self.plates();
        // A stray rang off it: the plates still on it shake along their
        // circle, each against its neighbours, and their steel brightens.
        // Reduce Motion keeps only the brightening.
        let ring = self.ring(clock, rate);
        let shake = match self.rang {
            Some(t0) if !view.reduce_motion && ring > 0.0 => ring * (std::f32::consts::TAU * SHIVER_HZ * Self::since(t0, clock, rate)).cos(),
            _ => 0.0,
        };
        for k in 0..PLATES {
            // A knocked-off plate is thrown out from its place and drops,
            // tumbling and shrinking. Reduce Motion only takes it away.
            let fall = match self.fell[k as usize] {
                _ if k < on => 0.0,
                Some(t0) if !view.reduce_motion && Self::since(t0, clock, rate) < FALL_SECS => Self::since(t0, clock, rate),
                _ => continue,
            };
            let jolt = if k < on { shake * if k % 2 == 0 { 1.0 } else { -1.0 } } else { 0.0 };
            let a = plate_angle(k, turn) + jolt * SHIVER_M / (1.5 * SIZE);
            let o = on_circle(a);
            let out = PLATE_OUT * fall;
            let drop = 0.5 * PLATE_G * fall * fall;
            let at = [pos[0] + (o[0] + out * a.sin()) * live, pos[1] + o[1] * live - drop, pos[2] + 1.0];
            let mut rot = math::quat_axis_angle([0.0, 0.0, 1.0], -a - PLATE_SPIN * fall);
            if fall > 0.0 {
                rot = math::quat_mul(rot, math::quat_axis_angle([1.0, 0.0, 0.0], 0.6 * PLATE_SPIN * fall));
            }
            let gone = (fall / FALL_SECS).powi(2);
            let shrink = 1.0 - gone;
            let (rgb, glow) = if k < on {
                let r = rung_tone(k, ring);
                (trim.map(|c| c + (1.0 - c) * 0.5 * r), PLATE_GLOW)
            } else {
                (trim, PLATE_GLOW * crate::torn_tone::glow(k as usize, gone))
            };
            scene.push(MeshId::Cube, at, [2.2 * live * shrink, 0.9 * live * shrink, 0.5 * shrink], rot, [rgb[0], rgb[1], rgb[2], glow]);
        }
    }
}

/// How far its armour has turned at half-time `beat` (one turn in eight),
/// still without one.
fn circling(beat: Option<f64>) -> f32 {
    beat.map_or(0.0, |b| (b / 8.0).rem_euclid(1.0) as f32) * std::f32::consts::TAU
}

/// Angle of plate `k` round its circle, turned by `turn`.
fn plate_angle(k: u32, turn: f32) -> f32 {
    turn + k as f32 / PLATES as f32 * std::f32::consts::TAU
}

/// Sideways and up offset from its centre of a plate at angle `a`.
fn on_circle(a: f32) -> [f32; 2] {
    [1.5 * SIZE * a.sin(), 1.15 * SIZE * a.cos()]
}

/// Glow of a plate on it.
const PLATE_GLOW: f32 = 0.5;

/// Whitening of its body and rise of its glow, each 0..=1, at `k` of a hit's
/// flash (0 on the hit, 1 at its end). Both go out in the flat shares of
/// `torn_tone` (docs/LOOK.md) instead of smoothly: the whitening steps a
/// dither ahead of the glow, so for half of every step the giant shows two
/// neighbouring tones, never a gradient. A pure function of the song clock:
/// both eyes and every refresh rate see the same.
fn flash_tones(k: f32) -> (f32, f32) {
    (crate::torn_tone::glow(1, k), crate::torn_tone::glow(0, k))
}

/// Share of the ringing brightness that plate `plate` shows when its armour
/// rings at `ring` (1 at the stray, falling to 0): flat steps of
/// `torn_tone`, odd plates a dither ahead of even ones, so the circle reads
/// as a checker of two tones while it settles.
fn rung_tone(plate: u32, ring: f32) -> f32 {
    if ring <= 0.0 {
        return 0.0;
    }
    crate::torn_tone::glow(plate as usize, 1.0 - ring)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::chart::cell_angles;

    const RATE: u32 = 48_000;

    /// The song frame `secs` after the start of a test fight (frame 1000):
    /// what the display clock was before everything ran on the song's.
    fn at(secs: f64) -> i64 {
        1000 + (secs * f64::from(RATE)).round() as i64
    }

    fn fight(hits: u32, misses: u32) -> (Boss, Vec<Blow>) {
        let mut b = Boss::new(1000, 2000, hits + misses).unwrap();
        let mut out: Vec<Blow> = (0..misses).map(|_| b.decided(1500, false, at(1.0))).collect();
        out.extend((0..hits).map(|_| b.decided(1500, true, at(2.0))));
        (b, out)
    }

    #[test]
    fn enough_hits_kill_it_on_its_last_note_and_too_few_let_it_go() {
        let (b, blows) = fight(12, 8);
        assert_eq!(b.outcome(), Some(true));
        assert_eq!((blows.iter().filter(|b| **b == Blow::Killed).count(), blows.last()), (1, Some(&Blow::Killed)));
        assert!(b.killed == Some(at(2.0)) && b.armour() == 0.0);
        let (b, blows) = fight(11, 9);
        assert!(!blows.contains(&Blow::Killed) && b.killed.is_none() && b.armour() > 0.0);
        assert_eq!(b.outcome(), Some(false));
        assert!(b.risen(at(2.0), at(2.0), RATE) == 1.0 && b.risen(at(2.1 + f64::from(RISE_SECS)), at(2.1 + f64::from(RISE_SECS)), RATE) == 0.0, "it sinks away");
        assert!(Boss::new(0, 10, 3).is_none());
        let mut b = Boss::new(1000, 2000, 9).unwrap();
        assert_eq!(b.outcome(), None, "undecided");
        assert_eq!((b.decided(999, true, 1000), b.decided(2000, true, 1000), b.decided(1000, true, 1000)), (Blow::None, Blow::None, Blow::Hit), "its own notes only");
    }

    #[test]
    fn the_growl_leaves_a_tenth_of_a_second_before_the_fight() {
        use pulsefire_audio::synth::{Patch, Sfx};
        for rate in [44_100, RATE] {
            let b = Boss::new(0, 1000, 10).unwrap();
            let cue = b.entrance(rate);
            assert_eq!(cue.patch, Patch::Sfx(Sfx::BossRise));
            let len = (Sfx::BossRise.length_secs() * rate as f32).round() as i64;
            assert_eq!(b.from - cue.frame - len, i64::from(rate / 10));
        }
    }

    #[test]
    fn targets_leave_it_smoothly_and_are_on_their_line_in_good_time() {
        let b = Boss::new(0, 1000, 10).unwrap();
        let p = [3.0, 2.0, -15.0];
        assert_eq!(b.thrown(500, 0, RATE, 0.0, p), CENTRE);
        assert_eq!((b.thrown(500, 0, RATE, THROWN, p), b.thrown(500, 0, RATE, 1.0, p), b.thrown(1000, 0, RATE, 0.0, p)), (p, p, p));
        // The shortest approach, Expert at the fastest setting: the window is
        // open for the last 80 ms only.
        assert!((1.0 - THROWN) * 1.05 / 1.3 > 0.4);
    }

    #[test]
    fn its_first_targets_leave_its_body_while_it_is_still_rising() {
        use pulsefire_core::chart::Difficulty;
        let from = 10 * RATE as i64;
        let b = Boss::new(from, from + 8 * RATE as i64, 10).unwrap();
        let body = |frame| {
            let mut scene = Scene::default();
            b.scene(frame, i64::MIN, RATE, 0.0, &View::default(), 1.0, 0.0, &mut scene);
            let at = enemies::bodies(&scene).next().map(|m| [m.pos[0], m.pos[1], m.pos[2]]);
            at
        };
        let p = [3.0, 2.0, -15.0];
        for d in Difficulty::ALL {
            // The fight's first note spawns while it rises, at any tempo the
            // practice allows (slower means a longer lead).
            for speed in [0.5, 1.0, 1.3] {
                let lead = (d.approach_secs() / speed * RATE as f32) as i64;
                let spawn = from - lead;
                for frame in [spawn, spawn + lead / 8, spawn + lead / 4] {
                    let near = (frame - spawn) as f32 / lead as f32;
                    let out = b.thrown(from, frame, RATE, near, p);
                    let k = 1.0 - near / THROWN;
                    let k = k * k * (3.0 - 2.0 * k);
                    // On the line from the body drawn this frame to its own.
                    let at = body(frame).map(|c| [0, 1, 2].map(|i| p[i] + (c[i] - p[i]) * k));
                    let at = at.unwrap_or_else(|| [0, 1, 2].map(|i| p[i] + (Boss::centre(0.0)[i] - p[i]) * k));
                    assert!((0..3).all(|i| (out[i] - at[i]).abs() < 1e-3), "{d:?} x{speed} at {frame}: {out:?} vs {at:?}");
                }
            }
        }
        // At Hard's first throw it is still well down: the old start at its
        // full height was metres above its head.
        let spawn = from - (Difficulty::Hard.approach_secs() * RATE as f32) as i64;
        let start = b.thrown(from, spawn, RATE, 0.0, p);
        assert!(CENTRE[1] - start[1] > SIZE, "{start:?}");
        assert_eq!(body(spawn).map(|c| c[1]), Some(start[1]));
        // Once up it throws from its centre.
        assert_eq!(b.thrown(from + 1, from, RATE, 0.0, p), CENTRE);
    }

    #[test]
    fn it_stands_behind_every_target_and_over_the_hud() {
        let (_, low) = cell_angles(3.0, 1.0, false);
        let bottom = ((CENTRE[1] - SIZE - 1.6) / -CENTRE[2]).atan().to_degrees();
        assert!(bottom > low - 2.0, "{bottom}");
        assert!(-CENTRE[2] - SIZE * 0.4 > 24.0, "behind the spawn shell");
    }

    #[test]
    fn reduced_motion_lights_the_boss_in_place_and_keeps_damage_visible() {
        let view = View { reduce_motion: true, ..View::default() };
        let draw = |b: &Boss, frame, beat| {
            let mut scene = Scene::default();
            b.scene(frame, i64::MIN, RATE, beat, &view, 1.0, 0.0, &mut scene);
            let body = *enemies::bodies(&scene).next().unwrap();
            (body, scene.lists[MeshId::Cube as usize].clone())
        };
        let mut b = Boss::new(0, 1000, 10).unwrap();
        let (full, plates) = draw(&b, 0, 0.0);
        assert_eq!(full.pos[..3], CENTRE);
        let half = (RISE_SECS * RATE as f32 / 2.0) as i64;
        let (rising, early) = draw(&b, -half, -1.8);
        assert_eq!(rising.pos[..3], CENTRE);
        assert_eq!(rising.color[0], full.color[0] * 0.5);
        assert_eq!(early.len(), plates.len());
        for (a, b) in early.iter().zip(&plates) {
            assert_eq!((a.pos, a.rot), (b.pos, b.rot));
            assert_eq!(a.color[0], b.color[0] * 0.5);
        }
        b.decided(0, true, 500);
        let (hit, remaining) = draw(&b, 500, 0.0);
        assert_eq!(hit.color, full.color);
        assert_eq!(remaining.len(), plates.len() - 1);
        let (escaped, _) = fight(1, 9);
        let (leaving, _) = draw(&escaped, at(2.9), 5.8);
        assert_eq!(leaving.pos[..3], CENTRE);
        assert_eq!(leaving.color, rising.color);
    }

    /// Its clang comes from the plate the player sees go: `plate_home` is
    /// where `scene` draws it, turning with the beat or still in Reduce
    /// Motion, and `knocked_off` names the plate the hit broke.
    #[test]
    fn a_knocked_off_plate_is_found_where_it_is_drawn() {
        let mut b = Boss::new(1000, 2000, 13).unwrap();
        for (beat, view) in [(4.0, View::default()), (4.0, View { reduce_motion: true, ..View::default() })] {
            let mut s = Scene::default();
            b.scene(at(1.0), i64::MIN, RATE, beat, &view, 1.0, 0.0, &mut s);
            let cubes = &s.lists[MeshId::Cube as usize];
            assert_eq!(cubes.len(), PLATES as usize);
            let turning = (!view.reduce_motion).then_some(beat);
            for (k, cube) in cubes.iter().enumerate() {
                let home = Boss::plate_home(k as u32, turning);
                for (d, (x, y)) in home.iter().zip(&cube.pos[..3]).enumerate() {
                    assert!((x - y).abs() < 1e-4, "plate {k} axis {d}: {home:?} vs {:?}", &cube.pos[..3]);
                }
            }
        }
        // Still, plate 2 is to the player's right and plate 6 to the left.
        assert!(Boss::plate_home(2, None)[0] > SIZE && Boss::plate_home(6, None)[0] < -SIZE);
        assert_eq!(b.decided(1500, false, at(1.0)), Blow::None);
        assert_eq!(b.knocked_off(at(1.0)), None, "a miss knocks nothing off");
        assert_eq!(b.decided(1500, true, at(2.0)), Blow::Hit);
        assert_eq!((b.knocked_off(at(2.0)), b.knocked_off(at(1.0))), (Some(PLATES - 1), None));
    }

    #[test]
    fn a_knocked_off_plate_falls_away_tumbling_and_is_gone_in_under_a_second() {
        let plates = |b: &Boss, t: f64, view: &View| {
            let mut s = Scene::default();
            b.scene(at(t), i64::MIN, RATE, 4.0, view, 1.0, 0.0, &mut s);
            s.lists[MeshId::Cube as usize].clone()
        };
        let view = View::default();
        // Eight hits to kill: one plate each.
        let mut b = Boss::new(1000, 2000, 13).unwrap();
        let whole = plates(&b, 1.0, &view);
        assert_eq!(whole.len(), PLATES as usize);
        assert_eq!(b.decided(1500, false, at(1.0)), Blow::None);
        assert_eq!(plates(&b, 1.0, &view).len(), PLATES as usize, "a miss knocks nothing off");
        assert_eq!(b.decided(1500, true, at(1.0)), Blow::Hit);
        assert_eq!(b.plates(), PLATES - 1);
        // The plate that came off is the last one, still in its place as it breaks.
        let k = PLATES as usize - 1;
        let when = |t| plates(&b, t, &view);
        assert_eq!(when(1.0)[k].pos, whole[k].pos);
        let mid = when(1.0 + f64::from(FALL_SECS) / 2.0);
        assert_eq!(mid.len(), PLATES as usize);
        assert_eq!(mid[..k].iter().map(|c| c.pos).collect::<Vec<_>>(), whole[..k].iter().map(|c| c.pos).collect::<Vec<_>>(), "the rest stay on");
        assert!(mid[k].pos[1] < whole[k].pos[1] - 1.0, "it drops: {:?}", mid[k].pos);
        assert_ne!(mid[k].rot, whole[k].rot, "it tumbles");
        assert!(mid[k].scale[0] < whole[k].scale[0], "it shrinks away");
        assert_eq!(when(1.0 + f64::from(FALL_SECS)).len(), k, "and is gone");
        assert_eq!(plates(&b, 1.5, &View { reduce_motion: true, ..View::default() }).len(), k, "Reduce Motion only takes it away");
    }

    #[test]
    fn when_it_gets_away_it_turns_its_back_as_it_sinks() {
        let body = |b: &Boss, t: f64, view: &View| {
            let mut s = Scene::default();
            b.scene(at(t), i64::MIN, RATE, 4.0, view, 1.0, 0.0, &mut s);
            let first = *enemies::bodies(&s).next().unwrap();
            first
        };
        let facing = |m: &crate::game::Instance| math::quat_rotate(m.rot, [0.0, 0.0, 1.0])[2];
        let view = View::default();
        // Ten targets, six hits to burst it: five and five lets it go at 2.0.
        let mut b = Boss::new(1000, 2000, 10).unwrap();
        for k in 0..10 {
            b.decided(1500, k % 2 == 0, at(if k == 9 { 2.0 } else { 1.0 }));
        }
        assert_eq!(b.outcome(), Some(false));
        let fresh = Boss::new(1000, 2000, 10).unwrap();
        let toward = facing(&body(&fresh, 2.0, &view));
        assert!(toward > 0.9, "a fighting boss faces the player: {toward}");
        assert_eq!(body(&b, 2.0, &view).rot, body(&fresh, 2.0, &view).rot, "no turn before it gets away");
        let mid = facing(&body(&b, 2.0 + f64::from(TURN_SECS) / 2.0, &view));
        assert!(mid.abs() < 0.2, "side on half way: {mid}");
        let away = body(&b, 2.0 + f64::from(TURN_SECS), &view);
        assert!((facing(&away) + toward).abs() < 1e-3, "its back to the player: {}", facing(&away));
        assert!(away.pos[1] < CENTRE[1] && away.pos[1] > CENTRE[1] - SIZE, "turned while still in sight: {:?}", away.pos);
        // A boss that bursts never turns, and Reduce Motion only dims it.
        let (dead, _) = fight(20, 0);
        assert_eq!(dead.turned(at(9.0), RATE), 0.0);
        let calm = View { reduce_motion: true, ..View::default() };
        assert_eq!(body(&b, 2.0 + f64::from(TURN_SECS), &calm).rot, QUAT_ID);
    }

    #[test]
    fn it_lunges_at_the_player_with_each_target_it_throws() {
        // Eight targets a beat apart at 120 BPM from 5 s, then four an
        // eighth apart: the boss throws all twelve.
        let mut src = String::from("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n");
        for k in 0..8 {
            src += &format!("tap {} {} any d2\n", 4800 + 480 * k, 1 + k);
        }
        for k in 0..4 {
            src += &format!("tap {} {} any d2\n", 9600 + 240 * k, 9 + k);
        }
        let chart = pulsefire_core::chart::Chart::parse(&src).unwrap();
        let play = crate::game::Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let judge = &play.judge;
        let targets = judge.targets();
        let b = Boss::new(targets[0].frame, targets[11].frame + 1, 12).unwrap();
        let first = targets[0].arrive - judge.lead_frames(&targets[0]);
        let secs = |s: f32| (s * RATE as f32) as i64;
        assert_eq!(b.lunge(judge, first - 1, RATE), 0.0, "still before its first throw");
        assert_eq!(b.lunge(judge, first, RATE), 0.0, "rises from rest as the target leaves");
        assert!(b.lunge(judge, first + secs(LUNGE_SECS / 4.0), RATE) > 0.99, "all of it a quarter in");
        let settling = b.lunge(judge, first + secs(LUNGE_SECS * 0.7), RATE);
        assert!(settling > 0.0 && settling < 0.9, "settling: {settling}");
        assert_eq!(b.lunge(judge, first + secs(LUNGE_SECS), RATE), 0.0, "upright between throws a beat apart");

        // Drawn: the top pitches towards the player about its centre, so
        // targets still leave from there.
        let body = |lunge: f32, view: &View| {
            let mut s = Scene::default();
            b.scene(first, i64::MIN, RATE, 4.0, view, 1.0, lunge, &mut s);
            let body = *enemies::bodies(&s).next().unwrap();
            body
        };
        let lean = |m: &crate::game::Instance| math::quat_rotate(m.rot, [0.0, 1.0, 0.0])[2];
        let view = View::default();
        let (still, lunging) = (body(0.0, &view), body(1.0, &view));
        assert_eq!(lunging.pos, still.pos);
        assert!(lean(&lunging) > lean(&still) + 0.1, "towards the player: {}", lean(&lunging));
        let calm = View { reduce_motion: true, ..View::default() };
        assert_eq!(body(1.0, &calm).rot, QUAT_ID, "Reduce Motion keeps it upright");

        // Throws an eighth apart overlap: each one is a sharp lunge, but
        // it never snaps back, falling at most 0.01 a millisecond, and
        // never stands upright between them.
        let eighths = targets[8].arrive - judge.lead_frames(&targets[8]);
        let last_throw = targets[11].arrive - judge.lead_frames(&targets[11]);
        let step = secs(0.001);
        let mut last = b.lunge(judge, eighths, RATE);
        for f in (eighths + step..eighths + secs(1.0)).step_by(step as usize) {
            let now = b.lunge(judge, f, RATE);
            assert!(last - now < 0.01, "frame {f}: {last} to {now}");
            assert!(now > 0.0 || f >= last_throw + secs(LUNGE_SECS), "frame {f}");
            last = now;
        }

        // A real run draws it lunging as its first target leaves.
        let mut play = crate::game::Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        play.set_boss([targets[0].frame, targets[11].frame + 1]);
        let drawn = |frame: i64| {
            let mut s = Scene::default();
            play.build_scene(frame, 10.0, 4.0, &[crate::game::HandPose::default(); 2], &mut s);
            let giant = *enemies::bodies(&s).find(|m| m.scale[2] == SIZE).expect("the boss is up");
            giant
        };
        assert!(lean(&drawn(first + secs(LUNGE_SECS / 4.0))) > lean(&drawn(first - 1)) + 0.1, "in play");

        // A boss that burst throws nothing more, and targets outside its
        // fight are not its throws.
        let mut dead = b;
        dead.killed = Some(0);
        assert_eq!(dead.lunge(judge, first + secs(LUNGE_SECS / 4.0), RATE), 0.0);
        let later = Boss::new(targets[8].frame, targets[11].frame + 1, 6).unwrap();
        assert_eq!(later.lunge(judge, first + secs(LUNGE_SECS / 4.0), RATE), 0.0);
    }

    #[test]
    fn it_shows_its_armour_and_is_gone_when_dead() {
        let (dead, _) = fight(20, 0);
        let view = View::default();
        let draw = |b: &Boss, frame: i64| {
            let mut s = Scene::default();
            b.scene(frame, i64::MIN, RATE, 4.0, &view, 1.0, 0.0, &mut s);
            (enemies::bodies(&s).count(), s.lists[MeshId::Cube as usize].len())
        };
        let fresh = Boss::new(1000, 2000, 10).unwrap();
        assert_eq!(draw(&fresh, 1000), (1, PLATES as usize));
        assert_eq!(draw(&fresh, 1000 - 2 * i64::from(RATE)), (0, 0), "not yet");
        assert_eq!(draw(&dead, at(2.5)), (0, 0));
        let [body, trim] = Boss::colours(&view);
        assert_ne!(body, trim);
    }

    #[test]
    fn the_hit_that_brings_it_half_way_makes_it_reel_back_and_settle() {
        let body = |b: &Boss, t: f64, view: &View| {
            let mut s = Scene::default();
            b.scene(at(t), i64::MIN, RATE, 4.0, view, 1.0, 0.0, &mut s);
            let body = *enemies::bodies(&s).next().unwrap();
            (body, s.lists[MeshId::Cube as usize].clone())
        };
        let view = View::default();
        // Ten targets, six hits to burst it: the third is half way.
        let mut b = Boss::new(1000, 2000, 10).unwrap();
        let (still, _) = body(&b, 1.0, &view);
        assert_eq!(b.decided(1500, false, at(1.0)), Blow::None, "a miss never staggers it");
        let blows: Vec<Blow> = (0..6).map(|_| b.decided(1500, true, at(2.0))).collect();
        assert_eq!(blows, [Blow::Hit, Blow::Hit, Blow::Staggered, Blow::Hit, Blow::Hit, Blow::Hit], "once only");
        let mut b = Boss::new(1000, 2000, 10).unwrap();
        for _ in 0..3 {
            b.decided(1500, true, at(2.0));
        }
        // At once it rears back, top away from the player, on its own centre.
        let lean = |m: &crate::game::Instance| math::quat_rotate(m.rot, [0.0, 1.0, 0.0])[2];
        let (reeled, _) = body(&b, 2.0, &view);
        assert_eq!(reeled.pos, still.pos, "targets still leave it from its centre");
        assert!(lean(&reeled) < lean(&still) - 0.2, "leans away: {}", lean(&reeled));
        // Half way through it is part way back, and then wholly upright.
        let (mid, _) = body(&b, 2.0 + f64::from(REEL_SECS) / 2.0, &view);
        assert!(lean(&mid) > lean(&reeled) && lean(&mid) < lean(&still));
        let (after, _) = body(&b, 2.0 + f64::from(REEL_SECS), &view);
        assert_eq!((after.pos, after.rot), (still.pos, still.rot));
        // Reduce Motion keeps it in place.
        let calm = View { reduce_motion: true, ..View::default() };
        let (rm, _) = body(&b, 2.0, &calm);
        assert_eq!(rm.pos[..3], CENTRE);
        assert_eq!(rm.rot, QUAT_ID);
    }

    #[test]
    fn a_stray_into_it_rings_off_its_armour_and_wears_nothing_down() {
        let plates = |b: &Boss, t: f64, view: &View| {
            let mut s = Scene::default();
            b.scene(at(t), i64::MIN, RATE, 4.0, view, 1.0, 0.0, &mut s);
            s.lists[MeshId::Cube as usize].clone()
        };
        let view = View::default();
        let head = v3(0.0, 1.6, 0.0);
        let to = |p: [f32; 3]| Ray { origin: head, dir: v3(p[0], p[1] - 1.6, p[2]) };
        let mut b = Boss::new(1000, 2000, 10).unwrap();
        let still = plates(&b, 1.0, &view);
        let armour = b.armour();
        // Wide of it, behind the player, or before it has risen: nothing.
        assert!(!b.stray(to([20.0, 1.6, -27.0]), at(1.0), RATE), "wide of it");
        assert!(!b.stray(Ray { origin: head, dir: v3(0.0, 0.0, 1.0) }, at(1.0), RATE), "behind the player");
        assert!(!b.stray(to(CENTRE), 0, RATE), "still rising");
        assert_eq!(plates(&b, 1.0, &view), still);
        // Through its plates' circle, off its middle: the armour rings.
        assert!(b.stray(to([CENTRE[0] + SIZE, CENTRE[1], CENTRE[2]]), at(1.0), RATE));
        assert_eq!(b.armour(), armour, "a stray wears nothing down");
        let rung = plates(&b, 1.0, &view);
        assert_eq!(rung.len(), still.len(), "no plate comes off");
        for (r, s) in rung.iter().zip(&still) {
            let moved = (0..3).map(|i| (r.pos[i] - s.pos[i]).powi(2)).sum::<f32>().sqrt();
            assert!(moved > 0.05 && moved < SHIVER_M + 1e-3, "each plate shakes, a little: {moved}");
            assert!(r.color[..3].iter().sum::<f32>() > s.color[..3].iter().sum::<f32>() + 0.05, "its steel brightens");
        }
        // Neighbours shake against each other.
        let side = |m: &crate::game::Instance, s: &crate::game::Instance| m.pos[0] - s.pos[0];
        assert!(side(&rung[0], &still[0]) * side(&rung[1], &still[1]) <= 0.0 || side(&rung[2], &still[2]) * side(&rung[1], &still[1]) <= 0.0);
        assert_eq!(plates(&b, 1.0 + f64::from(SHIVER_SECS), &view), still, "and settles");
        // Reduce Motion keeps the plates where they are and only brightens them.
        let calm = View { reduce_motion: true, ..View::default() };
        let (rm, rm_still) = (plates(&b, 1.0, &calm), plates(&b, 2.0, &calm));
        for (r, s) in rm.iter().zip(&rm_still) {
            assert_eq!((r.pos, r.rot), (s.pos, s.rot));
            assert!(r.color[..3].iter().sum::<f32>() > s.color[..3].iter().sum::<f32>() + 0.05);
        }
        // Once the fight is decided strays ring nothing.
        let (mut dead, _) = fight(20, 0);
        assert!(!dead.stray(to(CENTRE), at(3.0), RATE));
        let (mut gone, _) = fight(1, 9);
        assert!(!gone.stray(to(CENTRE), at(2.0), RATE));
    }

    /// A pause stops the drawn frame and the judge while the display clock
    /// runs on: the stagger holds with the targets. The resume's count-in
    /// goes back over judged beats, and there it waits as the pause left
    /// it; once play passes that point it settles as before.
    #[test]
    fn a_pause_holds_its_stagger_and_the_count_in_does_not_play_it_again() {
        use crate::game::{HandPose, Play};
        use pulsefire_core::chart::Hand;
        let mut src = String::from("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n");
        for k in 0..10 {
            src += &format!("tap {} {} any d2\n", 4800 + 480 * k, 1 + k);
        }
        let chart = pulsefire_core::chart::Chart::parse(&src).unwrap();
        let head = [0.0, 1.6, 0.0];
        let secs = |s: f32| (s * RATE as f32) as i64;
        let fight = || {
            let mut play = Play::new(&chart, RATE, head);
            let t = play.judge.targets();
            play.set_boss([t[0].frame, t[9].frame + 1]);
            play
        };
        // Ten targets, six hits to burst it: the third hit staggers it.
        let (mut play, mut still) = (fight(), fight());
        let targets = play.judge.targets().to_vec();
        let mut cues = Vec::new();
        for tg in &targets[..3] {
            let p = play.judge.position(tg, tg.frame);
            let rot = math::quat_look([p.x - head[0], p.y - head[1], p.z - head[2]]);
            play.shoot(tg.frame, Hand::Right, HandPose { pos: head, rot, valid: true }, 1.0, &mut cues);
            play.update(tg.frame, 1.0, &mut cues);
        }
        assert!(cues.iter().any(|c| matches!(c, crate::game::Cue::Sfx(s) if s.variant == pulsefire_audio::synth::Sfx::BIG_CLANG)), "it staggered");
        // Its pitch about its centre, less the unhurt boss's: the lunge is
        // the same in both, so what is left is the stagger.
        let pitch = |p: &Play, frame: i64, t: f64| {
            let mut s = Scene::default();
            p.build_scene(frame, t, 4.0, &[HandPose::default(); 2], &mut s);
            let giant = *enemies::bodies(&s).find(|m| m.scale[2] > SIZE * 0.9).expect("the boss is up");
            2.0 * giant.rot[0].atan2(giant.rot[3])
        };
        let reel = |play: &Play, still: &Play, frame: i64, t: f64| pitch(play, frame, t) - pitch(still, frame, t);
        // It rears back all at once on the hit's frame and settles from the
        // next: the judge's late grace does not hold it still at first.
        let hit = targets[2].frame;
        assert!((reel(&play, &still, hit, 1.0) + REEL_RAD).abs() < 1e-3, "all the way back on the hit");
        assert!(reel(&play, &still, hit + secs(0.02), 1.0) > reel(&play, &still, hit, 1.0) + 1e-3, "settling straight away");
        // Paused half way through its stagger.
        let paused = targets[2].frame + secs(REEL_SECS / 2.0);
        play.update(paused, 1.2, &mut cues);
        still.update(paused, 1.2, &mut Vec::new());
        let held = reel(&play, &still, paused, 1.2);
        assert!(held < -0.05 && held > -REEL_RAD, "rearing back, part way: {held}");
        assert_eq!(reel(&play, &still, paused, 31.2), held, "thirty seconds paused hold it");
        // The count-in starts four beats back and plays up to the pause.
        for back in [secs(2.0), secs(1.0), secs(0.1)] {
            assert!((reel(&play, &still, paused - back, 32.0) - held).abs() < 1e-4, "{back} frames back it waits as the pause left it");
        }
        // Past the pause it goes on settling and is upright in time.
        let after = paused + secs(REEL_SECS / 2.0) + 1;
        play.update(after, 33.0, &mut cues);
        still.update(after, 33.0, &mut Vec::new());
        let settled = reel(&play, &still, after, 33.0);
        assert!(settled.abs() < 1e-5, "upright again: {settled}");

        // Its knocked-off plates do the same: a plate half way down at the
        // pause is half way down through the count-in, not back on.
        let plates = |b: &Boss, frame: i64, judged: i64| {
            let mut s = Scene::default();
            b.scene(frame, judged, RATE, 4.0, &View::default(), 1.0, 0.0, &mut s);
            s.lists[MeshId::Cube as usize].clone()
        };
        let mut b = Boss::new(0, i64::MAX, 13).unwrap();
        b.decided(1, true, at(5.0));
        let paused = at(5.0) + secs(FALL_SECS / 2.0);
        let falling = plates(&b, paused, paused);
        assert_eq!(falling.len(), PLATES as usize);
        assert_eq!(plates(&b, paused - secs(2.0), paused), falling);
        assert_eq!(plates(&b, paused + secs(FALL_SECS / 2.0) + 1, paused).len(), PLATES as usize - 1, "and then gone");
    }
    /// However fast it is hit, it whitens at most three times in a second;
    /// each hit still squeezes it.
    #[test]
    fn quick_hits_whiten_it_three_times_a_second_at_most() {
        let mut b = Boss::new(1000, i64::MAX, 60).unwrap();
        let (mut white, mut hits) = (Vec::new(), 0);
        for n in 0..40 {
            let t = at(1.0 + n as f64 * 0.11);
            b.decided(1500, true, t);
            assert_eq!(b.struck, Some(t));
            hits += 1;
            if b.flash == Some(t) {
                white.push(t);
            }
        }
        assert!(white.len() * 5 > hits, "{white:?}");
        assert!(white.windows(4).all(|w| w[3] - w[0] >= i64::from(RATE)), "{white:?}");
    }

    /// The hit flash, the ringing steel and a knocked-off plate's glow go
    /// out in flat dithered tone steps, as `scene` draws them every 1 ms.
    #[test]
    fn its_flash_ring_and_fallen_plates_go_out_in_dithered_tone_steps() {
        let shares = [0.0, 0.25, 0.5, 0.75, 1.0];
        // The share a drawn value stands for, if it is one of the flat ones.
        let snap = |v: f32| shares.into_iter().find(|s| (v - s).abs() < 1e-4);
        let flat = |v: f32| snap(v).is_some();
        let view = View::default();
        let draw = |b: &Boss, t: f64| {
            let mut s = Scene::default();
            b.scene(at(t), i64::MIN, RATE, 4.0, &view, 1.0, 0.0, &mut s);
            s
        };
        let [base, trim] = Boss::colours(&view);
        // The channel of each colour with the most room to brighten.
        let room = |c: [f32; 3]| (0..3).min_by(|&i, &j| c[i].total_cmp(&c[j])).unwrap();
        let (bc, ch) = (room(base), room(trim));

        // The flash: whitening a dither ahead of the glow.
        let mut b = Boss::new(1000, 2000, 13).unwrap();
        b.decided(1500, true, at(1.0));
        let (mut seen, mut split, mut last) = (Vec::new(), 0, (2.0f32, 2.0f32));
        for ms in 0..=150 {
            let t = 1.0 + f64::from(ms) / 1000.0;
            let s = draw(&b, t);
            let body = *enemies::bodies(&s).next().unwrap();
            let whiten = (body.color[bc] - base[bc]) / ((1.0 - base[bc]) * 0.6);
            let glow = (body.color[3] - 0.35) / 0.65;
            let (Some(whiten), Some(glow)) = (snap(whiten), snap(glow)) else { panic!("{ms} ms: {whiten} {glow}") };
            assert!(whiten <= glow && glow - whiten <= 0.25 + 1e-5, "{ms} ms: whitening steps first, one tone at most");
            assert!(whiten <= last.0 && glow <= last.1, "{ms} ms: never brightens");
            let old = (1.0 - ms as f32 / 1000.0 / FLASH_SECS).max(0.0);
            assert!((glow - old).abs() <= 0.19 && (whiten - old).abs() <= 0.19, "{ms} ms near the old fade {old}");
            split += usize::from(whiten != glow);
            if seen.last() != Some(&glow) {
                seen.push(glow);
            }
            last = (whiten, glow);
        }
        assert_eq!(seen, [1.0, 0.75, 0.5, 0.25, 0.0], "each tone once, in order");
        assert!(split > 40, "two tones side by side for a good share of the flash: {split}");

        // The ring: plates a dither apart, flat shares of the brightening.
        let mut b = Boss::new(1000, 2000, 10).unwrap();
        let head = v3(0.0, 1.6, 0.0);
        assert!(b.stray(Ray { origin: head, dir: v3(SIZE, CENTRE[1] - 1.6, CENTRE[2]) }, at(1.0), RATE));
        let mut checker = 0;
        for ms in 0..300 {
            let s = draw(&b, 1.0 + f64::from(ms) / 1000.0);
            let p = &s.lists[MeshId::Cube as usize];
            let r: Vec<f32> = p.iter().map(|c| (c.color[ch] - trim[ch]) / ((1.0 - trim[ch]) * 0.5)).collect();
            assert!(r.iter().all(|v| flat(*v)), "{ms} ms: {r:?}");
            let r: Vec<f32> = r.into_iter().filter_map(snap).collect();
            assert!(r.windows(2).all(|w| (w[0] - w[1]).abs() <= 0.25 + 1e-5), "{ms} ms: neighbours one tone apart at most");
            assert!(r.chunks(2).all(|w| w[1] <= w[0]), "{ms} ms: odd plates step first");
            checker += usize::from(r[0] != r[1]);
        }
        assert!(checker > 60, "a checker while it settles: {checker}");

        // A knocked-off plate's glow: full as it breaks, flat shares down.
        let mut b = Boss::new(1000, 2000, 13).unwrap();
        b.decided(1500, true, at(1.0));
        let k = PLATES as usize - 1;
        let mut glows = Vec::new();
        for ms in 0..(FALL_SECS * 1000.0) as u32 {
            let g = draw(&b, 1.0 + f64::from(ms) / 1000.0).lists[MeshId::Cube as usize][k].color[3] / PLATE_GLOW;
            let Some(g) = snap(g) else { panic!("{ms} ms: {g}") };
            if glows.last() != Some(&g) {
                glows.push(g);
            }
        }
        // An odd plate steps early: its glow is out in the last, smallest moments.
        assert_eq!(glows, [1.0, 0.75, 0.5, 0.25, 0.0], "it goes out a share at a time");
    }
}
