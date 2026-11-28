//! Fingerprints the shader translator, so that cached translations
//! (`src/shader_cache.rs`) last until the translator itself changes and not
//! only until the next build of anything.

use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=VICTORY_STREAMLINE_SDK_DIR");
    println!("cargo:rerun-if-changed=src/streamline_bridge.cpp");
    println!("cargo:rustc-check-cfg=cfg(victory_streamline_sdk)");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        if let Some(sdk_dir) = std::env::var_os("VICTORY_STREAMLINE_SDK_DIR") {
            let sdk_dir = PathBuf::from(sdk_dir);
            let include = sdk_dir.join("include");
            if !include.join("sl.h").is_file() {
                panic!("VICTORY_STREAMLINE_SDK_DIR must point to an NVIDIA Streamline SDK root containing include/sl.h");
            }
            cc::Build::new()
                .cpp(true)
                .std("c++17")
                .file("src/streamline_bridge.cpp")
                .include(&include)
                .warnings(true)
                .compile("victory_streamline_bridge");
            println!("cargo:rustc-link-lib=wintrust");
            println!("cargo:rustc-link-lib=crypt32");
            println!("cargo:rustc-cfg=victory_streamline_sdk");
            println!("cargo:warning=Streamline native bridge enabled; runtime DLLs must be supplied in VICTORY_STREAMLINE_DIR");
        }
    }
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let crates = here.join("..");
    let root = crates.join("..");
    // The translator, what it is built from, and the form entries are kept in.
    let mut all = vec![
        crates.join("victory-shader/Cargo.toml"),
        here.join("src/shader_cache.rs"),
        root.join("Cargo.lock"),
        root.join("rust-toolchain.toml"),
    ];
    let source = crates.join("victory-shader/src");
    println!("cargo:rerun-if-changed={}", source.display());
    files(&source, &mut all);
    all.sort();
    let mut hash = blake3::Hasher::new();
    for path in &all {
        println!("cargo:rerun-if-changed={}", path.display());
        // Names and line endings as they are in every checkout.
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let bytes: Vec<u8> = std::fs::read(path).unwrap_or_default().into_iter().filter(|&b| b != 13).collect();
        hash.update(name.as_bytes());
        hash.update(&(bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=VICTORY_TRANSLATOR={}", hash.finalize().to_hex());
}
