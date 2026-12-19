//! A short reply from the scenery between musical accents (GAME_DESIGN §8).
//! Use display time like the enemy's debris, including at practice speeds.

use pulsefire_core::{tempo::PPQ, TempoMap};
use std::cell::OnceCell;

/// Seconds between two replies, and between a reply and a musical accent. Fast
/// bursts would otherwise raise the backdrop ten times a second. With this it
/// rises at most three times in any second, hits and music together (how
/// bright that is on the headset's display is not measured).
pub(super) const GAP: f64 = 0.35;

/// Retrigger from the peak, never sum hits. Stop after six time constants
/// (less than 0.001 of a full accent) and skip the exponential while idle.
pub(super) fn level(age: f64) -> f32 {
    if (0.0..0.5).contains(&age) {
        0.35 * crate::pulse::decay(age, 12.0) as f32
    } else {
        0.0
    }
}

/// The reply `age` seconds after its hit, at `beat` of the music: none to a
/// hit within [`GAP`] of an accent, before or after. The accent lights the
/// scenery then.
pub(super) fn between(age: f64, beat: f64, window: &OnceCell<(f64, f64)>, tempo: &TempoMap, accents: &[f64]) -> f32 {
    let level = level(age);
    if level > 0.0 {
        // A shuffle can change tempo inside either half of the gap, or
        // even between the hit and its first picture. Subtract age in
        // seconds, preserving the fractional tick of the display clock.
        let &(lo, hi) = window.get_or_init(|| {
            let ticks = beat * f64::from(PPQ);
            let tick = ticks as u64;
            let now = tempo.tick_to_seconds(tick)
                + (ticks - tick as f64) * 60.0 / (tempo.bpm_at(tick) * f64::from(PPQ));
            let hit = now - age;
            (tempo.beat_at_seconds(hit - GAP), tempo.beat_at_seconds(hit + GAP))
        });
        let next = accents.partition_point(|&a| a <= lo);
        if accents.get(next).is_some_and(|&a| a < hi) {
            return 0.0;
        }
    }
    level
}

