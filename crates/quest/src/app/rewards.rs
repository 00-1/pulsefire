use pulsefire_audio::{SfxCmd, synth::{Reward, Sfx}};
use pulsefire_game::progress::Progress;

/// Play once on completing the run. An unlock can coincide with both
/// a medal or mission and new stars. Give the longest phrase to the unlock alone.
pub(super) fn chime(p: &Progress, song: &str) -> Option<SfxCmd> {
    let reward = if p.expert_unlocked || p.pure_unlocked || !p.songs_unlocked.is_empty()
        || !p.tracers_unlocked.is_empty() || !p.shells_unlocked.is_empty() || !p.arenas_unlocked.is_empty() || !p.blasters_unlocked.is_empty()
    {
        Reward::Unlock
    } else if p.medal.is_some() || p.missions != 0 {
        Reward::Medal
    } else if p.stars_gained > 0 {
        Reward::Stars
    } else {
        return None;
    };
    // Results return to the preview, even if the final drop changed key.
    Some(SfxCmd { sfx: Sfx::Reward(reward), pan: 0.0, gain: 0.75, variant: SfxCmd::milestone_key(song) })
}

#[test]
fn one_phrase_for_new_rewards_only() {
    let mut p = Progress { new_best: true, ..Progress::default() };
    let sound = |p: &Progress| chime(p, "first-light").map(|c| c.sfx);
    assert_eq!(sound(&p), None);
    p.stars_gained = 2;
    assert_eq!(sound(&p), Some(Sfx::Reward(Reward::Stars)));
    p.missions = 0b100;
    assert_eq!(sound(&p), Some(Sfx::Reward(Reward::Medal)));
    p.medal = Some(pulsefire_core::modifier::Modifier::Mirror);
    assert_eq!(sound(&p), Some(Sfx::Reward(Reward::Medal)));
    p.tracers_unlocked.push(1);
    assert_eq!(sound(&p), Some(Sfx::Reward(Reward::Unlock)));
}
