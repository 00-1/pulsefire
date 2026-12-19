//! Chart text a player could drop in (authored overrides) or a tool could
//! damage: `Chart::parse` must refuse it cleanly, and whatever it accepts
//! must round-trip to the same text and hash and be safe for the judge.

use pulsefire_core::autoplay;
use pulsefire_core::chart::{Chart, ChartError, MAX_LEAD_S, MAX_RADIUS_M, MAX_WINDOW_MS};
use pulsefire_core::judge::{Arena, Judge};
use pulsefire_core::replay::Replay;

const RATE: u32 = 48_000;

/// Every line kind, every shape and every tunable.
const RICH: &str = "pulsefire-chart 1\nsong s\ntitle T\nseed 0x1\ndifficulty hard\nppq 480\n\
tempo 0 120.0\ntempo 1920 116.5\nmeter 0 4/4\nlead 1.5\nwindows 30 60 100\nradius 0.4\n\
tap 960 1 L b1\ntap 960 2 R f1\nmine 1440 3 - d3\ntwin 1920 4 - b2,f2\n\
hold 2400 5 R e3 dur=960 path=e3>f3>f2\nburst 3840 6 any c2 n=4 step=120 dir=+1,-0.25\n\
armour 4800 7 any c2 n=3 step=240\nsplit 6000 8 any c2 step=240 dir=+1,+0\n\
guard 7200 9 any d2 shield=L\nobstacle 9600 beam\n";

const HEAD: &str = "pulsefire-chart 1\nsong s\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n";

fn with(tuning: &str) -> Result<Chart, ChartError> {
    Chart::parse(&format!("{HEAD}{tuning}\ntap 960 1 any d2\nmine 1920 2 - b2\ntap 2400 3 any d2\n"))
}

/// A perfect bot's run of `c` under its own tunables.
fn bot_score(c: &Chart) -> u64 {
    let mut r = Replay::new(c, RATE, &Arena::default(), true);
    r.inputs = autoplay::inputs(&Judge::new(c, RATE, Arena::default()));
    r.play_back(c).expect("own chart").0.score
}

#[test]
fn tunables_the_judge_cannot_use_are_refused() {
    let plain = bot_score(&with("").unwrap());
    for bad in [
        "lead NaN", "lead inf", "lead 0", "lead -1.5", "lead 1e30", "lead 60.5",
        "radius NaN", "radius -inf", "radius 0", "radius -0.4", "radius 11",
        "windows 0 60 100", "windows 30 0 100", "windows 30 60 0", "windows 30 60 10001", "windows 60 30 100", "windows 30 100 60", "windows 4294967295 1 1",
    ] {
        let what = bad.split(' ').next().unwrap();
        assert!(matches!(with(bad), Err(ChartError::Tuning(w)) if w == what), "{bad}: {:?}", with(bad).map(|_| ()));
    }
    // The limits themselves stay usable, and a bot still clears the chart.
    for good in [format!("lead {MAX_LEAD_S}"), format!("radius {MAX_RADIUS_M}"), format!("windows 1 1 {MAX_WINDOW_MS}"), "lead 0.8".into(), "radius 0.2".into()] {
        let c = with(&good).unwrap_or_else(|e| panic!("{good}: {e:?}"));
        assert_eq!(bot_score(&c), plain, "{good}");
        assert_eq!(Chart::parse(&c.to_text()).unwrap().hash(), c.hash(), "{good}");
    }
    // Built in code, not parsed: `validate` holds the same line.
    let mut c = with("").unwrap();
    c.radius = Some(f32::NAN);
    assert_eq!(c.validate(), Err(ChartError::Tuning("radius")));
}

/// Tiny deterministic generator (xorshift64).
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn damaged_chart_text_never_panics_and_what_parses_round_trips() {
    const SPARE: [&str; 26] = [
        "0", "-1", "NaN", "inf", "1e30", "18446744073709551615", "4294967295", "a0", "g4", "b2.5", "+", "-", ",", "=", ">",
        "n=0", "step=0", "dir=+0,+0", "dur=18446744073709551615", "path=a1>g4>a1>g4>a1>g4>a1>g4>a1>g4", "#", "x", "é", "\n", "\t", "",
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut accepted = 0;
    for round in 0..20_000 {
        let mut words: Vec<String> = RICH.split(' ').map(String::from).collect();
        for _ in 0..1 + rng.below(3) {
            let i = rng.below(words.len());
            let spare = SPARE[rng.below(SPARE.len())];
            match rng.below(4) {
                0 => words[i] = spare.into(),
                1 => words.insert(i, spare.into()),
                2 if words.len() > 1 => drop(words.remove(i)),
                _ => {
                    let w = &mut words[i];
                    let k = rng.below(w.len() + 1);
                    if w.is_char_boundary(k) {
                        w.insert_str(k, spare);
                    }
                }
            }
        }
        let text = words.join(" ");
        let Ok(c) = Chart::parse(&text) else { continue };
        accepted += 1;
        let canon = c.to_text();
        let again = Chart::parse(&canon).unwrap_or_else(|e| panic!("round {round}: canonical text refused ({e:?}):\n{canon}"));
        assert_eq!(again.to_text(), canon, "round {round}");
        assert_eq!(again.hash(), c.hash(), "round {round}");
        let judge = Judge::new(&c, RATE, Arena::default());
        assert!(judge.radius.is_finite() && judge.radius > 0.0, "round {round}: {text}");
        assert!(judge.targets().iter().all(|t| (1..=i64::from(RATE) * 61).contains(&judge.lead_frames(t))), "round {round}: {text}");
    }
    // Enough survive to test the round trip, not only the refusals.
    assert!(accepted > 300, "{accepted}");
}
