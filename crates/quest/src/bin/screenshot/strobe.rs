//! Photosensitivity of the light that play adds: hits, muzzle flashes,
//! bursts, Overdrive, the boss and the sky. Every picture is compared with
//! the land alone at the same moment, as bright blocks gliding by are no
//! flash; the land's own light is `flashes`' to measure. A good bot plays the last bars of every song on Expert, and
//! the pictures are read as WCAG 2.3.1 asks: no more than three flashes in
//! any second, general or saturated red, over a quarter of any ten degrees.
//!
//! `STROBE="glasswork hard 64 8"` looks at that song, difficulty, first beat
//! and number of bars instead, `STROBE=glasswork` at that song's usual bars.
//! `STROBE_SAVE=1` writes the pictures as well.
use super::store::{flat, Lens};
use super::*;
use pulsefire::harness::{BotStyle, STEP};

/// Every second frame of the game's 90 a second.
const EVERY: usize = 2;
const SECOND: usize = 45;
const SIZE: usize = 400;
/// Half the height of the picture, as a tangent.
const TAN: f32 = 0.9;
/// Pixels on a side of a cell, two degrees in the middle of the view. A cell
/// is judged by its mean, so the land's texture gliding by is no flash.
const CELL: usize = 8;
const CELLS: usize = SIZE / CELL;
/// Cells in ten degrees, and how many of their square may flash too often.
const FIELD: usize = 5;
const MOST_CELLS: usize = FIELD * FIELD / 4;
/// Three flashes are six changes, up and down in turn. A seventh is one too many.
const CHANGES: usize = 6;
/// Pictures within which cells count as changing together, about 90 ms.
const TOGETHER: usize = 4;

/// Follows one value of one cell and tells when it has changed by `step`
/// against its last change.
#[derive(Clone, Copy, Default)]
struct Swing {
    low: f32,
    high: f32,
    /// The direction of the last change: 1, -1, or 0 before the first.
    way: i8,
}

impl Swing {
    /// 1 or -1 where the value has gone up or down by a whole step.
    fn see(&mut self, n: usize, v: f32, step: f32) -> i8 {
        if n == 0 {
            (self.low, self.high) = (v, v);
        }
        (self.low, self.high) = (self.low.min(v), self.high.max(v));
        let up = self.way <= 0 && v - self.low >= step;
        let down = self.way >= 0 && self.high - v >= step;
        if !up && !down {
            return 0;
        }
        self.way = if up { 1 } else { -1 };
        (self.low, self.high) = (v, v);
        self.way
    }
}

/// One square of ten degrees: the direction it last changed and when, in the
/// last second. It changes when more than a quarter of it goes one way at
/// once, over what goes the other way: bright and dark blocks of the land
/// passing by change as many cells up as down.
#[derive(Clone, Default)]
struct Field {
    way: i32,
    at: Vec<usize>,
}

/// The most changes any square had in a second.
#[derive(Clone, Copy, Default, Debug)]
struct Worst {
    changes: usize,
    n: usize,
    at: (usize, usize),
}

#[derive(Default)]
struct Eye {
    cells: Vec<Swing>,
    /// The cells' changes in the last `TOGETHER` pictures.
    ways: std::collections::VecDeque<Vec<i8>>,
    fields: Vec<Field>,
    worst: Worst,
}

impl Eye {
    fn see(&mut self, n: usize, values: &[f32], step: f32) {
        self.cells.resize(CELLS * CELLS, Swing::default());
        let across = CELLS - FIELD + 1;
        self.fields.resize(across * across, Field::default());
        self.ways.push_back(self.cells.iter_mut().zip(values).map(|(c, &v)| c.see(n, v, step)).collect());
        if self.ways.len() > TOGETHER {
            self.ways.pop_front();
        }
        let net: Vec<i32> = (0..CELLS * CELLS).map(|i| self.ways.iter().map(|w| i32::from(w[i])).sum::<i32>().signum()).collect();
        for (i, f) in self.fields.iter_mut().enumerate() {
            let (x, y) = (i % across, i / across);
            let sum: i32 = (y..y + FIELD).map(|y| net[y * CELLS + x..][..FIELD].iter().sum::<i32>()).sum();
            if sum.unsigned_abs() as usize > MOST_CELLS && sum.signum() != f.way {
                f.way = sum.signum();
                f.at.push(n);
            }
            f.at.retain(|&a| a + SECOND > n);
            if f.at.len() > self.worst.changes {
                self.worst = Worst { changes: f.at.len(), n, at: (x, y) };
            }
        }
    }
}

