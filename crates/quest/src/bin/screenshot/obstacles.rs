//! Stereo contrast of the movement cue at four beats and at the two-beat warning.
use super::{eyes, math, Camera, Path, Scene, EYE, HEAD, RATE};
use pulsefire::{game::View, mesh::MeshId, obstacles};
use pulsefire_audio::song::CATALOGUE;
use pulsefire_core::geom::v3;
use pulsefire_core::judge::Arena;
use pulsefire_core::obstacle::{Kind, Obstacle, M_PER_BEAT};
use pulsefire_core::tempo::{TempoMap, PPQ};
use pulsefire_game::catalogue;

/// Catalogue order, then the moor in Dusk, Aurora and Midnight. Put the
/// top two rows against light and the others against the dark clear colour.
/// Left walls are standing, right walls seated. Use a fixed tempo and no
/// other gameplay so that neither shots nor a chart edit can move the test.
pub(super) fn probe(cam: &mut Camera<'_>, out: &Path) {
    capture(cam, out, 2, "obstacle-materials.png");
    capture(cam, out, 4, "obstacle-materials-far.png");
}

fn capture(cam: &mut Camera<'_>, out: &Path, beats: u64, name: &str) {
    let distance = beats as f32 * M_PER_BEAT;
    let mut scene = Scene::default();
    scene.push(
        MeshId::Tile,
        [0., HEAD[1] + 3.5, -distance - 0.5],
        [14., 7., 1.],
        math::QUAT_ID,
        [0.55, 0.55, 0.55, 1.],
    );
    let tempo = TempoMap::constant(120_000);
    let stock = CATALOGUE.into_iter().map(|song| (song.id, 0));
    let moor = (1..=3).map(|choice| ("first-light", choice));
    let mut tips = Vec::new();
    for (i, (id, choice)) in stock.chain(moor).enumerate() {
        let (arena, sun) = catalogue::arena_palette(choice, id);
        let view = View {
            arena,
            sun,
            theme: catalogue::theme(id),
            ..View::default()
        };
        let (x, kind) = [
            (-3.3, Kind::WallLeft),
            (-1.5, Kind::Beam),
            (1.5, Kind::Beam),
            (3.3, Kind::WallRight),
        ][i % 4];
        let arena = Arena {
            head: v3(x, HEAD[1] + 3.9 - (i / 4) as f32 * 2.4, HEAD[2]),
            seated: kind == Kind::WallRight,
            ..Arena::default()
        };
        let o = Obstacle::at(kind, beats * u64::from(PPQ), &tempo, RATE, arena.seated);
        let start = scene.lists[MeshId::Tile as usize].len();
        obstacles::scene(&mut scene, &view, &[o], 0, RATE, &arena, 1., 1.);

        // Five outline tiles then five white ones. Sample the centre of
        // the point and halfway across its border towards the safe opening.
        let tiles = &scene.lists[MeshId::Tile as usize][start..];
        assert_eq!(tiles.len(), 10);
        let (back, tip) = (&tiles[2], &tiles[7]);
        let step = o.way_out().norm() * (0.25 * (back.scale[0] + tip.scale[0]));
        let inside = [tip.pos[0], tip.pos[1], tip.pos[2]];
        let border = [back.pos[0] + step.x, back.pos[1] + step.y, back.pos[2]];
        tips.push((id, choice, inside, border));
    }

    cam.capture_checked(&scene, &out.join(name), |rgba| {
        let w = EYE as usize;
        for (eye, view) in eyes().iter().enumerate() {
            let luma = |point| {
                let [x, y, _, clip_w] = math::transform(view, point);
                let px = |p: f32| ((p / clip_w + 1.) * 0.5 * EYE as f32) as usize;
                let at = ((eye * w + px(y)) * w + px(x)) * 4;
                let [r, g, b] = [0, 1, 2].map(|i| {
                    let v = f32::from(rgba[at + i]) / 255.;
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                });
                0.2126 * r + 0.7152 * g + 0.0722 * b
            };
            let mut lowest = f32::INFINITY;
            for &(id, choice, inside, border) in &tips {
                let ratio = (luma(inside) + 0.05) / (luma(border) + 0.05);
                assert!(ratio >= 4.5, "{id} arena {choice} eye {eye}: arrow contrast {ratio}");
                lowest = lowest.min(ratio);
            }
            println!(
                "eye {eye}: {} obstacle arrows at {distance} m, minimum tip contrast {lowest:.2}:1",
                tips.len()
            );
        }
    });
}
