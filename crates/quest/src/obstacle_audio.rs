//! Movement cues for live play. Menus and spectators use the original music.

use crate::game::Play;
use crate::songbank::Prepared;
use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::synth::ObstacleCue;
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

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::find;
    use pulsefire_audio::synth::{Patch, Sfx};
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
}
