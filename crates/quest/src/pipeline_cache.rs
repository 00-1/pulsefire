//! The driver's compiled shaders, kept between launches. Its own header
//! (vendor, device and driver) decides whether it can use them. This file only
//! makes sure it is handed the bytes it gave out: a driver may crash on
//! damaged ones, and at every launch. So the file is taken away before the
//! driver sees it and written again once the pipelines are built: a launch
//! that dies in between is followed by one that compiles.

use std::path::Path;

const MAGIC: &[u8; 8] = b"PFPIPE01";
const HEAD: usize = 16;
/// Far more than the game's few pipelines need.
const MOST: usize = 16 << 20;

/// FNV-1a.
fn sum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The bytes kept by the last launch, removed from disk. Empty if there are
/// none, they are damaged, or the file will not go away.
pub fn take(path: &Path) -> Vec<u8> {
    let small = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= (MOST + HEAD) as u64);
    let file = if small { std::fs::read(path).unwrap_or_default() } else { Vec::new() };
    if std::fs::remove_file(path).is_err() || file.len() <= HEAD {
        return Vec::new();
    }
    let (head, data) = file.split_at(HEAD);
    if head[..8] != MAGIC[..] || head[8..] != sum(data).to_le_bytes() {
        return Vec::new();
    }
    data.to_vec()
}

/// Keeps `data` for the next launch.
pub fn keep(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if data.is_empty() || data.len() > MOST {
        return Ok(());
    }
    let mut file = Vec::with_capacity(HEAD + data.len());
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&sum(data).to_le_bytes());
    file.extend_from_slice(data);
    pulsefire_game::profile::write_atomic(path, &file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_bytes_come_back_once_and_damaged_ones_never() {
        let dir = std::env::temp_dir().join(format!("pf-pipelines-{}", std::process::id()));
        let path = dir.join("pipelines.bin");
        assert!(take(&path).is_empty(), "first launch");
        let data: Vec<u8> = (0..5000u32).map(|i| (i * 7) as u8).collect();
        keep(&path, &data).unwrap();
        assert_eq!(take(&path), data);
        // The launch that took them died before it kept them again.
        assert!(!path.exists() && take(&path).is_empty());

        keep(&path, &data).unwrap();
        let good = std::fs::read(&path).unwrap();
        for (what, bytes) in [
            ("cut short", good[..good.len() - 1].to_vec()),
            ("only a header", good[..HEAD].to_vec()),
            ("one bit", good.iter().enumerate().map(|(i, b)| if i == 900 { b ^ 4 } else { *b }).collect()),
            ("another version", [b"PFPIPE00", &good[8..]].concat()),
            ("empty", Vec::new()),
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert!(take(&path).is_empty(), "{what}");
            assert!(!path.exists(), "{what}");
        }
        // Nothing to keep leaves no file.
        keep(&path, &[]).unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
