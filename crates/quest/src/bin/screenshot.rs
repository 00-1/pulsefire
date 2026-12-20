//! Headless screenshots of real gameplay frames through the Quest renderer.
//!
//! Runs `pulsefire::render::Renderer` (the same code the APK uses) on any
//! Vulkan 1.1 device with multiview — in CI that is Mesa's lavapipe — and
//! writes side-by-side stereo PNGs. Usage: `screenshot <out-dir> [arenas]`
//! (`arenas`: only the per-song arena gallery, a few seconds; `store`: the
//! pictures for the store page, and `film`: moving pictures with sound, both
//! only when asked for).

#[path = "screenshot/dither.rs"]
mod dither;
#[path = "screenshot/film.rs"]
mod film;
#[path = "screenshot/flashes.rs"]
mod flashes;
#[path = "screenshot/half.rs"]
mod half;
#[path = "screenshot/legible.rs"]
mod legible;
#[path = "screenshot/store.rs"]
mod store;
#[path = "screenshot/targets.rs"]
mod targets;

use std::path::{Path, PathBuf};

use ash::vk;
use pulsefire::app::Shot;
use pulsefire::game::{HandPose, Play, Scene};
use pulsefire::harness::{Driver, HAND};
use pulsefire::math;
use pulsefire::render::{Renderer, VIEW_COUNT};
use pulsefire_audio::song::{find, Song};
use pulsefire_core::modifier::Modifier;
use pulsefire_core::chart::{Difficulty, Hand, NoteKind};
use pulsefire_core::judge::TargetState;
use pulsefire::perf::AudioFacts;
use pulsefire_game::{Act, Key, Profile, Screen};

const RATE: u32 = 48_000;
const EYE: u32 = 960;
const FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;
const CLEAR: [f32; 4] = [0.004, 0.006, 0.020, 1.0];
const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "screens".into()));
    std::fs::create_dir_all(&out).expect("create output dir");
    unsafe { run(&out) }
}

struct Camera<'a> {
    gpu: &'a Gpu,
    renderer: &'a mut Renderer,
    targets: &'a pulsefire::render::Targets,
    image: vk::Image,
    extent: vk::Extent2D,
    /// Fragments counted for an empty scene: lavapipe counts its clears.
    blank: Option<u64>,
    /// GPU work of every capture, by picture name.
    work: Vec<(String, Work)>,
}

/// What one frame asks of the GPU, per eye. Fragments are in screens (1.0 =
/// every pixel shaded once). It ranks scenes and catches growth; it is not a
/// time. The rasteriser counts 4x4 blocks, so thin shapes read high.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Work {
    /// Before the instance upload cap.
    instances: usize,
    /// All fragments, and those of the additive glow pass alone.
    screens: f64,
    glow: f64,
    /// Vertex shader runs, thousands.
    kverts: f64,
}

/// Most work a picture may ask for. The heaviest on 2026-12-18 were 1.5
/// screens (the drop opening) and 64 thousand vertices (song select).
const MAX_SCREENS: f64 = 2.2;
const MAX_KVERTS: f64 = 100.0;

impl Camera<'_> {
    /// Render `scene` from the fixed head pose and write a stereo PNG;
    /// returns the instances drawn or culled, so a dropped one is missed.
    fn capture(&mut self, scene: &Scene, path: &Path) -> usize {
        self.capture_checked(scene, path, |_| {})
    }

    fn capture_checked(&mut self, scene: &Scene, path: &Path, check: impl FnOnce(&[u8])) -> usize {
        // The same scene without its glow first: the difference is the glow's.
        let mut plain = Scene::default();
        for (m, list) in scene.lists.iter().enumerate().filter(|(m, _)| !pulsefire::mesh::is_glow(*m)) {
            plain.lists[m].clone_from(list);
        }
        plain.ground.clone_from(&scene.ground);
        let without = self.draw(&plain, None, |_| {});
        if self.blank.is_none() {
            self.blank = self.draw(&Scene::default(), None, |_| {}).map(|n| n[1]);
        }
        // Last: the caller reads its instance count.
        let all = self.draw(scene, Some(path), check);
        if let (Some(a), Some(b), Some(blank)) = (all, without, self.blank) {
            let eyes = f64::from(self.extent.width * self.extent.height) * f64::from(VIEW_COUNT);
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let work = Work { instances: scene.len(), screens: a[1].saturating_sub(blank) as f64 / eyes, glow: a[1].saturating_sub(b[1]) as f64 / eyes, kverts: a[0] as f64 / f64::from(VIEW_COUNT) / 1e3 };
            self.work.push((name, work));
        }
        self.renderer.last_instances + self.renderer.last_culled
    }

    /// Draw a frame, optionally to a PNG; returns the vertex and fragment
    /// shader runs if the device counts them.
    fn draw(&mut self, scene: &Scene, path: Option<&Path>, check: impl FnOnce(&[u8])) -> Option<[u64; 2]> {
        self.draw_from(scene, &eyes(), path, check)
    }

    fn draw_from(&mut self, scene: &Scene, views: &[math::Mat4; 2], path: Option<&Path>, check: impl FnOnce(&[u8])) -> Option<[u64; 2]> {
        let read = path.map(|p| {
            |data: &[u8]| {
                write_stereo_png(p, data, EYE);
                check(data);
            }
        });
        self.render(scene, views, CLEAR, read)
    }

    /// Draw a frame and hand `read` both layers, RGBA.
    fn render(&mut self, scene: &Scene, views: &[math::Mat4; 2], clear: [f32; 4], read: Option<impl FnOnce(&[u8])>) -> Option<[u64; 2]> {
        let gpu = self.gpu;
        unsafe {
            let cmd = gpu
                .device
                .allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(gpu.pool).command_buffer_count(1))
                .expect("cmd")[0];
            gpu.device.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default()).expect("begin");
            if let Some(q) = gpu.stats {
                gpu.device.cmd_reset_query_pool(cmd, q, 0, 1);
                gpu.device.cmd_begin_query(cmd, q, 0, vk::QueryControlFlags::empty());
            }
            self.renderer.record(cmd, 0, self.targets, 0, scene, views, clear);
            if let Some(q) = gpu.stats {
                gpu.device.cmd_end_query(cmd, q, 0);
            }
            let back = read.map(|r| (r, readback(gpu, cmd, self.image, self.extent)));
            gpu.device.end_command_buffer(cmd).expect("end");
            gpu.device
                .queue_submit(gpu.queue, &[vk::SubmitInfo::default().command_buffers(&[cmd])], vk::Fence::null())
                .expect("submit");
            gpu.device.device_wait_idle().expect("idle");
            if let Some((read, (buf, buf_mem, bytes))) = back {
                let ptr = gpu.device.map_memory(buf_mem, 0, bytes, vk::MemoryMapFlags::empty()).expect("map") as *const u8;
                let data = std::slice::from_raw_parts(ptr, bytes as usize);
                read(data);
                gpu.device.unmap_memory(buf_mem);
                gpu.device.destroy_buffer(buf, None);
                gpu.device.free_memory(buf_mem, None);
            }
            gpu.device.free_command_buffers(gpu.pool, &[cmd]);
            gpu.stats.map(|q| {
                let mut n = [[0u64; 2]];
                gpu.device.get_query_pool_results(q, 0, &mut n, vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT).expect("statistics");
                n[0]
            })
        }
    }

    /// Capture the driver's current scene as `<name>.png`, checking the screen.
    fn app(&mut self, d: &Driver, out: &Path, name: &str, want: Screen) {
        assert_eq!(d.screen(), want, "{name}: wrong screen");
        let path = out.join(format!("{name}.png"));
        let n = self.capture(&d.scene, &path);
        println!("{}: {:?} instances {n}", path.display(), d.screen());
        assert!(n > 50, "{name}: scene unexpectedly empty");
    }
}

/// Play through the first step of the ramp, keeping the other menu
/// captures' song choices and profile intact.
fn endless_boss(cam: &mut Camera, out: &Path) {
    use pulsefire::{boss, enemies};
    let mut d = Driver::new(Profile::default());
    d.press(Act::Tour);
    d.press(Act::PrevTour);
    d.press(Act::StartTour);
    let up = |d: &Driver| enemies::bodies(&d.scene).any(|b| b.scale[2] == boss::SIZE && b.pos[..3] == boss::CENTRE);
    d.bot_until(90 * 240, up);
    // Let some plates come off and catch the next wave on its way in.
    d.bot_until(90 * 3, |_| false);
    assert_eq!(d.app.fe.endless_run().unwrap().cleared, 2);
    assert!(up(&d), "the boss is behind the targets in DROP 3");
    cam.app(&d, out, "app-endless-boss", Screen::Playing);
    d.bot_until(90 * 30, |d| !up(d));
    d.bot_until(16, |_| false);
    assert_eq!(d.app.fe.endless_run().unwrap().cleared, 2);
    assert!(!up(&d), "the boss breaks before the next drop");
    cam.app(&d, out, "app-endless-burst", Screen::Playing);
}

/// The lessons' demonstrations, each while its ghost is in flight.
fn lesson_demos(cam: &mut Camera, out: &Path) {
    use pulsefire_game::tutorial::{later_bits, stage_chart, Stage, Tutorial};
    const RATE: u32 = 48_000;
    let hands = [HandPose::default(); 2];
    use pulsefire_core::judge::{Form, Target};
    type Pick = fn(&Target) -> bool;
    let shots: [(Stage, &str, f64, Pick); 5] = [
        (Stage::Twins, "demo-twin", 0.2, |_| true),
        (Stage::Bursts, "demo-burst", 0.9, |_| true),
        (Stage::Tough, "demo-cross", 0.08, |t| matches!(t.form, Form::Shard { first: false })),
        (Stage::Tough, "demo-guard", 0.08, |t| matches!(t.form, Form::Guard { .. })),
        (Stage::Mines, "demo-mine", 0.35, |t| t.kind == NoteKind::Mine),
    ];
    for (stage, name, secs, pick) in shots {
        let mut play = Play::new(&stage_chart(stage, 4), RATE, [0.0, 1.6, 0.0]);
        play.view.demo = stage.demo();
        let due = play.judge.targets().iter().find(|t| pick(t)).unwrap().frame;
        let frame = due - (secs * f64::from(RATE)) as i64;
        let mut scene = Scene::default();
        // Age out the earlier misses before capturing a later TOUGH shot.
        if stage == Stage::Tough {
            play.update(frame - 4_800, 0.0, &mut Vec::new());
        }
        // Twice, so that a shot fired by the first is 50 ms old.
        for (at, t) in [(frame - 2_400, 1.0), (frame, 1.05)] {
            play.update(at, t, &mut Vec::new());
        }
        play.build_scene(frame, 1.05, 0.5, &hands, &mut scene);
        cam.capture(&scene, &out.join(format!("{name}.png")));
    }
    // The MINE lesson's closing gate, half a beat before its target, without
    // the misses of the unplayed bars before it.
    let mut chart = stage_chart(Stage::Mines, 4);
    let last = chart.notes.last().unwrap().tick;
    chart.notes.retain(|n| n.tick + u64::from(pulsefire_core::tempo::PPQ) >= last);
    let mut play = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
    let gate = play.judge.targets().iter().rev().find(|t| t.kind == NoteKind::Mine).unwrap().frame;
    let frame = gate - (0.67 * f64::from(RATE)) as i64;
    play.update(frame, 1.0, &mut Vec::new());
    let mut scene = Scene::default();
    play.build_scene(frame, 1.0, 0.5, &hands, &mut scene);
    cam.capture(&scene, &out.join("demo-gate.png"));
    // Ghost shots reaching for the first slug, half way in.
    let t = Tutorial::warm_up(later_bits([Stage::Slug]), None).unwrap();
    let mut play = Play::new(&t.chart(4), RATE, [0.0, 1.6, 0.0]);
    let slugs = t.obstacles(4, RATE, false);
    let fired = slugs[0].fired(RATE);
    play.set_obstacles(slugs);
    play.view.demo = t.stage().demo();
    for (name, secs) in [("demo-slug", 0.8), ("demo-slug-near", 1.7)] {
        let frame = fired + (secs * f64::from(RATE)) as i64;
        play.update(frame, 1.0 + secs, &mut Vec::new());
        let mut scene = Scene::default();
        play.build_scene(frame, 1.0 + secs, 0.5, &hands, &mut scene);
        cam.capture(&scene, &out.join(format!("{name}.png")));
    }
}

