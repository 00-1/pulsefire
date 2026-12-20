//! Movement cues for live play. Menus and spectators use the original music.

use crate::game::Play;
use crate::songbank::Prepared;
use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::synth::{Gunship, ObstacleCue, Patch, Sfx};
use pulsefire_core::obstacle::Kind;

/// Obstacles arrive on whole beats. Look up both beats in the tempo map
/// because a tempo change can fall between the warning and the obstacle.
fn warning_frame(song: &Prepared, rate: u32, contact: i64) -> i64 {
    song.beat_frame(song.beat_index(contact, rate) - 2, rate)
}

/// The judge already accounts for the difficulty, section, seated mode
/// and Obstacles setting. A resume rewinds the music by four beats, so
/// repeat warnings for upcoming obstacles but skip ones already passed.
pub(crate) fn warnings<'a>(song: &'a Prepared, play: &'a Play) -> impl Iterator<Item = FrameEvent> + 'a {
    let rate = play.judge.rate();
    play.pending_obstacles().iter().map(move |o| {
        // Heard as it is fired, from where it is fired.
        if let Kind::Slug { .. } = o.kind {
            return FrameEvent { pan: crate::obstacles::pan(o), ..FrameEvent::obstacle(o.fired(rate), ObstacleCue::Slug) };
        }
        // The wall's name is the blocked side. Cue the arrow.
        let cue = match o.kind {
            Kind::WallLeft => ObstacleCue::Right,
            Kind::WallRight => ObstacleCue::Left,
            Kind::Beam => ObstacleCue::Duck,
            Kind::Slug { .. } => ObstacleCue::Slug,
        };
        FrameEvent::obstacle(warning_frame(song, rate, o.frame), cue)
    })
}

/// Everything the obstacles still to come are heard by: their warnings, each
/// wall and beam closing in over the last beat, and each gunship's engine as
/// it comes in to fire, then the whine of its eye gathering the shot, which
/// ends as the slug is fired.
pub(crate) fn cues<'a>(song: &'a Prepared, play: &'a Play) -> impl Iterator<Item = FrameEvent> + 'a {
    let rate = play.judge.rate();
    let before = (crate::obstacles::gunner::IN_SECS.0 * rate as f32) as i64;
    let gather = (Sfx::Gunship(Gunship::Gather).length_secs() * rate as f32) as i64;
    let gunships = play.pending_obstacles().iter().filter(|o| o.is_slug()).flat_map(move |o| {
        let (fired, pan) = (o.fired(rate), crate::obstacles::pan(o));
        let aim = FrameEvent { patch: Patch::Sfx(Sfx::Gunship(Gunship::Gather)), vel: GATHER_GAIN, ..FrameEvent::gunship(fired - gather, pan) };
        [FrameEvent { var: engine_tone(play.view.theme), ..FrameEvent::gunship(fired - before, pan) }, aim]
    });
    warnings(song, play).chain(rushes(play)).chain(gunships)
}

/// A wall or beam closing in, from the side it blocks (as its whoosh), and
/// ending as it reaches the head, in the biome's tone. Scheduled with the
/// song: it comes whatever the player does, and the whoosh or the crash
/// answers it.
fn rushes(play: &Play) -> impl Iterator<Item = FrameEvent> + '_ {
    let rate = play.judge.rate();
    let len = (Sfx::Rush.length_secs() * rate as f32) as i64;
    let tone = engine_tone(play.view.theme);
    play.pending_obstacles().iter().filter(|o| !o.is_slug()).map(move |o| FrameEvent {
        patch: Patch::Sfx(Sfx::Rush),
        vel: if o.kind == Kind::Beam { BEAM_RUSH_GAIN } else { RUSH_GAIN },
        var: Sfx::rush_var(o.kind == Kind::Beam, tone),
        ..FrameEvent::gunship(o.frame - len, crate::obstacles::pan(o))
    })
}

