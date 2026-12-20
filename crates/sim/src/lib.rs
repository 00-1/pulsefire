//! Headless play simulation used by CI and tests.

use pulsefire_audio::rng::Rng;
use pulsefire_core::chart::{Chart, Hand, NoteKind};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::{Arena, Input, InputKind, Judge, Outcome, Role};
use pulsefire_core::modifier::Modifier;
use pulsefire_core::replay::Replay;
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
    /// Probability of standing still as an obstacle passes instead of
    /// leaning or ducking out of its way (OBSTACLES LOW and FULL).
    pub dodge_miss: f32,
    /// Probability of also shooting a slug down in the first quiet moment
    /// of its flight, with a hand that is not holding (GAME_DESIGN §2,
    /// Volleys). The bot still leans out of its way as `dodge_miss` says,
    /// in case the shot goes wide. 0 for the stock bots, so every other
    /// run is as before.
    pub slug_shoot: f32,
    pub seed: u64,
}

impl Bot {
    pub const PERFECT: Bot = Bot { sigma_ms: 0.0, bias_ms: 0.0, aim_sigma: 0.0, skip: 0.0, decoy_hit: 0.0, dodge_miss: 0.0, slug_shoot: 0.0, seed: 1 };
    pub const GOOD: Bot = Bot { sigma_ms: 25.0, bias_ms: 8.0, aim_sigma: 0.12, skip: 0.02, decoy_hit: 0.05, dodge_miss: 0.03, slug_shoot: 0.0, seed: 2 };
    pub const NOVICE: Bot = Bot { sigma_ms: 55.0, bias_ms: -20.0, aim_sigma: 0.3, skip: 0.12, decoy_hit: 0.3, dodge_miss: 0.2, slug_shoot: 0.0, seed: 3 };
}

fn gauss(r: &mut Rng) -> f32 {
    // Irwin–Hall approximation: deterministic and cheap.
    (0..12).map(|_| r.f32()).sum::<f32>() - 6.0
}

/// Aim-sample interval while holding (a 90 Hz input sync).
const AIM_HZ: i64 = 90;

/// How far along its way out of an obstacle's path the head is, 0 to 1, at
/// `secs` before the obstacle's beat (negative: after it): it eases out
/// from 1 s before, is there 0.25 s before, stays to 0.1 s after, then
/// eases back over 0.3 s. The person-shaped lean of the game's obstacle
/// tests.
pub fn lean(secs: f32) -> f32 {
    let ease = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    ease((1.0 - secs) / 0.75).min(ease((secs + 0.4) / 0.3))
}

/// Head samples at 90 Hz round each obstacle of the run (from 1.2 s before
/// its beat to 0.5 s after, never back over the last one's), relative to
/// where the head rests. The bot leans or ducks along [`lean`], shifted by
/// its own timing error, or with `dodge_miss` stays where it is. Draws its
/// own noise, so turning obstacles on leaves every aim as it was. None
/// when obstacles are off.
fn head_inputs(judge: &Judge, bot: Bot) -> Vec<Input> {
    let rate = i64::from(judge.rate());
    let step = rate / AIM_HZ;
    let mut out = Vec::new();
    let mut after_last = i64::MIN;
    for o in judge.obstacles().list() {
        // Seeded by its beat, so each song draws afresh and an obstacle
        // met at both LOW and FULL is met the same way.
        let mut r = Rng::new(bot.seed ^ 0x6a09_e667_f3bc_c908 ^ (o.frame as u64).wrapping_mul(0xff51_afd7_ed55_8ccd));
        let moves = !r.chance(bot.dodge_miss);
        let late = (gauss(&mut r) * bot.sigma_ms + bot.bias_ms) / 1000.0;
        let first = (o.frame - rate * 6 / 5).max(after_last + 1);
        let mut f = first + (step - first.rem_euclid(step)) % step;
        after_last = o.frame + rate / 2;
        while f <= after_last {
            let secs = (o.frame - f) as f32 / rate as f32 + late;
            let at = if moves { o.way_out() * lean(secs) } else { Vec3::ZERO };
            out.push(Input::head(f, judge.arena.head + at));
            f += step;
        }
    }
    out
}

/// Gap kept between a shot at a slug and any target due, so no target can
/// take the shot first: the charter's own `FREE_MS`.
const SLUG_FREE_MS: i64 = 200;

