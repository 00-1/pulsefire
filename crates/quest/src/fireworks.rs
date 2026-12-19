//! A firework over the hills for each star on the results, rising behind the
//! panel and opening as the star pops (GAME_DESIGN §7). Everything is a
//! function of the star's age, so 72, 90 and 120 Hz draw the same frames and
//! nothing is allocated.

use pulsefire_core::geom::{v3, Vec3};
use pulsefire_game::ui::{PanelPose, GOLD};

use crate::game::{self, Scene, View};
use crate::math::QUAT_ID;
use crate::mesh::MeshId;
use crate::spark_tone;

/// Seconds the rocket climbs before its star pops.
const RISE_SECS: f32 = 0.6;
const BURST_SECS: f32 = 1.7;
const SHARDS: u32 = 40;
/// Blocks in a rocket's tail.
const TAIL: u32 = 5;
/// Beyond the panel, metres.
const DIST: f32 = 24.0;
/// Reach of a burst, metres.
const REACH: f32 = 5.0;
/// Right and up from the panel's centre: left of it, right of it, then over
/// it. Clear of its edges as the player sees them.
const PLACES: [(f32, f32); 3] = [(-16.5, 8.0), (16.5, 8.0), (0.0, 17.0)];
/// Where a rocket is first seen, under the panel's centre.
const GROUND: f32 = -3.0;

/// `ages`: seconds since each star popped, negative before (None: no star).
pub fn draw(scene: &mut Scene, panel: &PanelPose, ages: [Option<f64>; 3], view: &View) {
    let colours = [view.hands[0], view.hands[1], GOLD];
    for (i, age) in ages.into_iter().enumerate() {
        let Some(age) = age else { continue };
        let (age, (x, top), c) = (age as f32, PLACES[i], colours[i]);
        let mut block = |p: Vec3, size: f32, c: [f32; 3], lit: f32| {
            let w = panel.to_world(p);
            scene.push(MeshId::Cube, [w.x, w.y, w.z], [size; 3], QUAT_ID, [c[0], c[1], c[2], lit]);
        };
        if (-RISE_SECS..0.0).contains(&age) {
            for n in 0..TAIL {
                // Slows towards the top; the tail follows 40 ms apart.
                let u = (-age + 0.04 * n as f32) / RISE_SECS;
                if u < 1.0 {
                    let y = top - (top - GROUND) * u * u;
                    block(v3(x, y, -DIST), 0.32 - 0.05 * n as f32, c, 1.0 - 0.15 * n as f32);
                }
            }
        } else if (0.0..BURST_SECS).contains(&age) {
            let out = REACH * (1.0 - (-3.5 * age).exp());
            for n in 0..SHARDS {
                // Even directions over a ball, each shard a little off.
                let r = |salt: u32| game::hash01((n + 100 * i as u32).wrapping_mul(7919).wrapping_add(salt));
                let h = 1.0 - 2.0 * (n as f32 + 0.5) / SHARDS as f32;
                let (s, co) = (n as f32 * 2.399_963).sin_cos();
                let ring = (1.0 - h * h).sqrt();
                let reach = out * (0.85 + 0.15 * r(1));
                let k = age / (BURST_SECS * (0.7 + 0.3 * r(2)));
                if k >= 1.0 {
                    continue;
                }
                let p = v3(x + reach * ring * co, top + reach * h - 1.1 * age * age, -DIST + reach * ring * s);
                // Every fourth shard is white.
                let c = if n % 4 == 0 { [1.0; 3] } else { c };
                block(p, 0.42 * (1.0 - k * k), c, spark_tone::shard(n, k));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Instance;

    fn drawn(ages: [Option<f64>; 3]) -> Vec<Instance> {
        let mut s = Scene::default();
        let pose = PanelPose::in_front(v3(0.0, 1.6, 0.0), 0.7, 2.3, 0.1);
        draw(&mut s, &pose, ages, &View::default());
        s.lists[MeshId::Cube as usize].clone()
    }

    #[test]
    fn a_rocket_for_each_star_and_nothing_before_or_after() {
        assert!(drawn([None; 3]).is_empty());
        assert!(drawn([Some(-1.0), Some(2.0), None]).is_empty());
        assert_eq!(drawn([Some(-0.3), None, None]).len(), TAIL as usize);
        assert_eq!(drawn([Some(0.1), Some(0.1), Some(0.1)]).len(), 3 * SHARDS as usize);
    }

    /// Seen from where the player stands, no burst reaches the panel
    /// (1.6 by 1.3 m, 2.3 m away) in front of which the score is read.
    #[test]
    fn the_bursts_stay_clear_of_the_panel() {
        let eye = v3(0.0, 1.6, 0.0);
        let pose = PanelPose::in_front(eye, 0.0, 2.3, 0.1);
        let mut s = Scene::default();
        for step in 0..170 {
            let a = Some(f64::from(step) * 0.01);
            draw(&mut s, &pose, [a; 3], &View::default());
        }
        for i in &s.lists[MeshId::Cube as usize] {
            let k = 2.3 / -i.pos[2];
            let (x, y) = (i.pos[0] * k, (i.pos[1] - eye.y) * k + 0.1);
            assert!(x.abs() > 0.85 || y > 0.7, "{x} {y}");
        }
    }

    /// A burst goes out in the four flat lights of `spark_tone`, two of them
    /// mixed in the ball at each step, while its shards shrink smoothly.
    #[test]
    fn shards_go_out_in_flat_dithered_steps() {
        let mut used = [false; spark_tone::STEPS];
        let mut mixed = 0;
        let mut sizes = Vec::new();
        for step in 0..170 {
            let shards = drawn([Some(f64::from(step) * 0.01), None, None]);
            let mut here = [false; spark_tone::STEPS];
            for i in &shards {
                let l = spark_tone::LEVELS.iter().position(|v| *v == i.color[3]);
                let l = l.unwrap_or_else(|| panic!("light {} is not a flat level", i.color[3]));
                (used[l], here[l]) = (true, true);
            }
            if here.iter().filter(|h| **h).count() > 1 {
                mixed += 1;
            }
            if shards.len() == SHARDS as usize {
                sizes.push(shards[0].scale[0]);
            }
        }
        assert_eq!(used, [true; spark_tone::STEPS], "every level shows");
        assert!(mixed > 40, "two levels side by side in {mixed} frames");
        assert!(sizes.windows(2).all(|w| w[1] < w[0]), "the first shard shrinks every frame while all are out");
    }
}