#[derive(Default)]
struct Meter {
    n: usize,
    general: Eye,
    red: Eye,
}

impl Meter {
    /// Takes one picture and its land alone, `SIZE` square, four bytes a pixel.
    fn see(&mut self, data: &[u8], land: &[u8], linear: &[f32; 256]) {
        let ([light, red], [land_light, land_red]) = (Self::cells(data, linear), Self::cells(land, linear));
        let added = |a: Vec<f32>, b: Vec<f32>| a.iter().zip(&b).map(|(a, b)| a - b).collect::<Vec<_>>();
        self.general.see(self.n, &added(light, land_light), 0.1);
        self.red.see(self.n, &added(red, land_red), 20.0);
        self.n += 1;
    }

    /// Light and redness of every cell.
    fn cells(data: &[u8], linear: &[f32; 256]) -> [Vec<f32>; 2] {
        let mut sum = vec![[0.0f32; 3]; CELLS * CELLS];
        for (i, px) in data[..SIZE * SIZE * 4].chunks_exact(4).enumerate() {
            let s = &mut sum[i / SIZE / CELL * CELLS + i % SIZE / CELL];
            (0..3).for_each(|c| s[c] += linear[px[c] as usize]);
        }
        let mean = sum.iter().map(|s| s.map(|v| v / (CELL * CELL) as f32));
        let light: Vec<f32> = mean.clone().map(|[r, g, b]| 0.2126 * r + 0.7152 * g + 0.0722 * b).collect();
        // Saturated red as the guideline's tools measure it: the redness
        // is (R - G - B) x 320, and 20 apart is a change.
        let red: Vec<f32> = mean.map(|[r, g, b]| if r >= 0.8 * (r + g + b) { (r - g - b).max(0.0) * 320.0 } else { 0.0 }).collect();
        [light, red]
    }
}