/// Presses at the slugs the bot shoots at (`slug_shoot`): at the first
/// 90 Hz moment after it has noticed one (0.25 s after it is fired, plus
/// its timing error) with no target due within [`SLUG_FREE_MS`] and a hand
/// not holding, aimed at where the slug is then with the bot's aim error.
/// `held` is each hand's holds, press to release. Draws its own noise,
/// seeded per slug, so the notes and the head are as without it.
fn slug_inputs(judge: &Judge, bot: Bot, held: &[(Hand, i64, i64)]) -> Vec<Input> {
    let rate = i64::from(judge.rate());
    let ms = |m: i64| m * rate / 1000;
    let step = rate / AIM_HZ;
    let mut out = Vec::new();
    for o in judge.obstacles().list().iter().filter(|o| o.is_slug()) {
        let mut r = Rng::new(bot.seed ^ 0x3c6e_f372_fe94_f82b ^ (o.frame as u64).wrapping_mul(0xc4ce_b9fe_1a85_ec53));
        if !r.chance(bot.slug_shoot) {
            continue;
        }
        let notice = ms(250) + ((gauss(&mut r) * bot.sigma_ms + bot.bias_ms).abs() * rate as f32 / 1000.0) as i64;
        let last = o.frame - ms(i64::from(pulsefire_core::obstacle::BEFORE_MS)) - 1;
        let quiet = |f: i64| judge.targets().iter().all(|t| t.kind == NoteKind::Mine || (t.frame - f).abs() >= ms(SLUG_FREE_MS));
        let free = |hand: Hand, f: i64| held.iter().all(|&(h, a, b)| h != hand || f < a || f > b);
        let shot = (0..)
            .map(|k| o.fired(judge.rate()) + notice + k * step)
            .take_while(|&f| f <= last)
            .filter(|&f| quiet(f))
            .find_map(|f| [Hand::Right, Hand::Left].into_iter().find(|&h| free(h, f)).map(|h| (f, h)));
        let Some((frame, hand)) = shot else { continue };
        let Some(at) = o.slug_at(frame, judge.rate()) else { continue };
        let origin = origin_for(judge, hand);
        let target = judge.arena.head + at + Vec3 { x: gauss(&mut r) * bot.aim_sigma, y: gauss(&mut r) * bot.aim_sigma, z: 0.0 };
        out.push(Input { frame, hand, kind: InputKind::Press, ray: Ray { origin, dir: target - origin } });
    }
    out
}

/// Where each hand's shots start, from the head at rest.
fn origin_for(judge: &Judge, hand: Hand) -> Vec3 {
    judge.arena.head + Vec3 { x: if hand == Hand::Left { -0.2 } else { 0.2 }, y: -0.3, z: -0.3 }
}

/// Produce the bot's inputs for a chart (song frames, with aim rays):
/// presses for every note it plays, and for holds a stream of aim samples
/// following the cursor plus a release at the end; with obstacles on, the
/// head's dodges ([`head_inputs`]) and shots at slugs ([`slug_inputs`]).
/// Sorted by frame.
pub fn bot_inputs(judge: &Judge, bot: Bot) -> Vec<Input> {
    let rate = judge.rate();
    let rate_f = rate as f32;
    let mut r = Rng::new(bot.seed);
    // Hold aim draws its own noise: a hold's sample count follows its length
    // in frames, so sharing `r` would give every later note other draws when
    // the tempo or rate changes, and runs that differ only there could not
    // be compared note for note.
    let mut aim_r = Rng::new(bot.seed ^ 0x9e37_79b9_7f4a_7c15);
    let mut inputs = Vec::new();
    let mut alt = Hand::Left;
    // Frame until which each hand is busy holding.
    let mut busy = [i64::MIN; 2];
    let mut held = Vec::new();
    for t in judge.targets() {
        let jitter = gauss(&mut r) * bot.sigma_ms + bot.bias_ms;
        let decoy = t.kind == NoteKind::Mine;
        if (decoy && !r.chance(bot.decoy_hit)) || (!decoy && r.chance(bot.skip)) {
            continue;
        }
        let frame = t.frame + (jitter * rate_f / 1000.0) as i64;
        let hand = match t.kind {
            NoteKind::Left => Hand::Left,
            NoteKind::Right => Hand::Right,
            _ => {
                let other = if alt == Hand::Left { Hand::Right } else { Hand::Left };
                // Prefer alternating, but never a hand that is holding.
                alt = if busy[other as usize] < frame { other } else { alt };
                alt
            }
        };
        if busy[hand as usize] >= frame {
            continue; // physically impossible for this bot; skip the note
        }
        let origin = origin_for(judge, hand);
        let target = judge.position(t, frame)
            + Vec3 { x: gauss(&mut r) * bot.aim_sigma, y: gauss(&mut r) * bot.aim_sigma, z: 0.0 };
        inputs.push(Input { frame, hand, kind: InputKind::Press, ray: Ray { origin, dir: target - origin } });
        if let Role::HoldHead { hold } = t.role {
            let h = &judge.holds()[hold];
            let step = i64::from(rate) / AIM_HZ;
            let mut f = frame + step;
            while f < h.end {
                let p = judge.hold_cursor(h, f) + Vec3 { x: gauss(&mut aim_r) * bot.aim_sigma * 0.5, y: gauss(&mut aim_r) * bot.aim_sigma * 0.5, z: 0.0 };
                inputs.push(Input { frame: f, hand, kind: InputKind::Aim, ray: Ray { origin, dir: p - origin } });
                f += step;
            }
            let release = h.end + i64::from(rate) / 50;
            inputs.push(Input { frame: release, hand, kind: InputKind::Release, ray: Ray { origin, dir: judge.hold_cursor(h, h.end) - origin } });
            busy[hand as usize] = release;
            held.push((hand, frame, release));
        }
    }
    inputs.extend(head_inputs(judge, bot));
    if bot.slug_shoot > 0.0 {
        inputs.extend(slug_inputs(judge, bot, &held));
    }
    inputs.sort_by_key(|s| (s.frame, s.hand, s.kind));
    inputs
}

