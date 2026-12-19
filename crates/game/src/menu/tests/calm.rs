use super::*;

fn marks(fe: &FrontEnd) -> (Quad, Quad) {
    let mut out = Vec::new();
    fe.build(&mut out);
    let mark = |side| {
        let mut found = out.iter().filter(|q| q.size == [side, side, 0.004]);
        let q = *found.next().unwrap();
        assert!(found.next().is_none());
        q
    };
    assert!(!out.iter().any(|q| matches!(q.size, [0.12, 0.12, 0.004] | [0.2, 0.2, 0.004])));
    (mark(0.06), mark(0.035))
}

#[test]
fn calm_calibration_keeps_the_display_edge_separate_from_taps() {
    let mut d = Driver::new();
    d.fe.profile.settings.set(Key::ReduceMotion, 1);
    d.fe.set_calibration_enabled(true, 48_000);
    d.click(Act::Calibrate);
    for visual in [false, true] {
        d.frame(MenuInput::default());
        d.fe.t = 0.01;
        let (beat, idle) = marks(&d.fe);
        d.fe.t = 0.11;
        let (dark, tapped) = marks(&d.fe);
        assert!(beat.colour[0] > dark.colour[0] && beat.colour[0] < 1.0);
        assert!(tapped.colour[0] > idle.colour[0]);

        d.click(Act::CalStart);
        d.frame(MenuInput::default());
        let first = d.fe.cal.as_ref().unwrap().first_frame();
        assert!(d.fe.calibration_tap(first - 480));
        for delta in [-1, 0, 4799, 4800] {
            d.fe.calibration_frame(Some(first - 480), Some(first + delta), &mut d.cmds);
            let (square, pip) = marks(&d.fe);
            let lit = visual && (0..4800).contains(&delta);
            assert_eq!(square.colour, if lit { beat } else { dark }.colour);
            assert_eq!(pip.colour, tapped.colour);
        }
        run_step(&mut d, 10, 2);
        d.click(Act::CalAccept);
    }
}