pub(super) fn measure(cam: &mut Camera, out: &Path) {
    let linear: [f32; 256] = std::array::from_fn(|c| (c as f32 / 255.0).powf(2.2));
    let asked = std::env::var("STROBE").ok().filter(|s| !s.is_empty());
    let save = std::env::var_os("STROBE_SAVE").is_some();
    let songs = pulsefire_game::catalogue::songs();
    let takes: Vec<(String, Difficulty, f64, f64)> = match &asked {
        Some(what) if what.contains(' ') => {
            let w: Vec<_> = what.split_whitespace().collect();
            let [id, diff, beat, bars] = w[..] else { panic!("STROBE={what}: want SONG DIFFICULTY BEAT BARS") };
            let diff = Difficulty::ALL.into_iter().find(|d| format!("{d:?}").eq_ignore_ascii_case(diff)).expect("a difficulty");
            vec![(id.into(), diff, beat.parse().expect("a beat"), bars.parse().expect("bars"))]
        }
        _ => pulsefire_audio::song::CATALOGUE
            .iter()
            // The tutorial has no difficulties.
            .filter(|s| songs.iter().any(|m| m.id == s.id && !m.tutorial))
            .filter(|s| asked.as_ref().is_none_or(|a| a == s.id))
            .map(|s| {
                let last = s.sections.iter().rposition(|s| s.0 == pulsefire_audio::song::Section::Drop).expect("a drop");
                let end: u32 = s.sections[..=last].iter().map(|s| s.1).sum();
                (s.id.into(), Difficulty::Expert, f64::from(end.saturating_sub(4)) * 4.0, 4.0)
            })
            .collect(),
    };
    let lens = Lens::new([SIZE as u32; 2], TAN, 0.0);
    let mut bad = Vec::new();
    flat(cam, [SIZE as u32; 2], |cam| {
        for (id, diff, beat, bars) in &takes {
            let t0 = std::time::Instant::now();
            let mut d = Driver::new(every_song_open());
            d.style = BotStyle { jitter_ms: 8.0, aim_deg: 0.5, hold_lag_ms: 20.0, hold_onset_ms: 60.0, bias_deg: 0.0, bias_ms: 0.0, aim_ahead_ms: 220.0, glides: true, ..BotStyle::human(5) };
            let mut d = start_in(d, id, *diff);
            let tempo = Song::generate(find(id).expect("song")).chart(*diff).tempo;
            let frame = |beat: f64| tempo.tick_to_frame((beat * f64::from(pulsefire_core::tempo::PPQ)) as u64, RATE);
            let (from, to) = (frame(*beat), frame(beat + bars * 4.0));
            let at = |d: &Driver| d.app.running().map(|(.., f)| f);
            d.bot_until(90 * 400, |d| at(d).is_some_and(|f| f + STEP >= from) || d.screen() == Screen::Results);
            let mut meter = Meter::default();
            let played = t0.elapsed().as_secs_f32();
            let mut n = 0;
            while at(&d).is_some_and(|f| f + STEP < to) && d.screen() == Screen::Playing {
                d.bot_step();
                if n % EVERY == 0 {
                    let mut land = Vec::new();
                    let mut bare = Scene::default();
                    bare.ground = d.scene.ground.clone();
                    cam.render(&bare, &lens.views(d.eye()), CLEAR, Some(|data: &[u8]| land.extend_from_slice(&data[..SIZE * SIZE * 4])));
                    cam.render(&d.scene, &lens.views(d.eye()), CLEAR, Some(|data: &[u8]| {
                        meter.see(data, &land, &linear);
                        if save {
                            let rgb: Vec<u8> = data[..SIZE * SIZE * 4].chunks_exact(SIZE * 4).flat_map(|row| std::iter::once(0).chain(row.iter().copied())).collect();
                            write_png(&out.join(format!("strobe-{id}-{:04}.png", n / EVERY)), [SIZE as u32; 2], 4, &rgb);
                        }
                    }));
                }
                n += 1;
            }
            assert!(meter.n > SECOND, "{id}: the run ended before its last bars");
            let tell = |w: Worst| format!("{} changes in the worst second (cell {:?}, picture {})", w.changes, w.at, w.n);
            let (light, red) = (meter.general.worst, meter.red.worst);
            println!("strobe {id} {diff:?}: {} pictures, {played:.0} s to get there. Light: {}. Red: {}", meter.n, tell(light), tell(red));
            if light.changes.max(red.changes) > CHANGES {
                bad.push(id.clone());
            }
        }
    });
    assert!(bad.is_empty(), "more than three large flashes in a second in {bad:?}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of a picture whose middle flashes `hz` times, `side` pixels wide.
    fn film(hz: usize, side: usize, colour: [u8; 4]) -> Meter {
        let linear: [f32; 256] = std::array::from_fn(|c| (c as f32 / 255.0).powf(2.2));
        let mut meter = Meter::default();
        let land = [20, 20, 20, 255].repeat(SIZE * SIZE);
        for n in 0..SECOND {
            let lit = n * hz * 2 / SECOND % 2 == 1;
            let mut data = [20, 20, 20, 255].repeat(SIZE * SIZE);
            for y in 0..side {
                for x in 0..side {
                    data[((y + 160) * SIZE + x + 160) * 4..][..4].copy_from_slice(&if lit { colour } else { [20, 20, 20, 255] });
                }
            }
            meter.see(&data, &land, &linear);
        }
        meter
    }

    #[test]
    fn only_large_and_quick_flashes_are_over_the_limit() {
        let white = [255, 255, 255, 255];
        let light = |hz, side| film(hz, side, white).general.worst.changes;
        assert!(light(5, 40) > CHANGES, "{}", light(5, 40));
        assert!((1..=CHANGES).contains(&light(3, 40)), "{}", light(3, 40));
        assert_eq!(light(5, 16), 0);
        // Red is dark for its danger: too faint to count as light.
        let red = film(5, 40, [150, 0, 0, 255]);
        assert!(red.red.worst.changes > CHANGES && red.general.worst.changes == 0);
    }
}
