//! Headless play simulation used by CI and tests.

use pulsefire_audio::rng::Rng;
use pulsefire_core::chart::{Chart, Hand, NoteKind};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::{Arena, Judge, Outcome, Shot};
use pulsefire_core::score::ScoreState;

#[derive(Clone, Copy, Debug)]
pub struct Bot {
    /// Timing standard deviation, ms.
    pub sigma_ms: f32,
    /// Constant timing bias, ms (positive = late).
    pub bias_ms: f32,
    /// Aim error standard deviation, metres at the target.
    pub aim_sigma: f32,
    /// Probability of simply not shooting a note.
    pub skip: f32,
    /// Probability of shooting a decoy.
    pub decoy_hit: f32,
    pub seed: u64,
}

impl Bot {
    pub const PERFECT: Bot = Bot { sigma_ms: 0.0, bias_ms: 0.0, aim_sigma: 0.0, skip: 0.0, decoy_hit: 0.0, seed: 1 };
    pub const GOOD: Bot = Bot { sigma_ms: 25.0, bias_ms: 8.0, aim_sigma: 0.12, skip: 0.02, decoy_hit: 0.05, seed: 2 };
    pub const NOVICE: Bot = Bot { sigma_ms: 55.0, bias_ms: -20.0, aim_sigma: 0.3, skip: 0.12, decoy_hit: 0.3, seed: 3 };
}

fn gauss(r: &mut Rng) -> f32 {
    // Irwin–Hall approximation: deterministic and cheap.
    (0..12).map(|_| r.f32()).sum::<f32>() - 6.0
}

/// Produce the bot's trigger edges for a chart (song frames, with aim rays).
pub fn bot_shots(judge: &Judge, bot: Bot) -> Vec<Shot> {
    let rate = judge.rate() as f32;
    let mut r = Rng::new(bot.seed);
    let mut shots = Vec::new();
    let mut alt = Hand::Left;
    for t in judge.targets() {
        let jitter = gauss(&mut r) * bot.sigma_ms + bot.bias_ms;
        let decoy = t.kind == NoteKind::Mine;
        if (decoy && !r.chance(bot.decoy_hit)) || (!decoy && r.chance(bot.skip)) {
            continue;
        }
        let frame = t.frame + (jitter * rate / 1000.0) as i64;
        let hand = match t.kind {
            NoteKind::Left => Hand::Left,
            NoteKind::Right => Hand::Right,
            _ => {
                alt = if alt == Hand::Left { Hand::Right } else { Hand::Left };
                alt
            }
        };
        let side = if hand == Hand::Left { -0.2 } else { 0.2 };
        let origin = judge.arena.head + Vec3 { x: side, y: -0.3, z: -0.3 };
        let target = judge.position(t, frame)
            + Vec3 { x: gauss(&mut r) * bot.aim_sigma, y: gauss(&mut r) * bot.aim_sigma, z: 0.0 };
        shots.push(Shot { frame, hand, ray: Ray { origin, dir: target - origin } });
    }
    shots.sort_by_key(|s| s.frame);
    shots
}

#[derive(Clone, Debug)]
pub struct Playthrough {
    pub score: ScoreState,
    pub outcomes: Vec<Outcome>,
}

/// Play `chart` with `bot`, delivering shots to the judge in batches at an
/// input-sync cadence of `sync_hz` with `sync_delay_ms` of delivery latency.
pub fn play(chart: &Chart, bot: Bot, rate: u32, sync_hz: u32, sync_delay_ms: u32) -> Playthrough {
    let mut judge = Judge::new(chart, rate, Arena::default());
    let shots = bot_shots(&judge, bot);
    assert!(rate > 0 && sync_hz > 0);
    let mut poll = 0i64;
    let delay = i64::from(sync_delay_ms) * i64::from(rate) / 1000;
    let end = judge.targets().last().map_or(0, |t| t.frame) + i64::from(rate) * 2;
    let mut score = ScoreState::new(chart.difficulty, true);
    let mut outcomes = Vec::new();
    let mut batch = Vec::new();
    let mut next = 0;
    let mut now = -i64::from(rate);
    while now <= end {
        batch.clear();
        while next < shots.len() && shots[next].frame + delay <= now {
            batch.push(shots[next]);
            next += 1;
        }
        let first = outcomes.len();
        judge.update(&batch, now, &mut outcomes);
        for o in &outcomes[first..] {
            score.apply(o);
        }
        // Round each absolute poll time to avoid drift at 72 and 90 Hz.
        poll += 1;
        now = poll * i64::from(rate) / i64::from(sync_hz) - i64::from(rate);
    }
    Playthrough { score, outcomes }
}
