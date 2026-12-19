use super::*;
use crate::menu::results_plots::{HIST_EARLY, HIST_LATE, STRIP_Y};

/// A hand with enough shots shows its plot, clear of every label.
#[test]
fn results_plot_the_aim_of_hands_that_shot() {
    let fills = |shots: [u32; 2]| {
        let mut d = Driver::new();
        let mut r = run(1, Difficulty::Normal, Grade::SPlus, 8_888_888, false);
        for (h, n) in shots.into_iter().enumerate() {
            for _ in 0..n {
                r.aim.add(hand_of(h), [1.4, 1.4]);
            }
        }
        d.click(Act::Play);
        d.click(Act::Start);
        d.fe.song_finished(r, &mut d.cmds);
        d.click(Act::Details);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        let plot: Vec<_> = l.fills.iter().map(|f| rect_box(&f.0)).filter(|b| b.1 > 0.05).collect();
        for b in &plot {
            assert!(b.0 > -l.w * 0.5 && !l.labels.iter().any(|x| overlap(*b, label_box(x))), "{b:?}");
        }
        plot.len()
    };
    let min = aim::MIN_SHOTS;
    let one = fills([min, 0]);
    assert!(one > 30, "{one}");
    assert_eq!(fills([min, min]), 2 * one);
    assert_eq!(fills([min - 1, min]), one);
    assert_eq!(fills([0, 0]), 0);
}

#[test]
fn results_offer_the_weakest_section_and_loop_it() {
    use crate::progress::SectionAcc;
    let mut d = Driver::new();
    let secs = d.fe.sections(1);
    let mut sections = vec![SectionAcc { acc_bp: 9_900, judged: 20 }; secs.len()];
    let finish = |d: &mut Driver, sections: &[SectionAcc], m| {
        let r = RunResult { sections: sections.to_vec(), modifier: m, speed_pct: 90, ..crate::progress::tests::run(1, Difficulty::Normal, Grade::B, 8_888_888, false) };
        d.fe.song_finished(r, &mut Vec::new());
        d.frame(MenuInput::default());
    };
    finish(&mut d, &sections, Modifier::None);
    assert!(d.fe.layout().find(Act::Weakest).is_none(), "nothing to practise");
    for (i, s) in secs.iter().enumerate() {
        sections[i].acc_bp = 6_000;
        for m in [Modifier::Mirror, Modifier::OneLife] {
            for replay in [false, true] {
                finish(&mut d, &sections, m);
                d.fe.replay_ready = replay;
                assert_no_collisions(&d.fe.results_layout(), &s.label);
                d.fe.details = true;
                let l = d.fe.results_layout();
                d.fe.details = false;
                assert_no_collisions(&l, &s.label);
                let b = &l.buttons[l.find(Act::Weakest).expect("practice button")];
                assert_eq!(b.text, s.label);
                // The strip: one block a section, a line under the weakest.
                let strip: Vec<_> = l.fills.iter().filter(|f| (f.0.y - STRIP_Y).abs() < 1e-6).collect();
                assert_eq!(strip.len(), secs.len());
                assert!(strip.iter().enumerate().all(|(k, f)| (f.1 == ui::WARN) == (k == i)));
                assert_eq!(l.fills.iter().filter(|f| f.0.y < STRIP_Y - 0.021).count(), 1);
                assert!(l.buttons.iter().all(|b| b.rect.x.abs() + b.rect.hw <= l.w / 2.0));
                for (k, a) in l.buttons.iter().enumerate() {
                    assert!(l.buttons[k + 1..].iter().all(|b| !overlap(rect_box(&a.rect), rect_box(&b.rect))), "buttons overlap");
                }
            }
            d.take();
            d.click(Act::Weakest);
            assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 90, section: Some(i as u8) }));
            assert_eq!(d.fe.run_modifier(), if m == Modifier::OneLife { Modifier::None } else { m });
        }
        sections[i].acc_bp = 9_900;
    }
}

