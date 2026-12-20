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
    println!("cargo:rustc-check-cfg=cfg(real_half)");
    if !android && !desktop {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let compiler = find_glslc();
    // The NDK keeps spirv-val beside glslc. Without one (a distribution's
    // glslc) the shaders go unchecked here, but the APK's never do.
    let validator = match &compiler {
        Some(Tool::Glslc(p)) => Some(p.with_file_name("spirv-val")).filter(|p| p.is_absolute() && p.exists()),
        _ => None,
    };
    assert!(!android || validator.is_some(), "no spirv-val beside the NDK's glslc");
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
        if let Some(val) = &validator {
            let status = Command::new(val).args(["--target-env", "vulkan1.1"]).arg(&dst).status().expect("run spirv-val");
            assert!(status.success(), "invalid SPIR-V: {name}");
        }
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
        // What `mediump` allows, done in real 16 bits. The software GPU takes
        // no notice of the hint, so a picture would not show a wrong one.
        // Without spirv-opt these are plain copies, and `swap_half` says so.
        let mut real = true;
        for name in ["scene.frag", "sky.frag", "glow.frag", "terrain.frag"] {
            let (src, dst) = (out.join(format!("{name}.spv")), out.join(format!("half-{name}.spv")));
            let made = Command::new("spirv-opt").arg("--convert-relaxed-to-half").arg(&src).arg("-o").arg(&dst).status();
            if !made.is_ok_and(|s| s.success()) {
                real = false;
                std::fs::copy(&src, &dst).expect("copy shader");
            }
        }
        if real {
            println!("cargo:rustc-cfg=real_half");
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
