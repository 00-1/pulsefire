//! MIRROR and 1 HAND over thousands of random valid charts (GAME_DESIGN §7):
//! the hand-written cases in `modifier.rs` and `tough_modifiers.rs` cover one
//! chart each. Here every shape, tempo and difficulty is mixed, and each
//! transformed chart must still validate, be written as played, and be
//! fair to the player: a mirror is judged exactly like the original seen
//! in a mirror, and 1 HAND only asks for shots that one hand can reach.

use pulsefire_core::autoplay;
use pulsefire_core::chart::{Chart, Difficulty, Hand, Note, NoteKind, Shape, COLUMNS, MAX_PATH};
use pulsefire_core::judge::{Arena, Form, Judge, Target};
use pulsefire_core::modifier::one_hand_reaches;
use pulsefire_core::obstacle::Kind;
use pulsefire_core::score::max_score_for;
use pulsefire_core::tempo::{TempoChange, TempoMap};

const RATE: u32 = 48_000;
const DIFFS: [Difficulty; 4] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard, Difficulty::Expert];

/// xorshift64: the same charts on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
}

fn row(r: &mut Rng) -> f32 {
    1.0 + r.below(7) as f32 * 0.5
}

fn dir(r: &mut Rng) -> (f32, f32) {
    const D: [f32; 5] = [-1.0, -0.5, 0.0, 0.5, 1.0];
    (r.pick(&D), r.pick(&D))
}

fn shape(r: &mut Rng) -> Shape {
    match r.below(8) {
        0 | 1 => Shape::Tap,
        2 => Shape::Twin { col2: r.below(u64::from(COLUMNS)) as u8, row2: row(r) },
        3 => {
            let mut path = [(0.0, 0.0); MAX_PATH];
            let len = 1 + r.below(MAX_PATH as u64) as u8;
            for p in &mut path[..usize::from(len)] {
                *p = (r.below(u64::from(COLUMNS)) as f32, row(r));
            }
            Shape::Hold { dur: 120 * (1 + r.below(16)), path, len }
        }
        4 => Shape::Burst { n: 2 + r.below(4) as u8, step: r.pick(&[120, 240, 480]), dir: dir(r) },
        5 => Shape::Armour { n: 1 + r.below(3) as u8, step: r.pick(&[240, 480, 960]) },
        6 => Shape::Split { step: r.pick(&[120, 240, 480]), dir: dir(r) },
        _ => Shape::Guard { side: r.pick(&[Hand::Left, Hand::Right]) },
    }
}

/// A random chart that passes `validate`, or `None` when the draw did not.
fn chart(r: &mut Rng) -> Option<Chart> {
    let bpm = 60_000 + r.below(140) as u32 * 1_000;
    let mut tempo = vec![TempoChange { tick: 0, bpm_milli: bpm }];
    if r.below(3) == 0 {
        tempo.push(TempoChange { tick: 1920 * (2 + r.below(6)), bpm_milli: 60_000 + r.below(140_000) as u32 });
    }
    let mut notes = Vec::new();
    let mut tick = 1920;
    for id in 1..=(4 + r.below(28)) as u32 {
        tick += 120 * r.below(9);
        let kind = r.pick(&[NoteKind::Any, NoteKind::Left, NoteKind::Right, NoteKind::Any, NoteKind::Mine]);
        let shape = match (kind, shape(r)) {
            (NoteKind::Mine, _) => Shape::Tap,
            (_, Shape::Twin { col2, row2 }) => {
                notes.push(Note { shape: Shape::Twin { col2, row2 }, ..Note::tap(id, tick, NoteKind::Any, r.below(u64::from(COLUMNS)) as u8, row(r)) });
                continue;
            }
            (_, s) => s,
        };
        let mut n = Note { shape, ..Note::tap(id, tick, kind, r.below(u64::from(COLUMNS)) as u8, row(r)) };
        if let Shape::Hold { path, .. } = &mut n.shape {
            path[0] = (f32::from(n.col), n.row);
        }
        notes.push(n);
    }
    let mut obstacles = Vec::new();
    let mut at = 0;
    for _ in 0..r.below(4) {
        at += 480 * (1 + r.below(8));
        // Slugs are worked out at load and never stored in a chart.
        obstacles.push((at, r.pick(&[Kind::WallLeft, Kind::WallRight, Kind::Beam])));
    }
    let c = Chart {
        song: "props".into(),
        title: "Props".into(),
        difficulty: r.pick(&DIFFS),
        seed: r.next() & 0xFFFF_FFFF,
        tempo: TempoMap::new(&tempo).ok()?,
        lead: None,
        windows_ms: None,
        radius: None,
        notes,
        obstacles,
    };
    c.validate().ok().map(|_| c)
}

