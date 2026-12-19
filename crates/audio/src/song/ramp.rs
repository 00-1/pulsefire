//! What Normal charts may ask for, by place in the setlist (GAME_DESIGN §5):
//! Easy has taught taps, holds, armour and dodges, and each of the first
//! Normal songs adds one thing to that. Hard and Expert use everything.

use super::{Rules, ShapeRules, CATALOGUE};
use pulsefire_core::chart::{Difficulty, Note, Shape};

/// First place in [`CATALOGUE`] whose Normal chart has each of these. Colours
/// come with the first song; slugs are the judge's business
/// (`obstacle::slug::NORMAL_WITHOUT`).
const TWINS: usize = 2;
const TOUGH: usize = 3;
/// The first whose music has brisk runs on Normal.
const BURSTS: usize = 5;
/// Shots in any two seconds of the first song's drops. At Normal's usual 7
/// its eighths made it the hardest Normal chart of all.
const FIRST_PER_2S: usize = 6;

#[derive(Clone, Copy, Debug)]
pub(super) struct Ramp {
    first: bool,
    pub twins: bool,
    pub bursts: bool,
    /// Splitters and shields.
    pub tough: bool,
}

pub(super) fn of(id: &str, d: Difficulty) -> Ramp {
    let place = CATALOGUE.iter().position(|s| s.id == id).filter(|&i| d == Difficulty::Normal && !CATALOGUE[i].tutorial);
    let from = |first: usize| place.map_or(true, |i| i >= first);
    Ramp { first: place == Some(1), twins: from(TWINS), bursts: from(BURSTS), tough: from(TOUGH) }
}

impl Ramp {
    pub fn allows(&self, s: &Shape) -> bool {
        match s {
            Shape::Twin { .. } => self.twins,
            Shape::Burst { .. } => self.bursts,
            Shape::Split { .. } | Shape::Guard { .. } => self.tough,
            Shape::Tap | Shape::Hold { .. } | Shape::Armour { .. } => true,
        }
    }
    pub fn ease(&self, rules: &mut Rules) {
        if self.first {
            rules.per_2s = rules.per_2s.min(FIRST_PER_2S);
        }
    }
    /// The shape rules without what has not been taught: those sounds stay
    /// taps, or become armour where that fits.
    pub fn limit(&self, sr: &mut ShapeRules) {
        if !self.twins {
            (sr.max_twins, sr.twin_chance) = (0, 0.0);
        }
        if !self.bursts {
            sr.burst_chance = 0.0;
        }
        if !self.tough {
            (sr.split_chance, sr.guard_chance) = (0.0, 0.0);
        }
    }
    /// A signature moment, written for every difficulty, with taps instead.
    pub fn plain(&self, notes: &mut [Note]) {
        for n in notes.iter_mut().filter(|n| !self.allows(&n.shape)) {
            n.shape = Shape::Tap;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Song;
    use super::*;
    use pulsefire_core::chart::NoteKind;
    use pulsefire_core::rating::rate;
    use std::collections::BTreeSet;

    fn asks(d: Difficulty, spec: super::super::SongSpec) -> BTreeSet<&'static str> {
        let c = Song::generate(spec).chart(d);
        c.notes
            .iter()
            .flat_map(|n| {
                let hand = matches!(n.kind, NoteKind::Left | NoteKind::Right).then_some("colour");
                let shape = match n.shape {
                    Shape::Tap => "tap",
                    Shape::Hold { .. } => "hold",
                    Shape::Armour { .. } => "armour",
                    Shape::Twin { .. } => "twin",
                    Shape::Burst { .. } => "burst",
                    Shape::Split { .. } | Shape::Guard { .. } => "tough",
                };
                [hand, Some(shape)].into_iter().flatten()
            })
            .collect()
    }

    /// In setlist order, after Easy. Splitters and shields share a lesson.
    #[test]
    fn normal_adds_at_most_one_thing_per_song() {
        let mut known: BTreeSet<&str> = ["tap", "hold", "armour"].into();
        let mut order = Vec::new();
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let new: Vec<&str> = asks(Difficulty::Normal, spec).difference(&known).copied().collect();
            println!("{}: {new:?}", spec.id);
            assert!(new.len() <= 1, "{}: {new:?}", spec.id);
            known.extend(&new);
            order.extend(new);
        }
        assert_eq!(order, ["colour", "twin", "tough", "burst"], "and all of them are met");
    }

    #[test]
    fn the_first_normal_song_is_no_harder_than_most() {
        let mut all: Vec<(f64, &str)> =
            CATALOGUE.into_iter().filter(|s| !s.tutorial).map(|s| (rate(&Song::generate(s).chart(Difficulty::Normal)).total, s.id)).collect();
        println!("{all:.1?}");
        let first = all[0].0;
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(first <= all[all.len() / 2].0, "{first:.1} in {all:.1?}");
    }
}
