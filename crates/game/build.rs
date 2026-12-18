//! Embeds authored chart overrides (GAME_DESIGN §5) from the repo's
//! `assets/charts/<song>/<difficulty>.pfc` into the binary, so the APK, the
//! desktop harness and CI all see the same files. Every `.pfc` found is
//! embedded as-is; `authored::tests` rejects unknown songs, unknown
//! difficulty names and charts that do not fit their song.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../assets/charts");
    // A directory path makes Cargo rescan everything under it.
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files: Vec<(String, String, PathBuf)> = Vec::new();
    if let Ok(songs) = std::fs::read_dir(&root) {
        for song in songs.flatten().filter(|e| e.path().is_dir()) {
            let id = song.file_name().to_string_lossy().into_owned();
            for f in std::fs::read_dir(song.path()).into_iter().flatten().flatten() {
                let p = f.path();
                if p.extension().is_some_and(|e| e == "pfc") {
                    let diff = p.file_stem().unwrap().to_string_lossy().into_owned();
                    files.push((id.clone(), diff, p.canonicalize().unwrap()));
                }
            }
        }
    }
    files.sort();
    let mut out = String::from("/// (song id, difficulty file stem, chart text), sorted.\npub static FILES: &[(&str, &str, &str)] = &[\n");
    for (id, diff, p) in &files {
        let _ = writeln!(out, "    ({id:?}, {diff:?}, include_str!({:?})),", p.display().to_string());
    }
    out.push_str("];\n");
    let dst = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("authored_files.rs");
    std::fs::write(dst, out).unwrap();
}