/// How the gunship's engine and its break, and a wall or beam closing in and
/// going by, sound in each biome (`catalogue::theme`, as drawn): -1 airy and
/// soft where the land is sea, snow or open downs, +1 gritty and hard over
/// furnaces, coils and steel (`Gunship::tone_variant`, `Sfx::rush_var`,
/// `Sfx::toned_whoosh`). Timing and
/// level stay the same everywhere; the eye's whine is the same gunship's in
/// every biome.
pub(crate) fn engine_tone(theme: u8) -> f32 {
    match theme {
        1 => -0.4,  // Glasswork: clean, glassy.
        2 => 1.0,   // Ember Relay: blast furnaces.
        3 => -0.6,  // Static Bloom: meadow.
        4 => -0.3,  // Lantern Drift: rice terraces.
        5 => 0.7,   // Copper Circuit: coils and a substation.
        6 => -1.0,  // Undertow: under the sea.
        7 => 0.9,   // Parallax Engine: steel plates and railway machines.
        8 => -0.15, // Moth Parade: a lamp-lit bandstand.
        9 => -0.8,  // Salt Radio: snow.
        10 => -0.7, // Second Wind: windy downs.
        11 => 0.4,  // Night Courier: city blocks.
        12 => 0.3,  // Tin Carousel: tin and brass.
        _ => 0.0,   // The moor, as designed.
    }
}

