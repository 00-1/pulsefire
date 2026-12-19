//! Moving pictures with sound: a bot's runs through the real app, drawn flat
//! by the game's renderer with the game's own mix. FILM says what:
//!
//! - unset or `trailer`: the store trailer, [`TRAILER`];
//! - `glasswork hard 64 8`: that song and difficulty, from beat 64, 8 bars.
//!
//! FILM_SIZE=640x360 draws smaller and faster. Needs `ffmpeg`. Writes
//! `<name>.mp4`, and the sound alone as `<name>.wav`.

use super::store::{flat, Lens};
use super::*;
use pulsefire::harness::{BotStyle, STEP};
use std::io::Write;
use std::process::{Command, Stdio};

/// One picture for every third 90 Hz frame of the game: 30 a second.
const EVERY: usize = 3;
/// Sound fades this long on both sides of a cut.
const CUT_SECS: f32 = 0.02;

#[derive(Clone, Debug)]
enum Take {
    /// The title for so many frames; its letters are shot near the end.
    Title(usize),
    /// Song, difficulty, first beat, bars.
    Song(String, Difficulty, f64, u32),
    /// The results of that song played to its end, for so many frames.
    Results(String, Difficulty, usize),
}

/// One world each, from a calm verse to the last boss: every cut falls on a
/// bar, the drops on the first beat of their take or a bar into it.
fn trailer() -> Vec<Take> {
    use pulsefire_audio::song::Section::Drop;
    // `nth` drop of a song (from the end if `last`), `lead` bars before it.
    let drop = |id: &str, d: Difficulty, last: bool, skip: u32, bars: u32| {
        let s = find(id).expect("a song").sections;
        let n = if last { s.iter().rposition(|s| s.0 == Drop) } else { s.iter().position(|s| s.0 == Drop) }.expect("a drop");
        let start: u32 = s[..n].iter().map(|s| s.1).sum();
        // The boss holds the last eight bars of the last drop.
        let at = if last { start + s[n].1.saturating_sub(8) + skip } else { start + skip };
        Take::Song(id.into(), d, f64::from(at) * 4.0, bars)
    };
    use Difficulty::{Expert, Hard, Normal};
    vec![
        Take::Title(200),
        drop("ember-relay", Normal, false, 0, 4),
        drop("glasswork", Hard, false, 0, 4),
        drop("night-courier", Hard, false, 2, 4),
        drop("static-bloom", Hard, false, 4, 4),
        drop("lantern-drift", Hard, true, 2, 4),
        drop("parallax-engine", Expert, true, 2, 6),
        Take::Results("glasswork".into(), Hard, 560),
    ]
}

/// What a take shows and sounds like.
#[derive(Default)]
struct Reel {
    shots: Vec<(Scene, [f32; 3])>,
    sound: Vec<f32>,
}

impl Reel {
    fn film(&mut self, d: &Driver, n: usize) {
        self.sound.extend_from_slice(d.heard());
        if n % EVERY == 0 {
            let mut s = Scene::default();
            (s.lists, s.ground) = (d.scene.lists.clone(), d.scene.ground.clone());
            self.shots.push((s, d.eye()));
        }
    }
}

fn driver() -> Driver {
    let mut d = Driver::new(every_song_open());
    d.listen();
    // A good player: a person's small errors, without the habits.
    d.style = BotStyle { jitter_ms: 8.0, aim_deg: 0.5, hold_lag_ms: 20.0, hold_onset_ms: 60.0, bias_deg: 0.0, bias_ms: 0.0, aim_ahead_ms: 220.0, glides: true, ..BotStyle::human(5) };
    d
}

