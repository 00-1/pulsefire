//! Stereo checks against the same static terrain as the gallery.

use crate::terrain::{detail, grid, laid, Faces, Mat, PIECES};

// Trace through all static pieces in view, including the ground behind
// a gap. A requested face must be the first hit, at the requested depth.
fn first_hit(theme: usize, banks: &[Faces], t: f64, [x, y]: [f32; 2], d: [f32; 3]) -> (Option<u8>, f32) {
    let mut first = f32::INFINITY;
    let mut hit = None;
    for l in laid(theme as u8, t) {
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

/// Check an approach in both eyes, standing and seated. A point marked
/// `None` must show sky through all pieces, even on either side of the beat.
pub(super) fn check_view(theme: usize, piece: usize, beat: f64, samples: &[([f32; 3], Option<Mat>)]) {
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
                    let (hit, first) = first_hit(theme, &banks, t, [x, y], d);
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
