use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/devin-rust.rc");
    println!("cargo:rerun-if-changed=assets/devin-rust.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join("devin-rust-icon.o");
    let status = Command::new("windres")
        .args(["-I", "assets", "-O", "coff", "-i", "assets/devin-rust.rc", "-o"])
        .arg(&out)
        .status();
    if let Ok(status) = status
        && status.success()
    {
        println!("cargo:rustc-link-arg-bins={}", out.display());
    } else {
        println!("cargo:warning=windres unavailable; skipping embedded Windows icon");
    }
}