#[test]
fn song_cards_show_levels_and_results_show_the_early_late_histogram() {
    let mut d = Driver::new();
    d.click(Act::Play);
    let song = d.fe.selected_song();
    assert!(!d.fe.layout().labels.iter().any(|l| l.text.starts_with("LV ")), "nothing before the host has charts");
    let st = |notes, level| ChartStats { notes, hits: notes, mines: 3, nps: 2.0, level };
    d.fe.set_chart_stats(song, [st(180, 2), st(296, 4), st(540, 6), st(812, 9)], [st(170, 1); 4]);
    d.fe.modifier = Modifier::OneHand;
    assert!(d.fe.select_layout().labels.iter().filter(|x| x.text == "LV 1").count() == 4, "1 HAND shows its own charts");
    d.fe.modifier = Modifier::None;
    d.frame(MenuInput::default());
    let l = d.fe.layout();
    let levels: Vec<&str> = l.labels.iter().filter(|l| l.text.starts_with("LV ")).map(|l| l.text.as_str()).collect();
    assert_eq!(levels, ["LV 2", "LV 4", "LV 6", "LV 9"]);
    let lit: Vec<&str> = l.labels.iter().filter(|l| l.text.starts_with("LV ") && l.colour == ui::TEXT).map(|l| l.text.as_str()).collect();
    assert_eq!(lit, ["LV 4"], "the chosen difficulty (Normal) is brighter");
    assert_no_collisions(l, "song select");
    // The rows from BPM down to the difficulty chips keep at least 2
    // small glyph px between them (they touched on the 5x7 renders).
    let min_gap = 2.0 * ui::SMALL_PX - 1e-4;
    let bpm = label_box(l.labels.iter().find(|x| x.text.contains(" BPM")).unwrap());
    let stars = label_box(l.labels.iter().find(|x| x.text.ends_with(" / 12")).unwrap());
    let chips = rect_box(&l.buttons[l.find(Act::Diff(Difficulty::Easy)).unwrap()].rect);
    assert!(bpm.1 - stars.3 >= min_gap, "BPM to stars: {}", bpm.1 - stars.3);
    for x in l.labels.iter().filter(|x| x.text.starts_with("LV ")) {
        let b = label_box(x);
        assert!(stars.1 - b.3 >= min_gap, "stars to {}: {}", x.text, stars.1 - b.3);
        assert!(b.1 - chips.3 >= min_gap, "{} to the chips: {}", x.text, b.1 - chips.3);
    }
    d.click(Act::Diff(Difficulty::Hard));
    assert!(d.fe.layout().labels.iter().any(|l| l.text == "LV 6" && l.colour == ui::TEXT));

    // Results: a bar per 10 ms bin, coloured early / centre / late.
    let mut r = run(song, Difficulty::Normal, Grade::A, 50_000, false);
    for (i, h) in r.hist.iter_mut().enumerate() {
        *h = (i as u16 % 7) * 3;
    }
    r.hist[progress::HIST_BINS / 2] = 40;
    d.fe.song_finished(r.clone(), &mut d.cmds);
    d.click(Act::Details);
    d.frame(MenuInput::default());
    let l = d.fe.layout();
    assert_eq!(l.fills.len(), progress::HIST_BINS + 2, "bars + zero tick + axis");
    let tallest = l.fills.iter().take(progress::HIST_BINS).map(|f| f.0.hh).fold(0.0, f32::max);
    assert_eq!(l.fills[progress::HIST_BINS / 2].0.hh, tallest);
    assert_eq!(l.fills[progress::HIST_BINS / 2].1, ui::TEXT);
    assert_eq!((l.fills[1].1, l.fills[progress::HIST_BINS - 1].1), (HIST_EARLY, HIST_LATE), "lit bins");
    assert!(l.fills[0].0.x < l.fills[progress::HIST_BINS - 1].0.x, "early on the left");
    assert_no_collisions(l, "results");
    d.fe.set_replay_available(true);
    assert_no_collisions(d.fe.layout(), "results + replay");
    r.grade = Grade::F;
    d.fe.song_finished(r.clone(), &mut d.cmds);
    d.click(Act::Details);
    d.frame(MenuInput::default());
    assert_no_collisions(d.fe.layout(), "failed results");
    // No hits: no histogram.
    r.hist = [0; progress::HIST_BINS];
    d.fe.song_finished(r, &mut d.cmds);
    d.click(Act::Details);
    d.frame(MenuInput::default());
    assert!(d.fe.layout().fills.is_empty());
}

/// Charges spent show beside the other counts, and only if there were any.
#[test]
fn results_count_the_overdrives() {
    for n in [0, 3] {
        let mut d = Driver::new();
        d.fe.song_finished(RunResult { overdrives: n, ..run(1, Difficulty::Normal, Grade::A, 8_888_888, false) }, &mut Vec::new());
        d.fe.details = true;
        let l = d.fe.results_layout();
        assert_eq!(l.icons.iter().filter(|i| i.icon == Icon::Bolt).count(), usize::from(n > 0));
        assert_eq!(l.labels.iter().any(|x| x.text == "3"), n > 0);
    }
}
