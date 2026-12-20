use super::super::grade::{COUNT_SECS, GRADE_WAIT_SECS};
use super::*;

const DT: f64 = 1.0 / 90.0;

/// A cleared run worth three stars, with a new best.
fn finish_song(d: &mut Driver) {
    d.fe.song_finished(run(1, Difficulty::Normal, Grade::S, 9_000, false), &mut d.cmds);
    d.cmds.clear();
}

/// One frame with the outro loop at 120 BPM and beat `b0` at time `t0`.
fn step(d: &mut Driver, t0: f64, b0: f64) {
    d.fe.set_music_beat(Some((b0 + (d.t + DT - t0) / 0.5, 0.5)));
    d.frame(MenuInput::default());
}

fn tallies(cmds: &[Command]) -> Vec<Tally> {
    cmds.iter().filter_map(|c| if let Command::Tally(t) = c { Some(*t) } else { None }).collect()
}

fn drawn(d: &Driver) -> Vec<Quad> {
    let mut out = Vec::new();
    d.fe.build(&mut out);
    out
}

#[test]
fn the_grade_lands_on_a_strong_beat_after_the_count() {
    for b0 in [4.0, 5.3, 6.9, 7.5] {
        let mut d = Driver::new();
        finish_song(&mut d);
        let t0 = d.t;
        let mut last = 0;
        while d.fe.grade_scale().is_none_or(|s| s > 1.08) {
            step(&mut d, t0, b0);
            let count = (d.fe.shown().count * 9_000.0) as u64;
            assert!(count >= last, "never counts back");
            last = count;
            assert!(d.t - t0 < 2.5, "lands in time");
        }
        // The slam eases out, so look at the landing itself.
        while !d.fe.shown().landed {
            step(&mut d, t0, b0);
        }
        let beat = b0 + (d.t - t0) / 0.5;
        assert!((beat / 2.0).fract() * 2.0 < DT / 0.5 + 1e-6, "beat {beat}");
        assert!(d.t - t0 >= COUNT_SECS && last == 9_000);
    }
}

#[test]
fn the_count_the_grade_the_stars_and_the_news_sound_in_order_and_once() {
    let mut d = Driver::new();
    finish_song(&mut d);
    // Drawn before the next update: the panel of the last screen is still set.
    assert!(!drawn(&d).is_empty());
    let t0 = d.t;
    assert!(!d.fe.results_settled());
    for _ in 0..90 * 5 {
        step(&mut d, t0, 4.0);
    }
    assert!(d.fe.results_settled());
    assert!(d.fe.star_ages().iter().all(|a| a.is_some_and(|a| a > 1.0)));
    let t = tallies(&d.cmds);
    let ticks: Vec<u8> = t.iter().map_while(|t| if let Tally::Tick(n) = t { Some(*n) } else { None }).collect();
    assert!(ticks.len() >= 4 && ticks.windows(2).all(|w| w[1] < w[0]), "{ticks:?}");
    assert_eq!(t[ticks.len()..], [Tally::Grade, Tally::Star(0), Tally::Star(1), Tally::Star(2), Tally::News]);
}

#[test]
fn without_a_clock_the_grade_still_lands() {
    let mut d = Driver::new();
    finish_song(&mut d);
    let t0 = d.t;
    while d.fe.grade_scale().is_none() {
        d.frame(MenuInput::default());
        assert!(d.t - t0 < GRADE_WAIT_SECS + COUNT_SECS);
    }
    while !d.fe.results_settled() {
        d.frame(MenuInput::default());
        assert!(d.t - t0 < 4.0);
    }
}

/// Every stage fits the panel, and the buttons are where the presses go.
#[test]
fn every_stage_is_tidy_and_the_buttons_stay_put() {
    let mut d = Driver::new();
    finish_song(&mut d);
    d.frame(MenuInput::default());
    let t0 = d.t;
    while !d.fe.results_settled() {
        step(&mut d, t0, 4.0);
        let Some(l) = d.fe.tally_panel() else { break };
        let mut l = l.clone();
        assert_eq!(l.buttons, d.fe.layout().buttons);
        let (r, _) = d.fe.result.as_ref().unwrap();
        for n in crate::menu::results_front::numbers(r, d.fe.shown().count) {
            l.label(n.text.as_ref(), n.x, n.y, n.px, n.align, n.colour);
        }
        if d.fe.shown().landed {
            for s in d.fe.star_row(r, d.fe.shown()).into_iter().flatten() {
                l.label(s.text, s.x, s.y, s.px, s.align, s.colour);
            }
        }
        // What has landed is as it stays.
        if d.fe.shown().stars == [Some(1.0); 3] {
            assert!(l.labels.iter().all(|a| d.fe.layout().labels.contains(a)), "{:?}", l.labels);
        }
        // A popping star may brush its neighbour for a moment.
        if d.fe.shown().stars.iter().flatten().all(|&s| s == 1.0) {
            assert_no_collisions(&l, "part of the results");
        }
    }
}

