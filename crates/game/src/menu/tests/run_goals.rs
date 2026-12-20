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
