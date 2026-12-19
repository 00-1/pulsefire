//! Movement cues for live play. Menus and spectators use the original music.

use crate::songbank::Prepared;
use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::synth::ObstacleCue;
use pulsefire_core::judge::Judge;
use pulsefire_core::obstacle::Kind;

/// Obstacles arrive on whole beats. Look up both beats in the tempo map
/// because a tempo change can fall between the warning and the obstacle.
fn warning_frame(song: &Prepared, rate: u32, contact: i64) -> i64 {
    song.beat_frame(song.beat_index(contact, rate) - 2, rate)
}

/// The judge already accounts for the difficulty, section, seated mode
/// and Obstacles setting. A resume rewinds the music by four beats, so
/// repeat warnings for upcoming obstacles but skip ones already judged.
pub(crate) fn warnings<'a>(song: &'a Prepared, judge: &'a Judge) -> impl Iterator<Item = FrameEvent> + 'a {
    let track = judge.obstacles();
    let list = track.list();
    let remaining = match track.current() {
        Some(next) => &list[list.partition_point(|o| o.frame < next.frame)..],
        None => &[],
    };
    let rate = judge.rate();
    remaining.iter().map(move |o| {
        // The wall's name is the blocked side. Cue the arrow.
        let cue = match o.kind {
            Kind::WallLeft => ObstacleCue::Right,
            Kind::WallRight => ObstacleCue::Left,
            Kind::Beam => ObstacleCue::Duck,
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
                let mut judge = Judge::new(song.chart(Difficulty::Normal), rate, arena);
                let cues: Vec<_> = warnings(&song, &judge).collect();
                let list = judge.obstacles().list();
                assert_eq!(cues.len(), list.len());
                assert_eq!(cues.is_empty(), obstacles == Level::Off);
                for (o, e) in list.iter().zip(&cues) {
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
                    judge.update_inputs(&[], first.frame + i64::from(rate), &mut Vec::new());
                    assert_eq!(warnings(&song, &judge).collect::<Vec<_>>(), cues[1..]);
                }
            }
        }
        assert!(seen.into_iter().all(|s| s), "exercise both walls and a beam");
    }
}