/// Every front-end screen, reached through the real `App` with a pointer and
/// a perfect bot on a lock-step audio deck (`pulsefire::harness`).
fn app_screens(cam: &mut Camera, out: &Path) {
    const S: usize = 90; // display frames per second
    endless_boss(cam, out);
    let mut d = Driver::new(Profile::default());
    d.app.fe.set_guided(true);
    d.idle(S / 2);
    cam.app(&d, out, "app-welcome", Screen::Welcome);
    d.press(Act::Back);
    d.idle(S / 2);
    cam.app(&d, out, "app-title", Screen::Title);
    // The name breaks: one letter in the air, one just hit.
    d.shoot_letter(3);
    d.idle(S / 5);
    d.shoot_letter(6);
    d.idle(3);
    cam.app(&d, out, "app-title-shot", Screen::Title);

    d.press(Act::Settings);
    d.idle(S / 4);
    cam.app(&d, out, "app-settings", Screen::Settings);
    // AUDIO tab: volumes and the CALIBRATE row (GAME_DESIGN §7).
    if let Some(p) = d.app.fe.settings_page_of(Key::MusicVolume) {
        d.press(Act::Page(p as u8));
        d.idle(S / 4);
        cam.app(&d, out, "app-settings-audio", Screen::Settings);
    }
    d.press(Act::Back);

    // Tutorial: first lesson with its label and pips, then pause over it.
    d.press(Act::Tutorial);
    d.idle(S / 2);
    cam.app(&d, out, "app-tutorial-start", Screen::Playing);
    d.shoot_start_target();
    d.bot_until(S * 9, |_| false);
    cam.app(&d, out, "app-tutorial", Screen::Playing);
    d.app.pause(&mut d.host);
    d.idle(S / 3);
    cam.app(&d, out, "app-paused", Screen::Paused);
    // Audio given up mid-song: NO AUDIO + RETRY beside the pause menu.
    d.app.set_audio_off(true);
    d.idle(S / 6);
    cam.app(&d, out, "app-paused-no-audio", Screen::Paused);
    d.app.set_audio_off(false);
    d.press(Act::QuitSong);

    // Song select on a real song with its preview running.
    while d.app.fe.songs[d.app.fe.selected_song()].tutorial {
        d.press(Act::NextSong);
    }
    d.idle(S);
    cam.app(&d, out, "app-song-select", Screen::SongSelect);

    // No shots: health drains, the fail sweep runs, then FAILED results.
    d.press(Act::Start);
    d.idle(S);
    cam.app(&d, out, "app-count-in", Screen::Playing);
    d.idle(S * 2);
    cam.app(&d, out, "app-play-start", Screen::Playing);
    let mut waited = 0;
    while d.screen() != Screen::Results && waited < S * 240 {
        d.idle(1);
        waited += 1;
    }
    grade_landed(&mut d, S);
    cam.app(&d, out, "app-results-failed", Screen::Results);

    // Retry with the perfect bot to a clear (stars, histogram, REPLAY).
    d.press(Act::Retry);
    // The finish moment half a second in, then on to the results.
    let mut frames = d.bot_until(S * 400, |d| d.app.running().is_some_and(|(p, ..)| p.finale.is_some()));
    frames += d.bot_until(S * 3 / 4, |_| false);
    cam.app(&d, out, "app-finale", Screen::Playing);
    frames += d.bot_until(S * 10, |d| d.screen() == Screen::Results);
    for s in &d.strays {
        println!("bot {s}");
    }
    let (r, _) = d.app.fe.result().expect("result");
    println!("cleared run: {frames} frames, counts {:?}, max combo {}, full combo {}, acc {}", r.counts, r.max_combo, r.full_combo, r.acc_bp);
    // The third star's firework just opened, with the first two still falling.
    for _ in 0..S * 8 {
        if d.app.fe.star_ages()[2].is_some_and(|a| a >= 0.2) {
            break;
        }
        d.idle(1);
    }
    cam.app(&d, out, "app-results-fireworks", Screen::Results);
    grade_landed(&mut d, S);
    cam.app(&d, out, "app-results-clear", Screen::Results);

    d.press(Act::WatchReplay);
    d.idle(S * 20);
    cam.app(&d, out, "app-replay", Screen::Replay);
    // Any trigger stops watching and returns to the results.
    let shot = Shot { hand: 1, pose: HandPose { pos: HAND, rot: math::QUAT_ID, valid: true }, mono_ns: d.t_ns };
    d.step(&[shot], None);
    d.idle(S / 4);
    d.press(Act::ToSongSelect);

    // The same chart again, a few notes missed: behind the best run's pace.
    d.press(Act::Start);
    d.idle(1);
    std::thread::sleep(std::time::Duration::from_millis(500)); // the pace worker
    d.bot_until(S * 20, |_| false);
    d.idle(S * 2);
    d.bot_until(S * 3, |_| false);
    cam.app(&d, out, "app-pace", Screen::Playing);
    d.app.pause(&mut d.host);
    d.idle(2);
    d.press(Act::QuitSong);
    d.idle(1);

    // TOUR screen over its first song's arena, then back to song select.
    let song = d.app.fe.selected_song();
    d.press(Act::Back);
    d.press(Act::Tour);
    d.idle(S / 2);
    cam.app(&d, out, "app-tour", Screen::Tour);
    // ENDLESS (the page before the first): a few seconds into its first drop.
    d.press(Act::PrevTour);
    d.idle(S / 2);
    cam.app(&d, out, "app-endless", Screen::Tour);
    d.press(Act::StartTour);
    d.idle(1);
    d.bot_until(S * 12, |_| false);
    cam.app(&d, out, "app-endless-play", Screen::Playing);
    d.app.pause(&mut d.host);
    d.idle(2);
    d.press(Act::QuitSong);
    d.idle(S / 2);
    d.press(Act::Back);
    d.press(Act::Records);
    d.press(Act::Rewards);
    d.idle(S / 2);
    cam.app(&d, out, "app-rewards", Screen::Rewards);
    // Pointing at locked rows previews them: the shell, then (after a
    // moment) the arena, the target still on its way to its beat.
    d.point(Act::Equip(Key::Shell, 1));
    d.idle(S / 3);
    cam.app(&d, out, "app-rewards-shell", Screen::Rewards);
    d.point(Act::Equip(Key::Shell, 3));
    d.idle(S / 3);
    cam.app(&d, out, "app-rewards-diamond", Screen::Rewards);
    for (i, name) in [(4, "orbit"), (5, "totem"), (6, "atom"), (7, "crown")] {
        d.point(Act::Equip(Key::Shell, i));
        d.idle(S / 3);
        cam.app(&d, out, &format!("app-rewards-{name}"), Screen::Rewards);
    }
    // Locked blasters are tried on in both hands.
    for (i, (name, _)) in pulsefire_game::profile::BLASTERS.iter().enumerate() {
        d.point(Act::Equip(Key::Blaster, i as u8));
        d.idle(S / 3);
        cam.app(&d, out, &format!("app-blaster-{}", name.to_lowercase()), Screen::Rewards);
    }
    d.point(Act::Equip(Key::Arena, 1));
    d.idle(S / 2);
    cam.app(&d, out, "app-rewards-arena", Screen::Rewards);
    d.press(Act::Back);
    d.press(Act::Back);
    // PLAYERS: a second player with the first's progress.
    let mut slots = [(); pulsefire_game::menu::players::PLAYERS].map(|_| pulsefire_game::Profile::default());
    slots[1] = d.app.fe.profile.clone();
    d.app.fe.set_players(0, slots);
    d.idle(1);
    d.press(Act::Players);
    d.idle(S / 2);
    cam.app(&d, out, "app-players", Screen::Players);
    d.press(Act::Back);
    d.press(Act::Play);
    d.idle(1);
    while d.app.fe.selected_song() != song {
        d.press(Act::NextSong);
        d.idle(1);
    }
    // The second player on a chart whose crown the first holds: their run is
    // raced, underlined in their colour.
    let mut slots = [(); pulsefire_game::menu::players::PLAYERS].map(|_| pulsefire_game::Profile::default());
    slots[0] = d.app.fe.profile.clone();
    d.app.fe.set_players(1, slots.clone());
    d.press(Act::Start);
    d.idle(1);
    std::thread::sleep(std::time::Duration::from_millis(500)); // the pace worker
    d.bot_until(S * 20, |_| false);
    d.idle(S * 2);
    d.bot_until(S * 3, |_| false);
    cam.app(&d, out, "app-pace-crown", Screen::Playing);
    d.app.pause(&mut d.host);
    d.idle(2);
    d.press(Act::QuitSong);
    d.idle(1);
    d.app.fe.set_players(0, slots);
    d.idle(1);

    // Section practice: DROP 1 looped; after one pass the LOOP 2 marker
    // and the first pass's accuracy sit above the score.
    let drop = d.app.fe.sections(d.app.fe.selected_song()).iter().position(|x| x.label == "DROP 1").expect("a DROP 1");
    for _ in 0..=drop {
        d.press(Act::Section);
    }
    d.press(Act::Start);
    d.bot_until(S * 46, |_| false);
    cam.app(&d, out, "app-section-loop", Screen::Playing);
    d.app.pause(&mut d.host);
    d.idle(2);
    d.press(Act::QuitSong);
    // The layout is rebuilt on the frame after a press: idle before reading it.
    d.idle(1);
    while d.app.fe.layout().buttons.iter().any(|b| b.act == Act::Section && b.text != "SECTION") {
        d.press(Act::Section);
        d.idle(1);
    }
    // Practice tempo chip lit at X0.75, then back to full speed.
    d.press(Act::Tempo);
    d.press(Act::Tempo);
    d.idle(S / 2);
    cam.app(&d, out, "app-song-select-tempo", Screen::SongSelect);
    while d.app.fe.layout().buttons.iter().any(|b| b.act == Act::Tempo && b.text != "TEMPO") {
        d.press(Act::Tempo);
        d.idle(1);
    }
    assert!(d.app.fe.selected_section().is_none(), "whole song, full tempo");

    // Seated mode with the performance HUD fed plausible Quest numbers,
    // once per HAND COLOURS set (colours are taken at the start of a run).
    let saved = d.app.fe.profile.settings.clone();
    d.app.fe.profile.settings.set(Key::Seated, 1);
    d.app.fe.profile.settings.set(Key::PerfHud, 1);
    for (i, name) in ["app-seated-hud", "app-hands-bluyel", "app-hands-maggrn", "app-hands-mono"].into_iter().enumerate() {
        d.app.fe.profile.settings.set(Key::HandColours, i as i32);
        if i == 0 {
            d.press(Act::Start);
        } else {
            d.app.pause(&mut d.host);
            d.idle(2);
            d.press(Act::Restart);
        }
        d.app.perf.gap();
        for f in 0..S * 7 {
            d.bot_step();
            let jitter = (f % 7) as i64 * 90_000;
            d.app.perf.frame(d.t_ns, 11_111_111, 3_200_000 + jitter);
            d.app.perf.gpu(6_400_000 + jitter * 2);
            d.app.perf.edge(d.t_ns - 24_000_000 - jitter, d.t_ns);
            d.app.perf.edge_sync(d.t_ns - 4_000_000, d.t_ns);
            if f % S == S - 1 {
                let audio = AudioFacts { rate: 48_000, burst: 96, buffer: 192, exclusive: true, latency_ms: Some(21.0), anchor_age_ms: Some(3.0), ..Default::default() };
                d.app.perf.tick(Some(audio));
            }
        }
        cam.app(&d, out, name, Screen::Playing);
    }
    // JUDGE OVERLAY (GAME_DESIGN §10): hit-volume rings and the window strip.
    d.app.fe.profile.settings.set(Key::HandColours, 0);
    d.app.fe.profile.settings.set(Key::JudgeOverlay, 1);
    d.app.fe.profile.settings.set(Key::PerfHud, 0);
    d.app.pause(&mut d.host);
    d.idle(2);
    d.press(Act::Restart);
    for _ in 0..S * 7 {
        d.bot_step();
    }
    cam.app(&d, out, "app-judge-overlay", Screen::Playing);
    d.app.fe.profile.settings.set(Key::JudgeOverlay, 0);
    d.app.pause(&mut d.host);
    d.idle(2);
    d.press(Act::QuitSong);
    d.app.fe.profile.settings = saved;

    d.press(Act::Back);

    // Calibration: intro, then mid-session (clicks running, no taps).
    d.press(Act::Calibrate);
    d.idle(S / 4);
    cam.app(&d, out, "app-calibrate", Screen::Calibrate);
    d.press(Act::CalStart);
    d.idle(S * 4);
    cam.app(&d, out, "app-calibrate-taps", Screen::Calibrate);
    // Step 2: the ring half way to its click.
    for click in d.app.tap_step().expect("taps run").0 {
        d.app.fe.calibration_tap(click);
    }
    while d.app.fe.calibration_running() {
        d.idle(S / 4);
    }
    d.press(Act::CalAccept);
    d.idle(S * 5 / 2);
    cam.app(&d, out, "app-calibrate-ring", Screen::Calibrate);
}

