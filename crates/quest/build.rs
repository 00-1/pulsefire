//! Compiles GLSL shaders to SPIR-V for Android builds using the NDK's glslc
//! (falls back to glslc / glslangValidator on PATH). Host builds (Linux unit
//! tests) skip this unless the `desktop` feature builds the renderer.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=shaders");
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_HOME");
    let android = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android");
    let desktop = std::env::var_os("CARGO_FEATURE_DESKTOP").is_some();
    if !android && !desktop {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let compiler = find_glslc();
    let compile = |dir: &str, name: &str| {
        let src = PathBuf::from(dir).join(name);
        let dst = out.join(format!("{name}.spv"));
        let status = match &compiler {
            Some(Tool::Glslc(p)) => Command::new(p).args(["-O", "-Werror", "--target-env=vulkan1.1"]).arg(&src).arg("-o").arg(&dst).status(),
            Some(Tool::Glslang(p)) => Command::new(p).args(["-V", "--target-env", "vulkan1.1"]).arg(&src).arg("-o").arg(&dst).status(),
            None => panic!("no GLSL compiler: set ANDROID_NDK_HOME (NDK ships shader-tools/*/glslc) or install glslc"),
        };
        let status = status.expect("run shader compiler");
        assert!(status.success(), "shader compile failed: {name}");
    };
    for name in ["scene.vert", "scene.frag", "sky.vert", "sky.frag", "glow.vert", "glow.frag", "terrain.vert", "terrain.frag"] {
        compile("shaders", name);
    }
    if desktop {
        // Pre-Bayer shaders (96108d8; land and sky da9a7bf), including the old per-fragment
        // lighting, so the screenshot A/B measures the whole change.
        println!("cargo:rerun-if-changed=tests/shaders");
        for name in ["before-scene.vert", "before-scene.frag", "before-glow.frag", "before-sky.frag", "before-terrain.vert", "before-terrain.frag"] {
            compile("tests/shaders", name);
        }
    }
}

enum Tool {
    Glslc(PathBuf),
    Glslang(PathBuf),
}

fn find_glslc() -> Option<Tool> {
    for var in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "ANDROID_NDK"] {
        if let Ok(ndk) = std::env::var(var) {
            let tools = PathBuf::from(ndk).join("shader-tools");
            if let Ok(entries) = std::fs::read_dir(&tools) {
                for e in entries.flatten() {
                    let p = e.path().join("glslc");
                    if p.exists() {
                        return Some(Tool::Glslc(p));
                    }
                }
            }
        }
    }
    let on_path = |exe: &str| Command::new(exe).arg("--version").output().is_ok();
    if on_path("glslc") {
        return Some(Tool::Glslc("glslc".into()));
    }
    if on_path("glslangValidator") {
        return Some(Tool::Glslang("glslangValidator".into()));
    }
    None
}