#[derive(Clone, Debug)]
pub struct Playthrough {
    pub score: ScoreState,
    pub outcomes: Vec<Outcome>,
    /// Every input in the order it was handed to the judge.
    pub replay: Replay,
    /// Index in `outcomes` of the one that failed the run, if one did.
    /// The judge goes on to the end; the score ignores what follows.
    pub failed_at: Option<usize>,
}

/// How a run is set up beyond the arena: whether it can fail, and the run
/// modifier. MIRROR and 1 HAND change the chart itself: hand this the
/// chart as played. ONE LIFE ends the run on the first mistake, but only
/// with No-Fail off, as in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunRules {
    pub no_fail: bool,
    pub modifier: Modifier,
}

impl RunRules {
    /// What the bot gate always played: No-Fail, no modifier.
    pub const NO_FAIL: RunRules = RunRules { no_fail: true, modifier: Modifier::None };
    /// A song played to be cleared: health can run out.
    pub const FAIL_ON: RunRules = RunRules { no_fail: false, modifier: Modifier::None };
    /// ONE LIFE, as song select starts it.
    pub const ONE_LIFE: RunRules = RunRules { no_fail: false, modifier: Modifier::OneLife };
}

/// Play `chart` with `bot`, delivering inputs to the judge in batches at an
/// input-sync cadence of `sync_hz` with `sync_delay_ms` of delivery latency.
pub fn play(chart: &Chart, bot: Bot, rate: u32, sync_hz: u32, sync_delay_ms: u32) -> Playthrough {
    play_in(chart, bot, rate, sync_hz, sync_delay_ms, Arena::default())
}

/// [`play`] with the player's own settings.
pub fn play_in(chart: &Chart, bot: Bot, rate: u32, sync_hz: u32, sync_delay_ms: u32, arena: Arena) -> Playthrough {
    play_run(chart, bot, rate, sync_hz, sync_delay_ms, arena, RunRules::NO_FAIL)
}

/// [`play_in`] under `rules`: the score and the replay header are set up
/// as the game's `set_modifier` does.
pub fn play_run(chart: &Chart, bot: Bot, rate: u32, sync_hz: u32, sync_delay_ms: u32, arena: Arena, rules: RunRules) -> Playthrough {
    let mut score = ScoreState::new(chart.difficulty, rules.no_fail);
    score.one_life = rules.modifier == Modifier::OneLife;
    play_on(chart, bot, rate, sync_hz, sync_delay_ms, arena, rules, score)
}

/// [`play_run`] that goes on from `score`, as an ENDLESS drop goes on from
/// the one before it: the caller sets it up (difficulty, life cap), and
/// the returned score holds both drops.
#[allow(clippy::too_many_arguments)]
pub fn play_on(chart: &Chart, bot: Bot, rate: u32, sync_hz: u32, sync_delay_ms: u32, arena: Arena, rules: RunRules, mut score: ScoreState) -> Playthrough {
    let mut judge = Judge::new(chart, rate, arena);
    let inputs = bot_inputs(&judge, bot);
    assert!(rate > 0 && sync_hz > 0);
    let mut poll = 0i64;
    let delay = i64::from(sync_delay_ms) * i64::from(rate) / 1000;
    let end = judge.last_frame() + i64::from(rate) * 2;
    let mut replay = Replay::new(chart, rate, &arena, rules.no_fail);
    replay.header.flags |= rules.modifier.flag();
    let mut failed_at = None;
    let mut outcomes = Vec::new();
    let mut next = 0;
    let mut now = -i64::from(rate);
    while now <= end {
        let start = next;
        while next < inputs.len() && inputs[next].frame + delay <= now {
            next += 1;
        }
        let first = outcomes.len();
        if let Some(sync) = judge.catch_up(&inputs[start..next]) {
            replay.record(&[sync]);
        }
        replay.record(&inputs[start..next]);
        judge.update_inputs(&inputs[start..next], now, &mut outcomes);
        for (i, o) in outcomes.iter().enumerate().skip(first) {
            score.apply(o);
            if score.failed && failed_at.is_none() {
                failed_at = Some(i);
            }
        }
        // Round each absolute poll time to avoid drift at 72 and 90 Hz.
        poll += 1;
        now = poll * i64::from(rate) / i64::from(sync_hz) - i64::from(rate);
    }
    Playthrough { score, outcomes, replay, failed_at }
}
