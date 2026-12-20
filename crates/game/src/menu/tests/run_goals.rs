//! TOUR and ENDLESS name the reward they still open, until it is open.

use super::*;
use crate::profile::{TourBest, ENDLESS_KEY};

/// The goal line's head and reward, and its icon, if the page shows one.
fn goal(l: &Layout<Act>, icon: Icon) -> Option<(String, String)> {
    let mark = l.icons.iter().find(|m| m.icon == icon && m.colour == ui::DIM)?;
    let row: Vec<&Label> = l.labels.iter().filter(|x| (x.y - (mark.y + 3.5 * x.px - 4.5 * x.px)).abs() < 0.01 && x.colour == ui::DIM).collect();
    let head = row.iter().find(|x| x.x < mark.x)?.text.clone();
    let what = row.iter().find(|x| x.x > mark.x)?.text.clone();
    Some((head, what))
}

fn fits(l: &Layout<Act>, what: &str) {
    assert_no_collisions(l, what);
    assert!(l.labels.iter().all(|x| label_box(x).0 >= -0.8 && label_box(x).2 <= 0.8), "{what}: off the panel");
}

fn best(songs: String, cleared: u32, assist: bool) -> TourBest {
    TourBest { songs, difficulty: Difficulty::Normal, cleared, score: 1_000, assist }
}

#[test]
fn tour_and_endless_pages_name_the_reward_they_still_open() {
    let mut d = tour_driver();
    let list = tour::tours(&d.fe.songs)[0].clone();
    let key = tour::tour_key(&d.fe.songs, &list, false);
    let mint = Some(("@".to_string(), "TRACER MINT".to_string()));
    let page = |d: &Driver| d.fe.tour_layout();
    assert_eq!(goal(&page(&d), Icon::Tour), mint, "nothing cleared yet");
    fits(&page(&d), "tour goal");
    // Short of the last song, or with aim assist, MINT is still to come.
    d.fe.profile.tours.push(best(key.clone(), list.len() as u32 - 1, false));
    d.fe.profile.tours.push(best(key.clone(), list.len() as u32, true));
    assert_eq!(goal(&page(&d), Icon::Tour), mint);
    d.fe.profile.tours.push(best(key, list.len() as u32, false));
    assert!(progress::tracer_unlocked(&d.fe.profile, crate::profile::TRACER_TOUR));
    assert_eq!(goal(&page(&d), Icon::Tour), None, "MINT is open");

    // ENDLESS: DIAMOND, then CROWN, by the drops one run needs.
    while !d.fe.endless_page() {
        d.click(Act::NextTour);
    }
    let endless = |d: &Driver| {
        let l = d.fe.endless_layout();
        fits(&l, "endless goal");
        goal(&l, Icon::Endless)
    };
    let shell = |n: &str, s: &str| Some((n.to_string(), s.to_string()));
    assert_eq!(endless(&d), shell("@10", "SHELL DIAMOND"));
    d.fe.profile.tours.push(best(ENDLESS_KEY.into(), 30, true));
    assert_eq!(endless(&d), shell("@10", "SHELL DIAMOND"), "an assisted run opens nothing");
    d.fe.profile.tours.push(best(ENDLESS_KEY.into(), 12, false));
    assert_eq!(endless(&d), shell("@20", "SHELL CROWN"));
    d.fe.profile.tours.push(best(ENDLESS_KEY.into(), 20, false));
    assert_eq!(endless(&d), None, "both shells open");
}

