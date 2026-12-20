//! Modifier medals open ROSE, then the LAUREL blaster at 40, and results
//! name the next of them after a run that won a medal.

use super::*;
use crate::profile::{Profile, BLASTER_MEDAL, BLASTER_MEDAL_COUNT, TRACER_MEDAL, TRACER_MEDAL_COUNT};
use pulsefire_core::modifier::Modifier;

/// `n` medals on charts of no list, one bit each.
fn medals(p: &mut Profile, n: u32) {
    for i in p.total_medals()..n {
        p.add_medals(&format!("m{i}"), Difficulty::Easy, 1);
    }
}

#[test]
fn forty_medals_open_the_laurel_blaster_once_and_it_is_kept() {
    let songs = songs();
    let mut p = Profile::default();
    medals(&mut p, BLASTER_MEDAL_COUNT - 1);
    assert!(progress::tracer_unlocked(&p, TRACER_MEDAL) && !progress::blaster_unlocked(&p, BLASTER_MEDAL));
    // A run that wins no medal opens nothing.
    let plain = run(1, Difficulty::Normal, Grade::B, 1_000, false);
    assert!(!progress::record_result(&mut p, &songs, &plain).blasters_unlocked.contains(&BLASTER_MEDAL));
    // The fortieth opens it; the same medal again does not tell twice.
    let mirror = RunResult { modifier: Modifier::Mirror, ..plain };
    assert_eq!(progress::record_result(&mut p, &songs, &mirror).blasters_unlocked, vec![BLASTER_MEDAL]);
    assert!(progress::blaster_unlocked(&p, BLASTER_MEDAL));
    assert!(progress::record_result(&mut p, &songs, &mirror).blasters_unlocked.is_empty());
    // Medals of a newer build do not count towards it.
    let mut newer = Profile::default();
    medals(&mut newer, BLASTER_MEDAL_COUNT - 1);
    newer.add_medals("z", Difficulty::Easy, 0x80);
    assert!(!progress::blaster_unlocked(&newer, BLASTER_MEDAL));
    let saved = Profile::parse(&p.to_text()).unwrap();
    assert!(progress::blaster_unlocked(&saved, BLASTER_MEDAL), "kept after a restart");
    p.settings.set(Key::Blaster, BLASTER_MEDAL as i32);
    assert_eq!(progress::blaster_for(&p), BLASTER_MEDAL);
}

#[test]
fn a_locked_laurel_asks_for_forty_medals_on_rewards() {
    let mut d = Driver::new();
    medals(&mut d.fe.profile, TRACER_MEDAL_COUNT);
    let l = d.fe.rewards_layout();
    assert_no_collisions(&l, "rewards with LAUREL locked");
    let b = &l.buttons[l.find(Act::Equip(Key::Blaster, BLASTER_MEDAL as u8)).expect("a LAUREL row")];
    assert!(!b.enabled && b.text == "LAUREL");
    let icon = l.icons.iter().find(|m| m.icon == Icon::Medal && m.colour == ui::WARN && (m.y - b.rect.y).abs() < 0.05).expect("the medal icon on its row");
    let need = l.labels.iter().find(|x| x.colour == ui::WARN && x.x > icon.x && (x.y - b.rect.y).abs() < 0.05).expect("the count beside it");
    assert_eq!(need.text, BLASTER_MEDAL_COUNT.to_string());
    assert!(label_box(need).2 <= l.w / 2.0, "inside the panel");
    // ROSE is open: its row asks for nothing.
    assert!(l.buttons[l.find(Act::Equip(Key::TracerColour, TRACER_MEDAL as u8)).unwrap()].enabled);
}

