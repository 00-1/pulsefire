//! Every chart `validate` accepts must be written as played: `parse` reads
//! its canonical text back to the same chart, the same text and the same
//! hash. Charts built in code (generators, modifiers, the tutorial) are
//! hashed into scores and replays by that text, so a chart that passes
//! `validate` but reads back as another one, or not at all, gives a record
//! or replay that no longer matches what was played.

use pulsefire_core::chart::{Chart, ChartError, Difficulty, Hand, Note, NoteKind, Shape, COLUMNS, MAX_PATH};
use pulsefire_core::obstacle::Kind;
use pulsefire_core::tempo::{TempoChange, TempoMap};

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
    /// A float in `lo..=hi` with an awkward binary expansion.
    fn float(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.below(1 << 24) as f32 / (1 << 24) as f32)
    }
}

fn row(r: &mut Rng) -> f32 {
    match r.below(3) {
        0 => 1.0 + r.below(7) as f32 * 0.5,
        1 => r.float(1.0, 4.0),
        _ => r.pick(&[1.0, 4.0, 1.1, 3.999_999, 2.333_333_3]),
    }
}

fn col(r: &mut Rng) -> u8 {
    r.below(u64::from(COLUMNS)) as u8
}

fn dir(r: &mut Rng) -> (f32, f32) {
    const D: [f32; 6] = [-1.0, -0.5, -0.0, 0.0, 0.25, 1.0];
    (r.pick(&D), r.pick(&D))
}

fn shape(r: &mut Rng, head: (u8, f32)) -> Shape {
    match r.below(8) {
        0 | 1 => Shape::Tap,
        2 => Shape::Twin { col2: col(r), row2: row(r) },
        3 => {
            let mut path = [(0.0, 0.0); MAX_PATH];
            let len = 1 + r.below(MAX_PATH as u64) as u8;
            path[0] = (f32::from(head.0), head.1);
            for p in &mut path[1..usize::from(len)] {
                *p = (f32::from(col(r)), row(r));
            }
            Shape::Hold { dur: 1 + r.below(4000), path, len }
        }
        4 => Shape::Burst { n: 2 + r.below(7) as u8, step: r.pick(&[120, 160, 240, 480]), dir: dir(r) },
        5 => Shape::Armour { n: 1 + r.below(3) as u8, step: r.pick(&[240, 480, 960]) },
        6 => Shape::Split { step: r.pick(&[120, 240, 480]), dir: dir(r) },
        _ => Shape::Guard { side: r.pick(&[Hand::Left, Hand::Right]) },
    }
}

/// A random chart in the shape every generator makes. It may not validate.
fn chart(r: &mut Rng) -> Chart {
    let mut tempo = vec![TempoChange { tick: 0, bpm_milli: 30_000 + r.below(270_000) as u32 }];
    if r.below(2) == 0 {
        tempo.push(TempoChange { tick: 1 + r.below(20_000), bpm_milli: 30_000 + r.below(270_000) as u32 });
    }
    let mut notes = Vec::new();
    let mut tick = r.below(2000);
    for id in 1..=(1 + r.below(24)) as u32 {
        tick += r.below(600);
        let kind = r.pick(&[NoteKind::Any, NoteKind::Left, NoteKind::Right, NoteKind::Mine]);
        let head = (col(r), row(r));
        let (kind, shape) = match (kind, shape(r, head)) {
            (NoteKind::Mine, _) => (NoteKind::Mine, Shape::Tap),
            (_, s @ Shape::Twin { .. }) => (NoteKind::Any, s),
            ks => ks,
        };
        notes.push(Note { id: 1 + r.below(3) as u32 * 1000 + id, tick, kind, col: head.0, row: head.1, shape });
    }
    let mut obstacles = Vec::new();
    let mut at = 0;
    for _ in 0..r.below(4) {
        at += 480 * (1 + r.below(8));
        obstacles.push((at, r.pick(&[Kind::WallLeft, Kind::WallRight, Kind::Beam])));
    }
    Chart {
        song: "props".into(),
        title: r.pick(&["Props", "Ember Relay", "x", "Tin Carousel 2", "Ünïcødé ✦ title"]).into(),
        difficulty: r.pick(&Difficulty::ALL),
        seed: r.next(),
        tempo: TempoMap::new(&tempo).expect("tempo"),
        lead: (r.below(2) == 0).then(|| r.float(0.01, 60.0)),
        windows_ms: (r.below(2) == 0).then(|| (1 + r.below(100) as u32, 1 + r.below(300) as u32, 1 + r.below(10_000) as u32)),
        radius: (r.below(2) == 0).then(|| r.float(0.01, 10.0)),
        notes,
        obstacles,
    }
}

