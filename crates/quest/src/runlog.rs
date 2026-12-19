//! Logcat lines that say what was being played, so that the `perf` and
//! `audio state` lines around them can be read per song. `key=value` words;
//! `tools/headset_log.py` reads them.

use pulsefire_core::chart::Difficulty;
use pulsefire_core::knobs::Knob;
use pulsefire_core::modifier::Modifier;
use pulsefire_game::profile::{Key, Profile};
use pulsefire_game::progress::RunResult;

/// What a run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Song,
    Section,
    /// One drop of an ENDLESS run.
    Endless,
    Tutorial,
    Replay,
    Auto,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Song => "song",
            Kind::Section => "section",
            Kind::Endless => "endless",
            Kind::Tutorial => "tutorial",
            Kind::Replay => "replay",
            Kind::Auto => "auto",
        }
    }
}

fn modifier_name(m: Modifier) -> &'static str {
    match m {
        Modifier::None => "none",
        Modifier::Mirror => "mirror",
        Modifier::Fade => "fade",
        Modifier::OneLife => "1life",
        Modifier::OneHand => "1hand",
    }
}

pub fn start(kind: Kind, song: &str, diff: Difficulty, speed_pct: u32, modifier: Modifier, p: &Profile) -> String {
    let s = &p.settings;
    format!(
        "run start kind={} song={song} diff={} speed={speed_pct} mod={} assist={} seated={} input_ms={} visual_ms={} aim_deg={}",
        kind.name(),
        diff.name(),
        modifier_name(modifier),
        u8::from(s.flag(Key::Assist)),
        u8::from(s.flag(Key::Seated)),
        s.get(Key::InputOffset),
        s.get(Key::VisualOffset),
        s.get(Key::AimAngle),
    )
}

/// LAB turned a knob, at this song and beat if one is paused.
/// `tools/headset_log.py --lab` reads the last line of each knob.
pub fn knob(k: Knob, from: f32, to: f32, at: Option<(&str, i64)>) -> String {
    let (song, beat) = at.unwrap_or(("-", 0));
    format!("lab {} {from} -> {to} song={song} beat={beat}", k.spec().name)
}

pub fn end(r: &RunResult) -> String {
    let [perfect, great, good, miss, mine, stray] = r.counts;
    let mut s = format!(
        "run end cleared={} grade={} acc={:.2} score={} perfect={perfect} great={great} good={good} miss={miss} mine={mine} stray={stray}",
        u8::from(r.cleared()),
        r.grade.label(),
        f64::from(r.acc_bp) / 100.0,
        r.score,
    );
    if let Some((mean, sd)) = r.timing_ms {
        s.push_str(&format!(" mean_ms={mean:.1} sd_ms={sd:.1}"));
    }
    // Mean landing place per hand, in hit radii (x right, y up).
    for (name, h) in [("l", &r.aim.hands[0]), ("r", &r.aim.hands[1])] {
        if let Some([x, y]) = h.mean() {
            s.push_str(&format!(" aim_{name}={x:+.2},{y:+.2}"));
        }
    }
    if let Some(won) = r.boss {
        s.push_str(if won { " boss=burst" } else { " boss=fled" });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::score::ScoreState;

    #[test]
    fn lines_are_key_value_words() {
        let a = start(Kind::Song, "glasswork", Difficulty::Hard, 100, Modifier::OneLife, &Profile::default());
        assert!(a.starts_with("run start kind=song song=glasswork diff=hard speed=100 mod=1life assist=0 seated=0 input_ms="), "{a}");
        let score = ScoreState::new(Difficulty::Hard, false);
        let mut r = RunResult::from_score(1, Difficulty::Hard, 0, &score, 48_000);
        r.aim.add(pulsefire_core::chart::Hand::Right, [0.25, -0.5]);
        let b = end(&r);
        assert!(b.ends_with(" aim_r=+0.25,-0.50"), "{b}");
        assert!(b.starts_with("run end cleared=1 grade="), "{b}");
        r.boss = Some(false);
        let c = end(&r);
        assert!(c.ends_with(" aim_r=+0.25,-0.50 boss=fled"), "{c}");
        for l in [a, b, c] {
            assert!(l.split(' ').skip(2).all(|w| w.split('=').count() == 2 && !w.ends_with('=')), "{l}");
        }
    }
}
