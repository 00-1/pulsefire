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
    sightlines(cam, out);
    clearance(cam, out);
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
        for (eye, view) in eyes().iter().enumerate() {
            let luma = |point| luminance(rgba, eye, view, point);
            let mut lowest = f32::INFINITY;
            for &(id, choice, inside, border) in &tips {
                let ratio = (luma(inside) + 0.05) / (luma(border) + 0.05);
                assert!(
                    ratio >= 4.5,
                    "{id} arena {choice} eye {eye}: arrow contrast {ratio}"
                );
                lowest = lowest.min(ratio);
            }
            println!(
                "eye {eye}: {} obstacle arrows at {distance} m, minimum tip contrast {lowest:.2}:1",
                tips.len()
            );
        }
    });
}

/// Compare identical frames at the warning with no obstacle, the original
/// uncut geometry, and the real gameplay draw. Deliberately put a boss
/// throw and an active slide behind the red edge, independent of the charter.
fn sightlines(cam: &mut Camera<'_>, out: &Path) {
    use super::{Hand, HandPose, Play, Profile};
    use pulsefire_core::Chart;

    let frame = i64::from(RATE);
    for (name, kind, notes) in [
        (
            "throw",
            Kind::Beam,
            "tap 1920 1 L d1\ntap 3840 2 R c2\ntap 4320 3 L e2\ntap 4800 4 R c2\ntap 5280 5 L e2\ntap 5760 6 R c2",
        ),
        ("slide", Kind::WallLeft, "hold 480 1 L c2.8 dur=960 path=c2.8>e2.8"),
    ] {
        let chart = Chart::parse(&format!(
            "pulsefire-chart 1\nsong t\nseed 1\ndifficulty hard\ntempo 0 120\n{notes}\n"
        ))
        .unwrap();
        let arena = Arena {
            seated: kind == Kind::WallLeft,
            ..Arena::default()
        };
        let o = Obstacle::at(kind, 1920, &chart.tempo, RATE, arena.seated);
        let mut play = Play::with_arena(&chart, RATE, arena);
        play.view = pulsefire::app::view_of(&Profile::default(), "glasswork");
        if arena.seated {
            let mut cues = Vec::new();
            for f in (frame / 2..=frame).step_by(480) {
                let t = f as f64 / f64::from(RATE);
                let p = play.judge.hold_cursor(&play.judge.holds()[0], f) - arena.head;
                let pose = HandPose {
                    pos: HEAD,
                    rot: math::quat_look([p.x, p.y, p.z]),
                    valid: true,
                };
                if f == frame / 2 {
                    play.shoot(f, Hand::Left, pose, t, &mut cues);
                }
                play.hold_input(f, f, [true, false], &[pose, HandPose::default()], [None; 2]);
                play.update(f, t, &mut cues);
            }
            assert_eq!(play.judge.active_hold(Hand::Left), Some(0));
        } else {
            play.set_boss([frame, 7 * frame]);
        }
        let mut scene = Scene::default();
        let draw = |p: &Play, s: &mut Scene| p.build_scene(frame, 1.0, 2.0, &[HandPose::default(); 2], s);
        draw(&play, &mut scene);
        let point = if arena.seated {
            let c = play.judge.hold_cursor(&play.judge.holds()[0], frame);
            [c.x, c.y, c.z]
        } else {
            let enemy = pulsefire::enemies::bodies(&scene).find(|i| i.scale[0] < 1.).unwrap();
            assert!(enemy.pos[1] > HEAD[1], "still leaving the boss, above its lane");
            [enemy.pos[0], enemy.pos[1], enemy.pos[2]]
        };
        let mut capture = |scene: &Scene, suffix: &str| {
            let mut samples = [[0u32; 25]; 2];
            cam.capture_checked(scene, &out.join(format!("obstacle-{name}-{suffix}.png")), |rgba| {
                let w = EYE as usize;
                for (eye, view) in eyes().iter().enumerate() {
                    let [x, y, _, clip_w] = math::transform(view, point);
                    let px = |p: f32| ((p / clip_w + 1.) * 0.5 * EYE as f32) as usize;
                    for (i, sample) in samples[eye].iter_mut().enumerate() {
                        let at = ((eye * w + px(y) + i / 5 - 2) * w + px(x) + i % 5 - 2) * 4;
                        *sample = u32::from_le_bytes(rgba[at..at + 4].try_into().unwrap());
                    }
                }
            });
            samples
        };
        let reference = capture(&scene, "open");
        obstacles::scene(&mut scene, &play.view, &[o], frame, RATE, &arena, 1., 1.);
        let before = capture(&scene, "uncut");
        play.set_obstacles(vec![o]);
        scene.clear();
        draw(&play, &mut scene);
        let after = capture(&scene, "play");
        for eye in 0..2 {
            let changed = |pixels: &[u32; 25]| reference[eye].iter().zip(pixels).filter(|(a, b)| a != b).count();
            let (old, new) = (changed(&before[eye]), changed(&after[eye]));
            println!("{name} eye {eye}: {old} of 25 centre pixels covered before, {new} in play");
            assert!(
                old > 0 && new == 0,
                "{name} eye {eye}: expected a real obstruction, then a clear aim point"
            );
        }
    }
}

