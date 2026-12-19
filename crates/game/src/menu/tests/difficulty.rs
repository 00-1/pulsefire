use super::*;
use Difficulty::*;

// Expert is usual but only Ember Relay has a valid Hard clear.
const SAVE: &str = concat!(
    "pulsefire-profile 1\n",
    "best glasswork easy 0 900 8000 B 0 0 1 1\n",
    "best ember-relay hard 1 1 8000 B 0 0 1 2\n",
    "best ember-relay expert 1 1 8000 B 0 0 5 2\n",
    "daily 20000 glasswork 0 0 3 5\n",
);

fn returning() -> Driver {
    let p = Profile::parse(SAVE).unwrap();
    let mut d = Driver::new();
    d.fe.profile = Profile::parse(&p.to_text()).unwrap();
    d.fe.set_guided(true);
    d
}

fn start(mut d: Driver, song: usize, level: Difficulty) {
    d.take();
    d.click(Act::Start);
    assert_eq!(starts(&d.take()), [(song, level, false, 100)]);
}

#[test]
fn daily_replaces_the_guides_pending_expert() {
    let mut d = returning();
    d.fe.set_day(0);
    d.fe.set_day(20000);
    d.click(Act::Daily);
    assert_eq!((d.fe.song, d.fe.difficulty), (1, Easy));
    d.click(Act::NextSong);
    d.click(Act::PrevSong);
    start(d, 1, Easy);
}

#[test]
fn record_choice_survives_browsing() {
    for level in [Easy, Normal, Hard] {
        let mut d = returning();
        d.click(Act::Records);
        d.click(Act::Record(1, level));
        d.click(Act::NextSong);
        start(d, 2, level);
    }
}

#[test]
fn play_rechecks_endless_expert_against_the_selected_song() {
    // Recovery must neither unlock Glasswork nor lose Ember Relay's clear.
    let dir = std::env::temp_dir().join(format!("pulsefire-level-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("profile.txt");
    std::fs::write(&path, format!("{SAVE}best glasswork hard broken\n")).unwrap();
    let (_, note) = crate::profile::load(&path);
    assert!(matches!(note, crate::profile::LoadNote::Recovered(..)));
    let mut d = Driver::new();
    d.fe.profile = crate::profile::load(&path).0;
    std::fs::remove_dir_all(dir).unwrap();
    d.fe.set_guided(true);
    d.click(Act::Tour);
    d.click(Act::NextTour);
    d.click(Act::Diff(Expert));
    assert_eq!(d.fe.difficulty, Expert);
    d.click(Act::Back);
    d.click(Act::Play);
    start(d, 1, Hard);
}

#[test]
fn browsing_uses_the_last_choice_across_locks_and_the_tutorial() {
    let mut seed = 37u32;
    for from_endless in [false, true] {
        let mut d = returning();
        if from_endless {
            d.click(Act::Tour);
            d.click(Act::NextTour);
            d.click(Act::Diff(Expert));
            d.click(Act::Back);
        }
        d.click(Act::Play);
        let mut choice = Expert;
        for _ in 0..96 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let song = d.fe.song;
            let expected = if choice == Expert && song != 2 {
                Hard
            } else {
                choice
            };
            if song != 0 {
                assert_eq!(d.fe.difficulty, expected, "song {song}, seed {seed}");
            }
            match seed >> 29 {
                n @ 0..=2 if song == 1 || song == 2 => {
                    choice = [Easy, Normal, Hard][n as usize];
                    d.click(Act::Diff(choice));
                }
                3 if song == 2 => {
                    choice = Expert;
                    d.click(Act::Diff(choice));
                }
                4 | 5 => d.click(Act::PrevSong),
                _ => d.click(Act::NextSong),
            }
        }
    }
}
