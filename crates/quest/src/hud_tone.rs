//! The life bar's empty sockets in low-fi tone steps (docs/LOOK.md). Before,
//! one dark plate sat behind the lit blocks, so a lost block left only a
//! gap. Now every lost block keeps its socket: a dark tile in a few shades
//! that fall from the edge of what is left to the far end, with the same
//! two-tap ordered dither as a hold's body (`crate::hold_tone`).
//! The player can count what is gone, and the edge of the bar stays clear.
//!
//! The sockets replace the plate, so the bar never draws more instances
//! than before. Shade depends only on a socket's place, never on time: no
//! shimmer, and both eyes see the same pattern.

/// Light (the shader's brightness, the colour's alpha) of the socket steps,
/// nearest the edge first. Each is more than 10% below the one before.
pub const LIGHTS: [f32; 4] = [0.34, 0.28, 0.23, 0.19];

/// The old plate's blue-grey, which the sockets keep.
const STONE: [f32; 3] = [0.1, 0.12, 0.2];
/// Share of the bar's own colour in a socket: a red bar's sockets go red.
const TINT: f32 = 0.3;

/// Step (index into [`LIGHTS`]) of socket `i` when blocks `edge..blocks`
/// are empty (the block at `edge` may still be partly lit). A short run
/// uses fewer steps, at most one for every two sockets, so the two-tap
/// dither (odd sockets round low, even ones high) never skips a step.
pub fn step(i: usize, edge: usize, blocks: usize) -> usize {
    let run = blocks.saturating_sub(edge);
    let used = LIGHTS.len().min(run.div_ceil(2));
    if used <= 1 {
        return 0;
    }
    let k = i.saturating_sub(edge).min(run - 1);
    let threshold = if k % 2 == 0 { 0.25 } else { 0.75 };
    let v = k as f32 / (run - 1) as f32 * (used - 1) as f32;
    ((v + threshold).floor() as usize).min(used - 1)
}

/// Colour of socket `i` for a bar whose blocks are `lit` (rgb, light).
pub fn socket(i: usize, edge: usize, blocks: usize, lit: [f32; 4]) -> [f32; 4] {
    let c = |k: usize| STONE[k] * (1.0 - TINT) + lit[k] * TINT * 0.35;
    [c(0), c(1), c(2), LIGHTS[step(i, edge, blocks)]]
}

/// Linear light reaching the eye from a HUD colour, as `scene.frag` draws it.
#[cfg(test)]
fn luma(c: [f32; 4]) -> f32 {
    (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) * c[3]
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEN: [f32; 4] = [0.3, 1.0, 0.6, 0.8];
    const RED: [f32; 4] = [1.0, 0.2, 0.2, 1.0];

    #[test]
    fn lights_fall_in_clear_steps_and_stay_visible() {
        for w in LIGHTS.windows(2) {
            assert!(w[1] < w[0] * 0.9, "{LIGHTS:?}");
        }
        assert!(LIGHTS[LIGHTS.len() - 1] >= 0.19, "no darker than the old plate");
    }

    #[test]
    fn the_socket_at_the_edge_is_lightest_and_the_far_end_darkest() {
        for edge in 0..20 {
            let run = 20 - edge;
            assert_eq!(step(edge, edge, 20), 0, "edge {edge}");
            let far = step(19, edge, 20);
            assert_eq!(far, (run.div_ceil(2).min(LIGHTS.len())).max(1) - 1, "edge {edge}");
            if run >= 7 {
                assert_eq!(far, LIGHTS.len() - 1, "a long run uses the whole ramp");
            }
        }
    }

    #[test]
    fn neighbours_differ_by_at_most_one_step_and_never_brighten_far_from_the_edge() {
        for edge in 0..20 {
            let s: Vec<_> = (edge..20).map(|i| step(i, edge, 20)).collect();
            for w in s.windows(2) {
                assert!(w[0].abs_diff(w[1]) <= 1, "edge {edge}: {s:?}");
            }
            // Pairs darken towards the far end (the dither may swap within a pair).
            let pairs: Vec<usize> = s.chunks(2).map(|p| p.iter().sum::<usize>() * 2 / p.len()).collect();
            for w in pairs.windows(2) {
                assert!(w[1] >= w[0], "edge {edge}: {s:?}");
            }
        }
    }

    #[test]
    fn a_lit_block_outshines_every_socket_by_far() {
        for lit in [GREEN, RED] {
            for edge in 0..20 {
                for i in edge..20 {
                    let s = socket(i, edge, 20, lit);
                    assert!(luma(lit) > 8.0 * luma(s), "{lit:?} vs {s:?}");
                    assert!(luma(s) > 0.02, "a socket stays visible: {s:?}");
                    assert!(s.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
                }
            }
        }
    }

    #[test]
    fn a_red_bar_gives_redder_sockets() {
        let (g, r) = (socket(10, 5, 20, GREEN), socket(10, 5, 20, RED));
        assert!(r[0] > g[0] && r[1] < g[1], "{g:?} {r:?}");
        assert_eq!(g[3], r[3], "same step, same light");
    }
}
