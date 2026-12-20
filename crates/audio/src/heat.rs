//! Layers the multiplier adds to a song (GAME_DESIGN §8): x2 fuller drums,
//! x4 an arpeggio, x8 the tune doubled an octave up (down where that is shrill) under a high pad, and
//! Overdrive a galloping pulse on the chord.
//!
//! They are extra events beside the song's own schedule, so charts and the
//! plain mix never depend on them. The mixer starts an event only while the
//! player's heat is at least its `layer`, and fades a layer that is lost.
//! Verses and drops only: intros, builds and breaks keep their contrast.

use crate::mixer::FrameEvent;
use crate::song::{touch::touch, Section, Song, BAR, BEAT, S16};
use crate::synth::{midi_to_hz, Instr, Patch};
use std::collections::BTreeSet;

/// Layers there are; heat runs from 0 (plain song) to this.
pub const LAYERS: usize = 4;
/// The heat of Overdrive: every layer.
pub const OVERDRIVE: u8 = LAYERS as u8;

/// The heat of a multiplier of 1, 2, 4 or 8.
pub fn for_multiplier(multiplier: u32) -> u8 {
    multiplier.max(1).ilog2().min(3) as u8
}

/// Quietest velocity a tune note has; arps on the same voice are below it.
const TUNE_VEL: f32 = 0.52;
/// Highest note the x8 layer doubles the tune with.
const TOP: u8 = 96;

struct LayerNote {
    layer: u8,
    tick: u64,
    instr: Instr,
    note: u8,
    vel: f32,
    len: u64,
    pan: f32,
}

fn notes(song: &Song) -> Vec<LayerNote> {
    let spec = &song.spec;
    let ticks = |i: Instr| -> BTreeSet<u64> { song.events.iter().filter(|e| e.instr == i).map(|e| e.tick).collect() };
    let (hats, open_hats) = (ticks(Instr::Hat), ticks(Instr::OpenHat));
    // The backbeat's other voice doubles it.
    let (clap, clap_vel) = if spec.snare == Instr::Clap { (Instr::Snare, 0.36) } else { (Instr::Clap, 0.95) };
    // A voice for the arpeggio that the song's lead and its own arps leave free.
    let (arp, arp_vel) = if spec.lead == Instr::Bell { (Instr::Pulse, 0.85) } else { (Instr::Bell, 0.40) };
    // Moth Parade's drops have a pluck replying to the tune: the arpeggio stands
    // back for it, or the two would cover the hits.
    let arp_vel = if spec.id == "moth-parade" { 0.8 * arp_vel } else { arp_vel };
    let up = spec.lead_root() - spec.root;

    // The added hats change sides every other place they can have.
    let side = |tick: u64, every: u64| if tick / every / 2 % 2 == 0 { 0.45 } else { -0.45 };
    let mut out = Vec::new();
    let mut push = |layer, tick, instr, note, vel, len, pan| out.push(LayerNote { layer, tick, instr, note, vel, len, pan });
    let hot = |s: Section| matches!(s, Section::Verse | Section::Drop);
    for (b, _) in song.bar_sections.iter().enumerate().filter(|(_, &s)| hot(s)) {
        let t0 = b as u64 * BAR;
        for st in (0..BAR / S16).filter(|&st| spec.feel.has_step(st)) {
            let tick = t0 + st * S16;
            if !hats.contains(&tick) {
                push(1, tick, Instr::Hat, 0, 0.72, S16, side(tick, S16));
            }
            if st % 4 == 2 && !open_hats.contains(&tick) {
                push(1, tick, Instr::OpenHat, 0, 0.6, S16, side(tick, BEAT));
            }
        }
        // Down the chord from its octave, two notes to a beat.
        let c = song.bar_chords[b];
        for i in 0..BAR / (BEAT / 2) {
            let n = [c[0] + 12, c[2], c[1], c[2]][i as usize % 4] + up;
            // The off-beats lead: hits and drums own the beats. They change
            // sides each bar, or the song would lean to theirs.
            let vel = if i % 2 == 0 { 0.75 * arp_vel } else { arp_vel };
            push(2, t0 + i * BEAT / 2, arp, n, vel, BEAT / 4, if (i + b as u64) % 2 == 0 { 0.5 } else { -0.5 });
        }
        // Overdrive: two short and a long on every beat, root and fifth.
        let triple = spec.feel == crate::song::Feel::Triple;
        for (i, st) in (0..BAR / S16).filter(|&st| spec.feel.has_step(st) && (triple || st % 4 != 1)).enumerate() {
            // The root, with the fifth on every third note.
            let n = c[if i % 3 == 2 { 2 } else { 0 }] + up;
            push(4, t0 + st * S16, Instr::Pulse, n, 0.42, S16, 0.0);
        }
        for (i, n) in c.into_iter().enumerate() {
            push(3, t0, Instr::Pad, n + up.min(24) + 12, 0.45, BAR, [-0.6, 0.0, 0.6][i]);
        }
    }
    for e in song.events.iter().filter(|e| hot(e.section) && e.instr == spec.snare && e.salience == 2) {
        push(1, e.tick, clap, 0, clap_vel, S16, 0.0);
    }
    for e in song.lead_notes().into_values().filter(|e| hot(e.section) && e.vel > TUNE_VEL) {
        // An octave up, where it is heard, or down where that would be shrill.
        let up = e.sounding() + 12 + song.key_lift_at(e.tick) <= TOP;
        push(3, e.tick, e.instr, if up { e.sounding() + 12 } else { e.sounding() - 12 }, e.vel * if up { 0.36 } else { 0.55 }, e.len, 0.0);
    }
    let climb = song.last_drop_tick().unwrap_or(u64::MAX);
    for n in out.iter_mut().filter(|n| n.tick >= climb && n.note != 0) {
        n.note += spec.key_lift;
    }
    out
}

