//! Thousands of profiles built through the game's own calls, saved and
//! loaded: each means the same after the trip and saves to the same bytes.

use super::*;

/// A small deterministic generator: the same profiles on every run.
pub(super) struct Rng(pub(super) u64);

impl Rng {
    pub(super) fn below(&mut self, m: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % m
    }
    pub(super) fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
    pub(super) fn flip(&mut self) -> bool {
        self.below(2) == 1
    }
}

const SONGS: [&str; 4] = ["a", "b", "glasswork", "moth-parade"];
const TOURS: [&str; 4] = ["a,b", ENDLESS_KEY, ENDLESS_ONE_HAND_KEY, "1hand:a,b,glasswork"];
const GRADES: [Grade; 6] = [Grade::F, Grade::D, Grade::C, Grade::B, Grade::A, Grade::S];

pub(super) fn build(r: &mut Rng) -> Profile {
    let mut p = Profile::default();
    for k in Key::ALL {
        let (lo, hi, _, _) = k.range();
        p.settings.set(k, k.snap(lo + r.below((hi - lo + 1) as u64) as i32));
    }
    (p.tutorial_done, p.calibrated, p.untaught) = (r.flip(), r.flip(), r.below(4) as u8);
    for _ in 0..r.below(3) {
        let s = r.pick(&SONGS).to_string();
        if !p.seen_unlocks.contains(&s) {
            p.seen_unlocks.push(s);
        }
    }
    if r.flip() {
        p.route = Some(r.pick(&AudioRoute::ALL));
    }
    for _ in 0..r.below(3) {
        let route = r.pick(&AudioRoute::ALL);
        if p.route_offsets(route).is_none() {
            p.route_offsets.push((route, r.below(100) as i32 - 50, r.below(100) as i32 - 50));
        }
    }
    if r.flip() {
        p.route_guess = Some((r.below(40) as i32 - 20, r.below(40) as i32 - 20));
    }
    for _ in 0..r.below(6) {
        let record = Record {
            difficulty: r.pick(&Difficulty::ALL),
            chart_hash: r.below(u64::MAX),
            score: r.below(2_000_000),
            acc_bp: r.below(10_001) as u32,
            grade: r.pick(&GRADES),
            full_combo: r.flip(),
            no_fail: r.flip(),
            plays: r.below(50) as u32,
            stars: r.below(4) as u8,
            assist: r.flip(),
        };
        p.insert(r.pick(&SONGS), record);
    }
    for _ in 0..r.below(6) {
        let (song, d) = (r.pick(&SONGS), r.pick(&Difficulty::ALL));
        p.record_practice(song, d, r.below(4) as u32 * 4, r.below(3) as u32 * 4, r.below(10_001) as u32, r.flip());
    }
    for _ in 0..r.below(4) {
        p.add_medals(r.pick(&SONGS), r.pick(&Difficulty::ALL), r.below(256) as u8);
        p.add_missions(r.pick(&SONGS), r.pick(&Difficulty::ALL), r.below(256) as u8);
    }
    for _ in 0..r.below(4) {
        let t = TourBest { songs: r.pick(&TOURS).into(), difficulty: r.pick(&Difficulty::ALL), cleared: r.below(5) as u32, score: r.below(3_000_000), assist: r.flip() };
        p.record_tour(t);
    }
    if r.flip() {
        let streak = r.below(10) as u32;
        let (day, song, modifier, done) = (20_000 + r.below(1000) as u32, r.pick(&SONGS).into(), r.pick(&Modifier::ALL), r.flip());
        p.daily = Some(Daily { day, song, modifier, unknown_modifier: None, done, streak, best: streak + r.below(5) as u32 });
    }
    for _ in 0..r.below(3) {
        p.drawn.insert(r.pick(&SONGS).into());
    }
    if r.flip() {
        p.career = Career { hits: r.below(100_000), combo: r.below(500) as u32, secs: r.below(100_000) };
    }
    p
}

#[test]
fn built_profiles_survive_a_save_and_load_unchanged() {
    for seed in 0..3000 {
        let p = build(&mut Rng(seed));
        let text = p.to_text();
        let q = Profile::parse(&text).unwrap_or_else(|e| panic!("seed {seed}: {e:?}\n{text}"));
        assert_eq!(q, p, "seed {seed}\n{text}");
        assert_eq!(q.to_text(), text, "seed {seed}: a second save changes no byte");
    }
}