/// `n` charts that validate, from a fixed seed.
fn charts(n: usize, seed: u64) -> Vec<Chart> {
    let mut r = Rng(seed);
    std::iter::repeat_with(|| chart(&mut r)).flatten().take(n).collect()
}

fn written_as_played(c: &Chart) {
    let back = Chart::parse(&c.to_text()).unwrap_or_else(|e| panic!("{e:?}\n{}", c.to_text()));
    assert_eq!((&back.notes, &back.obstacles), (&c.notes, &c.obstacles), "{}", c.to_text());
    assert_eq!(back.hash(), c.hash());
}

/// What the flawless bot scores on `c`, and the most `c` can give.
fn bot(c: &Chart) -> (u64, u64) {
    let arena = Arena::default();
    let (score, _) = autoplay::replay(c, RATE, arena).play_back(c).expect("same chart");
    (score.score, max_score_for(&Judge::new(c, RATE, arena), c.difficulty))
}

#[test]
fn the_generator_reaches_every_shape_and_kind() {
    let cs = charts(400, 0x5EED_0001);
    let notes = || cs.iter().flat_map(|c| c.notes.iter());
    for (name, has) in [
        ("tap", notes().any(|n| n.shape == Shape::Tap && n.kind != NoteKind::Mine)),
        ("mine", notes().any(|n| n.kind == NoteKind::Mine)),
        ("twin", notes().any(|n| matches!(n.shape, Shape::Twin { .. }))),
        ("hold", notes().any(|n| matches!(n.shape, Shape::Hold { len: 3.., .. }))),
        ("burst", notes().any(|n| matches!(n.shape, Shape::Burst { .. }))),
        ("armour", notes().any(|n| matches!(n.shape, Shape::Armour { .. }))),
        ("split", notes().any(|n| matches!(n.shape, Shape::Split { .. }))),
        ("guard", notes().any(|n| matches!(n.shape, Shape::Guard { .. }))),
        ("wall", cs.iter().any(|c| c.obstacles.iter().any(|o| o.1 == Kind::WallLeft))),
        ("tempo change", cs.iter().any(|c| c.tempo.changes().count() > 1)),
    ] {
        assert!(has, "no {name} among the random charts");
    }
}

#[test]
fn mirror_is_valid_written_as_played_and_undone_by_a_second_mirror() {
    for c in charts(2_000, 0x5EED_0002) {
        let m = c.mirrored();
        m.validate().unwrap_or_else(|e| panic!("{e:?}\n{}", c.to_text()));
        written_as_played(&m);
        let mm = m.mirrored();
        assert_eq!(mm.to_text(), c.to_text());
        assert_eq!(mm.hash(), c.hash());
        // Same notes, same ticks, same rows: only sides change.
        assert!(m.notes.iter().zip(&c.notes).all(|(a, b)| (a.id, a.tick, a.end_tick()) == (b.id, b.tick, b.end_tick())));
        assert_eq!(m.notes.iter().filter(|n| n.kind == NoteKind::Left).count(), c.notes.iter().filter(|n| n.kind == NoteKind::Right).count());
    }
}

fn swap(k: NoteKind) -> NoteKind {
    match k {
        NoteKind::Left => NoteKind::Right,
        NoteKind::Right => NoteKind::Left,
        k => k,
    }
}