#[cfg(test)]
mod tests {
    use super::GAP;
    use super::super::{a, math, ArenaPulse, Chart, Hand, HandPose, Judgement, MeshId, Outcome, Part, Play, PulseTrack, Scene};
    use Judgement::{Good, Great, Perfect};

    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];
    const NOW: f64 = 12_345.0;

    fn shoot(late_ms: i64, grade: Judgement, calm: bool) -> Play {
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong t\nseed 1\ndifficulty normal\ntempo 0 120\n\
            tap 960 1 L d2\nmine 1200 2 - g3\ntap 1440 3 R b2\n",
        )
        .unwrap();
        let mut p = Play::new(&chart, 48_000, HEAD);
        p.view.reduce_motion = calm;
        let tg = p.judge.targets()[0];
        let frame = tg.frame + late_ms * 48;
        let dir = a(p.judge.position(&tg, frame) - p.judge.arena.head);
        let pose = HandPose { pos: HEAD, rot: math::quat_look(dir), valid: true };
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Left, pose, NOW - 0.020, &mut cues);
        assert_eq!(p.hit_glow, f64::MIN, "trigger alone");
        p.update(frame, NOW, &mut cues);
        assert_eq!(p.outcomes()[0].judgement, grade);
        p
    }

    fn draw(p: &Play, age: f64, track: Option<&PulseTrack>) -> Scene {
        let mut sc = Scene::default();
        p.build_scene_with(52_800, NOW + age, 2.2, track, true, &[HandPose::default(); 2], &mut sc);
        sc
    }

    fn lights(sc: &Scene) -> ArenaPulse {
        let backdrop = sc.lists[MeshId::Sky as usize][0].scale[3];
        let kick = sc.ground[0].inst.pos[3];
        assert!(sc.ground.iter().all(|g| g.inst.rot[3] == backdrop && g.inst.pos[3] == kick));
        ArenaPulse { backdrop, kick }
    }

    #[test]
    fn catalogue_replies_fit_between_accents_at_every_practice_speed() {
        use pulsefire_audio::song::{Song, CATALOGUE};
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let track = PulseTrack::from_song(&song);
            for speed in pulsefire_game::menu::PRACTICE_SPEEDS {
                let tempo = crate::songbank::scaled_tempo(&song.tempo, speed);
                let seconds = |beat: f64| tempo.tick_to_seconds((beat * f64::from(super::PPQ)).round() as u64);
                for pair in track.accents().windows(2) {
                    let (a, b) = (seconds(pair[0]), seconds(pair[1]));
                    assert!(b - a >= GAP, "{} {speed}% {pair:?}", spec.id);
                    // Probe either edge and the widest opening, with a late first draw.
                    for hit in [a + GAP - 0.001, (a + b) / 2.0, b - GAP + 0.001] {
                        let age = 0.023;
                        let beat = tempo.beat_at_seconds(hit + age);
                        let reply = super::between(age, beat, &Default::default(), &tempo, track.accents());
                        assert_eq!(reply > 0.0, (hit - a).min(b - hit) >= GAP, "{} {speed}% {pair:?} at {hit}", spec.id);
                    }
                }
            }
        }
    }

    #[test]
    fn shuffle_cannot_relight_a_hit_or_hide_a_safe_reply() {
        use pulsefire_core::tempo::{TempoChange, TempoMap};
        let track = PulseTrack { accents: vec![0.0, 2.0], ..Default::default() };
        let moth = pulsefire_audio::song::find("moth-parade").unwrap().tempo_map();
        for (speed, tempo) in pulsefire_game::menu::PRACTICE_SPEEDS.into_iter().flat_map(|speed| {
            let fast_start = TempoMap::new(&[
                TempoChange { tick: 0, bpm_milli: 1680 * speed },
                TempoChange { tick: 480, bpm_milli: 840 * speed },
            ]).unwrap();
            [(speed, fast_start), (speed, crate::songbank::scaled_tempo(&moth, speed))]
        }) {
            // Moth Parade starts its short eighth just outside the gap.
            // The synthetic fast opening puts beat 0.5 inside it. Include
            // a first picture delayed across the change and both gap edges.
            let end = tempo.tick_to_seconds(960);
            for start in [0.0, 0.2] {
                for hit in [tempo.tick_to_seconds(240), GAP - 0.001, GAP + 0.001, end - GAP - 0.001, end - GAP + 0.001] {
                    let mut p = shoot(0, Perfect, false);
                    p.tempo = tempo.clone();
                    for i in 0..30 {
                        let age = start + f64::from(i) / 100.0;
                        let beat = p.tempo.beat_at_seconds(hit + age);
                        let mut sc = Scene::default();
                        p.build_scene_with(52_800, NOW + age, beat, Some(&track), true, &[HandPose::default(); 2], &mut sc);
                        let reply = if hit.min(end - hit) >= GAP { super::level(age) } else { 0.0 };
                        let expected = track.at(beat).backdrop.max(reply);
                        assert!((lights(&sc).backdrop - expected).abs() < 1e-5, "{speed}% hit {hit} age {age}");
                    }
                }
            }
        }
    }

    #[test]
    fn perfect_and_great_light_the_scenery_then_fade_in_display_time() {
        let quiet = PulseTrack::default();
        for (late, grade) in [(0, Perfect), (50, Great)] {
            let p = shoot(late, grade, false);
            let at = |age| lights(&draw(&p, age, Some(&quiet)));
            assert_eq!(at(0.0), ArenaPulse { backdrop: 0.35, kick: 0.175 });
            assert!((at(0.1).backdrop - 0.10542).abs() < 0.0001);
            assert_eq!(at(0.5), ArenaPulse::default());
        }
        assert_eq!(lights(&draw(&shoot(90, Good, false), 0.0, Some(&quiet))), ArenaPulse::default());
    }

    #[test]
    fn hits_cannot_stack_or_change_the_next_mine_enemy_or_hud() {
        let mut p = shoot(0, Perfect, false);
        let o = p.outcomes()[0];
        p.feedback(&Outcome { part: Part::Pip(1), ..o }, NOW + GAP, &mut Vec::new());
        let quiet = PulseTrack::default();
        let lit = draw(&p, GAP, Some(&quiet));
        assert_eq!(lights(&lit), ArenaPulse { backdrop: 0.35, kick: 0.175 });
        p.hit_glow = f64::MIN;
        let plain = draw(&p, GAP, Some(&quiet));
        assert_eq!(lit.len(), plain.len());
        assert!(!lit.lists[MeshId::Spike as usize].is_empty());
        assert!(crate::enemies::bodies(&lit).next().is_some());
        for (m, list) in lit.lists.iter().enumerate() {
            // Only sky, platform rim and beat sun may change in the mesh lists.
            if m == MeshId::Sky as usize {
                continue;
            }
            assert_eq!(list.len(), plain.lists[m].len());
            for (a, b) in list.iter().zip(&plain.lists[m]) {
                if a != b {
                    let rim = m == MeshId::Cube as usize && a.pos[1] < 0.0;
                    let sun = m == MeshId::Ring as usize && a.pos[2] == -48.0;
                    assert!(rim || sun, "unexpected change to mesh {m} at {:?}", a.pos);
                    assert!(a.color[3] > b.color[3]);
                }
            }
        }
    }

    #[test]
    fn a_fast_stream_alone_flashes_every_few_hits() {
        let mut p = shoot(0, Perfect, false);
        let o = p.outcomes()[0];
        let quiet = PulseTrack::default();
        let mut flashes = vec![0];
        let mut last = lights(&draw(&p, 0.0, Some(&quiet))).backdrop;
        for ms in 1..1600 {
            let age = f64::from(ms) * 0.001;
            if ms % 100 == 0 {
                p.feedback(&Outcome { part: Part::Pip(1), ..o }, NOW + age, &mut Vec::new());
            }
            let now = lights(&draw(&p, age, Some(&quiet))).backdrop;
            if now > last {
                flashes.push(ms);
            }
            last = now;
        }
        assert_eq!(flashes, [0, 400, 800, 1200]);
    }

    #[test]
    fn hits_and_accents_together_raise_the_backdrop_at_most_three_times_a_second() {
        // Accents every 1, 1.5 and 4 beats at 120 BPM, hits from every offset.
        for every in [1.0, 1.5, 4.0] {
            let track = PulseTrack { accents: (0..16).map(|i| f64::from(i) * every).collect(), ..Default::default() };
            let mut lit = 0;
            for offset in [0, 60, 120, 180, 230] {
                for calm in [false, true] {
                    let mut p = shoot(0, Perfect, calm);
                    let o = p.outcomes()[0];
                    p.hit_glow = f64::MIN;
                    let (mut rises, mut last) = (Vec::new(), 0.0);
                    for ms in (0..4000).step_by(10) {
                        let age = f64::from(ms) * 0.001;
                        if ms % 250 == offset {
                            p.feedback(&Outcome { part: Part::Pip(1), ..o }, NOW + age, &mut Vec::new());
                        }
                        let mut sc = Scene::default();
                        p.build_scene_with(52_800, NOW + age, 2.0 * age, Some(&track), true, &[HandPose::default(); 2], &mut sc);
                        let now = lights(&sc).backdrop;
                        if now > last {
                            rises.push(ms);
                        }
                        last = now;
                    }
                    assert!(rises.windows(4).all(|w| w[3] - w[0] >= 1000), "every {every} + {offset}: {rises:?}");
                    assert!(!calm || rises.is_empty());
                    lit += rises.len();
                }
            }
            // Where the music leaves room, hits still show.
            assert_eq!(lit > 5 * (8.0 / every) as usize, every > 1.4, "every {every}: {lit}");
        }
    }

    #[test]
    fn stronger_music_wins_independently_and_calibration_keeps_its_beat() {
        let p = shoot(0, Perfect, false);
        let mut track = PulseTrack { accents: vec![2.2], ..Default::default() };
        assert_eq!(lights(&draw(&p, 0.0, Some(&track))), ArenaPulse { backdrop: 1.0, kick: 0.0 }, "the accent's light alone");
        track.accents.clear();
        track.kicks.push(2.2);
        assert_eq!(lights(&draw(&p, 0.0, Some(&track))), ArenaPulse { backdrop: 0.35, kick: 1.0 });
        assert_eq!(lights(&draw(&p, 0.0, None)), ArenaPulse::every_beat(2.2));
    }

    #[test]
    fn no_hit_glow_on_hold_ticks_unfinished_twins_failure_or_reduced_motion() {
        let quiet = PulseTrack::default();
        let mut p = shoot(90, Good, false);
        let o = p.outcomes()[0];
        for part in [Part::Tick(1), Part::TwinHalf] {
            p.feedback(&Outcome { part, judgement: Perfect, ..o }, NOW, &mut Vec::new());
            assert_eq!(lights(&draw(&p, 0.0, Some(&quiet))), ArenaPulse::default());
        }
        let mut p = shoot(0, Perfect, false);
        p.fail_t = Some(NOW);
        assert_eq!(lights(&draw(&p, 0.0, Some(&quiet))), ArenaPulse::default());
        p.fail_t = None;
        p.view.reduce_motion = true;
        assert_eq!(lights(&draw(&p, 0.0, Some(&quiet))), ArenaPulse::default());
        assert_eq!(shoot(0, Perfect, true).hit_glow, f64::MIN);
    }
}