/// The song's own events and its layers in one schedule, by frame.
/// Allocates: call off the audio thread.
pub fn schedule(song: &Song, rate: u32) -> Vec<FrameEvent> {
    let mut all = song.compile(rate);
    all.extend(notes(song).into_iter().enumerate().map(|(i, n)| {
        let start = song.tempo.tick_to_seconds(n.tick);
        FrameEvent {
            frame: song.tempo.tick_to_frame(n.tick, rate),
            patch: Patch::Instr(n.instr),
            freq: midi_to_hz(f32::from(n.note)),
            // Hats and arps drift like the song's own.
            vel: if n.layer == 2 || matches!(n.instr, Instr::Hat | Instr::OpenHat) { n.vel * touch(song.spec.seed, n.instr, n.tick) } else { n.vel },
            gate: (song.tempo.tick_to_seconds(n.tick + n.len) - start) as f32,
            pan: n.pan,
            var: (i * 37 % 100) as f32 / 100.0,
            layer: n.layer,
        }
    }));
    // Stable: the song's own events keep their order and come first.
    all.sort_by_key(|e| e.frame);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::Mixer;
    use crate::queue::SfxQueue;
    use crate::song::CATALOGUE;
    use std::sync::Arc;

    const RATE: u32 = 48_000;

    fn mixer(song: &Song, events: Vec<FrameEvent>, heat: u8) -> Mixer {
        let mut m = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        m.load(Arc::from(events), 0);
        m.set_delay(song.delay_secs());
        m.set_playing(true);
        m.controls().set_heat(heat);
        m
    }

    /// The start of the song's last drop, its fullest part.
    fn last_drop(song: &Song) -> i64 {
        let bar = (1..song.bars as usize).rev().find(|&b| song.bar_sections[b] == Section::Drop && song.bar_sections[b - 1] != Section::Drop);
        song.tempo.tick_to_frame(bar.unwrap() as u64 * BAR, RATE)
    }

    #[test]
    fn layers_leave_the_songs_own_events_alone_and_stay_in_key() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let all = schedule(&song, RATE);
            let own: Vec<FrameEvent> = all.iter().filter(|e| e.layer == 0).copied().collect();
            assert_eq!(own, song.compile(RATE), "{}", spec.id);
            let key: Vec<u8> = (0..7).map(|d| spec.scale.note(spec.root, d) % 12).collect();
            let mut seen = [0; LAYERS + 1];
            for n in notes(&song) {
                seen[n.layer as usize] += 1;
                let bar = (n.tick / BAR) as usize;
                assert!(matches!(song.bar_sections[bar], Section::Verse | Section::Drop), "{} bar {bar}", spec.id);
                assert!(!n.instr.mono(), "{}: would cut the song's bass", spec.id);
                if !matches!(n.instr, Instr::Hat | Instr::OpenHat | Instr::Clap | Instr::Snare) {
                    assert!(key.contains(&((n.note - song.key_lift_at(n.tick)) % 12)), "{} {:?} {}", spec.id, n.instr, n.note);
                    assert!((45..=96).contains(&n.note), "{} {:?} {}", spec.id, n.instr, n.note);
                }
            }
            assert!(seen[1..].iter().all(|&n| n > 20), "{}: {seen:?}", spec.id);
        }
    }

    #[test]
    fn a_cold_song_sounds_exactly_as_without_layers() {
        let song = Song::generate(CATALOGUE[2]);
        let from = last_drop(&song);
        let (mut a, mut b) = (mixer(&song, song.compile(RATE), 0), mixer(&song, schedule(&song, RATE), 0));
        let (mut x, mut y) = (vec![0.0; 2 * 48_000], vec![0.0; 2 * 48_000]);
        for m in [&mut a, &mut b] {
            m.seek(from);
        }
        for (x, y) in x.chunks_mut(384).zip(y.chunks_mut(384)) {
            a.render(x);
            b.render(y);
        }
        assert_eq!(x, y);
    }

    #[test]
    fn the_fullest_drops_do_not_run_out_of_voices() {
        let check = |spec: crate::song::SongSpec| {
            let song = Song::generate(spec);
            let steals = |heat| {
                let mut m = mixer(&song, schedule(&song, RATE), heat);
                m.seek(last_drop(&song) + i64::from(RATE) * 14);
                let mut buf = vec![0.0; 2 * 480];
                for _ in 0..600 {
                    m.render(&mut buf);
                }
                m.stats.music_steals
            };
            assert_eq!(steals(LAYERS as u8), steals(0), "{}", spec.id);
        };
        std::thread::scope(|s| {
            for part in CATALOGUE.chunks(5) {
                s.spawn(move || part.iter().for_each(|&spec| check(spec)));
            }
        });
    }

    #[test]
    fn multipliers_map_to_heat() {
        assert_eq!([0, 1, 2, 4, 8, 16].map(for_multiplier), [0, 0, 1, 2, 3, 3]);
    }
}
