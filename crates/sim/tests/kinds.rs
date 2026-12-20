//! The newer enemy kinds (GAME_DESIGN §2: armoured, splitter, shielded) are
//! only as hard to hit as their size says. A bot that aims less steadily
//! than it times plays every song from Normal up, so most of its misses
//! come from aim and follow each kind's hit radius. Armoured hits and a
//! splitter's body are full size and must cost no more than taps; a
//! shielded one's weak spot is smaller than a tap but larger than that
//! chart's pips, and its misses must fall between the two.
//! Seeds are fixed, so the run is the same every time.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Difficulty, NoteKind};
use pulsefire_core::judge::{Arena, Form, Judge, Judgement, Part, Role};
use pulsefire_sim::{play, Bot};
use std::collections::HashMap;

const RATE: u32 = 48_000;
/// Times well, aims loosely (metres at the target), never skips.
const SHAKY: Bot = Bot { sigma_ms: 20.0, bias_ms: 5.0, aim_sigma: 0.22, skip: 0.0, decoy_hit: 0.0, dodge_miss: 0.0, slug_shoot: 0.0, seed: 11 };
const SEEDS: u64 = 12;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Size {
    /// Plain taps.
    Tap,
    /// Armoured hits and splitter bodies: a tap's radius.
    Full,
    /// A shielded one's weak spot.
    Guard,
    /// Burst pips and splitter mites.
    Pip,
}

fn size(form: Form, role: Role, kind: NoteKind) -> Option<Size> {
    match (form, role) {
        _ if kind == NoteKind::Mine => None,
        (Form::Plain, Role::Note) => Some(Size::Tap),
        (Form::Plain, Role::Pip(_)) | (Form::Shard { .. }, _) => Some(Size::Pip),
        (Form::Armour { .. } | Form::Splitter, _) => Some(Size::Full),
        (Form::Guard { .. }, _) => Some(Size::Guard),
        _ => None,
    }
}

/// Targets and misses of each size over every song at `d`.
fn misses(d: Difficulty) -> HashMap<Size, (u32, u32)> {
    let mut tally: HashMap<Size, (u32, u32)> = HashMap::new();
    for spec in CATALOGUE {
        let chart = Song::generate(spec).chart(d);
        let judge = Judge::new(&chart, RATE, Arena::default());
        for seed in 0..SEEDS {
            let p = play(&chart, Bot { seed: SHAKY.seed + seed, ..SHAKY }, RATE, 90, 6);
            let hit: HashMap<(u32, u8), Judgement> = p
                .outcomes
                .iter()
                .filter_map(|o| {
                    let sub = match o.part {
                        Part::Note => 0,
                        Part::Pip(k) => k,
                        _ => return None,
                    };
                    Some(((o.note_id?, sub), o.judgement))
                })
                .collect();
            for t in judge.targets() {
                let Some(s) = size(t.form, t.role, t.kind) else { continue };
                let e = tally.entry(s).or_default();
                e.0 += 1;
                e.1 += u32::from(hit.get(&(t.id, t.sub)).is_none_or(|j| *j == Judgement::Miss));
            }
        }
    }
    tally
}

#[test]
fn every_new_kind_is_as_hard_to_hit_as_its_size() {
    for d in [Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
        let tally = misses(d);
        let rate = |s: Size| {
            let (n, m) = tally.get(&s).copied().unwrap_or_default();
            assert!(n >= 100, "{d:?}: only {n} targets of size {s:?}");
            f64::from(m) / f64::from(n)
        };
        let (tap, full, guard, pip) = (rate(Size::Tap), rate(Size::Full), rate(Size::Guard), rate(Size::Pip));
        eprintln!("{d:?}: missed taps {:.1}%, full size {:.1}%, weak spots {:.1}%, pips {:.1}%", tap * 100.0, full * 100.0, guard * 100.0, pip * 100.0);
        assert!(full <= tap * 1.25 + 0.01, "{d:?}: armoured hits and splitters {full:.3} against taps {tap:.3}");
        // A point of slack for the pips: at 0.85 Normal's weak spots missed
        // two to four points more than its pips.
        assert!(guard > tap && guard <= pip + 0.01, "{d:?}: weak spots {guard:.3}, between taps {tap:.3} and pips {pip:.3}");
    }
}