struct Gpu {
    instance: ash::Instance,
    device: ash::Device,
    pdev: vk::PhysicalDevice,
    queue: vk::Queue,
    pool: vk::CommandPool,
    mem: vk::PhysicalDeviceMemoryProperties,
    /// Counts vertex and fragment shader runs, where the device can.
    stats: Option<vk::QueryPool>,
}

unsafe fn run(out: &Path) {
    let entry = ash::Entry::load().expect("libvulkan");
    let app = vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 1, 0));
    let instance = entry
        .create_instance(&vk::InstanceCreateInfo::default().application_info(&app), None)
        .expect("vkCreateInstance");
    let pdev = instance.enumerate_physical_devices().expect("devices")[0];
    let props = instance.get_physical_device_properties(pdev);
    let name = std::ffi::CStr::from_ptr(props.device_name.as_ptr()).to_string_lossy().into_owned();
    println!("device: {name}");
    let qfi = instance
        .get_physical_device_queue_family_properties(pdev)
        .iter()
        .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .expect("graphics queue") as u32;
    let mut mv = vk::PhysicalDeviceMultiviewFeatures { multiview: vk::TRUE, ..Default::default() };
    let counts = instance.get_physical_device_features(pdev).pipeline_statistics_query == vk::TRUE;
    if std::env::var_os("REQUIRE_GPU_STATS").is_some() {
        assert!(counts, "GPU budget checks require Vulkan pipeline statistics");
    }
    let features = vk::PhysicalDeviceFeatures { pipeline_statistics_query: counts.into(), ..Default::default() };
    // For `half`: only its shaders use it.
    let known = instance.enumerate_device_extension_properties(pdev).expect("device extensions");
    let half = ash::khr::shader_float16_int8::NAME;
    let half = known.iter().any(|e| e.extension_name_as_c_str() == Ok(half)).then_some(half.as_ptr());
    let mut f16s = vk::PhysicalDeviceShaderFloat16Int8Features::default().shader_float16(true);
    let device = instance
        .create_device(
            pdev,
            &vk::DeviceCreateInfo::default()
                .queue_create_infos(&[vk::DeviceQueueCreateInfo::default().queue_family_index(qfi).queue_priorities(&[1.0])])
                .enabled_features(&features)
                .enabled_extension_names(half.as_slice())
                .push_next(&mut mv)
                .push_next(&mut f16s),
            None,
        )
        .expect("vkCreateDevice");
    let queue = device.get_device_queue(qfi, 0);
    let pool = device
        .create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(qfi), None)
        .expect("pool");
    let mem = instance.get_physical_device_memory_properties(pdev);
    let stats = counts.then(|| {
        let kinds = vk::QueryPipelineStatisticFlags::VERTEX_SHADER_INVOCATIONS | vk::QueryPipelineStatisticFlags::FRAGMENT_SHADER_INVOCATIONS;
        let info = vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::PIPELINE_STATISTICS).query_count(1).pipeline_statistics(kinds);
        device.create_query_pool(&info, None).expect("query pool")
    });
    let gpu = Gpu { instance, device, pdev, queue, pool, mem, stats };

    let mut renderer = Renderer::new(&gpu.instance, &gpu.device, gpu.pdev, FORMAT, 1, false).expect("renderer");
    let extent = vk::Extent2D { width: EYE, height: EYE };
    let (image, image_mem) = make_image(&gpu, extent);
    let targets = renderer.make_targets(&[image], &[], extent).expect("targets");

    let mut cam = Camera { gpu: &gpu, renderer: &mut renderer, targets: &targets, image, extent, blank: None, work: Vec::new() };
    // All of them, or the sets named after the output folder ("arenas" is the
    // first six), so that a check of one change is quick.
    let want: Vec<String> = std::env::args().skip(2).collect();
    type Set = fn(&mut Camera, &Path);
    let sets: &[(&str, Set)] = &[
        ("arena", arena_gallery),
        ("enemy", enemy_gallery),
        ("mine", mine_gallery),
        ("obstacle", obstacle_gallery),
        ("show", show_gallery),
        ("debris", debris_gallery),
        ("overdrive", overdrive_gallery),
        ("gameplay", gameplay),
        ("peaks", expert_peaks),
        ("stereo", stereo_probe),
        ("dither", dither::probe),
        ("app", app_screens),
        ("lesson", lesson_demos),
        ("aftermath", aftermath_gallery),
        ("score", legible::digits),
        ("flashes", flashes::measure),
        ("targets", targets::stand_out),
        ("rival", rival_gallery),
    ];
    // Two and four minutes: only when asked for, after a change of colours.
    type Asked = fn(&mut Camera, &Path);
    let asked: [(&str, Asked); 2] = [("hands", targets::hands), ("palettes", targets::palettes)];
    for (_, set) in asked.iter().filter(|(name, _)| want.iter().any(|w| w == name)) {
        set(&mut cam, out);
    }
    if want.iter().any(|w| w == "store") {
        store::pictures(&mut cam, out);
    }
    if want.iter().any(|w| w == "film") {
        film::draw(&mut cam, out);
    }
    assert!(want.iter().all(|w| w == "arenas" || w == "store" || w == "film" || w == "hands" || w == "palettes" || sets.iter().any(|s| s.0 == w)), "unknown set in {want:?}");
    for (i, (name, set)) in sets.iter().enumerate() {
        if want.is_empty() || want.iter().any(|w| w == name || (w == "arenas" && i < 6)) {
            set(&mut cam, out);
        }
    }
    let work = std::mem::take(&mut cam.work);
    report(work, out);
    // Each capture waits for the queue: nothing is in flight. Targets and
    // renderer destroy their Vulkan objects when dropped, before the device.
    drop(targets);
    drop(renderer);
    gpu.device.destroy_image(image, None);
    gpu.device.free_memory(image_mem, None);
    if let Some(q) = gpu.stats {
        gpu.device.destroy_query_pool(q, None);
    }
    gpu.device.destroy_command_pool(gpu.pool, None);
    gpu.device.destroy_device(None);
    gpu.instance.destroy_instance(None);
}

/// GPU work of every picture, heaviest first, as `gpu-work.md`.
fn report(mut work: Vec<(String, Work)>, out: &Path) {
    use std::fmt::Write;
    work.sort_by(|a, b| b.1.screens.total_cmp(&a.1.screens));
    let mut t = String::from("### GPU work per eye\n\n| Picture | Screens shaded | of which glow | Vertices (k) | Instances |\n| --- | ---: | ---: | ---: | ---: |\n");
    for (name, w) in &work {
        writeln!(t, "| {name} | {:.2} | {:.2} | {:.1} | {} |", w.screens, w.glow, w.kverts, w.instances).expect("string");
    }
    println!("{t}");
    std::fs::write(out.join("gpu-work.md"), t).expect("write report");
    for (name, w) in &work {
        assert!(w.screens <= MAX_SCREENS && w.kverts <= MAX_KVERTS, "{name}: {w:?} is over {MAX_SCREENS} screens or {MAX_KVERTS}k vertices");
    }
}

/// Retain the exact scene, including the bot's hands and transient effects.
/// Instance count alone misses expensive meshes (a gem vs a HUD tile).
#[derive(Default)]
struct Peak {
    value: usize,
    frame: i64,
    scene: Scene,
}

impl Peak {
    fn observe(&mut self, value: usize, frame: i64, scene: &Scene) {
        if value > self.value {
            self.value = value;
            self.frame = frame;
            self.scene.lists.clone_from(&scene.lists);
            self.scene.ground.clone_from(&scene.ground);
        }
    }
}

/// Clip a triangle before dividing by w, including beams crossing the near
/// plane. Reverse Z has no far plane. Each plane adds at most one corner.
fn screen_area(tri: [[f32; 4]; 3]) -> f32 {
    let mut poly = [[0.0; 4]; 8];
    poly[..3].copy_from_slice(&tri);
    let mut n = 3;
    for plane in 0..5 {
        let distance = |[x, y, z, w]: [f32; 4]| match plane {
            0 => w - z,
            1 => w + x,
            2 => w - x,
            3 => w + y,
            _ => w - y,
        };
        let mut prev = poly[n - 1];
        let mut a = distance(prev);
        if a >= 0.0 && poly[..n - 1].iter().all(|&p| distance(p) >= 0.0) {
            continue;
        }
        let input = poly;
        let count = n;
        n = 0;
        for &p in &input[..count] {
            let b = distance(p);
            if (a < 0.0) != (b < 0.0) {
                let t = a / (a - b);
                poly[n] = std::array::from_fn(|i| prev[i] + t * (p[i] - prev[i]));
                n += 1;
            }
            if b >= 0.0 {
                poly[n] = p;
                n += 1;
            }
            prev = p;
            a = b;
        }
        if n < 3 {
            return 0.0;
        }
    }
    let project = |[x, y, _, w]: [f32; 4]| [x / w, y / w];
    let mut prev = project(poly[n - 1]);
    let mut twice_area = 0.0;
    for &p in &poly[..n] {
        let next = project(p);
        twice_area += prev[0] * next[1] - prev[1] * next[0];
        prev = next;
    }
    twice_area.abs() / 8.0 // NDC screen is 2 by 2
}