#[test]
fn a_whole_tour_on_hard_opens_the_helix_blaster_after_mint() {
    use crate::profile::{BLASTERS, BLASTER_TOUR, BLASTER_TOUR_LEAST, TRACER_TOUR};
    let mut d = tour_driver();
    let list = tour::tours(&d.fe.songs)[0].clone();
    let key = tour::tour_key(&d.fe.songs, &list, false);
    let n = list.len() as u32;
    let bars = Icon::Bars(BLASTER_TOUR_LEAST as u8 + 1);
    let helix = Some(("@".to_string(), BLASTERS[BLASTER_TOUR].0.to_string()));
    let page = |d: &Driver| d.fe.tour_layout();
    assert_eq!(goal(&page(&d), bars), None, "MINT is named first");

    // A Normal clear opens MINT and names HELIX next, with Hard's bars.
    d.fe.profile.tours.push(best(key.clone(), n, false));
    assert_eq!(goal(&page(&d), Icon::Tour), None);
    assert_eq!(goal(&page(&d), bars), helix);
    fits(&page(&d), "helix goal");
    // Short of the last song, or with aim assist, a Hard tour opens nothing.
    let hard = |cleared, assist| TourBest { difficulty: Difficulty::Hard, ..best(key.clone(), cleared, assist) };
    d.fe.profile.tours.extend([hard(n - 1, false), hard(n, true)]);
    assert!(!progress::blaster_unlocked(&d.fe.profile, BLASTER_TOUR));

    // REWARDS asks for it with the tour icon and Hard's bars, on the panel.
    let l = d.fe.rewards_layout();
    let asks: Vec<_> = l.icons.iter().filter(|m| m.colour == ui::WARN && (m.icon == Icon::Tour || m.icon == bars)).collect();
    let row = asks.iter().find(|m| m.icon == bars).expect("Hard's bars on a locked row");
    let tour = asks.iter().find(|m| m.icon == Icon::Tour && (m.y - row.y).abs() < 1e-4).expect("the tour icon beside them");
    assert!(tour.x < row.x && row.x + crate::icon::SIZE as f32 * row.px <= 1.08, "in order, inside the panel");
    let b = &l.buttons[l.find(Act::Equip(Key::Blaster, BLASTER_TOUR as u8)).expect("a HELIX row")];
    assert!(!b.enabled && (b.rect.y - row.y).abs() < 0.05, "locked, on its own row");

    // Playing a Hard tour through opens it on the last song, once.
    d.click(Act::Diff(Difficulty::Hard));
    d.click(Act::StartTour);
    for (i, &song) in list.iter().enumerate() {
        d.fe.song_finished(run(song, Difficulty::Hard, Grade::A, 1_000, false), &mut d.cmds);
        d.frame(MenuInput::default());
        let prog = &d.fe.result().unwrap().1;
        let last = i + 1 == list.len();
        assert_eq!(prog.blasters_unlocked.iter().filter(|&&b| b == BLASTER_TOUR).count(), usize::from(last), "song {i}");
        assert!(!prog.tracers_unlocked.contains(&TRACER_TOUR), "MINT was open already");
        if !last {
            d.click(Act::NextTourSong);
        }
    }
    assert!(d.fe.layout().labels.iter().any(|x| x.text.contains("+ BLASTER HELIX")), "named in the news");
    d.click(Act::EndTour);
    d.click(Act::Back);
    assert_eq!(goal(&page(&d), bars), None, "nothing left to name");
    let saved = crate::profile::Profile::parse(&d.fe.profile.to_text()).unwrap();
    assert!(progress::blaster_unlocked(&saved, BLASTER_TOUR), "kept after a restart");
    d.fe.profile.settings.set(Key::Blaster, BLASTER_TOUR as i32);
    assert_eq!(progress::blaster_for(&d.fe.profile), BLASTER_TOUR);
}

#[test]
fn a_first_tour_cleared_on_expert_opens_mint_and_helix_together() {
    use crate::profile::{BLASTER_TOUR, TRACER_TOUR};
    let mut p = crate::profile::Profile::default();
    p.tours.push(TourBest { difficulty: Difficulty::Expert, ..best("a,b".into(), 2, false) });
    assert!(progress::tracer_unlocked(&p, TRACER_TOUR) && progress::blaster_unlocked(&p, BLASTER_TOUR));
    p.tours[0].difficulty = Difficulty::Normal;
    assert!(progress::tracer_unlocked(&p, TRACER_TOUR) && !progress::blaster_unlocked(&p, BLASTER_TOUR));
    // ENDLESS drops are not a tour.
    let endless = TourBest { difficulty: Difficulty::Expert, ..best(crate::profile::ENDLESS_KEY.into(), 40, false) };
    assert!(!progress::blaster_unlocked(&crate::profile::Profile { tours: vec![endless], ..Default::default() }, BLASTER_TOUR));
}
