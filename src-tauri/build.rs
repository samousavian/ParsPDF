use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    println!("cargo:rerun-if-changed=bin/pdfium.dll");
    stage_runtime_dlls();
    tauri_build::build();
}

fn stage_runtime_dlls() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Ok(out_dir) = env::var("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let Some(profile_dir) = out_dir.ancestors().nth(3) else {
        return;
    };

    // Stage bundled pdfium.dll next to the compiled binary and test binaries
    if let Ok(manifest_dir) = env::var("CARGO_MANIFEST_DIR").map(PathBuf::from) {
        let pdfium_src = manifest_dir.join("bin").join("pdfium.dll");
        if pdfium_src.is_file() {
            let dest = profile_dir.join("pdfium.dll");
            let _ = fs::copy(&pdfium_src, &dest);
            let deps_dest = profile_dir.join("deps").join("pdfium.dll");
            let _ = fs::copy(&pdfium_src, &deps_dest);
        }
    }

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        return;
    }
    let arch_dir = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => return,
    };
    let dest = profile_dir.join("WebView2Loader.dll");
    if dest.exists() {
        return;
    }
    let build_root = profile_dir.join("build");
    if let Some(dll) = find_loader_in_dir(&build_root, arch_dir, 4) {
        let _ = fs::copy(dll, &dest);
        return;
    }
    if let Ok(cargo_home) = env::var("CARGO_HOME").map(PathBuf::from) {
        let reg_src = cargo_home.join("registry").join("src");
        if let Some(dll) = find_loader_in_dir(&reg_src, arch_dir, 4) {
            let _ = fs::copy(dll, &dest);
        }
    }
}

fn find_loader_in_dir(dir: &Path, arch_dir: &str, max_depth: usize) -> Option<PathBuf> {
    if max_depth == 0 || !dir.is_dir() {
        return None;
    }
    let candidate = dir.join(arch_dir).join("WebView2Loader.dll");
    if candidate.is_file() {
        return Some(candidate);
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if max_depth >= 3
            && !s.starts_with("webview2-com-sys")
            && !s.starts_with("index.crates.io")
            && s != "out"
        {
            continue;
        }
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_loader_in_dir(&p, arch_dir, max_depth - 1) {
                return Some(found);
            }
        }
    }
    None
}
