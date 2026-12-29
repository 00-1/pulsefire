use super::*;
use pulsefire_audio::{song::CATALOGUE, synth::Sfx, wav::write_wav, SfxCmd, Song};
use pulsefire_core::{chart::Difficulty, judge::{Judgement, Part}, tempo::PPQ};

fn save(name: &str, x: &[f32]) {
    let path = std::path::PathBuf::from(std::env::var_os("LISTEN").unwrap()).join(format!("{name}.wav"));
    write_wav(std::fs::File::create(path).unwrap(), RATE, 2, x).unwrap();
    let power = x.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / x.len() as f64;
    let peak = x.iter().fold(0f32, |a, s| a.max(s.abs()));
    assert!(power.is_finite() && power > 0.0 && peak <= 1.0);
    println!("{name} RMS {:.1} dBFS peak {:.1} dBFS", 10.0 * power.log10(), 20.0 * peak.log10());
}

// The same centre-lane shot forced through every grade, even outside
// that window. Render up to each event before writing the next command.
fn traces(song: &Song) {
    use std::io::Write;
    let events: Arc<[_]> = song.compile(RATE).into();
    let at = song.tempo.tick_to_frame(16 * u64::from(PPQ), RATE);
    let variant = Sfx::tuned_variant(song.hit_notes(RATE).at(at).unwrap(), 7);
    for error in [-70i64, -40, -20, 0, 20, 40, 70] {
        for grade in [Sfx::HitPerfect, Sfx::HitGreat, Sfx::HitGood] {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(RATE, q.clone());
            m.load(events.clone(), at - 24000);
            m.set_delay(song.delay_secs());
            m.set_trim(song.spec.music_trim());
            m.set_playing(true);
            let controls = m.controls();
            let b = controls.bodies();
            let note = SfxCmd { sfx: Sfx::HitPerfect, variant, gain: 0.7, pan: 0.0 };
            let slot = b.publish(at, note, true).unwrap();
            let edge = at + error * 48;
            let mut x = vec![0.0; 2 * (edge + 14401 - m.frame()) as usize];
            let mut rest = &mut x[..];
            let mut until = |m: &mut Mixer, end| {
                let n = 2 * (end - m.frame()) as usize;
                let (now, later) = std::mem::take(&mut rest).split_at_mut(n);
                for block in now.chunks_mut(384) { m.render(block); }
                rest = later;
            };
            if error > 45 {
                until(&mut m, at + 45 * 48 + 816);
                b.cancel(slot);
            }
            until(&mut m, edge + 816);
            q.push(SfxCmd { sfx: Sfx::Shot, pan: 0.5, gain: 0.55, variant: Sfx::shot_variant(1, edge) });
            if grade != Sfx::HitPerfect || !b.confirm(slot) {
                b.cancel(slot);
                q.push(if grade == Sfx::HitGood {
                    SfxCmd { sfx: grade, gain: 0.442, variant: 7, pan: 0.0 }
                } else { SfxCmd { sfx: grade, ..note } });
            }
            until(&mut m, edge + 14401);
            let path = std::path::PathBuf::from(std::env::var_os("LISTEN").unwrap()).join(format!("{grade:?}-{error}.csv"));
            let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            writeln!(file, "sample,left,right").unwrap();
            for (n, pair) in x[x.len()-28802..].chunks_exact(2).enumerate() {
                writeln!(file, "{n},{},{}", pair[0], pair[1]).unwrap();
            }
        }
    }
}

