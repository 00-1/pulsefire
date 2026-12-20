//! The stick retraces its steps: a push the opposite way of the last move
//! goes back to the button it came from. Focus moves to the nearest button
//! in a direction, and from a wide button that is often not the one the
//! player left. On the title SETTINGS up went to TUTORIAL, and down from
//! there to RECORDS. Now up then down is always back on SETTINGS, and a
//! held stick walks a path back as it came, up to `TRAIL` moves deep.

use super::*;

/// How many moves the stick can retrace.
const TRAIL: usize = 8;

/// One stick move: from `from` to `to`, pushed along `dir`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Move {
    from: Act,
    to: Act,
    dir: (f32, f32),
}

/// The latest stick moves on one screen, newest last. A fixed array: the
/// stick steps every frame it repeats, and nothing in the menu's frame
/// allocates for it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Trail {
    screen: Screen,
    moves: [Option<Move>; TRAIL],
    len: usize,
}

impl Default for Trail {
    fn default() -> Trail {
        Trail { screen: Screen::Title, moves: [None; TRAIL], len: 0 }
    }
}

impl Trail {
    fn top(&self) -> Option<Move> {
        self.len.checked_sub(1).and_then(|i| self.moves[i])
    }

    fn push(&mut self, m: Move) {
        if self.len == TRAIL {
            // Forget the oldest move.
            self.moves.copy_within(1.., 0);
            self.len -= 1;
        }
        self.moves[self.len] = Some(m);
        self.len += 1;
    }

    fn clear(&mut self, screen: Screen) {
        *self = Trail { screen, ..Trail::default() };
    }
}

impl FrontEnd {
    /// Where a stick push along `(dx, dy)` puts focus. With nothing in
    /// focus it lands on `stick_start` and a new trail begins.
    pub(super) fn stick_target(&mut self, dx: f32, dy: f32) -> Option<usize> {
        match self.focus {
            None => {
                self.trail.clear(self.screen);
                self.stick_start()
            }
            Some(f) => self.stick_move(f, dx, dy),
        }
    }

    /// Where a stick push along `(dx, dy)` takes focus from button `f`:
    /// back along the trail if it undoes the last move, else to the nearest
    /// button that way. Stays on `f` at an edge.
    fn stick_move(&mut self, f: usize, dx: f32, dy: f32) -> Option<usize> {
        let buttons = &self.layout.buttons;
        let here = buttons[f].act;
        // A laser, a press or another screen put focus here: a new trail.
        if self.trail.screen != self.screen || self.trail.top().is_some_and(|m| m.to != here) {
            self.trail.clear(self.screen);
        }
        if let Some(m) = self.trail.top().filter(|m| m.dir == (-dx, -dy)) {
            let back = self.layout.find(m.from).filter(|&i| buttons[i].enabled || buttons[i].previewable);
            if back.is_some() {
                self.trail.len -= 1;
                return back;
            }
            self.trail.clear(self.screen);
        }
        let next = self.onto_tabs(f, self.layout.neighbour(f, dx, dy));
        if let Some(n) = next {
            self.trail.push(Move { from: here, to: self.layout.buttons[n].act, dir: (dx, dy) });
        }
        next.or(Some(f))
    }
}
