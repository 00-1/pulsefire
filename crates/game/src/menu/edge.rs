//! A stick pushed against the end of a list gives a dull tick, so the
//! player hears that focus stayed put instead of wondering if the push was
//! lost. Once per push and way: a stick held against the edge ticks once,
//! not on every repeat. Let go, or move, and the next bump ticks again.

use super::*;

impl FrontEnd {
    /// After a stick push along `dir` chose `next`: if focus could not
    /// move, the edge tick, unless this way already bumped.
    pub(super) fn bump_edge(&mut self, next: Option<usize>, dir: (f32, f32), cmds: &mut Vec<Command>) {
        // A first push with nothing in focus lands somewhere: never an edge.
        if self.focus.is_none() || next != self.focus {
            self.bumped = None;
            return;
        }
        if self.bumped != Some(dir) {
            self.bumped = Some(dir);
            cmds.push(Command::Feedback { hand: None, kind: Feedback::Edge, source: self.button_source(next) });
        }
    }
}