#[test]
fn render() {
    let old = std::env::var("VERSION").unwrap() == "old";
    let version = if old { "old" } else { "new" };
    if old { traces(&Song::generate(CATALOGUE[1])); }
    for (sfx, gain) in [(Sfx::HitPerfect, 0.7), (Sfx::HitGreat, 0.7), (Sfx::HitGood, 0.442), (Sfx::Miss, 0.35), (Sfx::Shot, 0.55)] {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(RATE, q.clone());
        m.controls().set_speaker(false);
        let variant = if matches!(sfx, Sfx::HitPerfect | Sfx::HitGreat) { Sfx::tuned_variant(76, 1) } else { 1 };
        q.push(SfxCmd { sfx, pan: 0.0, gain, variant });
        if matches!(sfx, Sfx::HitPerfect | Sfx::HitGreat) { // new only
            let drum = Sfx::Stroke { left: false, layers: 0 }; // new only
            q.push(SfxCmd { sfx: drum, pan: 0.28, gain: if matches!(sfx, Sfx::HitGreat) { 0.364 } else { 0.7 }, variant }); // new only
        } // new only
        let mut x = vec![0.0; RATE as usize * 2];
        for chunk in x.chunks_mut(384) { m.render(chunk); }
        save(&format!("{version}-{sfx:?}"), &x);
    }
    for spec in &CATALOGUE[1..3] {
        let song = Song::generate(*spec);
        let notes = song.hit_notes(RATE);
        for diff in [Difficulty::Easy, Difficulty::Normal] {
            for mode in if old { &["old"][..] } else { &["song", "new", "human"][..] } {
                let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Default::default() });
                let human = *mode == "human";
                d.style = BotStyle { aim_ahead_ms: 100.0, jitter_ms: if human { 35.0 } else { 0.0 },
                    jitter_max_ms: 120.0, seed: 93, ..Default::default() }.for_song(spec.id);
                d.listen();
                d.app.apply_volumes(&mut d.host);
                d.idle(5);
                d.press(Act::Play);
                if spec.id == "ember-relay" { d.press(Act::NextSong); }
                d.press(Act::Diff(diff));
                d.press(Act::Start);
                let key = d.app.run_key().unwrap();
                assert_eq!((key.song, key.diff), (spec.id, diff));
                d.latency = 816;
                let controls = d.host.deck.mixer.controls();
                controls.set_speaker(false);
                let mut x = Vec::new();
                let (mut clash, mut overlap, mut total) = (0, 0, 0);
                let mut last = -100000;
                for _ in 0..5000 {
                    if *mode == "song" {
                        controls.set_heat(0);
                        controls.set_sfx_volume(0.0);
                        controls.set_ambience(0, 0.0);
                    }
                    d.bot_step();
                    let end = d.host.deck.mixer.frame();
                    if end <= 0 { continue; }
                    let play = d.app.running().unwrap().0;
                    if human {
                        for (done, g) in d.fired.iter_mut().zip(play.judge.targets()) {
                            if g.id.wrapping_mul(2654435761).rotate_left(7) % 10 == 0 { *done = true; }
                        }
                    }
                    for o in play.outcomes() {
                        if !matches!(o.part, Part::Note | Part::Pip(_)) ||
                           !matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good) { continue; }
                        let f = o.target_frame;
                        let b = song.tempo.beat_at_seconds(f as f64 / RATE as f64);
                        let tick = (b * f64::from(PPQ)).round() as u64;
                        let chord = song.bar_chords[(tick / (4 * u64::from(PPQ))) as usize];
                        let n = notes.at(f).unwrap();
                        let lead = song.events.iter().any(|e| e.tick == tick && e.instr == spec.lead && e.note % 12 == n % 12);
                        if !lead && !chord.iter().any(|c| c % 12 == n % 12) { clash += 1; }
                        if o.frame - last < 5760 { overlap += 1; }
                        last = o.frame;
                        total += 1;
                    }
                    let skip = (STEP - end).max(0) as usize * 2;
                    x.extend_from_slice(&d.heard()[skip..]);
                    if x.len() >= 80 * RATE as usize { break; }
                }
                assert!(total > 15);
                assert!(x.len() >= 80 * RATE as usize);
                x.truncate(80 * RATE as usize);
                save(&format!("{}-{diff:?}-{mode}", spec.id), &x);
                let score = &d.app.running().unwrap().0.score;
                println!("{total} hits, {} missed, {clash} outside chord and lead, {overlap} gaps below 120 ms", score.miss);
            }
        }
    }
}