fn luminance(rgba: &[u8], eye: usize, view: &math::Mat4, point: [f32; 3]) -> f32 {
    let w = EYE as usize;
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
}

/// Move both eyes with the simulated head. Draw the same frame without
/// sights (no guns here) to isolate the added HUD tiles and shader work.
fn clearance(cam: &mut Camera<'_>, out: &Path) {
    use super::{HandPose, Play, Profile};
    use pulsefire_core::Chart;
    use Kind::*;

    let chart = Chart::parse(
        "pulsefire-chart 1\nsong t\nseed 1\ndifficulty hard\ntempo 0 120\ntap 2040 1 L c2\ntap 2400 2 R e1\n",
    )
    .unwrap();
    let mut scene = Scene::default();
    let mut plain = Scene::default();
    for (name, kind, seated, reach, ms, tiles) in [
        ("right", WallLeft, false, 0.50, -500, 10),
        ("seated", WallRight, true, 0.85, -300, 10),
        ("duck", Beam, false, 1.10, -10, 10),
        ("pass", WallRight, true, 1.10, 90, 9),
        ("hit", WallLeft, false, 0.90, 90, 11),
    ] {
        let arena = Arena {
            head: v3(0., if seated { 1.1 } else { HEAD[1] }, 0.),
            seated,
            ..Arena::default()
        };
        let o = Obstacle::at(kind, 1920, &chart.tempo, RATE, seated);
        let mut play = Play::with_arena(&chart, RATE, arena);
        play.set_obstacles(vec![o]);
        play.view = pulsefire::app::view_of(&Profile::default(), "glasswork");
        play.view.reduce_motion = seated;

        let h = arena.head + o.way_out().norm() * (reach * o.clear);
        let shift = math::view(math::QUAT_ID, [h.x, h.y - HEAD[1], h.z]);
        let views = eyes().map(|eye| math::mul(&eye, &shift));
        let frame = o.frame + ms * 48;
        let mut cues = Vec::new();
        for f in [o.frame - 4800, o.frame, frame]
            .into_iter()
            .filter(|f| *f <= frame)
        {
            let t = f as f64 / f64::from(RATE);
            play.head_input(f, f, Some([h.x, h.y, h.z]), t, &mut cues);
            play.update(f, t, &mut cues);
        }
        let t = frame as f64 / f64::from(RATE);
        for (show, s) in [(false, &mut plain), (true, &mut scene)] {
            s.clear();
            play.build_scene_with(frame, t, t * 2., None, show, &[HandPose::default(); 2], s);
        }
        let mesh = MeshId::Tile as usize;
        let added = scene.lists[mesh]
            .strip_prefix(plain.lists[mesh].as_slice())
            .unwrap();
        assert_eq!(
            added.len(),
            tiles * if kind == Beam { 2 } else { 1 },
            "{name}"
        );
        let before = cam.draw_from(&plain, &views, None, |_| {});
        let mut lowest = f32::INFINITY;
        let path = out.join(format!("clearance-{name}.png"));
        let after = cam.draw_from(&scene, &views, Some(&path), |rgba| {
            for (eye, view) in views.iter().enumerate() {
                for sign in added.chunks_exact(tiles) {
                    // The upper left of the backing stays empty on all three glyphs.
                    let b = &sign[0];
                    let bg = [
                        b.pos[0] - 0.23 * b.scale[0],
                        b.pos[1] + 0.41 * b.scale[0],
                        b.pos[2],
                    ];
                    let dark = luminance(rgba, eye, view, bg);
                    for tile in &sign[2..] {
                        let [x, y, z, _] = tile.pos;
                        let contrast =
                            (luminance(rgba, eye, view, [x, y, z]) + 0.05) / (dark + 0.05);
                        assert!(
                            contrast >= 3.0,
                            "{name} eye {eye}: contrast {contrast} on {tile:?}"
                        );
                        lowest = lowest.min(contrast);
                    }
                }
            }
        });
        if let (Some(a), Some(b)) = (before, after) {
            let verts = (b[0] - a[0]) / 2;
            let fragments = (b[1] as i64 - a[1] as i64) / 2;
            println!("clearance-{name}: {lowest:.2}:1 minimum contrast, +{verts} vertices, {fragments:+} fragments per eye");
        }
    }
}
