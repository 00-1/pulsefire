//! Slugs: shots fired at the player between walls and beams (GAME_DESIGN §2,
//! Volleys). One flies straight at the head along a fixed bearing, so it
//! never crosses in front of a target, and reaches it on a beat. It can be
//! shot at any moment of its flight, or dodged like anything else.

use super::{Kind, Obstacle, Place};
use crate::chart::{Difficulty, NoteKind};
use crate::geom::{spherical, Vec3};
use crate::judge::{Role, SLUG_RAMP_RULES, SLUG_RULES};
use crate::tempo::{TempoMap, PPQ};

/// Distance from which one is fired, metres.
pub const SLUG_M: f32 = 18.0;
/// Radius that a shot must meet, before aim assist.
pub const SLUG_RADIUS_M: f32 = 0.5;
/// How far the head moves aside to let one by, standing, metres.
pub const SLUG_CLEAR_M: f32 = 0.16;
/// Closest it may come to a target in view at the same time: the cosine of
/// 9 degrees, written out so that every device draws the same line.
const APART_COS: f32 = 0.987_688_34;
/// Beats kept free after the last obstacle before one is fired, and before
/// the next obstacle once it has passed.
const AFTER_BEATS: u64 = 1;
const UNTIL_BEATS: u64 = 4;
/// No target is due this close to at least one moment of the flight, so a
/// hand is free to shoot.
const FREE_MS: i64 = 200;

/// Songs whose Normal chart has none: the first six of the setlist, each of
/// which has something else to teach (GAME_DESIGN §5, The first hour).
pub const NORMAL_WITHOUT_SLUGS: [&str; 6] = ["glasswork", "ember-relay", "static-bloom", "lantern-drift", "copper-circuit", "undertow"];

/// Shortest flight, seconds. None on Easy.
fn flight_secs(d: Difficulty) -> Option<f64> {
    match d {
        Difficulty::Easy => None,
        Difficulty::Normal => Some(2.2),
        Difficulty::Hard => Some(1.7),
        Difficulty::Expert => Some(1.4),
    }
}

impl Obstacle {
    /// One from `(az, el)` degrees that arrives on `tick` after `flight` ticks.
    pub fn slug(az: i8, el: i8, tick: u64, flight: u64, tempo: &TempoMap, rate: u32, seated: bool) -> Obstacle {
        let mut o = Obstacle::at(Kind::Slug { az, el }, tick, tempo, rate, seated);
        o.speed = SLUG_M / ((o.frame - tempo.tick_to_frame(tick - flight, rate)) as f32 / rate as f32);
        o
    }
    /// Where a slug is at `frame`, from the head it flies at. None before it
    /// is fired, once it has arrived, and for walls and beams.
    pub fn slug_at(&self, frame: i64, rate: u32) -> Option<Vec3> {
        let Kind::Slug { az, el } = self.kind else { return None };
        let d = self.distance(frame, rate);
        (0.0..=SLUG_M).contains(&d).then(|| spherical(f32::from(az), f32::from(el), 1.0, 0.0).norm() * d)
    }
    /// Song frame at which a slug is fired (always on a beat).
    pub fn fired(&self, rate: u32) -> i64 {
        self.frame - (f64::from(SLUG_M / self.speed) * f64::from(rate)).round() as i64
    }
}

