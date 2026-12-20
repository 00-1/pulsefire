//! On song select the stick turns the carousel: pushed outward from < (left)
//! or > (right), where it used to bump the panel's edge, it flips to the
//! next song. Held, it keeps flipping at the pace of a held arrow, so the
//! whole setlist can be browsed with the stick alone, no press per song.

use super::*;

impl FrontEnd {
    /// A stick push along `(dx, dy)` with focus on an outer song arrow, and
    /// nothing further that way: flip the song and keep focus. True when it
    /// did, so the push neither moves focus nor bumps.
    pub(super) fn flip_stick(&mut self, dx: f32, dy: f32, cmds: &mut Vec<Command>) -> bool {
        if self.screen != Screen::SongSelect || self.lab_open() || dy != 0.0 {
            return false;
        }
        let Some(f) = self.focus else { return false };
        let act = self.layout.buttons[f].act;
        let outward = match act {
            Act::PrevSong => dx < 0.0,
            Act::NextSong => dx > 0.0,
            _ => false,
        };
        if !outward || !self.layout.buttons[f].enabled || self.layout.neighbour(f, dx, dy).is_some() {
            return false;
        }
        // The first flip waits `STICK_DELAY` as any held stick does; after
        // that one song every `SONG_EVERY`, not every `STICK_EVERY`.
        self.stick_repeat = self.stick_repeat.map(|r| r.max(self.t + held::SONG_EVERY));
        self.activate(act, None, Some(f), cmds);
        true
    }
}
