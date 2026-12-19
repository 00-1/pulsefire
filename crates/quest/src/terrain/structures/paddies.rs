//! Lantern Drift. Swept eaves mark three different silhouettes above the
//! paddies. The paper is unlit so the moving lanterns keep the kick.

use super::{Faces, Mat, AROUND, BRIDGE, FLOOR, MID, PIECE_M, RIDE_M_PER_BEAT};

// The two landings reach into the high bank at the ends of the span.
const LANDING_X: f32 = -30.125;
const HALF_SPAN: f32 = 9.5;
const LANDING_LENGTH: f32 = 3.0;

// Lanterns move at the land's speed but repeat after 84 m, the land
// after 96 m. Subtracting the ride gives the same patch of ground for
// the whole ascent in view. Only at the hidden wrap can it change.
pub(in crate::terrain) fn lantern_x(side: f32, seed: f32, z: f32, beat: f64) -> f32 {
    let ground = (f64::from(z) - beat * RIDE_M_PER_BEAT).rem_euclid(f64::from(AROUND));
    let piece = (ground / f64::from(PIECE_M)) as usize;
    let local = ground as f32 - piece as f32 * PIECE_M as f32;
    // Rise beyond the outermost eave or landing, with room for the swaying cap.
    let edge = match piece {
        2 if side > 0.0 && (4.5..=15.5).contains(&local) => 29.75,
        0 if side < 0.0 => 27.75,
        BRIDGE if side < 0.0 && (local - MID).abs() >= HALF_SPAN - LANDING_LENGTH - 0.5 => -LANDING_X + 0.75,
        BRIDGE if side < 0.0 => 24.5,
        _ => return side * (19.0 + 10.0 * seed),
    };
    side * (edge + seed * (31.0 - edge))
}

impl Faces {
    pub(super) fn paddies(&mut self, piece: usize) {
        match piece {
            2 => self.pagoda(),
            0 => self.gatehouse(),
            BRIDGE => self.covered_bridge(),
            _ => unreachable!("the torii has its own banks"),
        }
    }

    // A rectangular course resting wholly on the one below. Its bottom is hidden
    // and its top above the platform's sightline, even on the low bridge.
    fn course(&mut self, [x, z]: [f32; 2], [w, d]: [f32; 2], y: [f32; 2], mat: Mat) {
        let xs = [x - w / 2.0, x + w / 2.0];
        let zs = [z - d / 2.0, z + d / 2.0];
        self.along(x - x.signum() * w / 2.0, y, zs, -x.signum(), mat);
        self.across(xs, y, zs[1], 1.0, mat);
        self.across(xs, y, zs[0], -1.0, mat);
    }

    // Lift all four corners. The ends of the silhouette change places
    // as we pass, and the middle of each edge stays low between them.
    fn eaves(&mut self, [x, y, z]: [f32; 3], w: f32, d: f32) {
        self.block([x, y + 0.5, z], [w, 1.0, d], Mat::Dark);
        for dx in [-1.0, 1.0] {
            for dz in [1.0, -1.0] {
                let corner = [x + dx * (w - 1.25) / 2.0, z + dz * (d - 1.25) / 2.0];
                self.course(corner, [1.25; 2], [y + 1.0, y + 1.875], Mat::Leaf);
            }
        }
        self.course([x, z], [w - 2.5, d - 2.5], [y + 1.0, y + 2.0], Mat::Turf);
    }

    fn pagoda(&mut self) {
        let (x, z) = (24.0, 10.0);
        // Stone terraces climb to the lowest pair of paper screens.
        for (cx, top, w, d) in [
            (18.875, -4.5, 1.25, 5.0),
            (20.125, -2.25, 1.25, 6.5),
            (24.0, 0.5, 6.5, 8.5),
        ] {
            self.block([cx, (FLOOR + top) / 2.0, z], [w, top - FLOOR, d], Mat::Rock);
        }
        for (base, roof, width) in [(0.5, 5.0, 10.0), (7.0, 10.25, 8.5), (12.25, 15.5, 7.0)] {
            let half = (width - 4.0) / 2.0;
            let y = [base + 0.375, roof - 0.375];
            for sign in [-1.0, 1.0] {
                let panel = |c| [c + sign * half * 0.45 - half * 0.3, c + sign * half * 0.45 + half * 0.3];
                self.along(x - half - 0.0625, y, panel(z), -1.0, Mat::Pale);
                for end in [1.0, -1.0] {
                    self.across(panel(x), y, z + end * (half + 0.0625), end, Mat::Pale);
                }
            }
            self.course([x, z], [2.0 * half; 2], [base, roof], Mat::Dark);
            self.eaves([x, roof, z], width, width);
        }
        self.course([x, z], [2.75; 2], [17.5, 18.75], Mat::Dark);
        self.course([x, z], [1.5; 2], [18.75, 19.5], Mat::Leaf);
        self.course([x, z], [0.75; 2], [19.5, 22.0], Mat::Pale);
    }