/// Mirror glow.vert on the actual mesh triangles. Count overlapping layers
/// separately. Depth rejection and rasterisation granularity remain GPU work.
fn glow_pixels(scene: &Scene, meshes: &pulsefire::mesh::MeshSet, views: &[math::Mat4; 2]) -> usize {
    let mut area = 0.0_f64;
    for (m, list) in scene.lists.iter().enumerate().filter(|(m, _)| pulsefire::mesh::is_glow(*m)) {
        let (first, count) = meshes.ranges[m];
        let vertices = &meshes.vertices[first as usize..(first + count) as usize];
        for inst in list {
            for tri in vertices.chunks_exact(3) {
                let world = [0, 1, 2].map(|j: usize| {
                    let scaled = std::array::from_fn(|i| tri[j].pos[i] * inst.scale[i]);
                    let rotated = math::quat_rotate(inst.rot, scaled);
                    std::array::from_fn(|i| rotated[i] + inst.pos[i])
                });
                for view in views {
                    area += f64::from(screen_area(world.map(|p| math::transform(view, p))));
                }
            }
        }
    }
    (area * f64::from(EYE * EYE) / 2.0).round() as usize
}

fn distinct_indices(indices: &[u32], first: u32, count: u32) -> usize {
    let mut draw = indices[first as usize..][..count as usize].to_vec();
    draw.sort_unstable();
    draw.dedup();
    draw.len()
}

#[test]
fn reuse_is_local_to_each_draw_range() {
    let indices = [8, 9, 10, 10, 9, 11, 4, 5, 6];
    assert_eq!(distinct_indices(&indices, 0, 6), 4);
    assert_eq!(distinct_indices(&indices, 3, 6), 6);
}

fn capture_indices<const N: usize>(steps: [i64; N]) -> [usize; N] {
    steps.map(|step| steps.iter().position(|&s| s == step).unwrap())
}

#[test]
fn coincident_peaks_reuse_the_first_capture() {
    assert_eq!(capture_indices([7, 8, 7, 8]), [0, 1, 0, 1]);
    assert_eq!(capture_indices([7, 7, 7]), [0, 0, 0]);
    assert_eq!(capture_indices([7, 8, 8]), [0, 1, 1]);
    assert_eq!(capture_indices([7, 8, 7]), [0, 1, 0]);
    assert_eq!(capture_indices([7, 7, 9]), [0, 0, 2]);
    assert_eq!(capture_indices([7, 8, 9]), [0, 1, 2]);
}

#[test]
fn clips_to_viewport_and_near_plane_before_projection() {
    let a = [-1., -1., 0.5, 1.];
    let b = [1., -1., 0.5, 1.];
    assert_eq!(screen_area([a, b, [-1., 1., 0.5, 1.]]), 0.5);
    assert_eq!(screen_area([a, b, [-1., 3., 0.5, 1.]]), 0.75);
    assert_eq!(screen_area([a, b, [0., 0., 0.5, 0.]]), 0.0);
    assert_eq!(screen_area([a, b, [0., 0.5, 0.5, 0.]]), 0.25);
}

#[test]
fn glow_area_tracks_distance_overlap_and_visibility() {
    use pulsefire::mesh::{MeshId, MeshSet};
    let meshes = MeshSet::build();
    let mut scene = Scene::default();
    let pixels = |scene: &Scene| glow_pixels(scene, &meshes, &eyes());
    let add = |scene: &mut Scene, mesh, x, z| {
        scene.push(mesh, [x, HEAD[1], z], [0.1; 3], math::QUAT_ID, [1.0; 4]);
    };
    add(&mut scene, MeshId::Cube, 0., -1.);
    add(&mut scene, MeshId::Glow, 10., -1.);
    add(&mut scene, MeshId::Glow, 0., 1.);
    assert_eq!(pixels(&scene), 0);
    add(&mut scene, MeshId::Glow, 0., -2.);
    let far = pixels(&scene);
    assert!(far > 0);
    add(&mut scene, MeshId::Glow, 0., -1.);
    assert!(pixels(&scene).abs_diff(5 * far) <= 3);
    add(&mut scene, MeshId::Shock, 0., -1.);
    assert!(pixels(&scene) > 5 * far + 3);
}

/// A player with three stars on everything.
fn every_song_open() -> Profile {
    use pulsefire_core::score::Grade;
    use pulsefire_game::profile::Record;

    let mut profile = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
    for song in pulsefire_game::catalogue::songs().iter().filter(|s| !s.tutorial) {
        for difficulty in Difficulty::ALL {
            profile.insert(song.id, Record {
                difficulty, chart_hash: 0, score: 1, acc_bp: 9_600, grade: Grade::S,
                full_combo: false, no_fail: false, plays: 1, stars: 3, assist: false,
            });
        }
    }
    profile
}

/// The app, with song `id` chosen and started from the menus.
fn start_song(profile: Profile, id: &str, difficulty: Difficulty) -> Driver {
    start_in(Driver::new(profile), id, difficulty)
}

fn start_in(mut d: Driver, id: &str, difficulty: Difficulty) -> Driver {
    d.idle(5);
    d.press(Act::Play);
    for _ in 0..d.app.fe.songs.len() {
        if d.app.fe.songs[d.app.fe.selected_song()].id == id {
            break;
        }
        d.press(Act::NextSong);
    }
    assert_eq!(d.app.fe.songs[d.app.fe.selected_song()].id, id);
    d.press(Act::Diff(difficulty));
    d.press(Act::Start);
    d
}

/// Scan whole Expert runs so drops, stacked hit effects and the finale all
/// compete. Only send the high-water marks to the software GPU.
fn expert_peaks(cam: &mut Camera, out: &Path) {
    use pulsefire::render::MAX_INSTANCES;
    let views = eyes();
    let meshes = pulsefire::mesh::MeshSet::build();
    // Model full reuse within each instance. Check actual invocations at capture.
    let (unique, terrain) = {
        let (_, indices) = pulsefire::mesh::weld(&meshes.vertices);
        let count = |first, n| distinct_indices(&indices, first, n);
        let ranges = meshes.ranges.map(|(first, n)| count(first, n));
        let ground = meshes.ground.iter().map(|p| {
            [count(p.first, p.ahead), count(p.first, p.all)]
        }).collect::<Vec<_>>();
        (ranges, ground)
    };
    let profile = every_song_open();
    let songs = pulsefire_game::catalogue::songs();
    // PEAKS=k/n: every nth song from the kth, to share the work out.
    let share = std::env::var("PEAKS").ok().and_then(|v| v.split_once('/').and_then(|(k, n)| Some((k.parse().ok()?, n.parse().ok()?))));
    let (from, every): (usize, usize) = share.unwrap_or((0, 1));
    for song in songs.iter().filter(|s| !s.tutorial).skip(from).step_by(every) {
        let id = song.id;
        let mut d = start_song(profile.clone(), id, Difficulty::Expert);
        let mut instances = Peak::default();
        let mut indexed = Peak::default();
        let mut vertices = Peak::default();
        let mut glow = Peak::default();
        for step in 0..90 * 400 {
            d.bot_step();
            if d.screen() == Screen::Results {
                break;
            }
            let Some((play, _, frame)) = d.app.running() else { continue };
            assert_eq!(play.score.difficulty, Difficulty::Expert);
            let n = d.scene.len();
            assert!(n <= MAX_INSTANCES, "{id} at {frame}: {n} instances exceed {MAX_INSTANCES}");
            let v = d.scene.lists.iter().zip(&meshes.ranges)
                .map(|(list, &(_, count))| list.len() * count as usize).sum::<usize>()
                + d.scene.ground.iter().map(|g| {
                    let p = meshes.ground[usize::from(g.piece)];
                    (if g.behind { p.all } else { p.ahead }) as usize
                }).sum::<usize>();
            // Use the display step for deduplication even if audio stood still.
            instances.observe(n, step, &d.scene);
            // The former peak had PERFECT across both cyan and amber.
            // Keep this comparison even when fewer text tiles move the peak.
            if id == "static-bloom" && step == 11_729 {
                cam.capture(&d.scene, &out.join("grades-static-bloom.png"));
            }
            let distinct = d.scene.lists.iter().zip(&unique)
                .map(|(list, &count)| list.len() * count).sum::<usize>()
                + d.scene.ground.iter().map(|g| terrain[usize::from(g.piece)][usize::from(g.behind)]).sum::<usize>();
            assert!(distinct <= v);
            indexed.observe(distinct, step, &d.scene);
            vertices.observe(v, step, &d.scene);
            glow.observe(glow_pixels(&d.scene, &meshes, &views), step, &d.scene);
        }
        assert_eq!(d.screen(), Screen::Results, "{id}");
        // Failure also reaches Results, skipping later drops and the finale.
        let (result, _) = d.app.fe.result().expect("Expert results");
        assert_eq!(d.app.fe.songs[result.song].id, id);
        assert_eq!(result.difficulty, Difficulty::Expert);
        assert!(result.perfect_run, "{id}: incomplete peak coverage, counts {:?}", result.counts);
        assert!(instances.value > 0 && vertices.value > 0);
        println!("Expert {id}: {}/{} instances at step {}, {} triangle corners at step {}",
            instances.value, MAX_INSTANCES, instances.frame, vertices.value, vertices.frame);
        assert!(glow.value > 0);
        println!("Expert {id}: {} distinct vertex-instance pairs at step {}", indexed.value, indexed.frame);
        let peaks = [&instances, &vertices, &glow, &indexed];
        let indices = capture_indices(peaks.map(|p| p.frame));
        let mut samples = [Work::default(); 4];
        let start = cam.work.len();
        for (i, prefix) in ["peak", "vertices", "glow", "indexed"].iter().enumerate() {
            if indices[i] == i {
                let scene = &peaks[i].scene;
                let drawn = cam.capture(scene, &out.join(format!("{prefix}-{id}.png")));
                assert_eq!(drawn, scene.len());
                if let Some((_, work)) = cam.work[start..].last() {
                    samples[i] = *work;
                }
            } else {
                samples[i] = samples[indices[i]];
            }
        }
        if cam.work.len() > start {
            println!("Expert {id}: {} projected glow pixels at step {}, Vulkan screens shaded (instances / corners / glow / indexed) {:.3?}, vertex invocations (k) {:.3?}",
                glow.value, glow.frame, samples.map(|w| w.screens), samples.map(|w| w.kverts));
        }
        if id == "tin-carousel" {
            dither::compare(cam, &instances.scene, out, "peak-tin-carousel");
        }
    }
}

#[test]
fn peak_keeps_first_maximum_even_after_scene_reuse() {
    let mut peak = Peak::default();
    let mut scene = Scene::default();
    scene.push(pulsefire::mesh::MeshId::Cube, [0.0; 3], [1.0; 3], math::QUAT_ID, [1.0; 4]);
    peak.observe(1, 1, &scene);
    peak.observe(2, 2, &scene);
    scene.clear();
    peak.observe(2, 3, &scene);
    peak.observe(0, 4, &scene);
    assert_eq!((peak.value, peak.frame, peak.scene.len()), (2, 2, 1));
}

/// Skipping the faces turned away must not be seen: no hole where a mesh
/// winds the wrong way, or where a block lacks the side that hid its inside.
/// Edge pixels may differ, where both sides of a thin block share a sample.
/// Rings are left out: their two faces lie in one plane, so with nothing
/// culled the far one, lit from behind, is drawn over the near one.
/// Says what is wrong, and then leaves `culling-<name>-all.png` and
/// `culling-<name>-culled.png` to find it with.
fn culling_shows_nothing(cam: &mut Camera, scene: &mut Scene, name: &str, out: &Path) -> Option<String> {
    const RING: usize = pulsefire::mesh::MeshId::Ring as usize;
    let rings = std::mem::take(&mut scene.lists[RING]);
    let mut all = Vec::new();
    // Pixels are read back only for a picture.
    let [with, without] = ["all", "culled"].map(|k| out.join(format!("culling-{name}-{k}.png")));
    cam.renderer.swap_both_sides().expect("cull off");
    let before = cam.draw(scene, Some(&with), |pixels| all.extend_from_slice(pixels));
    cam.renderer.swap_both_sides().expect("cull on");
    let mut differ = 0;
    let after = cam.draw(scene, Some(&without), |pixels| {
        assert!(!pixels.is_empty());
        assert_eq!(all.len(), pixels.len());
        differ = all.chunks_exact(4).zip(pixels.chunks_exact(4)).filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 12)).count();
    });
    scene.lists[RING] = rings;
    println!("{name} culled: {differ} of {} pixels differ, invocations {before:?} to {after:?}", all.len() / 4);
    if differ * 2_000 >= all.len() / 4 {
        return Some(format!("{name}: culling changes {differ} pixels"));
    }
    for p in [with, without] {
        let _ = std::fs::remove_file(p);
    }
    None
}

