//! The ride's materials, in courses small enough for a wall or a lintel.
//! The lattice owns all placement. This module can only change its colours.

use crate::game::View;
use crate::terrain::{Mat, THEMES};

#[derive(Clone, Copy)]
enum Pattern {
    Cap,
    Ribs,
    Veins,
    Flecks,
    Bands,
    Checks,
}

use Mat::*;
use Pattern::*;

/// Body, trim and the way the trim runs through the existing blocks.
/// Indexed like the land, including the plain moor under MIDNIGHT.
const MATERIALS: [(Mat, Mat, Pattern); THEMES] = [
    (Rock, Turf, Cap),    // First Light, grass on stone
    (Rock, Leaf, Ribs),   // Glasswork, columns of blue glass
    (Deep, Flow, Veins),  // Ember Relay, seams of lava
    (Turf, Leaf, Flecks), // Static Bloom, flowers
    (Dark, Leaf, Bands),  // Lantern Drift, painted torii
    (Rock, Turf, Bands),  // Copper Circuit, strata
    (Deep, Pale, Ribs),   // Undertow, pale coral ribs
    (Dark, Pale, Checks), // Parallax Engine, metal plates
    (Dark, Leaf, Cap),    // Moth Parade, canopy over trunks
    (Rock, Pale, Cap),    // Salt Radio, snow on rock
    (Turf, Pale, Veins),  // Second Wind, chalk downs
    (Deep, Glow, Flecks), // Night Courier, lit windows
    (Pale, Leaf, Checks), // Tin Carousel, fairground bunting
];

/// The same base and sun as terrain.vert, with a shorter range for nearby
/// blocks. Even lava and windows stay dim and steady beside the pulsing edge.
fn tone(view: &View, mat: Mat) -> [f32; 3] {
    let (base, sun, grey) = match mat {
        Deep => (0.12, 0.00, 0.006),
        Dark => (0.07, 0.00, 0.012),
        Rock => (0.22, 0.00, 0.008),
        Turf => (0.30, 0.03, 0.000),
        Pale => (0.18, 0.00, 0.080),
        Leaf => (0.12, 0.13, 0.000),
        Glow => (0.00, 0.19, 0.010),
        Flow => (0.06, 0.22, 0.000),
    };
    let rgb = [0, 1, 2].map(|i| base * view.arena[i] + sun * view.sun[i] + grey);
    let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    rgb.map(|v| v * (0.16 / luma.max(0.16)))
}

pub(super) struct Blocks {
    pub body: [f32; 3],
    trim: [f32; 3],
    pattern: Pattern,
}

impl Blocks {
    pub fn new(view: &View) -> Self {
        let &(body, trim, pattern) = MATERIALS.get(view.theme as usize).unwrap_or(&MATERIALS[0]);
        Self {
            body: tone(view, body),
            trim: tone(view, trim),
            pattern,
        }
    }

    /// Rows count down from the top. The hash is fixed to the cell, so a
    /// flower or window never jumps to another block as the player moves.
    pub fn at(&self, col: i32, row: i32, noise: f32) -> [f32; 3] {
        let trimmed = match self.pattern {
            Cap => row == 0,
            Ribs => col.rem_euclid(3) == 1,
            Veins => (col + row).rem_euclid(6) == 0,
            Flecks => noise > 0.7,
            Bands => row % 2 == 0,
            Checks => (col.div_euclid(2) + row / 2) % 2 == 0,
        };
        let colour = if trimmed { self.trim } else { self.body };
        colour.map(|v| v * (0.85 + 0.3 * noise))
    }
}