fn play(take: &Take) -> Reel {
    let mut reel = Reel::default();
    match take {
        Take::Title(frames) => {
            let mut d = driver();
            // Past the first fade-in.
            d.idle(90);
            for n in 0..*frames {
                d.step(&[], None);
                reel.film(&d, n);
            }
        }
        Take::Song(id, diff, beat, bars) => {
            let mut d = start_in(driver(), id, *diff);
            let tempo = Song::generate(find(id).expect("song")).chart(*diff).tempo;
            let frame = |beat: f64| tempo.tick_to_frame((beat * f64::from(pulsefire_core::tempo::PPQ)) as u64, RATE);
            let (from, to) = (frame(*beat), frame(*beat + f64::from(*bars) * 4.0));
            let at = |d: &Driver| d.app.running().map(|(.., f)| f);
            d.bot_until(90 * 400, |d| at(d).is_some_and(|f| f + STEP >= from) || d.screen() == Screen::Results);
            let mut n = 0;
            while at(&d).is_some_and(|f| f + STEP < to) && d.screen() == Screen::Playing {
                d.bot_step();
                reel.film(&d, n);
                n += 1;
            }
            let score = d.app.running().map(|(p, ..)| (p.score.score, p.score.streak, p.score.miss));
            println!("{id} {diff:?}: beat {beat}, {n} frames, (score, streak, misses) {score:?}");
        }
        Take::Results(id, diff, frames) => {
            let mut d = start_in(driver(), id, *diff);
            d.bot_until(90 * 400, |d| d.screen() == Screen::Results);
            assert_eq!(d.screen(), Screen::Results);
            for n in 0..*frames {
                d.step(&[], None);
                reel.film(&d, n);
            }
        }
    }
    assert!(!reel.shots.is_empty(), "nothing to film: {take:?}");
    // A cut in the middle of a wave would click.
    let fade = (CUT_SECS * RATE as f32) as usize;
    let len = reel.sound.len() / 2;
    for (i, lr) in reel.sound.chunks_exact_mut(2).enumerate() {
        let g = (i.min(len - 1 - i) as f32 / fade as f32).min(1.0);
        lr[0] *= g;
        lr[1] *= g;
    }
    reel
}

fn parse(what: &str) -> Take {
    let w: Vec<_> = what.split_whitespace().collect();
    let [id, diff, beat, bars] = w[..] else { panic!("FILM={what}: want SONG DIFFICULTY BEAT BARS") };
    let diff = Difficulty::ALL.into_iter().find(|d| format!("{d:?}").eq_ignore_ascii_case(diff)).expect("a difficulty");
    Take::Song(id.into(), diff, beat.parse().expect("a beat"), bars.parse().expect("bars"))
}

pub fn draw(cam: &mut Camera, out: &Path) {
    let what = std::env::var("FILM").ok().filter(|w| !w.is_empty() && w != "trailer");
    let (name, takes) = match &what {
        Some(w) => (w.replace(' ', "-"), vec![parse(w)]),
        None => ("trailer".into(), trailer()),
    };
    let size = std::env::var("FILM_SIZE").ok().filter(|s| !s.is_empty()).map_or([1920, 1080], |s| {
        let (w, h) = s.split_once('x').expect("FILM_SIZE=WxH");
        [w.parse().expect("width"), h.parse().expect("height")]
    });
    let t0 = std::time::Instant::now();
    // Playing up to a take is work for one core; each take has its own.
    let reels: Vec<Reel> = std::thread::scope(|s| {
        let runs: Vec<_> = takes.iter().map(|t| s.spawn(move || play(t))).collect();
        runs.into_iter().map(|r| r.join().expect("a take")).collect()
    });
    println!("played in {:.0} s", t0.elapsed().as_secs_f32());

    let wav = out.join(format!("{name}.wav"));
    let sound: Vec<f32> = reels.iter().flat_map(|r| &r.sound).copied().collect();
    let secs = sound.len() as f32 / 2.0 / RATE as f32;
    pulsefire_audio::wav::write_wav(std::fs::File::create(&wav).expect("wav"), RATE, 2, &sound).expect("wav");

    let mut ffmpeg = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "warning", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-s", &format!("{}x{}", size[0], size[1]), "-framerate", &format!("{RATE}/{}", STEP * EVERY as i64), "-i", "-", "-i"])
        .arg(&wav)
        // The mix goes to full scale, where a lossy codec would clip.
        .args(["-af", "volume=-2.5dB", "-r", "30", "-c:v", "libx264", "-preset", "fast", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"])
        .arg(out.join(format!("{name}.mp4")))
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg");
    let mut pipe = ffmpeg.stdin.take().expect("a pipe");
    let t0 = std::time::Instant::now();
    let mut drawn = 0;
    flat(cam, size, |cam| {
        let bytes = (size[0] * size[1] * 4) as usize;
        let shots = takes.iter().zip(&reels).flat_map(|(t, r)| r.shots.iter().map(move |s| (t, s)));
        for (take, (scene, eye)) in shots {
            // Closer to a panel than to a fight.
            let lens = match take {
                Take::Song(..) => Lens::new(size, 0.72, -5.0),
                Take::Title(_) | Take::Results(..) => Lens::new(size, 0.48, 0.0),
            };
            let save = |data: &[u8]| pipe.write_all(&data[..bytes]).expect("ffmpeg takes the picture");
            cam.render(scene, &lens.views(*eye), CLEAR, Some(save));
            drawn += 1;
        }
    });
    drop(pipe);
    assert!(ffmpeg.wait().expect("ffmpeg").success());
    println!("{name}: {drawn} pictures, {secs:.1} s, drawn in {:.0} s", t0.elapsed().as_secs_f32());
}
