//! One player, many headsets: the same trigger pulls, aim and dodges at the
//! same moments of the song, shown at 72, 90 and 120 Hz, at uneven frames and
//! through hitches. A frame rate may change the picture, never the score.
use super::*;
use pulsefire_core::chart::Difficulty;

const FRAMES: i64 = RATE as i64;
/// Display frames are predicted this many periods ahead, as on the Quest.
const LEAD: i64 = 2;

/// The length of each display frame, in audio frames.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pace {
    Hz(i64),
    /// 60 to 120 Hz, never twice the same.
    Uneven,
    /// 90 Hz, but every two seconds one frame takes this many ms.
    Hitches(i64),
}

impl Pace {
    fn step(self, n: u64, since: &mut i64) -> i64 {
        let s = match self {
            Pace::Hz(hz) => FRAMES / hz,
            Pace::Uneven => 400 + (n.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as i64 % 400,
            Pace::Hitches(ms) if *since >= 2 * FRAMES => {
                *since = 0;
                return ms * FRAMES / 1000;
            }
            Pace::Hitches(_) => STEP,
        };
        *since += s;
        s
    }
}

/// A trigger pull, planned in song frames before the song starts.
struct Pull {
    at: i64,
    until: i64,
    hand: usize,
    dir: [f32; 3],
    hold: Option<usize>,
}

/// What the player will do, whatever the headset shows. A careless one lets
/// go of two holds in three before their end.
fn plan(d: &Driver, st: &BotStyle, careless: bool) -> Vec<Pull> {
    let j = &d.app.running().unwrap().0.judge;
    let mut pulls: Vec<Pull> = Vec::new();
    let mut order: Vec<_> = j.targets().iter().enumerate().filter(|(_, t)| t.kind != NoteKind::Mine).collect();
    order.sort_by_key(|(_, t)| t.frame + st.jitter(t.id, t.sub));
    for (i, t) in order {
        let at = t.frame + st.jitter(t.id, t.sub);
        let busy = |h: usize| pulls.iter().any(|p| p.hand == h && p.hold.is_some() && p.until >= at);
        let hand = match t.kind {
            NoteKind::Left => 0,
            NoteKind::Right => 1,
            _ => usize::from(!busy(1) || busy(0)),
        };
        // One finger: the next pull ends the one before.
        for p in pulls.iter_mut().filter(|p| p.hand == hand) {
            p.until = p.until.min(at - FRAMES / 50);
        }
        let hold = j.holds().iter().position(|h| h.target == i);
        let until = hold.map_or(at + FRAMES / 20, |k| {
            let h = &j.holds()[k];
            let early = if careless { (h.end - h.start) * i64::from(h.id % 3) / 3 } else { -FRAMES / 20 };
            h.end - early
        });
        let c = j.position(t, at);
        let o = shifted(HANDS[hand], dodge_at(j.obstacles().list(), at));
        let dir = st.aim([c.x - o[0], c.y - o[1], c.z - o[2]], t.id, t.sub);
        pulls.push(Pull { at, until, hand, dir, hold });
    }
    pulls
}

/// Where `hand` points at song frame `f`.
fn aim_of(j: &pulsefire_core::judge::Judge, pulls: &[Pull], st: &BotStyle, hand: usize, f: i64) -> [f32; 3] {
    let Some(p) = pulls.iter().rev().find(|p| p.hand == hand && p.at <= f) else { return [0.0, -0.1, -1.0] };
    let Some(h) = p.hold.map(|k| &j.holds()[k]).filter(|_| f <= p.until) else { return p.dir };
    let c = j.hold_cursor(h, h.start + st.hold_follow(f - h.start));
    let o = shifted(HANDS[hand], dodge_at(j.obstacles().list(), f));
    st.biased([c.x - o[0], c.y - o[1], c.z - o[2]])
}

#[derive(Debug, PartialEq)]
struct Run {
    /// Every verdict in song order, without when it was given.
    verdicts: Vec<String>,
    score: String,
}

/// Plays the first song until the longest pause of these seconds, so that no
/// note is half judged at the end.
const END: core::ops::Range<i64> = 50 * FRAMES..60 * FRAMES;

fn play(diff: Difficulty, st: BotStyle, careless: bool, pace: Pace) -> Run {
    let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, untaught: 0, ..Profile::default() });
    d.idle(5);
    d.press(Act::Play);
    let id = pulsefire_game::catalogue::songs()[d.app.fe.selected_song()].id;
    if careless {
        d.press(Act::NoFail);
    }
    d.press(Act::Diff(diff));
    d.press(Act::Start);
    d.idle(1);
    let st = st.for_song(id);
    let pulls = plan(&d, &st, careless);
    let end = {
        let j = &d.app.running().unwrap().0.judge;
        let t: Vec<i64> = j.targets().iter().map(|t| t.frame).filter(|f| END.contains(f)).collect();
        t.windows(2).max_by_key(|w| w[1] - w[0]).unwrap()[1]
    };
    let base = d.t_ns;
    let (mut samples, mut n, mut since, mut before) = (0i64, 0u64, 0i64, i64::MIN);
    let mut seen: Vec<(i64, String)> = Vec::new();
    let mut score = String::new();
    loop {
        let step = pace.step(n, &mut since);
        n += 1;
        let mut left = step;
        while left > 0 {
            let part = left.min(STEP);
            d.host.deck.render(&mut vec![0.0; 2 * part as usize]);
            left -= part;
        }
        samples += step;
        d.t_ns = base + samples * 1_000_000_000 / FRAMES;
        let presented = d.presented();
        let Some((running, gen, _)) = d.app.running() else { break };
        let origin = d.host.transport.origin_at(presented - 1).filter(|o| o.gen == gen);
        let anchor = origin.map(|o| Anchor { epoch: 1, frame: presented, ns: d.t_ns, origin: o.origin, rate: RATE });
        let now = anchor.map_or(i64::MIN, |a| a.song_frame(d.t_ns));
        let period = if matches!(pace, Pace::Hitches(_)) { STEP } else { step };
        let display = now.saturating_add(LEAD * period);
        let j = &running.judge;
        let at = |h: usize, f: i64, dir: [f32; 3]| HandPose {
            pos: shifted(HANDS[h], dodge_at(j.obstacles().list(), f)),
            rot: math::quat_look(dir),
            valid: true,
        };
        let within = |f: i64| f > before && f <= now;
        let edge = |f: i64| anchor.unwrap().ns_for_song_frame(f);
        let mut shots = Vec::new();
        let (mut held, mut releases) = ([false; 2], [None; 2]);
        for p in &pulls {
            if within(p.at) {
                shots.push(Shot { hand: p.hand, pose: at(p.hand, p.at, p.dir), mono_ns: edge(p.at) });
            }
            if within(p.until) {
                releases[p.hand] = Some(edge(p.until));
            }
            held[p.hand] |= p.at <= now && now < p.until;
        }
        let hands = [0, 1].map(|h| at(h, display, aim_of(j, &pulls, &st, h, display)));
        // Careless: walks into the walls of every other 10 seconds.
        let ducks = !careless || display.div_euclid(10 * FRAMES) % 2 == 0;
        let head = if ducks { shifted(HEAD, dodge_at(j.obstacles().list(), display)) } else { HEAD };
        let input = Input {
            t: d.t_ns as f64 / 1e9,
            now_ns: d.t_ns,
            display_ns: d.t_ns + LEAD * period * 1_000_000_000 / FRAMES,
            frame_ns: period * 1_000_000_000 / FRAMES,
            head,
            head_rot: math::QUAT_ID,
            hands,
            aim_tracked: [true; 2],
            shots: &shots,
            held,
            releases,
            clock: anchor.map(|a| (a, gen)),
            ..Default::default()
        };
        d.app.frame(&input, &mut d.host, &mut d.scene);
        before = now;
        let Some((running, ..)) = d.app.running() else { break };
        if running.outcomes().iter().any(|o| o.target_frame >= end) {
            break;
        }
        assert!(now < end + FRAMES, "nothing judged at the end");
        for o in running.outcomes() {
            seen.push((o.target_frame, format!("{:?} {:?} {:?} {} {:?} bullseye {}", o.note_id, o.judgement, o.hand, o.error, o.part, o.bullseye)));
        }
        let s = &running.score;
        score = format!(
            "score {} combo {} counts {:?} stray {} ticks {:?} broken {} walls {:?} life {} failed {}",
            s.score, s.max_combo, [s.perfect, s.great, s.good, s.miss, s.mine_hit], s.stray,
            [s.ticks_held, s.ticks_dropped], s.holds_broken, [s.obstacles_passed, s.obstacles_hit], s.health, s.failed
        );
    }
    seen.sort();
    Run { verdicts: seen.into_iter().map(|(f, s)| format!("{f}: {s}")).collect(), score }
}

