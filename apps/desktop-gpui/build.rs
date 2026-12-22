//! Links the pinned libmpv on Windows and puts its DLL next to the binary.
//! Elsewhere the linker finds the system's libmpv.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let libmpv = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../desktop/libmpv");
    let dll = libmpv.join("libmpv-2.dll");
    assert!(
        dll.exists() && libmpv.join("mpv.lib").exists(),
        "libmpv is missing; run apps/desktop/scripts/setup-windows.ps1"
    );
    println!("cargo:rustc-link-search=native={}", libmpv.display());
    println!("cargo:rerun-if-changed={}", dll.display());

    // `cargo test` finds the DLL here: Cargo adds link paths inside the target
    // folder to PATH.
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    println!("cargo:rustc-link-search=native={}", out.display());
    fs::copy(&dll, out.join("libmpv-2.dll")).expect("copy libmpv-2.dll");
    // The binary finds it beside itself: OUT_DIR is <profile>/build/...
    let build = out.ancestors().find(|path| path.ends_with("build"));
    let profile = build.and_then(Path::parent).expect("profile folder");
    fs::copy(&dll, profile.join("libmpv-2.dll")).expect("copy libmpv-2.dll");
}
