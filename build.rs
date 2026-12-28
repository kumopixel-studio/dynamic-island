use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=packaging/app.manifest");
    println!("cargo:rerun-if-changed=packaging/app.msix.manifest");
    println!("cargo:rerun-if-changed=packaging/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let use_msix = env::var_os("CARGO_FEATURE_SPARSE_PACKAGE").is_some();
    let manifest_name = if use_msix {
        "app.msix.manifest"
    } else {
        "app.manifest"
    };
    let manifest_path = manifest_dir.join("packaging").join(manifest_name);

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        if manifest_path.exists() {
            let abs = fs::canonicalize(&manifest_path).unwrap_or(manifest_path);
            let clean = abs.to_string_lossy();
            let clean = clean.strip_prefix(r"\\?\").unwrap_or(&clean);
            println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{clean}");
        }

        // Compile and embed assets/app.ico using Windows SDK rc.exe (zero external crates).
        let rc_file = manifest_dir.join("packaging").join("app.rc");
        let ico_file = manifest_dir.join("assets").join("app.ico");
        if rc_file.exists() && ico_file.exists() && let Some(rc_exe) = find_rc_exe() {
            let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
            let res_file = out_dir.join("app.res");
            let status = Command::new(rc_exe)
                .arg("/nologo")
                .arg("/fo")
                .arg(&res_file)
                .arg(&rc_file)
                .status();
            if let Ok(s) = status {
                if s.success() && res_file.exists() {
                    println!("cargo:rustc-link-arg-bins={}", res_file.display());
                } else {
                    println!("cargo:warning=rc.exe failed with status {s}");
                }
            }
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = fs::read_dir(kits_bin).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    candidates.sort();
    candidates.reverse();
    for dir in candidates {
        let rc = dir.join("x64").join("rc.exe");
        if rc.exists() {
            return Some(rc);
        }
    }
    None
}
