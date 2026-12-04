//! Lets the binary find the native media core: on Linux through the rpath
//! (`$ORIGIN` for the packages, the core's build directory for debug
//! builds and `GELABBER_BUILD_RPATH=1`),
//! on Windows by copying `gelabber_media.dll` next to the executable, which
//! has no rpath.
//!
//! Also gives `gelabber.exe` its name and version (`VERSIONINFO`), which
//! Windows shows and a signed file must carry.
use std::path::{Path, PathBuf};
use std::process::Command;

fn place_core_dll(lib_dir: &Path) {
    let dll = lib_dir.join("gelabber_media.dll");
    println!("cargo:rerun-if-changed={}", dll.display());
    // OUT_DIR is `<profile dir>/build/<package>-<hash>/out`, on newer cargo
    // `<profile dir>/build/<package>/<hash>/out`.
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let profile_dir = out_dir
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent);
    match profile_dir {
        Some(profile_dir) if dll.is_file() => {
            std::fs::copy(&dll, profile_dir.join("gelabber_media.dll"))
                .expect("copy gelabber_media.dll next to the binary");
        }
        // Type checks (`cargo check`, clippy) run without the core.
        _ => println!(
            "cargo:warning=no gelabber_media.dll in {}: the built app will not start",
            lib_dir.display()
        ),
    }
}

/// The name and version the installer carries too (`installer.nsi`, `VI…`),
/// compiled by `llvm-rc`, which comes with the `clang-cl` of the core's build.
fn version_resource() {
    let env = |name: &str| std::env::var(name).expect("set by cargo");
    let version = env("CARGO_PKG_VERSION");
    let numeric = format!(
        "{},{},{},0",
        env("CARGO_PKG_VERSION_MAJOR"),
        env("CARGO_PKG_VERSION_MINOR"),
        env("CARGO_PKG_VERSION_PATCH")
    );
    // VOS_NT_WINDOWS32 and VFT_APP; the strings are US English in UTF-16.
    let resource = format!(
        r#"1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Gelabber"
      VALUE "FileDescription", "Gelabber"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "Gelabber"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 0x4B0
  END
END
"#
    );
    let out_dir = PathBuf::from(env("OUT_DIR"));
    let (source, compiled) = (out_dir.join("version.rc"), out_dir.join("version.res"));
    std::fs::write(&source, resource).expect("write version.rc");
    match Command::new("llvm-rc")
        .args(["/no-preprocess", "/FO"])
        .args([&compiled, &source])
        .status()
    {
        Ok(status) => {
            assert!(status.success(), "llvm-rc failed on {}", source.display());
            println!("cargo:rustc-link-arg-bins={}", compiled.display());
        }
        // Type checks run without it; CI checks the built binary
        // (check-binaries.ps1).
        Err(error) => println!(
            "cargo:warning=llvm-rc did not start ({error}): gelabber.exe carries no name and version"
        ),
    }
}

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS");
    let lib_dir = std::env::var("DEP_GELABBER_MEDIA_LIB_DIR");
    if target_os.as_deref() == Ok("linux") {
        // $ORIGIN first: a package must load its own core, not the build's.
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
        // The build directory only for `cargo run` builds: in a package it
        // would be a library search path on every user's machine.
        println!("cargo:rerun-if-env-changed=GELABBER_BUILD_RPATH");
        let dev = std::env::var("PROFILE").as_deref() == Ok("debug")
            || std::env::var_os("GELABBER_BUILD_RPATH").is_some_and(|v| v == "1");
        if dev && let Ok(dir) = &lib_dir {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{dir}");
        }
    }
    if target_os.as_deref() == Ok("windows") {
        version_resource();
        if let Ok(dir) = &lib_dir {
            place_core_dll(Path::new(dir));
        }
    }
}