/// What two runs do not share, in song order.
fn differences(a: &Run, b: &Run) -> Vec<String> {
    let only = |x: &Run, y: &Run, sign: char| -> Vec<String> {
        x.verdicts.iter().filter(|v| !y.verdicts.contains(v)).map(|v| format!("{sign} {v}")).collect()
    };
    let mut all = only(a, b, '-');
    all.extend(only(b, a, '+'));
    all.sort_by_key(|l| l[2..].split(':').next().and_then(|f| f.parse::<i64>().ok()));
    if a.score != b.score {
        all.insert(0, format!("- {}\n+ {}", a.score, b.score));
    }
    all
}

fn same_score(name: &str, diff: Difficulty, style: BotStyle, careless: bool) {
    let paces = [Pace::Hz(90), Pace::Hz(72), Pace::Hz(120), Pace::Uneven, Pace::Hitches(60), Pace::Hitches(200)];
    let runs = paces.map(|p| std::thread::spawn(move || play(diff, style, careless, p))).map(|t| t.join().unwrap());
    println!("{name}: {} verdicts, {}", runs[0].verdicts.len(), runs[0].score);
    assert!(runs[0].verdicts.len() > 60, "{name}: hardly played");
    let mut bad = Vec::new();
    for (p, r) in paces.iter().zip(&runs).skip(1) {
        let diff = differences(&runs[0], r);
        if !diff.is_empty() {
            bad.push(format!("{name} at {p:?}: {} lines\n{}", diff.len(), diff[..diff.len().min(14)].join("\n")));
        }
    }
    assert!(bad.is_empty(), "against 90 Hz:\n{}", bad.join("\n"));
}

#[test]
fn a_perfect_player_scores_the_same_at_any_frame_rate() {
    same_score("perfect", Difficulty::Hard, BotStyle::default(), false);
}

#[test]
fn a_human_player_scores_the_same_at_any_frame_rate() {
    same_score("human", Difficulty::Expert, BotStyle::human(3), false);
}

#[test]
fn a_sloppy_player_scores_the_same_at_any_frame_rate() {
    let sloppy = BotStyle { jitter_ms: 30.0, jitter_max_ms: 110.0, aim_deg: 1.4, hold_lag_ms: 60.0, ..BotStyle::human(5) };
    same_score("sloppy", Difficulty::Hard, sloppy, true);
}