/// One way a chart built in code can stray from what its text can say.
fn twist(r: &mut Rng, c: &mut Chart, which: u64) -> (&'static str, ChartError) {
    let id = |n: &Note| n.id;
    let i = r.below(c.notes.len() as u64) as usize;
    let n = &mut c.notes[i];
    match which {
        0 => {
            c.obstacles.push((c.obstacles.last().map_or(480, |o| o.0 + 480), Kind::Slug { az: 10, el: -5 }));
            ("a slug among the placed obstacles", ChartError::Unwritable("slug"))
        }
        1 => {
            let mut path = [(0.0, 0.0); MAX_PATH];
            path[0] = (f32::from((n.col + 1) % COLUMNS), n.row);
            path[1] = (f32::from(n.col), n.row);
            n.kind = NoteKind::Any;
            n.shape = Shape::Hold { dur: 480, path, len: r.pick(&[1, 2]) };
            ("a hold whose path does not start on its own cell", ChartError::ShapeRange { id: id(n) })
        }
        2 => {
            let mut path = [(0.0, 0.0); MAX_PATH];
            path[0] = (f32::from(n.col), n.row);
            path[1] = (2.5, 2.0);
            n.kind = NoteKind::Any;
            n.shape = Shape::Hold { dur: 480, path, len: 2 };
            ("a hold path through a half column", ChartError::CellRange { id: id(n) })
        }
        3 => {
            n.kind = NoteKind::Mine;
            n.shape = r.pick(&[Shape::Guard { side: Hand::Left }, Shape::Armour { n: 1, step: 480 }, Shape::Twin { col2: 1, row2: 2.0 }]);
            ("a mine with a shape", ChartError::ShapeRange { id: id(n) })
        }
        4 => {
            n.kind = r.pick(&[NoteKind::Left, NoteKind::Right]);
            n.shape = Shape::Twin { col2: 1, row2: 2.0 };
            ("a twin for one hand", ChartError::ShapeRange { id: id(n) })
        }
        5 => {
            c.song = r.pick(&["", " lead", "trail ", "a#b", "two\nlines", "tab\there"]).into();
            let e = if c.song.is_empty() { ChartError::Missing("song") } else { ChartError::Unwritable("song") };
            ("a song id the text cannot hold", e)
        }
        _ => {
            c.title = r.pick(&[" lead", "trail ", "No. #1", "two\nlines", "\r"]).into();
            ("a title the text cannot hold", ChartError::Unwritable("title"))
        }
    }
}

const TWISTS: u64 = 7;

/// Same chart, field by field (hold paths only up to their length).
fn same(a: &Chart, b: &Chart) -> bool {
    let notes = a.notes.len() == b.notes.len()
        && a.notes.iter().zip(&b.notes).all(|(x, y)| match (x.shape, y.shape) {
            (Shape::Hold { dur, path, len }, Shape::Hold { dur: d2, path: p2, len: l2 }) => {
                (x.id, x.tick, x.kind, x.col, x.row, dur, len) == (y.id, y.tick, y.kind, y.col, y.row, d2, l2) && path[..usize::from(len)] == p2[..usize::from(l2)]
            }
            _ => x == y,
        });
    notes
        && (&a.song, &a.title, a.difficulty, a.seed, a.lead, a.windows_ms, a.radius, &a.obstacles)
            == (&b.song, &b.title, b.difficulty, b.seed, b.lead, b.windows_ms, b.radius, &b.obstacles)
        && a.tempo.changes().eq(b.tempo.changes())
}

/// `Ok` when `c` is refused or written as played; otherwise what went wrong.
fn round_trip(c: &Chart) -> Result<(), String> {
    if c.validate().is_err() {
        return Ok(());
    }
    let text = c.to_text();
    let back = Chart::parse(&text).map_err(|e| format!("parse: {e:?}\n{text}"))?;
    if !same(&back, c) || back.to_text() != text || back.hash() != c.hash() {
        return Err(format!("reads back as another chart\n{text}---\n{}", back.to_text()));
    }
    Ok(())
}

#[test]
fn every_valid_chart_is_written_as_played() {
    let mut r = Rng(0x5EED_7E47);
    let mut valid = 0;
    for _ in 0..5_000 {
        let c = chart(&mut r);
        valid += usize::from(c.validate().is_ok());
        round_trip(&c).unwrap_or_else(|e| panic!("{e}"));
    }
    // The generator is no use if `validate` refuses nearly all it makes.
    assert!(valid > 1_000, "only {valid} of 5000 random charts validate");
}

#[test]
fn what_the_text_cannot_say_is_refused_by_validate() {
    let mut r = Rng(0x5EED_7E48);
    let mut seen = [0usize; TWISTS as usize];
    for k in 0..7_000u64 {
        let mut c = chart(&mut r);
        if c.validate().is_err() {
            continue;
        }
        let which = k % TWISTS;
        let (what, want) = twist(&mut r, &mut c, which);
        seen[which as usize] += 1;
        assert_eq!(c.validate(), Err(want), "{what}\n{}", c.to_text());
        round_trip(&c).unwrap_or_else(|e| panic!("{what}: {e}"));
    }
    assert!(seen.iter().all(|&n| n > 100), "{seen:?}");
}