    fn paper_lantern(&mut self, [x, y, z]: [f32; 3]) {
        self.course([x, z], [1.0, 1.25], [y - 1.75, y], Mat::Leaf);
        self.block([x, y - 2.0, z], [1.0, 0.5, 1.25], Mat::Dark);
    }

    fn gatehouse(&mut self) {
        // Leave a ten-metre opening through the three-metre-deep side
        // chambers. Seen obliquely the near jamb hides much of that gap.
        let x = -23.5;
        for i in 0..5 {
            let step = i as f32;
            let top = 0.5 - 1.25 * step;
            self.block(
                [x + 1.875 + step * 0.75, (FLOOR + top) / 2.0, MID],
                [0.75, top - FLOOR, 8.0 - 0.75 * step],
                Mat::Rock,
            );
        }
        self.block([x, -3.75, MID], [3.0, 8.5, 18.0], Mat::Rock);
        for end in [1.0, -1.0] {
            let z = MID + 7.0 * end;
            self.paper_lantern([-20.875, 8.0, z]);
            // Timber uprights frame a pair of recessed screens.
            for dz in [-1.625, 0.0, 1.625] {
                self.block([-21.875, 4.0, z + dz], [0.5, 7.0, 0.5], Mat::Dark);
            }
            for y in [2.0, 5.0] {
                self.block([-21.9375, y, z], [0.375, 0.5, 3.5], Mat::Dark);
            }
            self.block([x, 4.0, z], [3.0, 7.0, 4.0], Mat::Pale);
            self.block([x, 7.75, z - end], [3.75, 0.5, 6.0], Mat::Leaf);
        }
        self.eaves([x, 8.0, MID], 7.0, 21.0);
        self.course([x, MID], [3.0, 16.0], [10.0, 11.25], Mat::Dark);
        self.course([x, MID], [1.5, 14.0], [11.25, 12.25], Mat::Leaf);
    }

    fn covered_bridge(&mut self) {
        let x = -21.5;
        // Four trestles continue through the deck to support the roof.
        // Looking across the bank, the lantern hangs in the widest bay.
        self.paper_lantern([x, 8.25, MID]);
        self.block([x + 1.125, 4.25, MID], [0.5, 0.5, 18.0], Mat::Leaf);
        for z in [20.5, 16.5, 7.5, 3.5] {
            self.block([x, (FLOOR + 8.25) / 2.0, z], [1.875, 8.25 - FLOOR, 1.0], Mat::Dark);
        }
        self.paddy_deck(x);
        self.block([x, 8.75, MID], [4.5, 1.0, 21.0], Mat::Dark);
        self.course([x, MID], [3.0, 10.0], [9.25, 10.5], Mat::Turf);
        self.course([x, MID], [1.75, 6.0], [10.5, 11.75], Mat::Leaf);
    }

