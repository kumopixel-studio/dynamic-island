use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=packaging/app.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let manifest_path = manifest_dir.join("packaging").join("app.manifest");

    // Link the side-by-side application manifest on MSVC targets without external crates.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") && manifest_path.exists() {
        let abs = fs::canonicalize(&manifest_path).unwrap_or(manifest_path);
        // Strip Windows verbatim prefix `\\?\` if present, since link.exe prefers plain paths.
        let clean = abs.to_string_lossy();
        let clean = clean.strip_prefix(r"\\?\").unwrap_or(&clean);
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{clean}");
    }
}
