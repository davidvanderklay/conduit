//! Links the pinned libmpv on Windows and macOS. On Windows it also puts the DLL
//! next to the binary and gives the binary its icon. On Linux the linker finds
//! the system's libmpv.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let desktop = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../desktop");
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => windows(&desktop),
        Ok("macos") => macos(&desktop),
        _ => {}
    }
}

/// The libraries stay where they are. A packaged app has its own copy, which
/// comes first.
fn macos(desktop: &Path) {
    let libmpv = desktop.join("libmpv");
    let library = libmpv.join("libmpv.2.dylib");
    assert!(
        library.exists(),
        "libmpv is missing; run apps/desktop/scripts/setup-macos.sh"
    );
    let libmpv = libmpv.canonicalize().unwrap();
    println!("cargo:rustc-link-search=native={}", libmpv.display());
    for path in ["@executable_path/../Frameworks", libmpv.to_str().unwrap()] {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{path}");
    }
    println!("cargo:rerun-if-changed={}", library.display());
}

fn windows(desktop: &Path) {
    embed_details(&desktop.join("icons/icon.ico"));
    let libmpv = desktop.join("libmpv");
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

/// The icon, and what Explorer and the task manager show about the program.
fn embed_details(icon: &Path) {
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-env-changed=CONDUIT_VERSION");
    let version = env::var("CONDUIT_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let numbers = version.split('-').next().unwrap().replace('.', ",");
    let icon = icon.display().to_string().replace('\\', "/");
    // GPUI takes the window's icon from number 1.
    let resource = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x4
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Conduit"
      VALUE "ProductName", "Conduit"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "conduit-gpui.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("conduit.rc");
    fs::write(&path, resource).expect("write conduit.rc");
    embed_resource::compile(&path, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