#[test]
fn a_pull_past_the_buttons_shows_the_rest_and_a_button_works_at_once() {
    let mut d = Driver::new();
    finish_song(&mut d);
    d.frame(MenuInput::default());
    let pull = MenuInput { trigger_down: [false, true], ..Default::default() };
    d.frame(pull);
    assert!(!d.fe.results_settled(), "a last shot at the song does not skip");
    for _ in 0..50 {
        d.frame(MenuInput::default());
    }
    d.frame(pull);
    assert!(d.fe.results_settled());
    assert_eq!(tallies(&d.cmds), [Tally::Grade, Tally::News]);
    for _ in 0..300 {
        d.frame(MenuInput::default());
    }
    assert_eq!(tallies(&d.cmds).len(), 2, "nothing sounds twice");

    let mut d = Driver::new();
    d.click(Act::Play);
    d.click(Act::Start);
    finish_song(&mut d);
    d.click(Act::Retry);
    assert_eq!(d.fe.screen(), Screen::Playing);
}

/// The first star has popped when the player opens the second page.
#[test]
fn fireworks_burn_on_after_a_skip_but_not_after_leaving() {
    let mut d = Driver::new();
    finish_song(&mut d);
    let t0 = d.t;
    while !d.fe.star_ages()[0].is_some_and(|a| a > 0.1) {
        step(&mut d, t0, 4.0);
    }
    let before = d.fe.star_ages();
    d.click(Act::Details);
    assert!(d.fe.results_settled());
    for (a, b) in before.iter().zip(d.fe.star_ages()) {
        assert!(b.unwrap() > a.unwrap() && b.unwrap() < a.unwrap() + 0.2, "{before:?}");
    }
    d.frame(MenuInput { back: true, ..Default::default() });
    d.frame(MenuInput { back: true, ..Default::default() });
    assert_eq!((d.fe.screen(), d.fe.star_ages()), (Screen::SongSelect, [None; 3]));
}

/// A beat no music has would stretch the count to minutes or make it crawl.
#[test]
fn a_broken_clock_counts_as_none() {
    for spb in [0.0, 0.001, 20.0, f64::NAN, f64::INFINITY] {
        let mut d = Driver::new();
        finish_song(&mut d);
        let t0 = d.t;
        while !d.fe.results_settled() {
            d.fe.set_music_beat(Some((4.0, spb)));
            d.frame(MenuInput::default());
            assert!(d.t - t0 < 4.0, "{spb}");
        }
    }
}

