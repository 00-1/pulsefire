use super::super::grade::GRADE_WAIT_SECS;
use super::*;

fn finish_song(d: &mut Driver) {
    d.fe.song_finished(
        run(0, Difficulty::Normal, Grade::A, 9_000, false),
        &mut d.cmds,
    );
}

#[test]
fn results_grade_lands_on_the_outro_downbeat() {
    let mut d = Driver::new();
    finish_song(&mut d);
    // Outro loop at 120 BPM (0.5 s a beat), half a beat before beat 8.
    d.fe.set_music_beat(Some((7.5, 0.5)));
    d.frame(MenuInput::default());
    let land = d.t + 0.25;
    assert!(
        d.fe.grade_scale().is_some_and(|s| s > 2.1),
        "slam starts at once: {:?}",
        d.fe.grade_scale()
    );
    while d.t < land - 1e-6 {
        d.fe.set_music_beat(Some((7.5 + (d.t + 1.0 / 90.0 - (land - 0.25)) * 2.0, 0.5)));
        d.frame(MenuInput::default());
    }
    let s = d.fe.grade_scale().unwrap();
    assert!(
        (1.0..1.08).contains(&s),
        "landed on beat 8 with its kick: {s}"
    );
    // Later beats do not move the landing.
    d.fe.set_music_beat(Some((8.5, 0.5)));
    d.frame(MenuInput::default());
    assert!(
        d.fe.grade_scale().is_some_and(|s| (s - 1.0).abs() < 1e-4),
        "no kick off the beat"
    );

    // Beat 6.0: two beats (1 s) to the bar line, hidden until the slam starts.
    finish_song(&mut d);
    d.fe.set_music_beat(Some((6.0, 0.5)));
    d.frame(MenuInput::default());
    let land = d.t + 1.0;
    d.fe.set_music_beat(None);
    while d.t + 1.0 / 90.0 < land - 0.25 {
        d.frame(MenuInput::default());
        assert_eq!(d.fe.grade_scale(), None, "waits for the downbeat");
    }
    while d.t < land {
        d.frame(MenuInput::default());
    }
    assert!(d.fe.grade_scale().is_some());

    // No music clock: the grade slams in after the wait, off the beat.
    finish_song(&mut d);
    let t0 = d.t;
    while d.t - t0 < GRADE_WAIT_SECS - 0.02 {
        d.frame(MenuInput::default());
        assert_eq!(d.fe.grade_scale(), None);
    }
    for _ in 0..30 {
        d.frame(MenuInput::default());
    }
    assert!(
        d.fe.grade_scale().is_some_and(|s| (s - 1.0).abs() < 1e-4),
        "landed without a clock"
    );
}

#[test]
fn calm_results_are_complete_before_the_clock_and_stay_still() {
    let mut d = Driver::new();
    d.fe.profile.settings.set(Key::ReduceMotion, 1);
    finish_song(&mut d);
    let mut first = Vec::new();
    for beat in [None, Some(7.5), Some(8.0), Some(9.0), None] {
        d.fe.set_music_beat(beat.map(|b| (b, 0.5)));
        d.frame(MenuInput::default());
        assert_eq!(d.fe.grade_scale(), Some(1.0));
        let mut out = Vec::new();
        d.fe.build(&mut out);
        if first.is_empty() {
            first = out;
        } else {
            assert_eq!(first, out);
        }
        d.t += 0.5;
    }
}