/// Every song's arena in its own palette and scenery, mid-chart just after a
/// hit, as `arena-<song>.png`.
fn arena_gallery(cam: &mut Camera, out: &Path) {
    let profile = Profile::default();
    let mut holes = Vec::new();
    let mut coarse = Vec::new();
    for spec in pulsefire_audio::song::CATALOGUE {
        let song = Song::generate(spec);
        let pulses = pulsefire::game::PulseTrack::from_song(&song);
        let chart = song.chart(Difficulty::Hard);
        let mut play = Play::new(&chart, RATE, HEAD);
        play.view = pulsefire::app::view_of(&profile, spec.id);
        let frame = render_frame(&mut play, chart.notes.len() / 3);
        let t = frame as f64 / f64::from(RATE);
        let beat = chart.tempo.beat_at_seconds(t);
        let hands = hands_for(&play, frame);
        let mut scene = Scene::default();
        play.build_scene_with(frame, t, beat, Some(&pulses), true, &hands, &mut scene);
        let n = cam.capture(&scene, &out.join(format!("arena-{}.png", spec.id)));
        println!("arena {}: instances {n}", spec.id);
        holes.extend(culling_shows_nothing(cam, &mut scene, spec.id, out));
        coarse.extend(half::compare(cam, &scene, spec.id, out));
        if spec.id == "tin-carousel" {
            dither::compare(cam, &scene, out, "arena-tin-carousel");
        }
        // Chart edits move the usual shot. At fixed beats the same
        // banks are always 24 to 48 m ahead (pieces 2, 0 and 3).
        let banks: &[(u32, &str)] = match spec.id {
            "first-light" => &[(32, "abbey-right"), (48, "abbey-left")],
            "glasswork" => &[(32, "glass-right"), (48, "glass-left"), (56, "glass-bridge")],
            "ember-relay" => &[(32, "forge-right"), (48, "forge-left"), (56, "forge-bridge")],
            "static-bloom" => &[(32, "garden-right"), (48, "garden-left"), (56, "garden-bridge")],
            "lantern-drift" => &[(32, "paddy-pagoda"), (48, "paddy-gate"), (56, "paddy-bridge")],
            "copper-circuit" => &[(32, "copper-coils"), (48, "copper-station"), (56, "copper-span")],
            "undertow" => &[(48, "wreck-left"), (52, "wreck-near")],
            "night-courier" => &[(30, "gas-rest"), (48, "clock-tower"), (56, "flats-drop"), (62, "gas-drop"), (152, "flats-rest")],
            "parallax-engine" => &[(48, "signal-box"), (52, "signal-near"), (56, "pit-rest"), (120, "pit-drop")],
            "moth-parade" => &[(48, "moth-lamp"), (52, "moth-lamp-near")],
            "salt-radio" => &[(48, "relay-left"), (52, "relay-near")],
            "second-wind" => &[(32, "harbour-light"), (48, "harbour-jetty"), (52, "mill-rest"), (176, "mill-drop")],
            "tin-carousel" => &[(52, "carousel-rest"), (112, "carousel-drop")],
            _ => &[],
        };
        for &(beat, name) in banks {
            let mut ride = Play::new(&chart, RATE, HEAD);
            ride.view = pulsefire::app::view_of(&profile, spec.id);
            let frame = chart.tempo.tick_to_frame(u64::from(beat) * u64::from(pulsefire_core::tempo::PPQ), RATE);
            let shots = ride.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine && t.frame < frame).count();
            render_frame(&mut ride, shots);
            let t = frame as f64 / f64::from(RATE);
            ride.update(frame, t, &mut Vec::new());
            let hands = hands_for(&ride, frame);
            scene.clear();
            ride.build_scene_with(frame, t, f64::from(beat), Some(&pulses), true, &hands, &mut scene);
            cam.capture(&scene, &out.join(format!("{name}.png")));
        }
    }
    assert!(holes.is_empty(), "{holes:?}");
    assert!(coarse.is_empty(), "{coarse:?}");
}

/// Every species near enough to judge its drawing, just before its beat:
/// free, left and right, as `enemies.png`.
fn enemy_gallery(cam: &mut Camera, out: &Path) {
    use pulsefire::enemies::{self, Species, Stance};
    let hands = [pulsefire::game::LEFT_COLOUR, pulsefire::game::RIGHT_COLOUR];
    let mut scene = Scene::default();
    let rows = enemies::ALL.len().div_ceil(5);
    // Leave room for the top row in the 44° upper field as the cast grows.
    let depth = (0.36 * rows as f32 + 0.15).max(2.4);
    for (k, s) in enemies::ALL.into_iter().enumerate() {
        let row = k / 5;
        let width = (enemies::ALL.len() - row * 5).min(5);
        let col = (k % 5) as f32 - (width - 1) as f32 * 0.5;
        let body = [[0.85, 0.75, 1.00], hands[0], hands[1]][k % 3];
        let theme = match s {
            Species::Skate | Species::Stingray | Species::Manta | Species::CrownRay => pulsefire_game::catalogue::theme("glasswork"),
            Species::Crucible | Species::Stamper | Species::Bellows | Species::Furnace => pulsefire_game::catalogue::theme("ember-relay"),
            Species::Windup | Species::Pony | Species::Drum | Species::Carousel => pulsefire_game::catalogue::theme("tin-carousel"),
            Species::Tulip | Species::Bumblebee | Species::Dandelion | Species::Sunflower => pulsefire_game::catalogue::theme("static-bloom"),
            Species::Cat | Species::Pigeon | Species::Signal | Species::Tram => pulsefire_game::catalogue::theme("night-courier"),
            Species::Tadpole | Species::Dragonfly | Species::Boatman | Species::Bullfrog => pulsefire_game::catalogue::theme("lantern-drift"),
            Species::Coil | Species::Dynamo | Species::Relay | Species::Breaker => pulsefire_game::catalogue::theme("copper-circuit"),
            Species::Anglerfish | Species::Squid | Species::SeaTurtle | Species::Pufferfish => pulsefire_game::catalogue::theme("undertow"),
            Species::Semaphore | Species::Boiler | Species::Flywheel | Species::Locomotive => pulsefire_game::catalogue::theme("parallax-engine"),
            Species::LunaMoth | Species::HawkMoth | Species::PlumeMoth | Species::AtlasMoth => pulsefire_game::catalogue::theme("moth-parade"),
            Species::SnowHare | Species::Ptarmigan | Species::ArcticFox | Species::Radio => pulsefire_game::catalogue::theme("salt-radio"),
            Species::Gull | Species::Kite | Species::Sheep | Species::Windmill => pulsefire_game::catalogue::theme("second-wind"),
            _ => k as u8,
        };
        enemies::draw(&mut scene, s, &Stance {
            pos: [0.76 * col, HEAD[1] + 0.65 * ((rows - 1) as f32 * 0.5 - row as f32), -depth],
            face: math::quat_axis_angle([0.0, 1.0, 0.0], -0.2 * col),
            size: 0.28,
            body,
            trim: enemies::trim(theme, s, body, &hands),
            glow: [0.3, 0.6, 1.0][row.min(2)],
            beat: Some(4.25),
            id: k as u32,
        });
    }
    cam.capture(&scene, &out.join("enemies.png"));

    // Every kind at once, as charted: a splitter before and after its beat, a
    // swarm, a pair, an armoured one whole and with a plate gone, shields.
    let text = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n\
        armour 960 1 any b3 n=2 step=480\nsplit 960 2 any d3 step=240 dir=+1,+0\nguard 960 3 L f3 shield=L\n\
        armour 960 4 R b2 n=1 step=480\nburst 960 5 any d2 n=3 step=120 dir=+0.5,+0\nguard 960 6 R f2 shield=R\n\
        mine 1200 8 - a3\ntwin 1440 7 - c4,e4\nhold 1440 9 any c1 dur=960 path=c1>e1\n";
    let chart = pulsefire_core::Chart::parse(text).expect("gallery chart");
    let standard = pulsefire::app::view_of(&Profile::default(), "moth-parade");
    let mut mono = Profile::default();
    mono.settings.set(Key::HandColours, 3);
    let rays = pulsefire::app::view_of(&mono, "glasswork");
    let forge = pulsefire::app::view_of(&mono, "ember-relay");
    let tin = pulsefire::app::view_of(&mono, "tin-carousel");
    let meadow = pulsefire::app::view_of(&mono, "static-bloom");
    let city = pulsefire::app::view_of(&mono, "night-courier");
    let downs = pulsefire::app::view_of(&mono, "second-wind");
    let paddy = pulsefire::app::view_of(&mono, "lantern-drift");
    let circuit = pulsefire::app::view_of(&mono, "copper-circuit");
    let undertow = pulsefire::app::view_of(&mono, "undertow");
    let railway = pulsefire::app::view_of(&mono, "parallax-engine");
    let parade = pulsefire::app::view_of(&mono, "moth-parade");
    let salt = pulsefire::app::view_of(&mono, "salt-radio");
    let mut still = paddy;
    still.reduce_motion = true;
    for (name, secs, hits, view) in [
        ("before", 0.85, 0, standard), ("broken", 1.13, 6, standard),
        ("glasswork-mono", 0.85, 0, rays), ("ember-relay-mono", 0.85, 0, forge),
        ("tin-carousel-mono", 0.85, 0, tin), ("static-bloom-mono", 0.85, 0, meadow),
        ("night-courier-mono", 0.85, 0, city),
        ("second-wind-mono", 0.85, 0, downs),
        ("lantern-drift-mono", 0.85, 0, paddy), ("lantern-drift-still", 1.0, 0, still),
        ("copper-circuit-mono", 0.85, 0, circuit), ("copper-circuit-closed", 1.0, 0, circuit),
        ("copper-circuit-still", 1.0, 0, pulsefire::game::View { reduce_motion: true, ..circuit }),
        ("undertow-mono", 1.0, 0, undertow),
        ("undertow-still", 1.0, 0, pulsefire::game::View { reduce_motion: true, ..undertow }),
        ("parallax-engine-lift", 0.875, 0, railway),
        ("parallax-engine-mono", 1.0, 0, railway),
        ("parallax-engine-still", 1.0, 0, pulsefire::game::View { reduce_motion: true, ..railway }),
        ("moth-parade-mono", 1.0, 0, parade),
        ("moth-parade-still", 1.0, 0, pulsefire::game::View { reduce_motion: true, ..parade }),
        ("salt-radio-snare", 0.75, 0, salt),
        ("salt-radio-mono", 1.0, 0, salt),
        ("salt-radio-still", 1.0, 0, pulsefire::game::View { reduce_motion: true, ..salt }),
    ] {
        let mut play = Play::new(&chart, RATE, HEAD);
        play.view = view;
        let frame = (secs * f64::from(RATE)) as i64;
        let targets = play.judge.targets().to_vec();
        for (i, t) in targets.iter().enumerate().filter(|(_, t)| t.sub == 0 && t.frame < frame).take(hits) {
            let hand = if t.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
            let pose = aim(&play, i, t.frame, hand);
            play.shoot(t.frame, hand, pose, t.frame as f64 / f64::from(RATE), &mut Vec::new());
        }
        play.update(frame, secs, &mut Vec::new());
        let hands = hands_for(&play, frame);
        let mut scene = Scene::default();
        play.build_scene(frame, secs, secs * 2.0, &hands, &mut scene);
        cam.capture_checked(&scene, &out.join(format!("kinds-{name}.png")), |rgba| {
            if matches!(name, "parallax-engine-mono" | "parallax-engine-still") {
                railway_aim_points(&play, frame, rgba);
            }
        });
    }

    // The same stray, 40 ms after the right controller fired. Only the
    // visible guard should ring. The next note stays in view in both.
    let guard = pulsefire_core::Chart::parse(
        "pulsefire-chart 1\nsong t\nseed 1\ndifficulty hard\ntempo 0 120\n\
         guard 960 1 R d2 shield=R\ntap 1920 2 L c3\n",
    ).expect("shield comparison");
    for (modifier, name) in [(Modifier::None, "strike"), (Modifier::Fade, "fade")] {
        let mut play = Play::new(&guard, RATE, HEAD);
        play.view = standard;
        play.set_modifier(modifier);
        let tg = play.judge.targets()[0];
        let c = play.judge.position(&tg, tg.frame);
        let pos = hand_origin(Hand::Right);
        let rot = math::quat_look([c.x + 1.15 * play.judge.radius * tg.radius_scale - pos[0], c.y - pos[1], c.z - pos[2]]);
        let right = HandPose { pos, rot, valid: true };
        let mut cues = Vec::new();
        play.shoot(tg.frame, Hand::Right, right, 1.0, &mut cues);
        play.update(tg.frame, 1.0, &mut cues);
        assert_eq!(play.score.stray, 1);
        let frame = tg.frame + i64::from(RATE) * 40 / 1000;
        let mut scene = Scene::default();
        play.build_scene(frame, 1.04, 2.08, &[aim(&play, 1, frame, Hand::Left), right], &mut scene);
        assert_eq!(scene.lists[pulsefire::mesh::MeshId::Shock as usize].len(), usize::from(modifier == Modifier::None));
        cam.capture(&scene, &out.join(format!("shield-{name}.png")));
    }

    // The boss in the middle of its fight and just after its end.
    for (id, name, ms) in [
        ("moth-parade", "fight", -4000), ("night-courier", "fight", -4000), ("ember-relay", "fight", -6000),
        ("ember-relay", "dead", 180), ("moth-parade", "dead", 400),
        ("glasswork", "fight", -4000), ("glasswork", "dead", 240),
        ("tin-carousel", "fight", -4000),
        ("second-wind", "fight", -4000),
        ("static-bloom", "fight", -4000), ("static-bloom", "dead", 180),
        ("lantern-drift", "fight", -4000), ("lantern-drift", "dead", 180),
        ("copper-circuit", "fight", -4000), ("copper-circuit", "dead", 180),
        ("undertow", "fight", -4000), ("undertow", "dead", 180),
        ("parallax-engine", "fight", -4000), ("parallax-engine", "dead", 180),
        ("salt-radio", "fight", -4000), ("salt-radio", "dead", 180),
    ] {
        let spec = find(id).expect("song");
        let song = Song::generate(spec);
        let chart = song.chart(Difficulty::Hard);
        let mut play = Play::new(&chart, RATE, HEAD);
        play.view = pulsefire::app::view_of(&Profile::default(), id);
        let bars = spec.boss_bars();
        let [from, to] = [bars.start, bars.end].map(|b| chart.tempo.tick_to_frame(b * 4 * u64::from(pulsefire_core::tempo::PPQ), RATE));
        play.set_boss([from, to]);
        let last = play.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine && t.frame < to).map(|t| t.frame).max().expect("targets");
        let frame = last + i64::from(RATE) * ms / 1000;
        let hit = play.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine && t.frame <= frame).count();
        render_frame(&mut play, hit);
        let t = frame as f64 / f64::from(RATE);
        play.update(frame, t, &mut Vec::new());
        let hands = hands_for(&play, frame);
        let mut scene = Scene::default();
        play.build_scene_with(frame, t, chart.tempo.beat_at_seconds(t), None, true, &hands, &mut scene);
        let n = cam.capture(&scene, &out.join(format!("boss-{id}-{name}.png")));
        println!("boss {id} {name}: instances {n}");
    }
}

