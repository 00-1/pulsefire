//! The TOUGH lesson's retry follows what the try before it missed: the app
//! hands the attempt's judge to the tutorial before it is finished.
use super::*;
use pulsefire_core::judge::{Form, TargetState};
use tutorial::Stage;

#[test]
fn a_retry_after_missed_weak_spots_turns_the_shields_and_leaves_the_armour() {
    let mut rig = Rig::new();
    rig.start_tutorial();
    let mut retry = None;
    for _ in 0..90 * 240 {
        let Some(r) = rig.app.run.as_ref() else { break };
        let Some(t) = r.tutorial.as_ref() else { break };
        if t.stage() == Stage::Tough && t.try_no() == 2 {
            retry = Some(r.play.judge.targets().to_vec());
            break;
        }
        // In the first TOUGH try, shoot all but the weak spots.
        let j = &r.play.judge;
        let spots_left = t.stage() == Stage::Tough
            && (0..j.targets().len()).all(|i| matches!(j.targets()[i].form, Form::Guard { .. }) || j.state(i) != TargetState::Pending);
        let (shots, aim) = rig.bot();
        rig.step(if spots_left { &[] } else { &shots }, aim, false);
    }
    let targets = retry.expect("TOUGH was tried again");
    let sides: Vec<_> = targets.iter().filter_map(|t| match t.form {
        Form::Guard { side } => Some(side),
        _ => None,
    })
    .collect();
    assert_eq!(sides, [Hand::Right; 3], "every shield on the same side");
    let armour: Vec<_> = targets.iter().filter(|t| matches!(t.form, Form::Armour { .. }) && t.sub == 0).map(|t| t.az).collect();
    assert_eq!(armour.len(), 2);
    assert_ne!(armour[0], armour[1], "the plates were shot: the armour stays where it was");
}