#[test]
fn a_run_that_only_wins_a_medal_names_what_medals_open_next() {
    let mut d = Driver::new();
    // The line under the news: "@n", the medal if it shows one, the reward.
    let goal = |d: &mut Driver, r: RunResult| {
        d.fe.song_finished(r, &mut Vec::new());
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert_no_collisions(l, "results with a medal goal");
        let at = l.labels.iter().find(|x| x.text.starts_with('@'))?;
        let medal = l.icons.iter().any(|m| m.icon == Icon::Medal && m.colour == at.colour);
        let rest = l.labels.iter().find(|x| x.colour == at.colour && x.x > at.x && x.y == at.y).map(|x| x.text.clone());
        Some(if medal { format!("{} = {}", at.text, rest.unwrap_or_default()) } else { at.text.clone() })
    };
    let plain = |diff| run(1, diff, Grade::B, 1_000, false);
    let with = |m, diff| RunResult { modifier: m, ..plain(diff) };
    // A first clear earns stars: they lead, even with a medal.
    assert_eq!(goal(&mut d, with(Modifier::Mirror, Difficulty::Easy)).as_deref(), Some("@3 *  LANTERN DRIFT"));
    // Only a medal this time: 2 of 10 for ROSE.
    assert_eq!(goal(&mut d, with(Modifier::Fade, Difficulty::Easy)).as_deref(), Some("@8 = TRACER ROSE"));
    // No new medal: back to the stars.
    assert_eq!(goal(&mut d, with(Modifier::Fade, Difficulty::Easy)).as_deref(), Some("@3 *  LANTERN DRIFT"));
    // ROSE open: LAUREL is next.
    medals(&mut d.fe.profile, TRACER_MEDAL_COUNT + 5);
    let n = BLASTER_MEDAL_COUNT - d.fe.profile.total_medals() - 1;
    assert_eq!(goal(&mut d, with(Modifier::OneLife, Difficulty::Easy)), Some(format!("@{n} = BLASTER LAUREL")));
    // The fortieth is news, and the line falls back to the stars.
    medals(&mut d.fe.profile, BLASTER_MEDAL_COUNT - 1);
    d.fe.song_finished(plain(Difficulty::Normal), &mut Vec::new());
    assert_eq!(goal(&mut d, with(Modifier::Mirror, Difficulty::Normal)).as_deref(), Some("@2 *  LANTERN DRIFT"));
    assert!(d.fe.layout().labels.iter().any(|x| x.text.contains("+ BLASTER LAUREL")), "named in the news");
    assert_eq!(goal(&mut d, with(Modifier::Fade, Difficulty::Normal)).as_deref(), Some("@2 *  LANTERN DRIFT"), "nothing left to open");
}

/// REWARDS' foot, right of BACK: "@n", the icon and the reward, per goal
/// line, right to left: missions, then medals.
fn reward_goals(d: &Driver) -> Vec<String> {
    let l = d.fe.rewards_layout();
    assert_no_collisions(&l, "rewards with goal lines");
    let back = &l.buttons[l.find(Act::Back).expect("BACK")];
    let foot = |y: f32| (y - 3.5 * ui::SMALL_PX - back.rect.y).abs() < 0.01;
    let mut heads: Vec<_> = l.labels.iter().filter(|x| x.text.starts_with('@') && foot(x.y)).collect();
    heads.sort_by(|a, b| b.x.total_cmp(&a.x));
    heads
        .into_iter()
        .map(|at| {
            assert!(at.colour == ui::DIM && at.x > back.rect.x + back.rect.hw, "dim, right of BACK");
            let what = l.labels.iter().filter(|x| x.x > at.x && x.y == at.y && !x.text.starts_with('@')).min_by(|a, b| a.x.total_cmp(&b.x)).expect("the reward");
            assert!(label_box(what).2 <= l.w / 2.0, "inside the panel");
            let icon = l.icons.iter().find(|m| m.x > at.x && m.x < what.x && (m.y - at.y).abs() < 0.03).map(|m| m.icon);
            let mark = match icon {
                Some(Icon::Spark) => "spark",
                Some(Icon::Medal) => "medal",
                other => panic!("no goal icon: {other:?}"),
            };
            format!("{} {mark} {}", at.text, what.text)
        })
        .collect()
}

#[test]
fn rewards_name_what_missions_and_medals_open_next() {
    use crate::profile::{ARENA_MISSIONS, SHELL_MISSIONS};
    let mut d = Driver::new();
    // A new player: both currencies at nothing.
    assert_eq!(reward_goals(&d), ["@24 spark ARENA REEF", "@10 medal TRACER ROSE"]);
    // The counts go down as they are earned, and the next reward follows.
    for i in 0..ARENA_MISSIONS[0].1 + 5 {
        d.fe.profile.add_missions(&format!("x{i}"), Difficulty::Easy, 1);
    }
    medals(&mut d.fe.profile, TRACER_MEDAL_COUNT + 1);
    let left = BLASTER_MEDAL_COUNT - TRACER_MEDAL_COUNT - 1;
    assert_eq!(reward_goals(&d), [format!("@{} spark SHELL ORBIT", SHELL_MISSIONS[0].1 - ARENA_MISSIONS[0].1 - 5), format!("@{left} medal BLASTER LAUREL")]);
    // The two longest names fit side by side.
    for i in d.fe.profile.total_missions()..SHELL_MISSIONS[0].1 {
        d.fe.profile.add_missions(&format!("w{i}"), Difficulty::Easy, 1);
    }
    let orchid = ARENA_MISSIONS[1].1 - SHELL_MISSIONS[0].1;
    assert_eq!(reward_goals(&d), [format!("@{orchid} spark ARENA ORCHID"), format!("@{left} medal BLASTER LAUREL")]);
    // Every medal reward open: only the missions' line is left, then none.
    medals(&mut d.fe.profile, BLASTER_MEDAL_COUNT);
    assert!(reward_goals(&d).iter().all(|g| g.contains("spark")) && reward_goals(&d).len() == 1);
    for i in d.fe.profile.total_missions()..SHELL_MISSIONS[2].1 {
        d.fe.profile.add_missions(&format!("y{i}"), Difficulty::Easy, 1);
    }
    assert!(reward_goals(&d).is_empty(), "nothing left to name");
}
