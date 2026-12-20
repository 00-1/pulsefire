//! How a song's tune changes as it comes back, and how the song ends on it.
//!
//! A drop is four-bar phrases of one hook. Played the same way each time it
//! wears out, so every phrase takes a turn of its own: a leap of an octave
//! by some bars or half of one,
//! a second voice that answers, grace notes into the long gaps, an echo after
//! the held notes. None of it
//! moves, adds or removes a note the charts know of: targets follow the plain
//! tune, octaves and levels are left to the mixer, and the added notes
//! ([`Song::extras`]) are not among the song's `events`.

use super::{Feel, Hook, SeqEvent, Song, SongSpec, BAR, S16};
use super::Section::{self, *};
use crate::synth::Instr;

/// What one bar of the tune does beyond the plain hook.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Turn {
    /// Octaves up.
    pub octave: i8,
    /// Another voice has the tune; the lead only shadows it.
    pub answer: bool,
    /// Short notes lead into the ones after a gap.
    pub grace: bool,
    /// Held notes are struck once more, softly and an octave up.
    pub echo: bool,
    /// Octaves the end of the bar goes up besides, and the 16th step it
    /// starts at.
    pub tail: (i8, u8),
}

/// Level of the lead while another voice answers: the player's own hits,
/// which ring the same notes, stand in front of it.
const SHADOW: f32 = 0.3;
/// Level of a bar that leaps up: high notes carry further, and the peaks have
/// to leave room for the hits.
const LEAPT: f32 = 0.8;
/// Songs whose drops pluck a line of their own into the tune's gaps
/// (`copper.rs`, `parade.rs`, `undertow.rs`).
const LINES: [&str; 3] = ["copper-circuit", "moth-parade", "undertow"];
/// Highest note the tune leaps to: bells above it are shrill on the headset.
const TOP: u8 = 93;
/// The furthest a key climbs. Whether a tune leaps must not depend on its own.
const MOST_LIFT: u8 = 2;

impl Turn {
    /// Octaves up at 16th step `st`.
    pub fn octave_at(self, st: u64) -> i8 {
        self.octave + if st >= u64::from(self.tail.1) { self.tail.0 } else { 0 }
    }

    pub fn level_at(self, st: u64) -> f32 {
        match self {
            Turn { answer: true, .. } => SHADOW,
            _ if self.octave_at(st) > 0 => LEAPT,
            _ => 1.0,
        }
    }
}

/// The turn of bar `bar` of a section. `nth`: which section of its kind it is
/// from 0, and how many the song has.
pub(super) fn turn(spec: &SongSpec, sec: Section, bar: u32, nth: (u32, u32)) -> Turn {
    let plain = Turn::default();
    if spec.tutorial {
        return plain;
    }
    let (phrase, q) = (bar / 4, bar % 4);
    let tune = if sec == Verse { &spec.style.tune } else { &spec.style.hook };
    let room = spec.scale.note(spec.lead_root(), tune.span().1) + 12 + MOST_LIFT <= TOP;
    // Half of the phrase an octave over the other half.
    let leap = |late: bool| {
        let up = (q >= 2) == late;
        if room { i8::from(up) } else { -i8::from(!up) }
    };
    // The end of a bar leaps instead, back if the bar has leapt already.
    let tail = |octave: i8, from: u8| {
        let by = if octave != 0 { -octave } else if room { 1 } else { -1 };
        Turn { octave, tail: (by, from), ..plain }
    };
    let grace = Turn { grace: true, ..plain };
    // Songs whose drops have a line of their own in the tune's gaps need no echo.
    let echoes = !LINES.contains(&spec.id);
    let echo = Turn { echo: echoes, ..plain };
    // The second and fourth bars: the last one's run up the chord is already
    // an answer, so only the second changes voice.
    let answer = Turn { answer: q == 1, grace: q != 1, ..plain };
    // The voices trade bar for bar.
    let trade = |first: u32| Turn { answer: q % 2 == first, grace: q % 2 != first, ..plain };
    match sec {
        // A tune that comes round again is played with more, and a second
        // verse takes up where the first left off.
        Verse => [
            plain,
            grace,
            Turn { octave: leap(true), echo: q % 2 == 0, ..trade(1) },
            Turn { octave: leap(false), ..trade(0) },
        ][(phrase + 2 * nth.0) as usize % 4],
        // The last drop is the fullest, one between the others' mirror image.
        Drop if nth.0 + 1 == nth.1 && nth.1 > 1 => {
            let up = leap(phrase % 2 == 1);
            // It must not open by sinking where there is no room to leap.
            let open = up.max(0);
            [
                if open == 0 { Turn { echo: echoes, ..tail(0, 8) } } else { Turn { octave: open, ..plain } },
                Turn { octave: up, ..answer },
                Turn { grace: true, echo: echoes, ..tail(up, 8) },
                Turn { octave: up, ..trade(0) },
            ][phrase as usize % 4]
        }
        Drop if nth.0 > 0 => [
            Turn { octave: leap(false), ..echo },
            Turn { octave: leap(true), ..answer },
            trade(0),
            Turn { octave: leap(false), ..grace },
        ][phrase as usize % 4],
        Drop => [plain, answer, Turn { echo: echoes, ..tail(leap(true), 8) }, Turn { grace: true, echo: echoes, ..tail(0, 12) }][phrase as usize % 4],
        _ => plain,
    }
}

