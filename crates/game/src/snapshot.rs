//! Debug rasteriser: draws a panel's quads face-on into an RGB image and
//! encodes it as PNG (stored deflate, no dependencies). Used by CI to
//! publish menu screenshots; not used on device.

use crate::ui::{PanelPose, Quad};
use pulsefire_core::geom::v3;

pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u8>,
}

/// Renders quads that lie on `pose`'s panel. `w_m` x `h_m` metres of panel
/// map onto the image at `px_per_m`.
pub fn rasterise(pose: &PanelPose, quads: &[Quad], w_m: f32, h_m: f32, px_per_m: f32) -> Image {
    let w = (w_m * px_per_m).ceil() as u32;
    let h = (h_m * px_per_m).ceil() as u32;
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    // Back-to-front by the panel-space depth of the front face.
    let (s, c) = pose.yaw.sin_cos();
    let mut local: Vec<(f32, f32, f32, &Quad)> = quads
        .iter()
        .map(|q| {
            let d = v3(q.pos[0], q.pos[1], q.pos[2]) - pose.centre;
            (d.x * c - d.z * s, d.y, d.x * s + d.z * c + q.size[2] * 0.5, q)
        })
        .collect();
    local.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (x, y, _, q) in local {
        let x0 = ((x - q.size[0] / 2.0 + w_m / 2.0) * px_per_m).round().max(0.0) as u32;
        let x1 = (((x + q.size[0] / 2.0 + w_m / 2.0) * px_per_m).round().max(0.0) as u32).min(w);
        let y0 = ((h_m / 2.0 - y - q.size[1] / 2.0) * px_per_m).round().max(0.0) as u32;
        let y1 = (((h_m / 2.0 - y + q.size[1] / 2.0) * px_per_m).round().max(0.0) as u32).min(h);
        let px = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
        let col = [px(q.colour[0]), px(q.colour[1]), px(q.colour[2])];
        for yy in y0..y1 {
            for xx in x0..x1 {
                let i = ((yy * w + xx) * 3) as usize;
                rgb[i..i + 3].copy_from_slice(&col);
            }
        }
    }
    Image { w, h, rgb }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

pub fn png(img: &Image) -> Vec<u8> {
    let mut raw = Vec::with_capacity(((img.w * 3 + 1) * img.h) as usize);
    for row in img.rgb.chunks((img.w * 3) as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let n = b.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&img.w.to_be_bytes());
    ihdr.extend_from_slice(&img.h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn rasterises_a_quad_in_the_right_place() {
        let pose = PanelPose { centre: v3(0.0, 1.0, -2.0), yaw: 0.0 };
        let q = Quad { pos: [0.25, 1.25, -2.0], size: [0.1, 0.1, 0.01], rot: pose.quat(), colour: [1.0, 0.0, 0.0, 1.0] };
        let img = rasterise(&pose, &[q], 1.0, 1.0, 100.0);
        let at = |x: u32, y: u32| img.rgb[((y * img.w + x) * 3) as usize];
        assert_eq!(at(75, 25), 255);
        assert_eq!(at(25, 75), 0);
        let p = png(&img);
        assert_eq!(&p[1..4], b"PNG");
        assert!(p.len() > 30_000);
    }
}
