//! The DODGE lesson's retry drills the crossing that was hit: the app hands
//! each decided crossing to the tutorial.
use super::*;
use pulsefire_core::obstacle::Kind;
use tutorial::Stage;

#[test]
fn a_beam_not_ducked_opens_and_closes_the_retry() {
    let mut rig = Rig::new();
    rig.start_tutorial();
    let mut first = None;
    let mut retry = None;
    for _ in 0..90 * 240 {
        let Some(r) = rig.app.run.as_ref() else { break };
        let Some(t) = r.tutorial.as_ref() else { break };
        let kinds = || r.play.judge.obstacles().list().iter().map(|o| o.kind).collect::<Vec<_>>();
        if t.stage() == Stage::Dodge && t.try_no() == 2 {
            retry = Some(kinds());
            break;
        }
        if t.stage() == Stage::Dodge {
            first.get_or_insert_with(kinds);
        }
        // In the first DODGE try, stand under the beam and clear the walls.
        rig.stays = t.stage() == Stage::Dodge && r.play.judge.obstacles().current().is_some_and(|o| o.kind == Kind::Beam);
        let (shots, aim) = rig.bot();
        rig.step(&shots, aim, false);
    }
    assert_eq!(first.expect("DODGE was played"), [Kind::WallLeft, Kind::WallRight, Kind::Beam]);
    let retry = retry.expect("DODGE was tried again");
    assert_eq!(retry, [Kind::Beam, Kind::WallLeft, Kind::Beam], "the beam twice, a wall between");
}