/// The voice that answers the lead.
fn answering(lead: Instr) -> Instr {
    if lead == Instr::Bell { Instr::Pulse } else { Instr::Bell }
}

/// Grace notes of a bar: (16th step, degree). One before each note that comes
/// after a gap, the next bar's first included, a step from it on the side the
/// tune comes from.
fn graces(hook: &Hook, bar: u32, feel: Feel) -> Vec<(u8, i32)> {
    let (notes, next) = (hook.0[bar as usize % 4], hook.0[(bar as usize + 1) % 4][0]);
    let to = notes.iter().skip(1).copied().chain([(16, next.1, 0)]);
    let before = |from: u8, to: u8| {
        let step = match to - from {
            4.. if feel.has_step(u64::from(to - 2)) => to - 2,
            3.. => to - 1,
            _ => return None,
        };
        feel.has_step(u64::from(step)).then_some(step)
    };
    notes.iter().zip(to).filter_map(|(a, b)| Some((before(a.0, b.0)?, b.1 + if a.1 < b.1 { -1 } else { 1 }))).collect()
}

/// Echoes of a bar: (16th step, degree). One after each note held for a
/// quarter or more, clear of a grace note into the next.
fn echoes(hook: &Hook, bar: u32, feel: Feel) -> Vec<(u8, i32)> {
    let notes = hook.0[bar as usize % 4];
    let to = notes.iter().skip(1).map(|n| n.0).chain([16]);
    notes.iter().zip(to).filter_map(|(a, to)| (to - a.0 >= 5).then(|| [3, 2, 4].into_iter().map(|s| a.0 + s).find(|&st| st + 2 < to && feel.has_step(u64::from(st))).map(|st| (st, a.1))).flatten()).collect()
}

impl Song {
    /// Notes only the mixer hears of, by tick: answers, graces and the hook
    /// once more as the song ends.
    pub(crate) fn extras(&self) -> Vec<SeqEvent> {
        let spec = &self.spec;
        let mut out = Vec::new();
        if spec.tutorial {
            return out;
        }
        let root = spec.lead_root();
        let drops = spec.sections.iter().filter(|s| s.0 == Drop).count() as u32;
        let verses = spec.sections.iter().filter(|s| s.0 == Verse).count() as u32;
        let (mut at, mut drop, mut verse) = (0, 0, 0);
        let mut push = |tick: u64, instr: Instr, d: i32, oct: i8, vel: f32, len: u64, section: Section| {
            let note = if instr == spec.bass { spec.scale.note(spec.root, d) } else { spec.scale.note(root, d) };
            out.push(SeqEvent { tick, instr, note, vel, len, section, salience: 0, octave: oct });
        };
        for &(sec, bars) in spec.sections {
            for b in 0..bars {
                let t0 = u64::from(at + b) * BAR;
                let t = turn(spec, sec, b, if sec == Verse { (verse, verses) } else { (drop, drops) });
                let tune = if sec == Verse { &spec.style.tune } else { &spec.style.hook };
                let level = if sec == Verse { 0.75 } else { 1.0 };
                // Every other phrase of a drop ends in a run of its own.
                let end = if sec == Drop && b % 8 == 7 { t0 + BAR / 2 } else { t0 + BAR };
                if t.answer {
                    tune.emit(t0, b, |tick, d, len, vel| {
                        if tick < end {
                            push(tick, answering(spec.lead), d, t.octave_at((tick - t0) / S16), vel * level * ANSWER, len, sec);
                        }
                    });
                }
                if t.grace {
                    for (st, d) in graces(tune, b, spec.feel) {
                        let tick = t0 + u64::from(st) * S16;
                        if tick < end && (b + 1 < bars || st < 12) {
                            push(tick, spec.lead, d, t.octave_at(st.into()), 0.5 * level, S16, sec);
                        }
                    }
                }
                if t.echo {
                    for (st, d) in echoes(tune, b, spec.feel) {
                        let tick = t0 + u64::from(st) * S16;
                        // Over the tune where there is room, else on its note.
                        let here = t.octave_at(st.into());
                        let top = i32::from(spec.scale.note(root, d)) + 12 * i32::from(here + 1) + i32::from(MOST_LIFT);
                        if tick < end {
                            push(tick, spec.lead, d, here + i8::from(top <= i32::from(TOP)), 0.5 * level, S16, sec);
                        }
                    }
                }
                if sec == Outro {
                    self.goodbye(b, bars, t0, &mut push);
                }
            }
            at += bars;
            drop += u32::from(sec == Drop);
            verse += u32::from(sec == Verse);
        }
        // The tune comes home with the last chord.
        push(u64::from(at) * BAR, spec.lead, 0, 0, 0.75, BAR, Outro);
        out.sort_by_key(|e| e.tick);
        out
    }

