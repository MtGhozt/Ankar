//! Places the vendored ConPTY beside the built exe: `conpty.dll` and `x64\OpenConsole.exe`.
//! The inbox Windows ConPTY swallows OSC 10/11/4 queries; this one passes them.
//! On Windows targets, embeds `assets/ankar.ico` and VERSIONINFO into `ankar.exe`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(target_os = "windows")]
    embed_windows_resources();
    copy_conpty();
}

#[cfg(target_os = "windows")]
fn embed_windows_resources() {
    println!("cargo:rerun-if-changed=assets/ankar.ico");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let icon_src = manifest_dir.join("assets/ankar.ico");
    let icon_abs = fs::canonicalize(&icon_src).unwrap_or(icon_src);
    let icon_rc = icon_abs.display().to_string().replace('\\', "\\\\");

    let version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let version_display = version.split(['-', '+']).next().unwrap_or(&version);
    let numeric = version_numeric_tuple(version_display);

    let out_dir = env::var("OUT_DIR").expect("OUT_DIR");
    let rc_path = Path::new(&out_dir).join("ankar-resources.rc");
    let rc = format!(
        r#"1 ICON "{icon_rc}"

1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "MtGhozt"
            VALUE "FileDescription", "Ankar terminal"
            VALUE "FileVersion", "{version_display}"
            VALUE "InternalName", "ankar.exe"
            VALUE "OriginalFilename", "ankar.exe"
            VALUE "ProductName", "Ankar"
            VALUE "ProductVersion", "{version_display}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );
    fs::write(&rc_path, rc).expect("write ankar-resources.rc");
    embed_resource::compile(&rc_path, embed_resource::NONE);
}

#[cfg(target_os = "windows")]
fn version_numeric_tuple(version: &str) -> String {
    let mut parts = [0u16; 4];
    for (slot, piece) in version.split('.').take(4).enumerate() {
        parts[slot] = piece.parse().unwrap_or(0);
    }
    format!("{}, {}, {}, {}", parts[0], parts[1], parts[2], parts[3])
}

fn copy_conpty() {
    println!("cargo:rerun-if-changed=vendor/conpty");
    let out_dir = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    // OUT_DIR is target\<profile>\build\ankar-<hash>\out (newer cargo: build\ankar\<hash>\out);
    // the exe lives in target\<profile>.
    let Some(profile_dir) = Path::new(&out_dir)
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(Path::parent)
    else {
        return;
    };
    let vendor = Path::new("vendor/conpty");
    copy(&vendor.join("conpty.dll"), &profile_dir.join("conpty.dll"));
    copy(
        &vendor.join("x64/OpenConsole.exe"),
        &profile_dir.join("x64/OpenConsole.exe"),
    );
}

fn copy(from: &Path, to: &Path) {
    if let Some(parent) = to.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // A running ankar.exe keeps the dll locked; the copy already there is the same file.
    if let Err(err) = fs::copy(from, to) {
        println!(
            "cargo:warning=could not copy {} to {}: {err}",
            from.display(),
            to.display()
        );
    }
}