/// Under the engine's 0.6: it is a warning of the shot, not a feature.
const GATHER_GAIN: f32 = 0.45;
/// Heard in a drop, but quieter than the whoosh that answers it: it says when,
/// the chirp said where. A beam's is darker, so the music hides more of it.
/// The sim's audibility table holds both (`sim/src/mix.rs`).
const RUSH_GAIN: f32 = 0.7;
const BEAM_RUSH_GAIN: f32 = 0.9;

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::find;
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::geom::v3;
    use pulsefire_core::judge::Arena;
    use pulsefire_core::obstacle::Level;

    #[test]
    fn two_beat_warning_crosses_a_tempo_change_at_both_practice_speeds() {
        // Second Wind changes from 105 to 140 BPM at beat 160.
        for (rate, speed) in [(48_000, 100), (44_100, 90), (48_000, 75)] {
            let song = Prepared::build_at(find("second-wind").unwrap(), rate, speed);
            let contact = song.beat_frame(161, rate);
            let at = warning_frame(&song, rate, contact);
            assert_eq!(at, song.beat_frame(159, rate));
            let lead = (contact - at) as f64 / f64::from(rate);
            let expected = (60.0 / 105.0 + 60.0 / 140.0) * 100.0 / f64::from(speed);
            assert!((lead - expected).abs() <= 1.0 / f64::from(rate));
        }
    }

    #[test]
    fn every_cue_leads_to_clear_space_and_only_pending_obstacles_repeat() {
        let rate = 48_000;
        let song = Prepared::build(find("moth-parade").unwrap(), rate); // Shuffle.
        let mut seen = [false; 3];
        for seated in [false, true] {
            for obstacles in [Level::Off, Level::Low, Level::Full] {
                let arena = Arena { seated, obstacles, ..Arena::default() };
                let mut play = Play::with_arena(song.chart(Difficulty::Normal), rate, arena);
                let cues: Vec<_> = warnings(&song, &play).collect();
                let list = play.judge.obstacles().list();
                assert_eq!(cues.len(), list.len());
                assert_eq!(cues.is_empty(), obstacles == Level::Off);
                for (o, e) in list.iter().zip(&cues) {
                    if o.is_slug() {
                        // Heard on the beat it is fired, on its own side.
                        assert_eq!(e.patch, Patch::Sfx(Sfx::Obstacle(ObstacleCue::Slug)));
                        assert!((song.beat_frame(song.beat_index(e.frame, rate), rate) - e.frame).abs() <= 2);
                        assert!((e.pan < 0.0) == (o.way_out().x > 0.0));
                        continue;
                    }
                    assert_eq!(song.beat_frame(song.beat_index(e.frame, rate) + 2, rate), o.frame);
                    let (i, step) = match e.patch {
                        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Left)) => (0, v3(-o.clear, 0.0, 0.0)),
                        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Right)) => (1, v3(o.clear, 0.0, 0.0)),
                        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Duck)) if !seated => (2, v3(0.0, -o.clear, 0.0)),
                        _ => panic!("unexpected cue {e:?} for seated={seated}"),
                    };
                    seen[i] = true;
                    assert!(!o.blocks(step) && o.blocks(step * -1.0));
                }
                if let Some(first) = list.first() {
                    play.judge.update_inputs(&[], first.frame + i64::from(rate), &mut Vec::new());
                    assert_eq!(warnings(&song, &play).collect::<Vec<_>>(), cues[1..]);
                }
            }
        }
        assert!(seen.into_iter().all(|s| s), "exercise both walls and a beam");
    }

    #[test]
    fn each_gunship_is_heard_coming_in_on_its_side_and_is_done_before_it_fires() {
        let rate = 48_000;
        let engine = Patch::Sfx(Sfx::Gunship(Gunship::Swoop));
        let aim = Patch::Sfx(Sfx::Gunship(Gunship::Gather));
        let song = Prepared::build(find("moth-parade").unwrap(), rate);
        for obstacles in [Level::Off, Level::Full] {
            let play = Play::with_arena(song.chart(Difficulty::Hard), rate, Arena { obstacles, ..Arena::default() });
            let slugs: Vec<_> = play.pending_obstacles().iter().filter(|o| o.is_slug()).collect();
            assert_eq!(slugs.is_empty(), obstacles == Level::Off);
            let all: Vec<_> = cues(&song, &play).collect();
            let engines: Vec<_> = all.iter().filter(|e| e.patch == engine).collect();
            let aims: Vec<_> = all.iter().filter(|e| e.patch == aim).collect();
            assert_eq!(engines.len(), slugs.len());
            assert_eq!(aims.len(), slugs.len());
            let rushes = all.iter().filter(|e| e.patch == Patch::Sfx(Sfx::Rush)).count();
            assert_eq!(all.len() - engines.len() - aims.len() - rushes, warnings(&song, &play).count());
            let len = |g: Gunship| (Sfx::Gunship(g).length_secs() * rate as f32) as i64;
            for ((o, e), a) in slugs.iter().zip(engines).zip(aims) {
                assert!(e.frame + len(Gunship::Swoop) < o.fired(rate) && o.fired(rate) - e.frame < 2 * i64::from(rate));
                assert!((e.pan < 0.0) == (o.way_out().x > 0.0));
                // The whine starts as the engine is almost gone and ends on
                // the shot, where the bark takes over, on the same side and quieter.
                assert!(a.frame > e.frame + len(Gunship::Swoop) - i64::from(rate) / 20);
                assert!((a.frame + len(Gunship::Gather) - o.fired(rate)).abs() <= 1);
                assert_eq!(a.pan, e.pan);
                assert!(a.vel < e.vel);
            }
        }
    }

    #[test]
    fn each_wall_and_beam_closes_in_after_its_chirp_and_arrives_as_its_rush_ends() {
        let rush = Patch::Sfx(Sfx::Rush);
        let mut kinds = [false; 3];
        // Every song, with their shuffles and tempo changes, the fastest at a
        // practice speed too.
        let songs = pulsefire_audio::song::CATALOGUE.into_iter().map(|s| (s, 100)).chain([(find("second-wind").unwrap(), 75)]);
        for (spec, speed) in songs {
            let (rate, name) = (48_000, spec.id);
            let song = Prepared::build_at(spec, rate, speed);
            for seated in [false, true] {
                let arena = Arena { seated, obstacles: Level::Full, ..Arena::default() };
                let play = Play::with_arena(song.chart(Difficulty::Hard), rate, arena);
                let walls: Vec<_> = play.pending_obstacles().iter().filter(|o| !o.is_slug()).collect();
                let all: Vec<_> = cues(&song, &play).collect();
                let rushes: Vec<_> = all.iter().filter(|e| e.patch == rush).collect();
                assert_eq!(rushes.len(), walls.len(), "{name}");
                let len = (Sfx::Rush.length_secs() * rate as f32) as i64;
                let chirp = (Sfx::Obstacle(ObstacleCue::Left).length_secs() * rate as f32) as i64;
                for (o, r) in walls.iter().zip(&rushes) {
                    // It ends as the obstacle reaches the head, where the
                    // whoosh or the crash takes over.
                    assert!((r.frame + len - o.frame).abs() <= 1);
                    // The chirp two beats out is over before it starts.
                    assert!(warning_frame(&song, rate, o.frame) + chirp < r.frame, "{name} at {}", o.frame);
                    // From where the whoosh comes (`synth/rush.rs` checks that
                    // it is quieter than it at these gains), and a
                    // beam's own darker sound.
                    assert_eq!(r.pan, crate::obstacles::pan(o));
                    assert_eq!(r.vel, if o.kind == Kind::Beam { 0.9 } else { 0.7 });
                    assert_eq!(Sfx::rush_parts(r.var), (o.kind == Kind::Beam, engine_tone(play.view.theme)));
                    kinds[match o.kind { Kind::WallLeft => 0, Kind::WallRight => 1, _ => 2 }] = true;
                }
            }
        }
        assert!(kinds.into_iter().all(|k| k), "both walls and a beam");
    }

    #[test]
    fn resuming_after_the_whoosh_skips_that_wall_even_before_the_score_settles() {
        use crate::game::Cue;
        let song = Prepared::build(find("glasswork").unwrap(), 48_000);
        let arena = Arena { obstacles: Level::Full, seated: true, ..Arena::default() };
        let mut play = Play::with_arena(song.chart(Difficulty::Normal), 48_000, arena);
        play.set_no_fail(true);
        let original = warnings(&song, &play).collect::<Vec<_>>();
        let wall = play.pending_obstacles()[0];
        let clear = play.judge.arena.head + wall.way_out();
        let after = play.judge.obstacles().closes().unwrap() + 1;
        let mut cues = Vec::new();
        play.head_input(wall.frame, wall.frame, Some([clear.x, clear.y, clear.z]), 0.0, &mut cues);
        assert_eq!(warnings(&song, &play).collect::<Vec<_>>(), original);
        play.head_input(after, after, None, 0.03, &mut cues);
        play.update(after, 0.03, &mut cues);
        assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Whoosh)));
        assert_eq!(play.judge.obstacles().current(), Some(&wall));
        assert_eq!(warnings(&song, &play).collect::<Vec<_>>(), original[1..]);
    }

    #[test]
    fn the_gunship_sounds_soft_over_sea_and_snow_and_hard_over_furnaces_and_steel() {
        use pulsefire_game::catalogue::theme;
        let tone = |id| engine_tone(theme(id));
        for spec in pulsefire_audio::song::CATALOGUE {
            assert!((-1.0..=1.0).contains(&tone(spec.id)), "{}", spec.id);
        }
        assert_eq!(tone("first-light"), 0.0, "the moor is the sound as designed");
        for id in ["ember-relay", "copper-circuit", "parallax-engine"] {
            assert!(tone(id) >= 0.7, "{id}");
        }
        for id in ["undertow", "salt-radio", "second-wind"] {
            assert!(tone(id) <= -0.7, "{id}");
        }
        // Most biomes are told apart.
        let mut all: Vec<i32> = (0..=12).map(|t| (engine_tone(t) * 100.0) as i32).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 13);

        // Each engine coming in carries its biome; the eye's whine does not.
        let rate = 48_000;
        let song = Prepared::build(find("moth-parade").unwrap(), rate);
        let mut play = Play::with_arena(song.chart(Difficulty::Hard), rate, Arena { obstacles: Level::Full, ..Arena::default() });
        for id in ["undertow", "first-light", "ember-relay"] {
            play.view.theme = theme(id);
            let engines: Vec<_> = cues(&song, &play).filter(|e| matches!(e.patch, Patch::Sfx(Sfx::Gunship(_)))).collect();
            assert!(engines.len() >= 4, "{id}");
            for e in engines {
                let want = if e.patch == Patch::Sfx(Sfx::Gunship(Gunship::Swoop)) { tone(id) } else { 0.0 };
                assert_eq!(e.var, want, "{id} {e:?}");
            }
        }
    }

    #[test]
    fn walls_and_beams_close_in_with_the_biomes_tone() {
        use pulsefire_game::catalogue::theme;
        let rate = 48_000;
        let song = Prepared::build(find("moth-parade").unwrap(), rate);
        let mut play = Play::with_arena(song.chart(Difficulty::Hard), rate, Arena { obstacles: Level::Full, ..Arena::default() });
        let mut kinds = [false; 2];
        for id in ["undertow", "first-light", "ember-relay"] {
            play.view.theme = theme(id);
            let walls = play.pending_obstacles().iter().filter(|o| !o.is_slug());
            let rushes: Vec<_> = cues(&song, &play).filter(|e| e.patch == Patch::Sfx(Sfx::Rush)).collect();
            assert!(rushes.len() >= 4, "{id}");
            for (o, r) in walls.zip(&rushes) {
                let (beam, tone) = Sfx::rush_parts(r.var);
                assert_eq!(beam, o.kind == Kind::Beam, "{id}");
                assert_eq!(tone, engine_tone(theme(id)), "{id}");
                kinds[usize::from(beam)] = true;
            }
        }
        assert!(kinds.into_iter().all(|k| k), "walls and a beam");
    }
}