/// `walls` with a slug near the middle of each space between two, where one
/// fits.
pub(super) fn between(walls: Vec<Obstacle>, place: &Place, rules: u16) -> Vec<Obstacle> {
    let Some(secs) = flight_secs(place.chart.difficulty).filter(|_| rules >= SLUG_RULES) else { return walls };
    if rules >= SLUG_RAMP_RULES && place.chart.difficulty == Difficulty::Normal && NORMAL_WITHOUT_SLUGS.contains(&place.chart.song.as_str()) {
        return walls;
    }
    let beat = u64::from(PPQ);
    let tempo = &place.chart.tempo;
    let beat_of = |o: &Obstacle| tempo.beat_at_seconds(o.frame as f64 / f64::from(place.rate)).round() as u64;
    let mut out = Vec::with_capacity(2 * walls.len());
    for (k, o) in walls.iter().enumerate() {
        out.push(*o);
        let Some(next) = walls.get(k + 1) else { continue };
        let (a, b) = (beat_of(o), beat_of(next));
        let mid = (a + b) / 2;
        // The middle first, then outwards.
        let found = (0..=(b - a)).find_map(|n| {
            let to = if n % 2 == 0 { mid + n / 2 } else { mid.checked_sub(n / 2 + 1)? };
            // Whole beats, counted on the tempo map: a shuffle has no even ones.
            let frame = |b: u64| tempo.tick_to_frame(b * beat, place.rate);
            let flight = (1..=to).find(|&n| (frame(to) - frame(to - n)) as f64 >= secs * f64::from(place.rate))?;
            (to >= a + AFTER_BEATS + flight && to + UNTIL_BEATS <= b).then(|| place.slug(to * beat, flight * beat, k as u32)).flatten()
        });
        out.extend(found);
    }
    out
}

impl Place<'_> {
    /// A slug that arrives on `tick` after `flight` ticks, if a bearing is
    /// free of targets all the way and a hand is free to shoot.
    fn slug(&self, tick: u64, flight: u64, n: u32) -> Option<Obstacle> {
        let tempo = &self.chart.tempo;
        let (fired, frame) = (tempo.tick_to_frame(tick - flight, self.rate), tempo.tick_to_frame(tick, self.rate));
        let ms = |m: i64| m * i64::from(self.rate) / 1000;
        let half = (tempo.tick_to_frame(tick + u64::from(PPQ), self.rate) - frame) / 2;
        let on_beat = |f: i64| (f - frame).abs() < half;
        if self.targets.iter().any(|t| matches!(t.role, Role::TwinHalf { .. }) && on_beat(t.frame)) || self.holds.iter().any(|h| on_beat(h.end)) {
            return None;
        }
        // Some moment with no target due, after time to notice it.
        let (from, to) = (fired + ms(250), frame - ms(150));
        let mut free = from;
        let mut open = false;
        for t in self.targets.iter().filter(|t| t.kind != NoteKind::Mine && t.frame > from - ms(FREE_MS)) {
            open |= t.frame.min(to + ms(FREE_MS)) - ms(FREE_MS) >= free;
            free = free.max(t.frame + ms(FREE_MS));
            if open || free > to {
                break;
            }
        }
        if !open && free > to {
            return None;
        }
        let near: Vec<Vec3> = self
            .targets
            .iter()
            .filter(|t| t.frame >= fired - ms(150) && t.frame <= frame + ms(400))
            .flat_map(|t| [t.bearing, t.from])
            .chain(self.holds.iter().filter(|h| h.end >= fired && h.start <= frame + ms(400)).flat_map(|h| {
                let steps = 4 * (h.path.len().max(2) - 1);
                (0..=steps).map(move |k| {
                    let at = k as f32 / 4.0;
                    let i = (at as usize).min(h.path.len() - 1);
                    let (p, q) = (h.path[i], h.path[(i + 1).min(h.path.len() - 1)]);
                    let f = at - at.floor();
                    spherical(p.0 + (q.0 - p.0) * f, p.1 + (q.1 - p.1) * f, 1.0, 0.0).norm()
                })
            }))
            .collect();
        let seed = (self.chart.seed as u32 ^ n.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B) >> 16;
        let spots = BEARINGS.len() * ELEVATIONS.len();
        let kind = (0..spots).map(|k| (k + seed as usize) % spots).map(|k| (BEARINGS[k % BEARINGS.len()], ELEVATIONS[k / BEARINGS.len()])).find(|&(az, el)| {
            let dir = spherical(f32::from(az), f32::from(el), 1.0, 0.0).norm();
            near.iter().all(|p| p.dot(dir) < APART_COS)
        })?;
        Some(Obstacle::slug(kind.0, kind.1, tick, flight, tempo, self.rate, self.seated))
    }
}

