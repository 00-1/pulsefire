//! What a hit was worth, at the hit: points from x2 up, the new multiplier
//! on a tier, the count on a combo milestone. Plus the HUD's rolling score
//! and one colour per multiplier. Drawing only.

use super::{a, combo_milestone, Fx, FxKind, Judgement, Outcome, Part, Play};

/// Points closes on the true score at this rate, per second.
const ROLL_RATE: f64 = 20.0;

/// Combo, multiplier and popups at x1, x2, x4 and x8. The digit says the
/// same, so nothing depends on telling them apart. Clear of the default hand
/// colours (cyan, orange) and the red of a broken combo.
const TIERS: [[f32; 3]; 4] = [[0.6, 0.8, 1.0], [0.55, 1.0, 0.75], [1.0, 0.8, 0.3], [1.0, 0.55, 0.85]];

pub(super) fn tier_colour(multiplier: u32) -> [f32; 3] {
    TIERS[multiplier.max(1).ilog2().min(3) as usize]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Gain {
    /// `+200`
    Points(u32),
    /// `X4`
    Tier(u32),
    /// `100`
    Combo(u32),
}

impl Gain {
    /// Glyph pixel, metres at the strike shell (a grade word's is 0.036).
    pub(super) fn px(self) -> f32 {
        match self {
            Gain::Points(_) => 0.026,
            _ => 0.034,
        }
    }

    pub(super) fn label(self) -> Label {
        let (sign, n) = match self {
            Gain::Points(n) => (Some(b'+'), n),
            Gain::Tier(n) => (Some(b'X'), n),
            Gain::Combo(n) => (None, n),
        };
        let mut l = Label::default();
        let mut rest = n.min(999_999);
        loop {
            l.start -= 1;
            l.buf[l.start] = b'0' + (rest % 10) as u8;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        if let Some(s) = sign {
            l.start -= 1;
            l.buf[l.start] = s;
        }
        l
    }
}

/// A few ASCII characters, right-aligned: formatted without allocating.
#[derive(Clone, Copy, Debug)]
pub(super) struct Label {
    buf: [u8; 8],
    start: usize,
}

impl Default for Label {
    fn default() -> Self {
        Label { buf: [b' '; 8], start: 8 }
    }
}

impl Label {
    pub(super) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[self.start..]).unwrap_or("")
    }
}

/// The HUD's score: where the digits were when the score last changed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Roll {
    from: f64,
    t0: f64,
}

impl Default for Roll {
    fn default() -> Self {
        Roll { from: 0.0, t0: f64::MIN }
    }
}

impl Roll {
    /// Digits to show at display time `t`: a closed form, so the same at any
    /// frame rate, and exact once settled.
    pub(super) fn shown(&self, score: u64, t: f64) -> u64 {
        let left = (-(t - self.t0).max(0.0) * ROLL_RATE).exp();
        let score = score as f64;
        (score - (score - self.from) * left).round().max(0.0) as u64
    }

    /// The score moves on from what is `shown` now.
    pub(super) fn restart(&mut self, shown: u64, t: f64) {
        *self = Roll { from: shown as f64, t0: t };
    }
}

