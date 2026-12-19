//! Splitters, shields and armour under MIRROR and 1 HAND (GAME_DESIGN §2,
//! §7): the transformed chart is still valid and written as played, every
//! tough part stays on the grid and on the player's side of the change, and
//! a flawless run still clears it at the chart's maximum score.

use pulsefire_core::autoplay;
use pulsefire_core::chart::{Chart, Difficulty, Hand, Note, NoteKind, Shape, COLUMNS};
use pulsefire_core::judge::{Arena, Form, Judge, Judgement};
use pulsefire_core::score::max_score_for;
use pulsefire_core::tempo::TempoMap;

const RATE: u32 = 48_000;

/// 120 BPM, a beat is 0.5 s: every tough shape twice, on both sides, plus
/// a splitter too quick for one trigger.
fn tough(d: Difficulty) -> Chart {
    let at = |beat: u64| 480 * beat;
    let notes = vec![
        Note { shape: Shape::Split { step: 480, dir: (1.0, 0.5) }, ..Note::tap(1, at(4), NoteKind::Any, 1, 2.0) },
        Note { shape: Shape::Guard { side: Hand::Left }, ..Note::tap(2, at(8), NoteKind::Right, 5, 2.0) },
        Note { shape: Shape::Armour { n: 2, step: 480 }, ..Note::tap(3, at(10), NoteKind::Left, 2, 3.0) },
        Note { shape: Shape::Split { step: 240, dir: (0.0, 1.0) }, ..Note::tap(4, at(14), NoteKind::Right, 6, 2.0) },
        Note { shape: Shape::Guard { side: Hand::Right }, ..Note::tap(5, at(18), NoteKind::Any, 1, 3.0) },
        Note::tap(6, at(19), NoteKind::Mine, 3, 2.0),
        // A sixteenth between shards: 0.125 s, quicker than Hard's one-hand 0.25 s.
        Note { shape: Shape::Split { step: 120, dir: (1.0, 0.0) }, ..Note::tap(7, at(22), NoteKind::Any, 3, 2.0) },
    ];
    let c = Chart { song: "t".into(), title: "t".into(), difficulty: d, seed: 1, tempo: TempoMap::constant(120_000), lead: None, windows_ms: None, radius: None, notes, obstacles: Vec::new() };
    c.validate().unwrap();
    c
}

/// Autoplay clears `c` without a miss or stray, at its maximum score, and
/// shoots only with `hands`.
fn clears(c: &Chart, hands: &[Hand]) {
    let arena = Arena::default();
    let judge = Judge::new(c, RATE, arena);
    assert!(autoplay::inputs(&judge).iter().all(|i| hands.contains(&i.hand)), "{hands:?}");
    let (score, out) = autoplay::replay(c, RATE, arena).play_back(c).expect("same chart");
    assert!(score.perfect_run() && score.stray == 0, "{score:?}");
    assert!(out.iter().all(|o| o.judgement != Judgement::Miss));
    assert_eq!(score.score, max_score_for(&judge, c.difficulty));
}

fn forms(c: &Chart) -> Vec<(u32, Form)> {
    Judge::new(c, RATE, Arena::default()).targets().iter().map(|t| (t.id, t.form)).collect()
}

#[test]
fn mirror_flips_shields_and_shard_flights_and_still_clears() {
    for d in [Difficulty::Hard, Difficulty::Expert] {
        let c = tough(d);
        let m = c.mirrored();
        m.validate().unwrap();
        assert_eq!(Chart::parse(&m.to_text()).unwrap().notes, m.notes, "written as played");
        // Shields swap sides, so the open side is the mirrored one.
        let guards = |c: &Chart| c.notes.iter().filter_map(|n| if let Shape::Guard { side } = n.shape { Some((n.id, side)) } else { None }).collect::<Vec<_>>();
        assert_eq!(guards(&m), [(2, Hand::Right), (5, Hand::Left)]);
        // Same parts in the same order, each one the mirror image of the
        // original at every frame: splitter heads, shards crossing to their
        // places, armour plates waiting at the lock point.
        let (jc, jm) = (Judge::new(&c, RATE, Arena::default()), Judge::new(&m, RATE, Arena::default()));
        assert_eq!(jc.targets().len(), jm.targets().len());
        for (a, b) in jc.targets().iter().zip(jm.targets()) {
            assert_eq!((a.id, a.sub, a.frame, a.arrive), (b.id, b.sub, b.frame, b.arrive));
            let flipped = match a.form {
                Form::Guard { side } => Form::Guard { side: if side == Hand::Left { Hand::Right } else { Hand::Left } },
                f => f,
            };
            assert_eq!(b.form, flipped);
            for frame in (a.arrive - jc.lead_frames(a)..=a.frame).step_by(2400) {
                let (p, q) = (jc.position(a, frame), jm.position(b, frame));
                assert!((p.x + q.x).abs() < 1e-4 && (p.y - q.y).abs() < 1e-4 && (p.z - q.z).abs() < 1e-4, "id {} sub {} frame {frame}: {p:?} {q:?}", a.id, a.sub);
            }
        }
        clears(&c, &[Hand::Left, Hand::Right]);
        clears(&m, &[Hand::Left, Hand::Right]);
        assert_eq!(m.mirrored().notes, c.notes);
    }
}

#[test]
fn one_hand_keeps_reachable_splitters_shields_and_armour_for_that_hand() {
    let mid = f32::from(COLUMNS - 1) / 2.0;
    for d in [Difficulty::Hard, Difficulty::Expert] {
        let c = tough(d);
        for hand in [Hand::Left, Hand::Right] {
            let o = c.one_handed(hand);
            o.validate().unwrap();
            assert_eq!(Chart::parse(&o.to_text()).unwrap().notes, o.notes, "written as played");
            let kind = if hand == Hand::Left { NoteKind::Left } else { NoteKind::Right };
            assert!(o.notes.iter().all(|n| n.kind == if n.id == 6 { NoteKind::Mine } else { kind }), "{hand:?}");
            let shape = |id| o.notes.iter().find(|n| n.id == id).map(|n| n.shape);
            // Shields keep their side; armour keeps its hits.
            assert_eq!((shape(2), shape(5)), (Some(Shape::Guard { side: Hand::Left }), Some(Shape::Guard { side: Hand::Right })));
            assert_eq!(shape(3), Some(Shape::Armour { n: 2, step: 480 }));
            // A beat apart there is time to cross between shards, and they
            // move in with the lanes. A sixteenth apart only the head stays.
            assert_eq!(shape(1), Some(Shape::Split { step: 480, dir: (0.6, 0.5) }));
            assert_eq!(shape(7), Some(Shape::Tap), "{d:?}");
            for n in &o.notes {
                for k in 0..=n.pips().0 {
                    let (col, _) = n.pip_cell(k);
                    assert!((col - mid).abs() <= 2.0 + 1e-4, "id {} part {k} at column {col} outside the one-hand lanes", n.id);
                }
            }
            // Ids come through with the same parts, so splitters still break.
            let shards = forms(&o).iter().filter(|(_, f)| matches!(f, Form::Shard { .. })).count();
            assert_eq!(shards, forms(&c).iter().filter(|(id, f)| *id != 7 && matches!(f, Form::Shard { .. })).count());
            clears(&o, &[hand]);
        }
    }
}