#[test]
fn leaving_mid_count_is_silent_and_complete_on_return() {
    let mut d = Driver::new();
    finish_song(&mut d);
    d.fe.set_replay_available(true);
    d.click(Act::WatchReplay);
    d.t += 30.0;
    d.cmds.clear();
    d.frame(MenuInput { back: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Results);
    for _ in 0..10 {
        d.frame(MenuInput::default());
    }
    assert!(d.fe.results_settled());
    assert_eq!(tallies(&d.cmds), []);
}

/// The system menu over a drawn panel, and a headset taken off (no frames).
#[test]
fn a_player_who_leaves_mid_count_sees_and_hears_it_all_on_return() {
    for frames in [true, false] {
        let mut d = Driver::new();
        finish_song(&mut d);
        let t0 = d.t;
        while !d.fe.shown().landed {
            step(&mut d, t0, 4.0);
        }
        for _ in 0..900 {
            if frames {
                d.fe.hold_results();
                d.frame(MenuInput::default());
            }
        }
        if !frames {
            d.t += 10.0;
        }
        d.cmds.clear();
        d.frame(MenuInput::default());
        assert!(d.fe.shown().count < 0.1 && tallies(&d.cmds).is_empty(), "starts over");
        let mut most = 0;
        while !d.fe.results_settled() {
            let had = tallies(&d.cmds).len();
            d.frame(MenuInput::default());
            most = most.max(tallies(&d.cmds).len() - had);
        }
        assert_eq!(most, 1, "one sound at a time");
        assert_eq!(tallies(&d.cmds).last(), Some(&Tally::News));
        // Once it has all been seen, leaving changes nothing.
        d.t += 10.0;
        d.fe.hold_results();
        d.frame(MenuInput::default());
        assert!(d.fe.results_settled());
    }
}

#[test]
fn a_failed_run_counts_in_silence() {
    let mut d = Driver::new();
    d.fe.song_finished(run(1, Difficulty::Normal, Grade::F, 9_000, false), &mut d.cmds);
    for _ in 0..400 {
        d.frame(MenuInput::default());
    }
    assert!(d.fe.results_settled());
    assert_eq!(tallies(&d.cmds), []);
}

#[test]
fn the_second_page_holds_the_plots_and_back_closes_it() {
    let mut d = Driver::new();
    let mut r = run(1, Difficulty::Normal, Grade::A, 9_000, false);
    r.counts = [10, 5, 2, 1, 3, 47];
    r.hist[3] = 9;
    d.fe.song_finished(r, &mut d.cmds);
    let has = |d: &Driver, t: &str| d.fe.layout().labels.iter().any(|l| l.text == t);
    d.frame(MenuInput::default());
    assert!(!has(&d, "47") && !has(&d, "PERFECT"), "the first page goes without words for the counts");
    let front = d.fe.layout().fills.len();
    d.click(Act::Details);
    d.frame(MenuInput::default());
    assert!(has(&d, "47") && has(&d, "PERFECT") && d.fe.layout().fills.len() > front);
    d.frame(MenuInput { back: true, ..Default::default() });
    d.frame(MenuInput::default());
    assert_eq!(d.fe.screen(), Screen::Results);
    assert!(!has(&d, "47"));
    d.frame(MenuInput { back: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::SongSelect);
}

/// Four digits each, and every row of icons beside them.
#[test]
fn the_widest_counts_fit_both_pages() {
    let mut d = Driver::new();
    let mut r = run(1, Difficulty::Normal, Grade::A, 9_000, false);
    (r.counts, r.bullseyes, r.overdrives, r.obstacles) = ([8888; 6], (8, 8), 88, (0, 88));
    r.hist = [9; progress::HIST_BINS];
    d.fe.song_finished(r, &mut d.cmds);
    for page in ["first", "second"] {
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert_eq!(l.labels.iter().filter(|x| x.text == "8888").count(), if page == "first" { 4 } else { 6 }, "{page}");
        assert_no_collisions(l, page);
        d.click(Act::Details);
    }
}

#[test]
fn calm_results_are_complete_before_the_clock_and_stay_still() {
    let mut d = Driver::new();
    d.fe.profile.settings.set(Key::ReduceMotion, 1);
    finish_song(&mut d);
    let mut first = Vec::new();
    for beat in [None, Some(7.5), Some(8.0), Some(9.0), None] {
        d.fe.set_music_beat(beat.map(|b| (b, 0.5)));
        d.frame(MenuInput::default());
        assert_eq!(d.fe.grade_scale(), Some(1.0));
        let out = drawn(&d);
        if first.is_empty() {
            first = out;
        } else {
            assert_eq!(first, out);
        }
        d.t += 0.5;
    }
    assert_eq!(tallies(&d.cmds), [Tally::Grade, Tally::News]);
}

#[test]
fn a_failed_run_shows_how_far_it_came() {
    use crate::progress::SectionAcc;
    let mut d = Driver::new();
    let n = d.fe.sections(1).len();
    let mut sections = vec![SectionAcc::default(); n];
    sections[0] = SectionAcc { acc_bp: 9_900, judged: 20 };
    sections[1] = SectionAcc { acc_bp: 4_000, judged: 20 };
    let mut strip = |grade| {
        d.fe.song_finished(RunResult { sections: sections.clone(), ..run(1, Difficulty::Normal, grade, 9_000, false) }, &mut Vec::new());
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert_no_collisions(l, "failed");
        l.fills.iter().filter(|f| (f.0.y - crate::menu::results_front::FAIL_STRIP_Y).abs() < 1e-6).map(|f| f.1).collect::<Vec<_>>()
    };
    let lit = strip(Grade::F);
    assert_eq!((lit.len(), lit[0], lit[1]), (n, ui::GOLD, ui::WARN));
    assert!(lit[2..].iter().all(|&c| c != ui::GOLD && c != ui::WARN), "not reached");
    assert!(strip(Grade::A).is_empty());
}
