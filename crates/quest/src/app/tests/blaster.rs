//! The blaster a player wears is the one drawn, and only once it is earned.
use super::*;
use pulsefire_game::profile::{Record, BLASTERS};
use pulsefire_core::score::Grade;
use pulsefire_game::Act;

/// Stars enough for DRUM, the second blaster, and no more.
fn profile(stars: u32, worn: i32) -> Profile {
    let mut p = Profile::default();
    for i in 0..stars.div_ceil(3) {
        let r = Record {
            difficulty: Difficulty::Easy,
            chart_hash: 0,
            score: 1,
            acc_bp: 9_000,
            grade: Grade::A,
            full_combo: false,
            no_fail: false,
            plays: 1,
            stars: 3,
            assist: false,
        };
        p.insert(&format!("song{i}"), r);
    }
    assert_eq!(p.total_stars(), stars);
    p.settings.set(Key::Blaster, worn);
    p
}

/// The cubes about the hands, whatever way they point.
fn guns(rig: &Rig) -> Vec<[u32; 7]> {
    let hand = rig.hand_pos;
    let mut v: Vec<_> = rig.scene.lists[MeshId::Cube as usize].iter()
        .filter(|i| (0..3).all(|k| (i.pos[k] - hand[k]).abs() < 0.3))
        .map(|i| [i.scale[0], i.scale[1], i.scale[2], i.color[0], i.color[1], i.color[2], i.color[3]].map(f32::to_bits))
        .collect();
    v.sort_unstable();
    v
}

fn rest(rig: &mut Rig, aim: Option<[f32; 3]>) -> Vec<[u32; 7]> {
    for _ in 0..60 {
        rig.step(&[], aim, false);
    }
    guns(rig)
}

#[test]
fn the_worn_blaster_is_drawn_and_a_locked_one_is_not() {
    let need = BLASTERS[1].1;
    let worn = |stars, i| view_of(&profile(stars, i), "glasswork").blaster;
    assert_eq!((worn(need, 1), worn(need, 2), worn(0, 1), worn(need, 0)), (1, 0, 0, 0));

    let title = |stars, i| rest(&mut Rig::with_profile(profile(stars, i)), None);
    let (pulse, drum) = (title(need, 0), title(need, 1));
    assert!(!pulse.is_empty());
    assert_ne!(pulse, drum, "the model that was chosen");
    assert_eq!(title(0, 1), pulse, "not earned");
}

#[test]
fn a_blaster_tried_on_in_rewards_comes_off_again() {
    let mut rig = Rig::with_profile(profile(BLASTERS[1].1, 1));
    let before = rest(&mut rig, None);
    rig.press(Act::Records);
    rig.press(Act::Rewards);
    let b = {
        rig.step(&[], None, false);
        let l = rig.app.fe.layout();
        let last = Act::Equip(Key::Blaster, BLASTERS.len() as u8 - 1);
        l.buttons[l.find(last).expect("a row for every blaster")].rect
    };
    let w = rig.app.fe.pose().to_world(Vec3 { x: b.x, y: b.y, z: 0.0 });
    let aim = [w.x - rig.hand_pos[0], w.y - rig.hand_pos[1], w.z - rig.hand_pos[2]];
    let tried = rest(&mut rig, Some(aim));
    assert_eq!(rig.app.fe.reward_preview().expect("a preview").blaster, BLASTERS.len() - 1);
    assert_ne!(tried, before);
    rig.press(Act::Back);
    assert_eq!(rest(&mut rig, None), before, "back to the worn one");
    assert_eq!(rig.app.fe.profile.settings.get(Key::Blaster), 1);
}