    /// Bar `b` of `bars` of the outro: the hook's first phrase in outline, at
    /// half its pace, over a bass that leaves half way.
    fn goodbye(&self, b: u32, bars: u32, t0: u64, push: &mut impl FnMut(u64, Instr, i32, i8, f32, u64, Section)) {
        let spec = &self.spec;
        let level = 0.6 * (1.0 - 0.4 * b as f32 / bars as f32);
        // The last phrase sings; what is before it in a long outro is drums.
        if b + 4 >= bars {
            let bar = spec.style.hook.0[b as usize % 4];
            for half in [0, 8] {
                if let Some(n) = bar.iter().find(|n| (half..half + 8).contains(&n.0)) {
                    push(t0 + u64::from(n.0) * S16, spec.lead, n.1, 0, level, BAR / 2 - u64::from(n.0 - half) * S16, Outro);
                }
            }
        }
        if 2 * b < bars {
            push(t0, spec.bass, spec.style.chords[b as usize % 4], 0, 0.8, 3 * BAR / 4, Outro);
        }
    }
}

/// Level of the answering voice against the lead's.
const ANSWER: f32 = 0.6;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::CATALOGUE;
    use std::collections::{BTreeMap, BTreeSet};

    /// Each bar's tune as it is heard: (step, note, whether the lead has it).
    fn heard(song: &Song) -> Vec<(u64, Vec<(u64, u8, bool)>)> {
        let mut bars: BTreeMap<u64, BTreeSet<(u64, u8, bool)>> = BTreeMap::new();
        let extras = song.extras();
        // An arp on the lead's voice is not the tune.
        let tune = |e: &&SeqEvent| {
            let (style, st) = (song.spec.style, (e.tick % BAR / S16) as u8);
            let of = if e.section == Verse { style.tune } else { style.hook };
            e.vel > 0.35 && (e.section != Drop || st >= 8 || of.0.iter().any(|b| b.iter().any(|n| n.0 == st)))
        };
        // The third under the last drop's tune is heard as well.
        let third = |e: &&SeqEvent| e.section == Drop && e.instr == song.spec.lead && e.salience == 0 && e.vel > 0.35;
        let lead = song.lead_notes().into_values().filter(tune).chain(song.events.iter().filter(third));
        for e in lead.chain(extras.iter().filter(|e| e.instr != song.spec.bass)) {
            let note = (i32::from(e.note) + 12 * i32::from(e.octave)) as u8;
            bars.entry(e.tick / BAR).or_default().insert((e.tick % BAR, note, e.instr == song.spec.lead));
        }
        bars.into_iter().map(|(b, n)| (b, n.into_iter().collect())).collect()
    }

    #[test]
    fn the_tune_rarely_comes_back_note_for_note() {
        let mut bad = Vec::new();
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            // The opening figure repeats by design, and the ending recalls.
            let mut bars = heard(&song);
            bars.retain(|b| matches!(song.bar_sections.get(b.0 as usize), Some(Verse | Drop | Break)));
            let again: Vec<usize> = (0..bars.len()).filter(|&i| bars[..i].iter().any(|b| b.1 == bars[i].1)).collect();
            let name = |i: usize| format!("{:?}{}", song.bar_sections.get(bars[i].0 as usize), bars[i].0);
            println!("{:?}", again.iter().map(|&i| name(i)).collect::<Vec<_>>());
            let again = again.len();
            let pct = 100 * again / bars.len();
            println!("{:16} {again} of {} bars, {pct}%", spec.id, bars.len());
            if pct > 25 {
                bad.push((spec.id, pct));
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }

    /// Share of the bars led by the lead's own loud notes that are an earlier
    /// one note for note, in per cent: what a listener hears come back, with
    /// the soft voices left out.
    fn loud_again(song: &Song) -> (usize, Vec<usize>) {
        let lead = song.spec.lead;
        let extras = song.extras();
        let mut bars: BTreeMap<u64, BTreeSet<(u64, u8)>> = BTreeMap::new();
        for e in song.lead_notes().into_values().chain(extras.iter().filter(|e| e.instr == lead)).filter(|e| e.vel > 0.35) {
            bars.entry(e.tick / BAR).or_default().insert((e.tick % BAR, e.sounding()));
        }
        let bars: Vec<_> = bars.into_iter().filter(|(b, _)| matches!(song.bar_sections.get(*b as usize), Some(Verse | Drop | Break))).collect();
        let again = (0..bars.len()).filter(|&i| bars[..i].iter().any(|b| b.1 == bars[i].1)).map(|i| bars[i].0 as usize).collect();
        (bars.len(), again)
    }

    #[test]
    fn the_loud_lead_rarely_repeats_itself() {
        let mut bad = Vec::new();
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            let (bars, again) = loud_again(&song);
            let pct = 100 * again.len() / bars;
            let list: Vec<_> = again.iter().map(|&b| format!("{:?}{b}", song.bar_sections[b])).collect();
            println!("{:16} {} of {bars} bars, {pct}%: {}", spec.id, again.len(), list.join(" "));
            if pct > 30 {
                bad.push((spec.id, pct));
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    fn extras_stay_in_key_in_reach_and_off_the_notes_that_are_there() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let extras = song.extras();
            assert_eq!(extras.is_empty(), spec.tutorial, "{}", spec.id);
            let key: Vec<u8> = (0..7).map(|d| spec.scale.note(spec.root, d) % 12).collect();
            let lead: BTreeSet<u64> = song.lead_notes().into_values().filter(|e| e.vel > 0.6).map(|e| e.tick).collect();
            for e in song.events.iter().chain(&extras).filter(|e| e.note != 0) {
                let note = i32::from(e.note) + 12 * i32::from(e.octave) + i32::from(song.key_lift_at(e.tick));
                assert!(key.contains(&(e.note % 12)), "{} {e:?}", spec.id);
                assert!(e.octave <= 0 || note <= i32::from(TOP), "{} {note} {e:?}", spec.id);
                assert!(spec.feel.has_step(e.tick % BAR / S16), "{} {e:?}", spec.id);
            }
            for e in extras.iter().filter(|e| e.instr == spec.lead && e.section != Outro) {
                assert!(!lead.contains(&e.tick), "{}: a grace on the tune {e:?}", spec.id);
            }
        }
    }

    #[test]
    fn turns_never_change_a_chart() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let mut plain = song.clone();
            plain.events.iter_mut().for_each(|e| (e.octave, e.vel) = (0, 1.0));
            for d in pulsefire_core::chart::Difficulty::ALL {
                assert_eq!(song.chart(d).hash(), plain.chart(d).hash(), "{} {}", spec.id, d.name());
            }
        }
    }

    #[test]
    fn every_song_ends_on_its_hook_and_its_home_note() {
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            let extras = song.extras();
            let sung: Vec<_> = extras.iter().filter(|e| e.section == Outro && e.instr == spec.lead).collect();
            assert!(spec.key_lift <= MOST_LIFT, "{}", spec.id);
            assert!(sung.len() >= 5, "{}: {}", spec.id, sung.len());
            let last = sung.last().unwrap();
            assert_eq!((last.tick, last.note), (u64::from(song.bars) * BAR, spec.lead_root()), "{}", spec.id);
        }
    }
}
