use pulsefire_audio::{SfxCmd, synth::{Reward, Sfx}};
use pulsefire_core::score::Grade;
use pulsefire_game::menu::Tally;
use pulsefire_game::progress::{Progress, RunResult};

use crate::game::Cue;

/// Sound and pulse of one step of the results.
pub(super) fn tally(t: Tally, run: &RunResult, p: &Progress, song: &str, cues: &mut Vec<Cue>) {
    let (reward, gain, (amplitude, ms)) = match t {
        // Felt only as the roll of a counter: the grade is the event.
        Tally::Tick(left) => (Reward::Tick(left), 0.5, (0.12, 5)),
        Tally::Grade => (Reward::Grade, 0.75, (if run.grade >= Grade::S { 1.0 } else { 0.7 }, 40)),
        Tally::Star(i) => (Reward::Star(i), 0.75, (0.45, 20)),
        Tally::News => match chime(p) {
            // A failed run may be the furthest yet, but is not cheered. Nor is
            // one that No-Fail carried.
            Some(Reward::Best) if !run.won() => return,
            Some(Reward::Best) => (Reward::Best, 0.75, (0.4, 20)),
            Some(r) => (r, 0.75, (0.5, 25)),
            None => return,
        },
    };
    // Results return to the preview, even if the final drop changed key.
    cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Reward(reward), pan: 0.0, gain, variant: SfxCmd::milestone_key(song) }));
    cues.extend((0..2).map(|hand| Cue::Haptic { hand, amplitude, ms }));
}

/// One phrase for everything new. The stars have had their own bells.
fn chime(p: &Progress) -> Option<Reward> {
    if p.expert_unlocked || p.pure_unlocked || !p.songs_unlocked.is_empty()
        || !p.tracers_unlocked.is_empty() || !p.shells_unlocked.is_empty() || !p.arenas_unlocked.is_empty() || !p.blasters_unlocked.is_empty()
    {
        Some(Reward::Unlock)
    } else if p.medal.is_some() || p.missions != 0 {
        Some(Reward::Medal)
    } else if p.new_best && p.stars_gained == 0 {
        Some(Reward::Best)
    } else {
        None
    }
}

#[test]
fn one_phrase_for_new_rewards_only() {
    let mut p = Progress { new_best: true, stars_gained: 2, ..Progress::default() };
    assert_eq!(chime(&p), None);
    p.stars_gained = 0;
    assert_eq!(chime(&p), Some(Reward::Best));
    p.missions = 0b100;
    assert_eq!(chime(&p), Some(Reward::Medal));
    p.medal = Some(pulsefire_core::modifier::Modifier::Mirror);
    assert_eq!(chime(&p), Some(Reward::Medal));
    p.tracers_unlocked.push(1);
    assert_eq!(chime(&p), Some(Reward::Unlock));
}
