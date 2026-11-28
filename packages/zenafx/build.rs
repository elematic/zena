//! Embeds `out/platform.wasm` and `out/chrome.wasm` when built with
//! `--features bundled`, or emits stub `None`s for in-repo development and
//! tests that load `.wasm` components directly from disk.

use std::path::PathBuf;

const STUB: &str = "\
pub static BUNDLED_PLATFORM: Option<&'static [u8]> = None;
pub static BUNDLED_CHROME: Option<&'static [u8]> = None;
";

fn main() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let target = out_dir.join("platform_bundle.rs");

    if std::env::var_os("CARGO_FEATURE_BUNDLED").is_none() {
        println!("cargo:rerun-if-changed=build.rs");
        std::fs::write(&target, STUB).expect("failed to write stub platform_bundle.rs");
        return;
    }

    println!("cargo:rerun-if-changed=out/platform.wasm");
    println!("cargo:rerun-if-changed=out/chrome.wasm");
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let platform_wasm = manifest_dir.join("out/platform.wasm");
    if !platform_wasm.is_file() {
        panic!(
            "--features bundled needs {}. Build it with `zebra run ./packages/zenafx:build:platform`.",
            platform_wasm.display()
        );
    }
    let chrome_wasm = manifest_dir.join("out/chrome.wasm");
    if !chrome_wasm.is_file() {
        panic!(
            "--features bundled needs {}. Build it with `zebra run ./packages/zenafx:build:chrome`.",
            chrome_wasm.display()
        );
    }
    let code = format!(
        "pub static BUNDLED_PLATFORM: Option<&'static [u8]> = Some(include_bytes!({:?}));\n\
         pub static BUNDLED_CHROME: Option<&'static [u8]> = Some(include_bytes!({:?}));\n",
        platform_wasm.to_string_lossy(),
        chrome_wasm.to_string_lossy(),
    );
    std::fs::write(&target, code).expect("failed to write platform_bundle.rs");
}