/// At ring closure the semaphore used to merge into the white aim
/// diamond. Sample the centre and just beyond its tip towards the
/// shield, where the lamp sits. Include the halo in both samples.
fn railway_aim_points(play: &Play, frame: i64, rgba: &[u8]) {
    use pulsefire_core::geom::v3;
    use pulsefire_core::judge::Form;

    let w = EYE as usize;
    let mut guards = 0;
    for t in play.judge.targets() {
        let Form::Guard { side } = t.form else { continue };
        guards += 1;
        let radius = play.judge.radius * t.radius_scale;
        let p = play.judge.position(t, frame);
        let front = v3(HEAD[0] - p.x, 0., HEAD[2] - p.z).norm();
        let right = v3(front.z, 0., -front.x);
        let centre = p + front * (0.30 * radius);
        let offset = if side == Hand::Left { -0.55 } else { 0.55 };
        for (eye, view) in eyes().iter().enumerate() {
            // The weakest channel distinguishes white from a coloured light.
            let white = |x: f32| {
                let at = centre + right * (x * radius);
                let [cx, cy, _, cw] = math::transform(view, [at.x, at.y, at.z]);
                let pixel = |c: f32| ((c / cw + 1.) * 0.5 * EYE as f32) as usize;
                let i = ((eye * w + pixel(cy)) * w + pixel(cx)) * 4;
                *rgba[i..i + 3].iter().min().unwrap()
            };
            let (aim, lamp) = (white(0.), white(offset));
            assert!(aim > 220 && aim - 12 > lamp, "{side:?} guard, eye {eye}: aim {aim}, lamp {lamp}");
        }
    }
    assert_eq!(guards, 2);
}

/// What is left of a hold let go right after its head, and a mine nobody
/// shot, as `aftermath-<what>-<ms after>.png` with the next target in view.
fn aftermath_gallery(cam: &mut Camera, out: &Path) {
    const CHART: &str = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n\
        hold 960 1 R b2 dur=1920 path=b2>f3\ntap 1440 2 L e2\nmine 1920 3 - c3\ntap 2400 4 L d2\n";
    let chart = pulsefire_core::Chart::parse(CHART).expect("gallery chart");
    let ms = |n: i64| n * i64::from(RATE) / 1000;
    for (what, after) in [("hold", 60), ("hold", 180), ("mine", 50), ("mine", 140)] {
        let mut play = Play::new(&chart, RATE, HEAD);
        play.view = pulsefire::app::view_of(&Profile::default(), "glasswork");
        let start = play.judge.targets()[0].frame;
        let mine = play.judge.targets().iter().find(|t| t.kind == NoteKind::Mine).expect("a mine").frame;
        let pose = aim(&play, 0, start, Hand::Right);
        let mut cues = Vec::new();
        play.shoot(start, Hand::Right, pose, start as f64 / f64::from(RATE), &mut cues);
        // Let go one poll later; a mine passes when its window closes.
        let from = if what == "hold" { start + ms(10) } else { mine + play.judge.windows.good + play.judge.windows.late_grace };
        let end = from + ms(after);
        let mut frame = start;
        while frame < end {
            frame = (frame + ms(10)).min(end);
            play.hold_input(frame, frame, [false; 2], &[pose; 2], [None; 2]);
            play.update(frame, frame as f64 / f64::from(RATE), &mut cues);
        }
        let mut scene = Scene::default();
        let t = end as f64 / f64::from(RATE);
        play.build_scene_with(end, t, chart.tempo.beat_at_seconds(t), None, true, &hands_for(&play, end), &mut scene);
        cam.capture(&scene, &out.join(format!("aftermath-{what}-{after}.png")));
    }
}

/// A mine about to land, in the two purple arenas (nearest its rim's colour),
/// a blue and a warm one, as `mine-<song>.png`, and the first gate as `gate-<song>.png`.
fn mine_gallery(cam: &mut Camera, out: &Path) {
    for id in ["undertow", "night-courier", "glasswork", "copper-circuit"] {
        let song = Song::generate(find(id).expect("song"));
        let chart = song.chart(Difficulty::Hard);
        let targets = Play::new(&chart, RATE, HEAD).judge.targets().to_vec();
        let mine = targets.iter().position(|t| t.kind == NoteKind::Mine).expect("a Hard chart has mines");
        // Two mines at once are a gate: shown as the target in it is due.
        let gate = targets.windows(2).position(|w| w[0].frame == w[1].frame && w.iter().all(|t| t.kind == NoteKind::Mine)).expect("a Hard chart has gates");
        let held = targets[..gate].iter().rfind(|t| t.kind != NoteKind::Mine).expect("a target in the gate");
        for (name, frame) in [("mine", targets[mine].frame - i64::from(RATE) / 10), ("gate", held.frame - i64::from(RATE) / 20)] {
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = pulsefire::app::view_of(&Profile::default(), id);
            let hit = targets.iter().filter(|t| t.kind != NoteKind::Mine && t.frame < frame).count();
            if hit > 0 {
                render_frame(&mut play, hit);
            }
            let t = frame as f64 / f64::from(RATE);
            play.update(frame, t, &mut Vec::new());
            let hands = hands_for(&play, frame);
            let mut scene = Scene::default();
            play.build_scene_with(frame, t, chart.tempo.beat_at_seconds(t), None, true, &hands, &mut scene);
            cam.capture(&scene, &out.join(format!("{name}-{id}.png")));
        }
    }
}

#[path = "screenshot/obstacles.rs"]
mod obstacle_samples;

/// Walls, beams and slugs coming up in four worlds, as `obstacle-<song>-<kind>-<cm>.png`:
/// the first of each kind, far off, at the warning distance and close by.
fn obstacle_gallery(cam: &mut Camera, out: &Path) {
    use pulsefire_core::obstacle::Level;
    obstacle_samples::probe(cam, out);
    for id in ["glasswork", "ember-relay", "undertow", "static-bloom"] {
        let song = Song::generate(find(id).expect("song"));
        let chart = song.chart(Difficulty::Hard);
        let arena = pulsefire_core::judge::Arena { obstacles: Level::Full, ..Default::default() };
        let list = Play::with_arena(&chart, RATE, arena).judge.obstacles().list().to_vec();
        let mut seen = Vec::new();
        for o in list {
            // One slug is enough, wherever it comes from.
            let kind = if o.is_slug() { "Slug".to_string() } else { format!("{:?}", o.kind) };
            if seen.contains(&kind) {
                continue;
            }
            seen.push(kind.clone());
            if o.is_slug() {
                gunner(cam, out, id, &chart, arena, &o);
            }
            for metres in [12.0f32, 6.0, 3.5] {
                let mut play = Play::with_arena(&chart, RATE, arena);
                play.view = pulsefire::app::view_of(&Profile::default(), id);
                let frame = o.frame - (metres / o.speed * RATE as f32) as i64;
                let hit = play.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine && t.frame < frame).count();
                if hit > 0 {
                    render_frame(&mut play, hit);
                }
                let t = frame as f64 / f64::from(RATE);
                play.update(frame, t, &mut Vec::new());
                let hands = hands_for(&play, frame);
                let mut scene = Scene::default();
                play.build_scene_with(frame, t, chart.tempo.beat_at_seconds(t), None, true, &hands, &mut scene);
                cam.capture(&scene, &out.join(format!("obstacle-{id}-{kind}-{:.0}.png", metres * 100.0)));
            }
        }
    }
}