    // Turn both ends back into the bank. Share the end faces with
    // the main span. The deck is too high to see its upper surface.
    fn paddy_deck(&mut self, x: f32) {
        let deck = [x - 1.375, x + 1.375];
        let y = [2.5, 3.25];
        let z = [MID - HALF_SPAN, MID + HALF_SPAN];
        self.along(deck[1], y, z, 1.0, Mat::Pale);
        self.level(deck, y[0], z, -1.0, Mat::Pale);
        for sign in [1.0, -1.0] {
            let end = MID + sign * HALF_SPAN;
            let turn = end - sign * LANDING_LENGTH;
            let landing = [LANDING_X, deck[0]];
            self.across([LANDING_X, deck[1]], y, end, sign, Mat::Pale);
            self.across(landing, y, turn, -sign, Mat::Pale);
            self.level(landing, y[0], [end.min(turn), end.max(turn)], -1.0, Mat::Pale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::structures::{side_of, taken, Side, GATE};
    use crate::terrain::{column, detail, grid, laid, land, movers, moving, FIELD_X, HALF, LANTERN, PIECES};

    fn drift() -> usize {
        usize::from(pulsefire_game::catalogue::theme("lantern-drift"))
    }

    #[test]
    fn drifting_lanterns_clear_the_roofs_on_every_pass() {
        let theme = drift();
        let lamp = moving(LANTERN);
        let mut radius = 0.0f32;
        let mut depth = 0.0f32;
        for v in lamp.front.iter().chain(&lamp.back) {
            let [x, y, z] = v.pos;
            radius = radius.max(x.hypot(y));
            depth = depth.max(z.abs());
        }
        // Test the whole vertical path, independent of each lamp's height.
        let banks = [0, 2, BRIDGE].map(|piece| {
            let (_, side) = side_of(theme, piece).unwrap();
            let mut f = Faces::default();
            f.paddies(piece);
            (piece, side, f)
        });
        // Eight 28-beat lantern paths meet seven 32-beat circuits.
        let mut previous = [(0.0, 0.0); 18];
        for step in 0..=224 * 4 {
            let t = f64::from(step) / 4.0;
            let mut count = 0;
            movers(theme as u8, t, |lamp| {
                let [x, _, z] = lamp.pos;
                let (old_x, old_z) = previous[count];
                if step > 0 && z > old_z {
                    assert_eq!(x, old_x, "changed course in view at beat {t}");
                }
                previous[count] = (x, z);
                count += 1;
                for l in laid(theme as u8, t) {
                    for &(piece, side, ref f) in &banks {
                        if l.piece as usize % PIECES != piece || x * side <= 0.0 {
                            continue;
                        }
                        // At the ends of the span the landing reaches farther
                        // out than the roof. Check each face at its own z.
                        for q in f.front.chunks_exact(6).chain(f.back.chunks_exact(6)) {
                            let [a, b] = [q[0].pos, q[2].pos];
                            let along = a[2].min(b[2]) - depth..=a[2].max(b[2]) + depth;
                            if along.contains(&(z - l.z)) {
                                let edge = a[0].abs().max(b[0].abs()) + radius;
                                assert!(x * side > edge, "lantern at {x}/{z} in bank {piece} at beat {t}");
                            }
                        }
                    }
                }
            });
            assert_eq!(count, 18);
        }
    }

    #[test]
    fn the_deck_reaches_the_hillside_at_both_ends() {
        let mut f = Faces::default();
        f.covered_bridge();
        let g = grid(drift(), BRIDGE);
        let mut ends = [false; 2];
        for q in f.front.chunks_exact(6) {
            let [a, b] = [q[0].pos, q[2].pos];
            if q[0].nrm[1] >= 0.0 || a[0] != LANDING_X {
                continue;
            }
            let i = (a[0] + HALF as f32) as usize;
            for j in a[2] as usize..=b[2] as usize {
                let (h, mat) = g[j + 1][i];
                assert!(FLOOR + h as f32 >= 3.25 && mat != Mat::Flow);
            }
            ends[usize::from(a[2] > MID)] = true;
        }
        assert_eq!(ends, [true; 2]);
    }

    #[test]
    fn the_roofs_and_their_footings_stay_on_the_bank_within_the_old_mesh_budget() {
        let theme = drift();
        assert!(side_of(theme, GATE).is_none());
        // Quads on approach and in total for the old keep, temple and
        // viaduct, including the five, seven and zero pines and lamps.
        for (piece, side, front, all) in [(2, 1.0, 83, 110), (0, -1.0, 107, 143), (BRIDGE, -1.0, 30, 41)] {
            assert!(matches!(side_of(theme, piece), Some((Side::Paddies, s)) if s == side));
            for drop in [false, true] {
                let mut f = Faces {
                    drop,
                    ..Faces::default()
                };
                f.beside(theme, piece, Side::Paddies, side);
                let ahead = f.front.len() / 6;
                let total = ahead + f.back.len() / 6;
                assert!(ahead <= front && total <= all, "piece {piece}: {ahead}/{total}");
                let mut grounded = false;
                for v in f.front.iter().chain(&f.back) {
                    let [x, y, z] = v.pos;
                    assert!(x * side > FIELD_X && x.abs() < HALF as f32);
                    assert!((0.0..PIECE_M as f32).contains(&z) && taken(theme, piece, x, z));
                    assert!(v.nrm.iter().all(|n| n.abs() < 1.0 + Mat::Glow as u8 as f32));
                    if y == FLOOR {
                        let (h, mat) = column(
                            theme,
                            &land(theme),
                            (x + HALF as f32) as i32,
                            piece as i32 * PIECE_M + z as i32,
                        );
                        assert!(h >= 0 && mat != Mat::Flow);
                        grounded = true;
                    }
                }
                assert!(grounded);
            }
        }
    }

    // Trace through all static pieces in view, including the ground behind
    // a gap. A requested face must be the first hit, at the requested depth.
    fn first_hit(banks: &[Faces], t: f64, [x, y]: [f32; 2], d: [f32; 3]) -> (Option<u8>, f32) {
        let mut first = f32::INFINITY;
        let mut hit = None;
        for l in laid(drift() as u8, t) {
            let f = &banks[l.piece as usize % PIECES];
            let eye = [x, y, -l.z];
            let back = if l.behind { &f.back[..] } else { &[] };
            for q in f.front.chunks_exact(6).chain(back.chunks_exact(6)) {
                let [a, b] = [q[0].pos, q[2].pos];
                let n = q[0].nrm;
                let axis = n.iter().position(|&v| v != 0.0).unwrap();
                let k = (a[axis] - eye[axis]) / d[axis];
                if k > 0.0
                    && k < first
                    && (0..3).all(|i| i == axis || (a[i].min(b[i])..=a[i].max(b[i])).contains(&(eye[i] + k * d[i])))
                {
                    first = k;
                    hit = Some(n[axis].abs() as u8 - 1);
                }
            }
        }

        (hit, first)
    }

    fn check_view(piece: usize, beat: f64, samples: &[([f32; 3], Option<Mat>)]) {
        let theme = drift();
        for drop in [false, true] {
            let banks: Vec<_> = (0..PIECES)
                .map(|i| {
                    let mut f = Faces {
                        drop,
                        ..Faces::default()
                    };
                    let g = grid(theme, i);
                    f.ground(theme, &g);
                    f.props(theme, i);
                    detail::scatter(&mut f, theme, i, &g);
                    f
                })
                .collect();
            for t in [beat - 0.25, beat, beat + 0.25] {
                let approach = laid(theme as u8, t)
                    .find(|l| l.piece as usize % PIECES == piece && !l.behind)
                    .unwrap();
                for [x, y] in [[-0.032, 1.1], [0.032, 1.1], [-0.032, 1.6], [0.032, 1.6]] {
                    for &([px, py, pz], expected) in samples {
                        let d = [px - x, py - y, pz + approach.z];
                        assert!((d[0] / d[2]).abs() < 0.9, "outside the narrower eye");
                        let (hit, first) = first_hit(&banks, t, [x, y], d);
                        assert_eq!(
                            hit,
                            expected.map(|m| m as u8),
                            "beat {t}, eye {x}/{y}, sample {px}/{py}/{pz}, hit at {first}"
                        );
                        if hit.is_some() {
                            assert!((first - 1.0).abs() < 1e-4, "beat {t}: hidden at {first}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn both_eyes_see_three_upturned_tips_two_gaps_and_the_finial() {
        // Beat 32 is also the stopped ride at beat zero.
        check_view(
            2,
            32.0,
            &[
                ([28.375, 6.5, 15.0], Some(Mat::Leaf)),
                ([27.625, 8.5, 14.25], None),
                ([27.625, 11.75, 14.25], Some(Mat::Leaf)),
                ([26.875, 13.75, 13.5], None),
                ([26.875, 17.0, 13.5], Some(Mat::Leaf)),
                ([24.0, 20.75, 10.375], Some(Mat::Pale)),
            ],
        );
    }

    #[test]
    fn both_eyes_see_through_the_gate_and_around_the_hanging_lantern() {
        check_view(
            0,
            48.0,
            &[
                ([-20.375, 7.0, 5.0], Some(Mat::Leaf)),
                ([-23.5, 5.75, 10.75], None),
                ([-23.5, 5.75, 13.25], None),
                ([-20.375, 7.0, 19.0], Some(Mat::Leaf)),
            ],
        );
        check_view(
            BRIDGE,
            56.0,
            &[
                ([-21.5, 6.75, 10.0], None),
                ([-21.0, 7.375, MID], Some(Mat::Leaf)),
                ([-21.5, 6.75, 14.0], None),
            ],
        );
    }
}