/// Where they come from, degrees, in an order that changes sides.
const BEARINGS: [i8; 8] = [-20, 14, -8, 26, -26, 8, -14, 20];
const ELEVATIONS: [i8; 3] = [10, 16, 4];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Chart, Hand, Note};
    use crate::geom::{v3, Ray};
    use crate::judge::{Arena, Input, InputKind, Judge, Judgement, Outcome, Part};
    use crate::obstacle::Level;
    use crate::replay::Replay;

    const RATE: u32 = 48_000;

    /// A tap every second beat for 40 bars, low in the middle.
    fn chart(difficulty: Difficulty) -> Chart {
        Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty,
            seed: 7,
            tempo: TempoMap::constant(120_000),
            lead: None,
            windows_ms: None,
            radius: None,
            notes: (0..80).map(|k| Note::tap(k, u64::from(k) * 960, NoteKind::Any, 3, 1.0)).collect(),
            obstacles: Vec::new(),
        }
    }
    fn arena() -> Arena {
        Arena { obstacles: Level::Full, ..Arena::default() }
    }
    fn first(j: &Judge) -> Obstacle {
        *j.obstacles().list().iter().find(|o| o.is_slug()).expect("a slug")
    }
    /// A shot at where the slug is at `frame`, `off` metres to one side.
    fn shot(o: &Obstacle, frame: i64, off: f32) -> Input {
        let origin = v3(0.2, 1.2, -0.3);
        let at = arena().head + o.slug_at(frame, RATE).unwrap_or(v3(0.0, 0.0, -10.0)) + v3(0.0, off, 0.0);
        Input { frame, hand: Hand::Right, kind: InputKind::Press, ray: Ray { origin, dir: at - origin } }
    }
    fn after(mut j: Judge, o: &Obstacle, inputs: &[Input]) -> Vec<Outcome> {
        let mut out = Vec::new();
        for i in inputs {
            j.update_inputs(std::slice::from_ref(i), i.frame, &mut out);
        }
        j.update_inputs(&[], o.frame + 24_000, &mut out);
        out.retain(|x| x.target_frame == o.frame && x.part == Part::Obstacle || x.judgement == Judgement::Stray);
        out
    }

    #[test]
    fn the_cut_off_is_nine_degrees() {
        assert_eq!(APART_COS, 9f64.to_radians().cos() as f32);
    }

    #[test]
    fn none_on_easy_or_under_older_rules_or_with_obstacles_off() {
        let n = |d, a| Judge::new(&chart(d), RATE, a).obstacles().list().iter().filter(|o| o.is_slug()).count();
        assert_eq!(n(Difficulty::Easy, arena()), 0);
        assert_eq!(n(Difficulty::Hard, Arena { rules: SLUG_RULES - 1, ..arena() }), 0);
        assert_eq!(n(Difficulty::Hard, Arena { obstacles: Level::Off, ..arena() }), 0);
        for d in [Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
            assert!(n(d, arena()) > 0 && n(d, Arena { obstacles: Level::Low, seated: true, ..arena() }) > 0, "{d:?}");
        }
        // The first songs have none on Normal, but had under older rules.
        let named = |d| Chart { song: NORMAL_WITHOUT_SLUGS[0].into(), ..chart(d) };
        let n = |d, rules| Judge::new(&named(d), RATE, Arena { rules, ..arena() }).obstacles().list().iter().filter(|o| o.is_slug()).count();
        assert_eq!(n(Difficulty::Normal, SLUG_RAMP_RULES), 0);
        assert!(n(Difficulty::Normal, SLUG_RAMP_RULES - 1) > 0 && n(Difficulty::Hard, SLUG_RAMP_RULES) > 0);
        // Rules 34 keep the walls exactly as they were.
        let c = chart(Difficulty::Hard);
        let mut now = Judge::new(&c, RATE, arena()).obstacles().list().to_vec();
        now.retain(|o| !o.is_slug());
        assert_eq!(now, Judge::new(&c, RATE, Arena { rules: 34, ..arena() }).obstacles().list());
    }

    #[test]
    fn it_flies_straight_in_from_the_beat_it_is_fired_on() {
        let j = Judge::new(&chart(Difficulty::Hard), RATE, arena());
        let o = first(&j);
        let fired = o.fired(RATE);
        assert!((fired % 24_000).min(24_000 - fired % 24_000) <= 1, "{fired}");
        assert!(o.slug_at(fired - 100, RATE).is_none() && o.slug_at(o.frame + 1, RATE).is_none());
        let (far, near) = (o.slug_at(fired + 100, RATE).unwrap(), o.slug_at(o.frame - 4_800, RATE).unwrap());
        assert!((far.norm() - near.norm()).len() < 1e-4 && far.len() > 17.9 && near.len() < 2.0);
    }

    #[test]
    fn a_shot_passes_it_and_a_wide_early_or_late_one_is_a_stray() {
        let c = chart(Difficulty::Hard);
        let j = || Judge::new(&c, RATE, arena());
        let o = first(&j());
        // Off the beat, so no target is due.
        let mid = o.frame - 48_000 + 12_000 - 4_800;
        let still = |f| Input::head(f, arena().head);
        let out = after(j(), &o, &[shot(&o, mid, 0.0), still(o.frame)]);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].judgement == Judgement::MinePassed && out[0].hand == Some(Hand::Right) && out[0].frame == mid);
        for i in [shot(&o, mid, 1.5), shot(&o, o.fired(RATE) - 4_800, 0.0)] {
            let out = after(j(), &o, &[i, still(o.frame)]);
            assert_eq!(out.iter().map(|o| o.judgement).collect::<Vec<_>>(), [Judgement::Stray, Judgement::MineHit]);
        }
        // Stepping aside works without a shot.
        let out = after(j(), &o, &[Input::head(o.frame, arena().head + o.way_out())]);
        assert!(out.len() == 1 && out[0].judgement == Judgement::MinePassed && out[0].hand.is_none());
    }

    #[test]
    fn a_target_in_its_window_takes_the_shot_first() {
        let c = chart(Difficulty::Hard);
        let mut j = Judge::new(&c, RATE, arena());
        let o = first(&j);
        let t = *j.targets().iter().find(|t| t.frame > o.fired(RATE) + 4_800 && t.frame < o.frame - 9_600).unwrap();
        let origin = arena().head;
        let dir = j.position(&t, t.frame) - origin;
        let mut out = Vec::new();
        j.update_inputs(&[Input { frame: t.frame, hand: Hand::Left, kind: InputKind::Press, ray: Ray { origin, dir } }], t.frame, &mut out);
        assert_eq!(out.last().map(|o| (o.judgement, o.part)), Some((Judgement::Perfect, Part::Note)));
        assert!(j.obstacles().list().iter().skip(j.obstacles().next_index()).any(|w| *w == o));
    }

    #[test]
    fn a_replay_brings_the_same_ones_down() {
        let c = chart(Difficulty::Expert);
        let mut j = Judge::new(&c, RATE, arena());
        let inputs: Vec<Input> = j.obstacles().list().iter().filter(|o| o.is_slug()).enumerate()
            .map(|(k, o)| shot(o, o.frame - 16_800, if k % 2 == 0 { 0.0 } else { 2.0 })).collect();
        assert!(inputs.len() >= 2);
        let mut out = Vec::new();
        for i in &inputs {
            j.update_inputs(std::slice::from_ref(i), i.frame, &mut out);
        }
        j.update_inputs(&[], j.last_frame() + i64::from(2 * RATE), &mut out);
        let mut r = Replay::new(&c, RATE, &arena(), true);
        r.record(&inputs);
        let (score, again) = Replay::from_bytes(&r.to_bytes()).unwrap().play_back(&c).unwrap();
        assert_eq!(again, out);
        let shot = out.iter().filter(|o| o.part == Part::Obstacle && o.hand.is_some()).count();
        assert_eq!((shot, score.stray as usize), (inputs.len().div_ceil(2), inputs.len() / 2));
    }
}