/// The gunship behind a slug, as `gunner-<song>-<ms after it fires>.png`:
/// swooping in, about to fire, kicked back, and broken by a shot at its slug.
fn gunner(cam: &mut Camera, out: &Path, id: &str, chart: &pulsefire_core::Chart, arena: pulsefire_core::judge::Arena, o: &pulsefire_core::obstacle::Obstacle) {
    let after = |ms: i64| o.fired(RATE) + ms * i64::from(RATE) / 1000;
    for (what, ms) in [("in", -850i64), ("aim", -100), ("fire", 60), ("shot", 700)] {
        let mut play = Play::with_arena(chart, RATE, arena);
        play.view = pulsefire::app::view_of(&Profile::default(), id);
        play.set_no_fail(true);
        let mut frame = after(ms);
        let secs = |f: i64| f as f64 / f64::from(RATE);
        let hit = play.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine && t.frame < frame).count();
        if hit > 0 {
            render_frame(&mut play, hit);
        }
        play.update(frame, secs(frame), &mut Vec::new());
        if what == "shot" {
            let origin = pulsefire_core::geom::v3(0.2, 1.2, -0.3);
            let dir = arena.head + o.slug_at(frame, RATE).expect("in flight") - origin;
            let ray = pulsefire_core::geom::Ray { origin, dir };
            let press = pulsefire_core::judge::Input { frame, hand: Hand::Right, kind: pulsefire_core::judge::InputKind::Press, ray };
            play.feed(press, secs(frame), &mut Vec::new());
            play.update(frame, secs(frame), &mut Vec::new());
            frame = after(ms + 170);
            play.update(frame, secs(frame), &mut Vec::new());
        }
        let hands = hands_for(&play, frame);
        let mut scene = Scene::default();
        play.build_scene_with(frame, secs(frame), chart.tempo.beat_at_seconds(secs(frame)), None, true, &hands, &mut scene);
        cam.capture(&scene, &out.join(format!("gunner-{id}-{what}.png")));
    }
}

/// A hit breaking up (also one struck near its edge), a miss crumbling and the labels over a new multiplier
/// and a combo milestone, as `debris-<what>.png`.
fn debris_gallery(cam: &mut Camera, out: &Path) {
    let song = Song::generate(find("static-bloom").expect("static-bloom"));
    let pulses = pulsefire::game::PulseTrack::from_song(&song);
    let chart = song.chart(Difficulty::Normal);
    // Keep the twelfth shot for comparisons. Also catch a hit between
    // accents, where both the sky and the land would otherwise be dim.
    let probe = Play::new(&chart, RATE, HEAD);
    let quiet = probe.judge.targets().iter().filter(|g| g.kind != NoteKind::Mine).position(|g| {
        let beat = chart.tempo.beat_at_seconds(g.frame as f64 / f64::from(RATE) + 0.040);
        let music = pulses.at(beat);
        matches!(g.role, pulsefire_core::judge::Role::Note) && music.backdrop < 0.05 && music.kick < 0.05
    }).expect("Static Bloom tap between accents") + 1;
    for (name, shots, ms) in [("hit-40", 12, 0), ("hit-120", 12, 80), ("hit-250", 12, 210), ("edge-120", 12, 80), ("miss", 0, 60), ("quiet-40", quiet, 0), ("tier", 10, 60), ("milestone", 25, 60)] {
        let mut play = Play::new(&chart, RATE, HEAD);
        play.view = pulsefire::app::view_of(&Profile::default(), "static-bloom");
        // Struck near its right edge, a target flies off to the left.
        let off = if name == "edge-120" { 0.8 } else { 0.0 };
        let mut frame = render_frame_off(&mut play, shots, off);
        while shots == 0 && play.score.miss == 0 {
            frame += i64::from(RATE) / 90;
            play.update(frame, frame as f64 / f64::from(RATE), &mut Vec::new());
        }
        frame += i64::from(RATE) * ms / 1000;
        let t = frame as f64 / f64::from(RATE);
        play.update(frame, t, &mut Vec::new());
        let hands = hands_for(&play, frame);
        let mut scene = Scene::default();
        let beat = chart.tempo.beat_at_seconds(t);
        play.build_scene_with(frame, t, beat, Some(&pulses), true, &hands, &mut scene);
        if name == "quiet-40" {
            let g = scene.ground[0].inst;
            println!("Static Bloom hit {shots} at beat {beat:.3}: music {:?}, scenery backdrop {:.3} kick {:.3}", pulses.at(beat), g.rot[3], g.pos[3]);
        }
        cam.capture(&scene, &out.join(format!("debris-{name}.png")));
    }
}

/// The raced run's shot and the lead on the platform's front rim, behind a
/// crown holder and ahead of an own best that stopped early, as
/// `rival-<side>.png`.
fn rival_gallery(cam: &mut Camera, out: &Path) {
    use pulsefire_core::pace::PaceLine;
    for (name, song) in [("behind", "glasswork"), ("ahead", "ember-relay")] {
        let chart = Song::generate(find(song).expect(song)).chart(Difficulty::Normal);
        let mut play = Play::new(&chart, RATE, HEAD);
        play.view = pulsefire::app::view_of(&Profile::default(), song);
        let behind = name == "behind";
        let mut best = Play::new(&chart, RATE, HEAD);
        render_frame(&mut best, if behind { 60 } else { 30 });
        let best = best.replay;
        play.begin_pace_load();
        play.finish_pace_load(Some((PaceLine::of(&best, &chart).expect("race"), behind.then_some([0.9, 0.5, 1.0]))));
        let mut frame = render_frame(&mut play, if behind { 30 } else { 40 });
        if behind {
            // Let three go by; the rival hits the last of them.
            let next = play.judge.targets().iter().filter(|t| t.frame > frame && t.kind != NoteKind::Mine).nth(2).expect("targets left").frame;
            frame = next + i64::from(RATE) * 40 / 1000;
            play.update(frame, frame as f64 / f64::from(RATE), &mut Vec::new());
        }
        let t = frame as f64 / f64::from(RATE);
        let hands = hands_for(&play, frame);
        let mut scene = Scene::default();
        play.build_scene(frame, t, chart.tempo.beat_at_seconds(t), &hands, &mut scene);
        assert_eq!(play.pace_delta().expect("a race") < 0, behind);
        assert!(!behind || play.rival_shots(frame) > 0, "its shot shows");
        cam.capture(&scene, &out.join(format!("rival-{name}.png")));
    }
}

/// The light show through one song on a full multiplier: the end of a build,
/// the dark beat, the drop opening, mid-drop and the break, as
/// `show-<moment>.png`.
fn show_gallery(cam: &mut Camera, out: &Path) {
    use pulsefire_audio::song::Section;
    let song = Song::generate(find("ember-relay").expect("ember-relay"));
    let pulses = pulsefire::game::PulseTrack::from_song(&song);
    let chart = song.chart(Difficulty::Hard);
    let bar = |s: Section, after: usize| song.bar_sections.iter().skip(after).position(|&x| x == s).expect("section") + after;
    let drop = bar(Section::Drop, 0);
    let rest = bar(Section::Break, drop);
    let at = |bar: usize| bar as f64 * 4.0;
    for (name, beat) in [("build", at(drop) - 2.3), ("dark", at(drop) - 0.4), ("open", at(drop) + 1.1), ("drop", at(drop) + 22.1), ("break", at(rest) + 8.5)] {
        let secs = chart.tempo.tick_to_seconds((beat * f64::from(pulsefire_core::tempo::PPQ)) as u64);
        let mut play = Play::new(&chart, RATE, HEAD);
        play.view = pulsefire::app::view_of(&Profile::default(), "ember-relay");
        let end = (secs * f64::from(RATE)) as i64;
        let hit = play.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine && t.frame < end).count();
        render_frame(&mut play, hit);
        let hands = hands_for(&play, end);
        let mut scene = Scene::default();
        play.build_scene_with(end, secs, beat, Some(&pulses), true, &hands, &mut scene);
        let n = cam.capture(&scene, &out.join(format!("show-{name}.png")));
        println!("show {name}: instances {n}");
    }
}

/// A full Overdrive charge, then the same moment with it spent, as
/// `overdrive-<what>.png`. On Glasswork, the palest land behind the guns.
fn overdrive_gallery(cam: &mut Camera, out: &Path) {
    let song = Song::generate(find("glasswork").expect("glasswork"));
    let pulses = pulsefire::game::PulseTrack::from_song(&song);
    let chart = song.chart(Difficulty::Hard);
    let mut play = Play::new(&chart, RATE, HEAD);
    play.view = pulsefire::app::view_of(&Profile::default(), "glasswork");
    let mut frame = render_frame(&mut play, 40);
    // These shots let go of the holds: give the streak and charge directly.
    play.score.streak = 100;
    play.score.charge = pulsefire_core::score::CHARGE_NOTES;
    for name in ["full", "on", "zone"] {
        if name == "on" {
            frame += i64::from(RATE) / 10;
            assert!(play.press_overdrive(frame, &mut Vec::new()));
        } else if name == "zone" {
            // The wave on its way out and the light come up.
            frame += i64::from(RATE) * 3 / 10;
        }
        let t = frame as f64 / f64::from(RATE);
        play.update(frame, t, &mut Vec::new());
        let mut scene = Scene::default();
        play.build_scene_with(frame, t, chart.tempo.beat_at_seconds(t), Some(&pulses), true, &hands_for(&play, frame), &mut scene);
        cam.capture(&scene, &out.join(format!("overdrive-{name}.png")));
    }
}

fn gameplay(cam: &mut Camera, out: &Path) {
    let song = Song::generate(find("first-light").expect("first-light"));
    for diff in [Difficulty::Normal, Difficulty::Expert] {
        let chart = song.chart(diff);
        for (label, shots) in shots_for(&chart) {
            let mut play = Play::new(&chart, RATE, HEAD);
            let frame = render_frame(&mut play, shots);
            let mut scene = Scene::default();
            let t = frame as f64 / f64::from(RATE);
            let beat = chart.tempo.beat_at_seconds(t);
            let hands = hands_for(&play, frame);
            play.build_scene(frame, t, beat, &hands, &mut scene);
            let path = out.join(format!("{}-{}.png", diff.name().to_lowercase(), label));
            let n = cam.capture(&scene, &path);
            println!("{}: frame {frame} instances {n} score {} combo {}", path.display(), play.score.score, play.score.combo);
            assert!(n > 100, "scene unexpectedly empty");
            // The same moment with a modifier: FADE hides near notes, 1 LIFE
            // swaps the life bar for a gem.
            if diff == Difficulty::Expert && label == "combo" {
                play.set_no_fail(false);
                for (m, name) in [(Modifier::Fade, "fade"), (Modifier::OneLife, "one-life")] {
                    play.set_modifier(m);
                    let mut scene = Scene::default();
                    play.build_scene(frame, t, beat, &hands, &mut scene);
                    cam.capture(&scene, &out.join(format!("mod-{name}.png")));
                }
                // A late ENDLESS drop: half the life bar gone for good.
                play.set_modifier(Modifier::None);
                (play.score.health_cap, play.score.health) = (52.0, 38.0);
                let mut scene = Scene::default();
                play.build_scene(frame, t, beat, &hands, &mut scene);
                cam.capture(&scene, &out.join("endless-late.png"));
            }
        }
    }
}

