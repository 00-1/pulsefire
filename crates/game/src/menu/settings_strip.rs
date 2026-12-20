//! Indicators beneath non-toggle settings.

use super::{ui, Act, Key, Layout, Rect, HAND_COLOURS, TRACER_COLOURS};
use crate::profile::{Settings, FIRE_POINTS};

const W: f32 = 0.34;
const OFF: [f32; 3] = [0.14, 0.17, 0.24];

/// The value of setting `k` as a thin strip under its text: colours for the
/// colour sets, one cell per choice, or a level filled from its neutral
/// point (zero, or 100% for speed and brightness).
pub(super) fn draw(l: &mut Layout<Act>, s: &Settings, k: Key, pull: [f32; 2], x: f32, y: f32) {
    const H: f32 = 0.010;
    let v = s.get(k);
    let (lo, hi, step, _) = k.range();
    let mut cells = |n: usize, colour: &dyn Fn(usize) -> [f32; 3]| {
        let w = W / n as f32;
        for i in 0..n {
            l.fill(Rect::new(x - W * 0.5 + w * (i as f32 + 0.5), y, w - 0.010, H), colour(i), 1.0);
        }
    };
    let (_, left, right) = HAND_COLOURS[s.get(Key::HandColours) as usize];
    let hands = [left, right];
    match (k, v) {
        (Key::FirePoint, _) => pull_strip(l, v, hands, pull, x, y),
        // Choice 0 takes each hand's own colour.
        (Key::HandColours, _) | (Key::TracerColour, 0) => cells(2, &|i| hands[i]),
        (Key::TracerColour, _) => cells(1, &|_| TRACER_COLOURS[v as usize].1),
        (Key::DominantHand | Key::FireButton | Key::RefreshRate | Key::RideSpeed | Key::Arena | Key::Shell | Key::Obstacles, _) => {
            let chosen = ((v - lo) / step) as usize;
            cells(((hi - lo) / step) as usize + 1, &|i| if i == chosen { ui::GOLD } else { OFF });
        }
        _ => {
            let at = |v: i32| W * ((v - lo) as f32 / (hi - lo) as f32 - 0.5);
            let neutral = if matches!(k, Key::ApproachSpeed | Key::Brightness) { 100 } else { 0 };
            let (a, b) = (at(v.min(neutral)), at(v.max(neutral)));
            l.fill(Rect::new(x, y, W, H * 0.5), OFF, 1.0);
            if lo < neutral {
                // A tick marks the neutral point of a two-sided range.
                l.fill(Rect::new(x + at(neutral), y, 0.004, H), ui::DIM, 1.0);
            }
            if b > a {
                l.fill(Rect::new(x + (a + b) * 0.5, y, b - a, H), ui::GOLD, 1.0);
            }
        }
    }
}

/// PULL: the whole pull as a strip, a mark at every choice (the chosen one
/// gold) and how far each hand's button is pulled now, left over right.
fn pull_strip(l: &mut Layout<Act>, chosen_index: i32, [left, right]: [[f32; 3]; 2], pull: [f32; 2], x: f32, y: f32) {
    const H: f32 = 0.012;
    l.fill(Rect::new(x, y, W, H), OFF, 1.0);
    for (depth, colour, dy) in [(pull[0], left, 0.25 * H), (pull[1], right, -0.25 * H)] {
        if depth > 0.0 {
            l.fill(Rect::new(x - W * 0.5 * (1.0 - depth), y + dy, W * depth, 0.4 * H), colour, 1.0);
        }
    }
    for (i, &percent) in FIRE_POINTS.iter().enumerate().skip(1) {
        let chosen = i as i32 == chosen_index;
        let (w, h, colour) = if chosen { (0.008, 1.6 * H, ui::GOLD) } else { (0.004, H, ui::DIM) };
        l.fill(Rect::new(x + W * (percent as f32 / 100.0 - 0.5), y, w, h), colour, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::tests::{assert_no_collisions, Driver};

    /// Every row has its own icon and fits at each end of its range, and the
    /// strip under a value follows it.
    #[test]
    fn settings_rows_are_led_by_icons_and_show_their_level() {
        for (i, a) in Key::ALL.iter().enumerate() {
            assert!(Key::ALL[i + 1..].iter().all(|b| b.icon() != a.icon()), "{a:?} shares its icon");
            assert!(a.label().split(' ').count() <= 2, "{a:?}");
        }
        let gold = |l: &Layout<Act>, y: f32| -> Vec<Rect> {
            l.fills.iter().filter(|f| f.1 == ui::GOLD && (f.0.y - y).abs() < 0.04).map(|f| f.0).collect()
        };
        let mut d = Driver::new();
        for at_max in [false, true] {
            for k in Key::ALL {
                let (lo, hi, _, _) = k.range();
                d.fe.profile.settings.set(k, if at_max { hi } else { lo });
            }
            for p in 0..d.fe.settings_pages() {
                d.fe.settings_page = p;
                let l = d.fe.settings_layout();
                assert_no_collisions(&l, &format!("settings page {} at max {at_max}", p + 1));
                for k in d.fe.settings_rows(p) {
                    assert!(l.icons.iter().any(|m| m.icon == k.icon()), "{k:?}");
                }
            }
        }
        d.fe.settings_page = d.fe.settings_page_of(Key::MusicVolume).unwrap();
        let mut widths = Vec::new();
        for v in [0, 50, 100] {
            d.fe.profile.settings.set(Key::MusicVolume, v);
            let l = d.fe.settings_layout();
            let y = l.buttons[l.find(Act::Inc(Key::MusicVolume)).unwrap()].rect.y;
            widths.push(gold(&l, y).iter().map(|r| 2.0 * r.hw).sum::<f32>());
        }
        assert!(widths[0] == 0.0 && widths[1] > 0.1 && (widths[2] - 2.0 * widths[1]).abs() < 1e-5, "{widths:?}");
        // Two-sided: early and late fill opposite sides of the zero mark.
        d.fe.settings_page = d.fe.settings_page_of(Key::AimAngle).unwrap();
        let mut side = |v: i32| {
            d.fe.profile.settings.set(Key::AimAngle, v);
            let l = d.fe.settings_layout();
            let b = l.buttons[l.find(Act::Inc(Key::AimAngle)).unwrap()].rect;
            gold(&l, b.y).first().map(|r| r.x - 0.32)
        };
        assert!(side(-10).unwrap() < 0.0 && side(10).unwrap() > 0.0 && side(0).is_none());
    }
}