impl Play {
    /// After `o` took the combo and multiplier from `combo` and `mult` and
    /// paid `points`. One label per hit: the rarest news wins.
    pub(super) fn popup(&mut self, o: &Outcome, combo: u32, mult: u32, points: u64, t: f64) {
        let now = self.score.multiplier();
        let gain = if combo_milestone(combo, self.score.combo) {
            Gain::Combo(self.score.combo)
        } else if now > mult {
            Gain::Tier(now)
        } else if mult >= 2 && points > 0 && o.part == Part::Note && o.judgement != Judgement::MinePassed {
            // Pips and held ticks come too fast to read.
            Gain::Points(points.min(u64::from(u32::MAX)) as u32)
        } else {
            return;
        };
        self.push_fx(Fx { kind: FxKind::Gain(gain), pos: a(o.pos), t0: t, colour: tier_colour(now) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{math, v, HandPose, MAX_FX};
    use pulsefire_core::chart::{Chart, Hand, NoteKind};
    use pulsefire_core::score::multiplier_for;

    const RATE: u32 = 48_000;

    #[test]
    fn labels_are_plain_numbers() {
        assert_eq!(Gain::Points(200).label().as_str(), "+200");
        assert_eq!(Gain::Tier(8).label().as_str(), "X8");
        assert_eq!(Gain::Combo(1300).label().as_str(), "1300");
        assert_eq!(Gain::Points(0).label().as_str(), "+0");
        assert_eq!(Gain::Points(u32::MAX).label().as_str(), "+999999");
    }

    #[test]
    fn the_score_rolls_up_and_settles_exactly() {
        let mut r = Roll::default();
        assert_eq!(r.shown(700, 3.0), 700, "nothing to roll from");
        r.restart(700, 3.0);
        let mut last = 700;
        for k in 0..=90 {
            let s = r.shown(1500, 3.0 + f64::from(k) / 90.0);
            assert!((last..=1500).contains(&s), "{s}");
            last = s;
        }
        assert_eq!(r.shown(1500, 3.0), 700);
        assert_eq!(r.shown(1500, 3.4), 1500);
        assert_eq!(r.shown(1500, 2.0), 700, "a clock behind the hit");
    }

    /// Every target hit on time with its own hand. Returns the label each hit left.
    fn labels(n: u32) -> Vec<Option<Gain>> {
        let mut notes = String::from("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n");
        for i in 0..n {
            let (hand, cell) = if i % 2 == 0 { ("L", "b2") } else { ("R", "f2") };
            notes += &format!("tap {} {} {hand} {cell}\n", 480 * (i + 1), i + 1);
        }
        let mut p = Play::new(&Chart::parse(&notes).unwrap(), RATE, [0.0, 1.6, 0.0]);
        let mut cues = Vec::new();
        (0..p.judge.targets().len())
            .map(|i| {
                let tg = p.judge.targets()[i];
                let hand = if tg.kind == NoteKind::Left { Hand::Left } else { Hand::Right };
                let pose = HandPose {
                    pos: [0.0, 1.6, 0.0],
                    rot: math::quat_look(a(p.judge.position(&tg, tg.frame) - v([0.0, 1.6, 0.0]))),
                    valid: true,
                };
                let t = tg.frame as f64 / f64::from(RATE);
                p.shoot(tg.frame, hand, pose, t, &mut cues);
                p.update(tg.frame, t, &mut cues);
                assert!(p.fx.len() <= MAX_FX);
                p.fx.iter().filter(|f| f.t0 == t).find_map(|f| match f.kind {
                    FxKind::Gain(g) => Some(g),
                    _ => None,
                })
            })
            .collect()
    }

    #[test]
    fn a_streak_names_its_points_tiers_and_milestones() {
        let got = labels(62);
        for (i, g) in got.iter().enumerate() {
            // Hits so far, this one included; it pays the multiplier before it.
            let hits = i as u32 + 1;
            let paid = multiplier_for(hits - 1);
            let want = match hits {
                25 | 50 => Some(Gain::Combo(hits)),
                _ if multiplier_for(hits) > paid => Some(Gain::Tier(multiplier_for(hits))),
                _ if paid >= 2 => Some(Gain::Points(300 * paid)),
                _ => None,
            };
            assert_eq!(*g, want, "hit {hits}");
        }
    }

    /// The aim target sits where the label is: the label goes, the word below it stays.
    #[test]
    fn a_label_gives_way_to_a_target_without_taking_its_word() {
        let mut p = Play::new(
            &Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\ntap 960 1 L d2\n").unwrap(),
            RATE,
            [0.0, 1.6, 0.0],
        );
        let pos = [0.0, 1.6, -7.0];
        let mark = Fx { kind: FxKind::Mark(Judgement::Great), pos, t0: 0.0, colour: [1.0; 3] };
        p.push_fx(mark);
        p.push_fx(Fx { kind: FxKind::Gain(Gain::Points(400)), ..mark });
        let mut grades = super::super::Grades::new(&p, 0.0, v([0.0, 1.6, 0.0]));
        grades.protect([0.0, 1.6 + p.judge.radius * 1.3 + 0.27, -7.0], 0.05);
        grades.retire(&mut p.fx);
        assert_eq!(p.fx.iter().map(|f| f.kind).collect::<Vec<_>>(), [FxKind::Mark(Judgement::Great)]);
    }
}
