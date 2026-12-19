//! Replay availability and round trips from results and song select.

use super::{progress, Act, Command, FrontEnd, Screen};

impl FrontEnd {
    /// Host: whether a replay of the run on the results screen can be
    /// watched (shows REPLAY). Call after `song_finished`.
    pub fn set_replay_available(&mut self, on: bool) {
        self.replay_ready = on;
        self.dirty = true;
    }

    /// Host: a best-run replay file exists (at start-up and after each save).
    pub fn set_saved_replay(&mut self, name: &str) {
        if !self.saved_replays.iter().any(|n| n == name) {
            self.saved_replays.push(name.to_string());
            self.dirty = true;
        }
    }

    /// The host could not publish this best. Results still owns the live recording.
    pub fn forget_saved_replay(&mut self, name: &str) {
        if let Some(i) = self.saved_replays.iter().position(|n| n == name) {
            self.saved_replays.swap_remove(i);
            self.dirty = true;
        }
    }

    pub(super) fn best_replay_saved(&self) -> bool {
        let s = &self.songs[self.song];
        progress::song_unlocked(&self.profile, s)
            && self.saved_replays.contains(&self.replay_file(s.id, self.difficulty))
    }

    /// Autoplay is offered for a chart the player could start (not the
    /// tutorial, which plays its own staged chart).
    pub(super) fn can_autoplay(&self) -> bool {
        let s = &self.songs[self.song];
        !s.tutorial && progress::song_unlocked(&self.profile, s) && progress::difficulty_unlocked(&self.profile, s, self.difficulty)
    }

    pub(super) fn start_replay(&mut self, act: Act, cmds: &mut Vec<Command>) {
        let song = self.song;
        let difficulty = self.difficulty;
        let command = match (self.screen, act) {
            (Screen::Results, Act::WatchReplay) if self.replay_ready => Command::WatchReplay,
            (Screen::SongSelect, Act::WatchBest) if self.best_replay_saved() => Command::WatchBest { song, difficulty },
            (Screen::SongSelect, Act::Autoplay) if self.can_autoplay() => Command::Autoplay { song, difficulty },
            _ => return,
        };
        cmds.push(command);
        self.replay_return = self.screen;
        self.go(Screen::Replay, cmds);
    }

    /// Host or player interrupted playback. Ask the host to stop before returning.
    pub fn stop_replay(&mut self, cmds: &mut Vec<Command>) {
        if self.screen == Screen::Replay {
            cmds.push(Command::StopReplay);
            self.replay_finished(cmds);
        }
    }

    /// Host: the replay reached its end (or could not start); back to the
    /// screen it was started from.
    pub fn replay_finished(&mut self, cmds: &mut Vec<Command>) {
        if self.screen == Screen::Replay {
            self.go(self.replay_return, cmds);
        }
    }
}
