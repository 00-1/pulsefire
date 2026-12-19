use super::*;
use Difficulty::*;

// Expert is usual but only Ember Relay has a valid Hard clear.
fn returning() -> Driver {
    let p = Profile::parse(concat!(
        "pulsefire-profile 1\n",
        "best glasswork easy 0 900 8000 B 0 0 1 1\n",
        "best ember-relay hard 1 1 8000 B 0 0 1 2\n",
        "best ember-relay expert 1 1 8000 B 0 0 5 2\n",
        "daily 20000 glasswork 0 0 3 5\n",
    )).unwrap();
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