/// Scenario name -> number of leading notes to shoot perfectly before the
/// captured frame (0 = pure approach view).
fn shots_for(chart: &pulsefire_core::Chart) -> Vec<(&'static str, usize)> {
    let n = chart.notes.len();
    vec![("approach", 0), ("combo", (n / 3).max(1)), ("late", (2 * n / 3).max(1))]
}

/// Shoot the first `count` notes perfectly; return the frame to capture
/// (40 ms after the last shot so the hit burst and tracer are visible), or a
/// frame just before the first note for the approach view.
fn render_frame(play: &mut Play, count: usize) -> i64 {
    render_frame_off(play, count, 0.0)
}

/// The same, with the last shot `off` hit radii right of the target's middle.
fn render_frame_off(play: &mut Play, count: usize, off: f32) -> i64 {
    let mut cues = Vec::new();
    let targets = play.judge.targets().to_vec();
    if count == 0 {
        return targets[0].frame - (RATE as i64) / 4;
    }
    let mut last = 0;
    let mut shot = 0;
    for (i, tg) in targets.iter().enumerate() {
        if shot >= count {
            break;
        }
        if tg.kind == NoteKind::Mine {
            continue;
        }
        let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
        let mut pose = aim(play, i, tg.frame, hand);
        if off != 0.0 && shot + 1 == count {
            let (c, o) = (play.judge.position(tg, tg.frame), pose.pos);
            pose.rot = math::quat_look([c.x + off * play.judge.radius - o[0], c.y - o[1], c.z - o[2]]);
        }
        let t = tg.frame as f64 / f64::from(RATE);
        play.update(tg.frame - 1, t, &mut cues);
        play.shoot(tg.frame, hand, pose, t, &mut cues);
        play.update(tg.frame, t, &mut cues);
        last = tg.frame;
        shot += 1;
    }
    let frame = last + (RATE as i64) * 40 / 1000;
    play.update(frame, frame as f64 / f64::from(RATE), &mut cues);
    frame
}

fn hand_origin(hand: Hand) -> [f32; 3] {
    match hand {
        Hand::Left => [-0.22, 1.25, -0.35],
        Hand::Right => [0.22, 1.25, -0.35],
    }
}

fn aim(play: &Play, i: usize, frame: i64, hand: Hand) -> HandPose {
    let o = hand_origin(hand);
    let tg = play.judge.targets()[i];
    let c = play.judge.position(&tg, frame);
    HandPose { pos: o, rot: math::quat_look([c.x - o[0], c.y - o[1], c.z - o[2]]), valid: true }
}

/// Hands pointing at the next pending target (or straight ahead).
fn hands_for(play: &Play, frame: i64) -> [HandPose; 2] {
    let next = play
        .judge
        .visible_range(frame)
        .find(|&i| play.judge.state(i) == TargetState::Pending && play.judge.targets()[i].kind != NoteKind::Mine);
    [Hand::Left, Hand::Right].map(|h| match next {
        Some(i) => aim(play, i, frame, h),
        None => HandPose { pos: hand_origin(h), rot: math::quat_look([0.0, -0.1, -1.0]), valid: true },
    })
}

// Independent frustum calculation in docs/research/astra-20261218-1400.md.
// The asymmetric FOV alone would make the eyes differ even at zero IPD.
fn stereo_probe(cam: &mut Camera<'_>, out: &Path) {
    let mut scene = Scene::default();
    for (z, slope, color) in [(1.0, 0.2, [1., 0., 0., 1.]), (4.0, -0.2, [0., 1., 0., 1.])] {
        scene.push(
            pulsefire::mesh::MeshId::Cube,
            [0., HEAD[1] + slope * z, -z],
            [0.1 * z, 0.1 * z, 0.001],
            math::QUAT_ID,
            color,
        );
    }
    cam.capture_checked(&scene, &out.join("stereo-probe.png"), |rgba| {
        let w = EYE as usize;
        assert_eq!(rgba.len(), 2 * w * w * 4);
        for (eye, layer) in rgba.chunks_exact(w * w * 4).enumerate() {
            for (channel, left, top) in [(0, 577.64, 340.71), (1, 567.08, 518.70)] {
                let mut count = 0;
                let (mut sx, mut sy) = (0usize, 0usize);
                for (i, pixel) in layer.chunks_exact(4).enumerate() {
                    if pixel[channel] > 128 {
                        count += 1;
                        sx += i % w;
                        sy += i / w;
                    }
                }
                assert!(count > 100, "missing marker {channel} in eye {eye}");
                let x = sx as f64 / count as f64 + 0.5;
                let y = sy as f64 / count as f64 + 0.5;
                let expected = if eye == 0 { left } else { 960.0 - left };
                println!("eye {eye} marker {channel} at ({x:.2}, {y:.2})");
                assert!(
                    (x - expected).abs() <= 1.0 && (y - top).abs() <= 1.0,
                    "eye {eye} marker {channel} expected ({expected}, {top}), got ({x}, {y})"
                );
            }
        }
    });
}

/// Stereo views: eyes 64 mm apart, Quest-3-like asymmetric field of view.
fn eyes() -> [math::Mat4; 2] {
    let d = |x: f32| x.to_radians();
    let ipd = 0.064;
    [(-1.0f32, d(-52.0), d(42.0)), (1.0, d(-42.0), d(52.0))].map(|(side, l, r)| {
        let proj = math::projection(l, r, d(44.0), d(-50.0));
        let pos = [HEAD[0] + side * ipd / 2.0, HEAD[1], HEAD[2]];
        math::mul(&proj, &math::view(math::QUAT_ID, pos))
    })
}

unsafe fn find_mem(gpu: &Gpu, bits: u32, flags: vk::MemoryPropertyFlags) -> u32 {
    (0..gpu.mem.memory_type_count)
        .find(|&i| bits & (1 << i) != 0 && gpu.mem.memory_types[i as usize].property_flags.contains(flags))
        .expect("memory type")
}

unsafe fn make_image(gpu: &Gpu, e: vk::Extent2D) -> (vk::Image, vk::DeviceMemory) {
    let image = gpu
        .device
        .create_image(
            &vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(FORMAT)
                .extent(vk::Extent3D { width: e.width, height: e.height, depth: 1 })
                .mip_levels(1)
                .array_layers(VIEW_COUNT)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC),
            None,
        )
        .expect("image");
    let req = gpu.device.get_image_memory_requirements(image);
    let mem = gpu
        .device
        .allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(find_mem(gpu, req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)),
            None,
        )
        .expect("image memory");
    gpu.device.bind_image_memory(image, mem, 0).expect("bind");
    (image, mem)
}

/// Record a copy of both layers into a host-visible buffer.
unsafe fn readback(gpu: &Gpu, cmd: vk::CommandBuffer, image: vk::Image, e: vk::Extent2D) -> (vk::Buffer, vk::DeviceMemory, u64) {
    let bytes = u64::from(e.width) * u64::from(e.height) * 4 * u64::from(VIEW_COUNT);
    let buf = gpu
        .device
        .create_buffer(&vk::BufferCreateInfo::default().size(bytes).usage(vk::BufferUsageFlags::TRANSFER_DST), None)
        .expect("buffer");
    let req = gpu.device.get_buffer_memory_requirements(buf);
    let mem = gpu
        .device
        .allocate_memory(
            &vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(find_mem(
                gpu,
                req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )),
            None,
        )
        .expect("buffer memory");
    gpu.device.bind_buffer_memory(buf, mem, 0).expect("bind buffer");
    let range = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: VIEW_COUNT,
    };
    gpu.device.cmd_pipeline_barrier(
        cmd,
        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
        vk::PipelineStageFlags::TRANSFER,
        vk::DependencyFlags::empty(),
        &[],
        &[],
        &[vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(range)],
    );
    gpu.device.cmd_copy_image_to_buffer(
        cmd,
        image,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        buf,
        &[vk::BufferImageCopy {
            buffer_offset: 0,
            buffer_row_length: 0,
            buffer_image_height: 0,
            image_subresource: vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: VIEW_COUNT,
            },
            image_offset: vk::Offset3D::default(),
            image_extent: vk::Extent3D { width: e.width, height: e.height, depth: 1 },
        }],
    );
    gpu.device.cmd_pipeline_barrier(
        cmd,
        vk::PipelineStageFlags::TRANSFER,
        vk::PipelineStageFlags::HOST,
        vk::DependencyFlags::empty(),
        &[vk::MemoryBarrier::default().src_access_mask(vk::AccessFlags::TRANSFER_WRITE).dst_access_mask(vk::AccessFlags::HOST_READ)],
        &[],
        &[],
    );
    (buf, mem, bytes)
}

/// Write the two eye layers side by side as an RGB PNG (stored deflate
/// blocks: no compression dependency).
fn write_stereo_png(path: &Path, rgba: &[u8], eye: u32) {
    let (w, h) = (eye * 2, eye);
    let layer = (eye * eye * 4) as usize;
    let mut raw = Vec::with_capacity(((w * 3 + 1) * h) as usize);
    for y in 0..eye as usize {
        raw.push(0u8);
        for l in 0..2 {
            let row = &rgba[l * layer + y * eye as usize * 4..][..eye as usize * 4];
            for px in row.chunks_exact(4) {
                raw.extend_from_slice(&px[..3]);
            }
        }
    }
    write_png(path, [w, h], 3, &raw);
}

/// Write rows that each start with a filter byte (0), 3 or 4 bytes a pixel.
fn write_png(path: &Path, [w, h]: [u32; 2], channels: u32, raw: &[u8]) {
    assert_eq!(raw.len(), ((w * channels + 1) * h) as usize);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, if channels == 4 { 6 } else { 2 }, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    let mut z = vec![0x78, 0x01];
    for (i, block) in raw.chunks(65_535).enumerate() {
        let last = (i + 1) * 65_535 >= raw.len();
        z.push(u8::from(last));
        z.extend_from_slice(&(block.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&adler32(raw).to_be_bytes());
    chunk(&mut png, b"IDAT", &z);
    chunk(&mut png, b"IEND", &[]);
    std::fs::write(path, png).expect("write png");
}

fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

/// Idle until the results grade has slammed in and settled (it waits for the
/// outro loop's next downbeat, up to a bar), so captures show the grade.
fn grade_landed(d: &mut Driver, fps: usize) {
    for _ in 0..fps * 6 {
        if d.app.fe.results_settled() {
            break;
        }
        d.idle(1);
    }
    d.idle(fps / 4);
}

#[test]
fn ride_vertex_math_budget() {
    // Count static SPIR-V math instructions in the actual desktop build.
    // The six-colour ramp used to bring this to 71. Leave room for
    // different compiler versions and FMA contraction (35 to 23 with piece lighting on glslc 2025.2).
    let module = include_bytes!(concat!(env!("OUT_DIR"), "/terrain.vert.spv"));
    let mut words = module[20..].chunks_exact(4); // skip the five header words
    let mut math = 0;
    while let Some(header) = words.next() {
        let op = u32::from_le_bytes(header.try_into().unwrap());
        if op & 0xffff == 12 {
            // OpExtInst operands: type, result, set, GLSL.std.450 instruction.
            let id = u32::from_le_bytes(words.clone().nth(3).unwrap().try_into().unwrap());
            assert!(!matches!(id, 13 | 14), "per-vertex Sin or Cos in the ride");
        }
        // ExtInst, FAdd, FSub, FMul, FDiv, VectorTimesScalar, Dot.
        if matches!(op & 0xffff, 12 | 129 | 131 | 133 | 136 | 142 | 148) {
            math += 1;
        }
        words.by_ref().take((op >> 16) as usize - 1).for_each(drop);
    }
    assert!((1..=32).contains(&math), "{math} ride vertex math instructions");
}
