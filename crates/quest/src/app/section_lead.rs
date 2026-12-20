//! Section practice: a count-in long enough for the section's walls, beams
//! and gunships to come in whole, as they do in the song, and not only for
//! its targets. Without it a wall on the section's first beats appeared
//! half way along the land at every wrap, and a slug's gunship came in
//! mid-swoop with no engine heard.

use crate::obstacles::gunner;
use pulsefire_core::obstacle::{Obstacle, VIEW_M};
use std::ops::Range;

/// Frames before it reaches the head that `o` comes into view: a wall or
/// beam at the far end of the land, a slug's gunship before it fires.
pub(super) fn lead(o: &Obstacle, rate: u32) -> i64 {
    let rate = f64::from(rate);
    if o.is_slug() {
        // `obstacle_audio::cues` starts the gunship's engine here too.
        o.frame - o.fired(rate as u32) + (f64::from(gunner::IN_SECS.0) * rate) as i64
    } else {
        (f64::from(VIEW_M / o.speed) * rate).ceil() as i64
    }
}

/// The first frame anything met inside `span` is in view, if anything is.
pub(super) fn first_seen(obstacles: &[Obstacle], span: Range<i64>, rate: u32) -> Option<i64> {
    obstacles.iter().filter(|o| span.contains(&o.frame)).map(|o| o.frame - lead(o, rate)).min()
}

#[cfg(test)]
mod tests {
    use super::super::SectionLoop;
    use super::*;
    use crate::songbank::Prepared;
    use pulsefire_audio::song::CATALOGUE;
    use pulsefire_core::chart::{Difficulty, Hand};
    use pulsefire_core::judge::{Arena, Judge};
    use pulsefire_core::obstacle::{Kind, Level};
    use pulsefire_core::tempo::TempoMap;
    use pulsefire_game::practice;

    const RATE: u32 = 48_000;

    #[test]
    fn a_wall_shows_from_the_far_end_of_the_land_and_a_slug_with_its_gunship() {
        let tempo = TempoMap::constant(120_000);
        let wall = Obstacle::at(Kind::WallLeft, 32 * 480, &tempo, RATE, false);
        // 24 m at 3 m a beat is 8 beats: 4 s at 120 bpm.
        assert_eq!(lead(&wall, RATE), 4 * i64::from(RATE));
        let slug = Obstacle::slug(8, 4, 32 * 480, 4 * 480, &tempo, RATE, false);
        // Two beats of flight, then 1.3 s for the gunship (a frame of rounding in `fired`).
        assert!((lead(&slug, RATE) - (2 * i64::from(RATE) + (1.3 * f64::from(RATE)) as i64)).abs() <= 1);
        let both = [wall, slug];
        assert_eq!(first_seen(&both, 0..wall.frame + 1, RATE), Some(wall.frame - lead(&wall, RATE)), "the earlier of the two");
        assert_eq!(first_seen(&both, 0..wall.frame, RATE), None, "only what is met in the span");
    }

    /// Every section of every song, at the song's tempo and the slowest
    /// practice tempo, standing and seated, at OBSTACLES LOW and FULL, as
    /// `App` plans it: everything the section meets comes into view after
    /// the loop starts. Before, 171 of 1,667 at FULL popped in part of the
    /// way along.
    #[test]
    fn every_section_count_in_shows_its_walls_beams_and_gunships_coming_in() {
        let mut longer = 0;
        for spec in CATALOGUE.iter().filter(|s| !s.tutorial) {
            for pct in [100, 75] {
                let prep = Prepared::build_at(*spec, RATE, pct);
                for d in Difficulty::ALL {
                    let chart = prep.chart(d);
                    // LOW (the default) plans other walls and beams than FULL.
                    for (level, seated) in [Level::Low, Level::Full].into_iter().flat_map(|l| [(l, false), (l, true)]) {
                        let arena = Arena { obstacles: level, seated, lean: Some(Hand::Right), ..Arena::default() };
                        let song = Judge::new(chart, RATE, arena);
                        for s in practice::sections(spec.id) {
                            let span = prep.tempo.tick_to_frame(s.start_tick(), RATE)..prep.tempo.tick_to_frame(s.end_tick(), RATE);
                            let met: Vec<Obstacle> = song.obstacles().list().iter().copied().filter(|o| span.contains(&o.frame)).collect();
                            let cut = practice::section_chart(chart, &s);
                            let approach = song.approach_frames();
                            let l = SectionLoop::new(&prep, &cut, &s, approach, &met, RATE);
                            let plain = SectionLoop::new(&prep, &cut, &s, approach, &[], RATE);
                            longer += usize::from(l.count_in_beats > plain.count_in_beats);
                            for o in &met {
                                assert!(o.frame - lead(o, RATE) >= l.loop_start, "{} x{pct} {d:?} {level:?} seated {seated} {}: {:?} pops in", spec.id, s.label, o.kind);
                            }
                        }
                    }
                }
            }
        }
        assert!(longer > 0, "some count-ins grow");
    }
}