/// The judge sees the mirror image: every target of the original has one in
/// the mirrored chart with the same note, beat and arrival, the other
/// hand's colour (a twin's two halves swap), the other shield side, and the mirrored place all along
/// its flight.
#[test]
fn a_mirrored_chart_puts_every_target_at_its_mirror_image() {
    for c in charts(600, 0x5EED_0003) {
        let (jc, jm) = (Judge::new(&c, RATE, Arena::default()), Judge::new(&c.mirrored(), RATE, Arena::default()));
        assert_eq!(jc.targets().len(), jm.targets().len(), "{}", c.to_text());
        assert_eq!(jc.holds().len(), jm.holds().len());
        for a in jc.targets() {
            let mirror_of = |b: &&Target| {
                let (p, q) = (jc.position(a, a.frame), jm.position(b, a.frame));
                (b.id, b.frame, b.arrive, b.kind) == (a.id, a.frame, a.arrive, swap(a.kind)) && (p.x + q.x).abs() < 1e-4 && (p.y - q.y).abs() < 1e-4 && (p.z - q.z).abs() < 1e-4
            };
            let b = jm.targets().iter().find(mirror_of).unwrap_or_else(|| panic!("no mirror of {a:?}\n{}", c.to_text()));
            let flipped = match a.form {
                Form::Guard { side } => Form::Guard { side: if side == Hand::Left { Hand::Right } else { Hand::Left } },
                f => f,
            };
            assert_eq!(b.form, flipped);
            for frame in (a.arrive - jc.lead_frames(a)..=a.frame).step_by(4800) {
                let (p, q) = (jc.position(a, frame), jm.position(b, frame));
                assert!((p.x + q.x).abs() < 1e-4 && (p.y - q.y).abs() < 1e-4 && (p.z - q.z).abs() < 1e-4, "id {} frame {frame}: {p:?} {q:?}", a.id);
            }
        }
    }
}

/// A pulse hold in the middle lane, then a note for the hand the bot would
/// have held it with: the bot must hold with the other hand. It used to
/// take every middle-lane hold with the right hand, and so missed the
/// right-hand shield under MIRROR, which a player clears holding left.
#[test]
fn the_bot_holds_a_pulse_with_the_hand_a_coloured_note_does_not_need() {
    let text = "pulsefire-chart 1\nsong s\nseed 0x1\ndifficulty expert\nppq 480\ntempo 0 120.0\n\
        hold 1920 1 any d2 dur=1920 path=d2>g2\nguard 2880 2 L f3 shield=R\n";
    let c = Chart::parse(text).unwrap();
    for c in [c.clone(), c.mirrored()] {
        let (score, max) = bot(&c);
        assert_eq!(score, max, "{}", c.to_text());
    }
}

#[test]
fn one_hand_is_valid_and_only_asks_for_reachable_shots_of_that_hand() {
    for c in charts(2_000, 0x5EED_0004) {
        for (hand, kind) in [(Hand::Left, NoteKind::Left), (Hand::Right, NoteKind::Right)] {
            let o = c.one_handed(hand);
            o.validate().unwrap_or_else(|e| panic!("{hand:?} {e:?}\n{}", c.to_text()));
            written_as_played(&o);
            assert_eq!(o.obstacles, c.obstacles);
            // Every mine stays; every other note is a kept original, on the
            // same tick, played by `hand`, and never a twin.
            assert_eq!(o.notes.iter().filter(|n| n.kind == NoteKind::Mine).count(), c.notes.iter().filter(|n| n.kind == NoteKind::Mine).count());
            for n in &o.notes {
                let orig = c.notes.iter().find(|p| p.id == n.id).expect("an original note");
                assert_eq!((n.tick, n.row == orig.row || matches!(orig.shape, Shape::Twin { .. })), (orig.tick, true));
                assert!(n.kind == NoteKind::Mine || n.kind == kind, "{n:?}");
                assert!(!matches!(n.shape, Shape::Twin { .. }), "{n:?}");
            }
            let shots: Vec<&Note> = o.notes.iter().filter(|n| n.kind != NoteKind::Mine).collect();
            assert!(!shots.is_empty() || c.notes.iter().all(|n| n.kind == NoteKind::Mine), "1 HAND kept no shot\n{}", c.to_text());
            for w in shots.windows(2) {
                assert!(one_hand_reaches(w[0], w[1], &o.tempo, o.difficulty), "{hand:?} {:?} then {:?}\n{}", w[0], w[1], c.to_text());
            }
            // The flawless bot plays it with that hand alone, to full marks.
            let judge = Judge::new(&o, RATE, Arena::default());
            assert!(autoplay::inputs(&judge).iter().all(|i| i.hand == hand), "{hand:?}\n{}", c.to_text());
            let (score, max) = bot(&o);
            assert_eq!(score, max, "{hand:?}\n{}", o.to_text());
        }
    }
}
