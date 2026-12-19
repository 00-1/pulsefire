//! Lantern Drift's rice paddies. Leave the lanterns on the banks and
//! give each creature a silhouette that also works with motion off.

// A round head tapering to a tail.
pub(super) const TADPOLE: &[&str] = &[
    "..bb", ".bbb", "bdhb", "bddb", "bbbb", ".bbb", "..tt", "...t", "...t",
];

// Each side carries two wings with daylight between their tips.
pub(super) const DRAGONFLY: &[&str] = &[
    ".bb.", "bhdd", "bddd", "bbbb", ".bbb", "..tt", "...b", "...t", "...t",
];
pub(super) const WINGS: &[&str] = &[".tttt", "btttt", "bb...", ".tttt"];

// A striped back and two oar-like hind legs.
pub(super) const BOATMAN: &[&str] = &[
    "..tt", ".bbb", "hdbb", "ddbb", "bbbb", "ttbb", ".bbb", "..tt",
];
pub(super) const PADDLE: &[&str] = &["...tt", "bbbtt", "...tt"];

// Raised eyes look out over the plates. The last one hides the mouth.
pub(super) const BULLFROG: &[&str] = &[
    "..bb.", ".bhdb", ".bddb", "bbbbb", "bbdbb", "bbbdd", ".bttt", "..t.t",
];

/// Angle and breadth of the paddle. Both legs sweep down together,
/// broadside on the beat, then narrow on the way back up. Reduce
/// Motion keeps the full span.
pub(super) fn stroke(beat: Option<f64>) -> (f32, f32) {
    let (s, c) = beat.map_or((0.0, 1.0), |b| super::turn(b).sin_cos());
    (-0.68 * s, 0.72 + 0.28 * c)
}

/// The bullfrog takes two beats to puff up and settle, four as the
/// giant. Use the body's own scale so the eyes and mouth stay together.
pub(super) fn breath(beat: f64) -> f32 {
    0.085 * super::turn(beat * 0.5).cos()
}
