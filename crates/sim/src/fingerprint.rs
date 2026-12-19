//! `pulsefire-sim fingerprint` — one line per chart and way of playing it,
//! with a hash of everything a saved run depends on: the chart's text, its
//! obstacles, every judged shot to the bit, and the score.
//!
//! CI prints it on x86-64 with glibc and on arm64 with musl, whose maths
//! library is not glibc's (nor is the headset's), and compares the two. Any
//! difference means a replay or a shared score could be refused elsewhere.

use super::{per_song, RATE};
use pulsefire_audio::song::Song;
use pulsefire_core::chart::{Difficulty, Hand};
use pulsefire_core::judge::Arena;
use pulsefire_core::obstacle::Level;
use pulsefire_sim::{play_in, Bot, Playthrough};
use std::fmt::Write;

/// FNV-1a: short, and the same everywhere.
struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Hash(0xcbf2_9ce4_8422_2325)
    }

    fn bytes(mut self, bytes: &[u8]) -> Self {
        for b in bytes {
            self.0 = (self.0 ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
        self
    }

    fn debug(self, value: &impl std::fmt::Debug) -> Self {
        // `Debug` prints the shortest digits that read back as the same float,
        // so it tells any two apart, and it covers fields added later.
        self.bytes(format!("{value:?}").as_bytes())
    }
}

/// Ways to play that take different paths through the judge.
fn arenas() -> [(&'static str, Arena); 3] {
    let plain = Arena::default();
    [
        ("stand", Arena { obstacles: Level::Full, ..plain }),
        ("sit", Arena { obstacles: Level::Low, seated: true, head: pulsefire_core::geom::v3(0.07, 1.17, -0.03), speed_pct: 115, ..plain }),
        ("assist", Arena { assist: true, lean: Some(Hand::Left), speed_pct: 90, ..plain }),
    ]
}

fn run_line(p: &Playthrough) -> String {
    let judged = Hash::new().debug(&p.outcomes).0;
    let replay = Hash::new().bytes(&p.replay.to_bytes()).0;
    format!("judged {judged:016x} replay {replay:016x} score {}", p.score.score)
}

pub fn lines() -> String {
    per_song(|spec| {
        let song = Song::generate(spec);
        let mut out = String::new();
        for d in Difficulty::ALL {
            let chart = pulsefire_game::authored::chart(&song, d).chart;
            let id = format!("{}-{}", spec.id, d.name());
            let _ = writeln!(out, "{id} chart {} LV {}", chart.hash_hex(), pulsefire_core::rating::rate(&chart).level());
            for (name, arena) in arenas() {
                let judge = pulsefire_core::judge::Judge::new(&chart, RATE, arena);
                let list = judge.obstacles().list();
                // A slug is shot at wherever it is in its flight.
                let flights: Vec<_> = list.iter().flat_map(|o| (0..8).map(|k| o.slug_at(o.frame - k * i64::from(RATE) / 4, RATE))).collect();
                let _ = writeln!(out, "{id} {name} obstacles {} {:016x}", list.len(), Hash::new().debug(&list).debug(&flights).0);
                for (bot, b) in [("good", Bot::GOOD), ("novice", Bot::NOVICE)] {
                    let _ = writeln!(out, "{id} {name} {bot} {}", run_line(&play_in(&chart, b, RATE, 90, 6, arena)));
                }
            }
        }
        out
    })
    .concat()
}
