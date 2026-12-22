//! Embeds the icon, version and manifest into the Windows executable.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=windows");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let (tool, format) = if arch == "x86" {
        ("i686-w64-mingw32-windres", "pe-i386")
    } else {
        ("x86_64-w64-mingw32-windres", "pe-x86-64")
    };
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("pickpic-resources.o");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.split('.').chain(["0"]).collect::<Vec<_>>().join(",");
    let status = Command::new(tool)
        .current_dir(Path::new("windows"))
        .args(["--codepage=65001", "-F", format, "-O", "coff"])
        .arg(format!("-DVERSION_NUMBERS={numbers}"))
        .arg(format!("-DVERSION_TEXT=\\\"{version}\\\""))
        .arg("pickpic.rc")
        .arg(&out)
        .status()
        .unwrap_or_else(|e| panic!("cannot run {tool}: {e}"));
    assert!(status.success(), "{tool} failed");
    println!("cargo::rustc-link-arg-bins={}", out.display());
}
