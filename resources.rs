// Included by both build scripts: the icon and the details Windows shows for a program.
fn embed(file: &str, about: &str, version: &str, assets: &std::path::Path) {
    let set = |name: &str| std::env::var(name).unwrap_or_default();
    if set("CARGO_CFG_TARGET_OS") != "windows" || set("CARGO_CFG_TARGET_ENV") != "gnu" {
        return;
    }
    println!("cargo:rerun-if-changed={}", assets.join("revin.ico").display());
    let out = std::path::PathBuf::from(set("OUT_DIR"));
    let (script, object) = (out.join("details.rc"), out.join("details.o"));
    let numbers = version.replace('.', ",");
    let text = format!(
        r#"1 ICON "revin.ico"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "HaydernCenterpoint\0"
      VALUE "FileDescription", "{about}\0"
      VALUE "FileVersion", "{version}\0"
      VALUE "OriginalFilename", "{file}\0"
      VALUE "ProductName", "Revin\0"
      VALUE "ProductVersion", "{version}\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    std::fs::write(&script, text).expect("OUT_DIR is writable");
    let mut windres = std::process::Command::new("windres");
    windres.arg("-I").arg(assets).args(["-O", "coff", "-i"]).arg(&script).arg("-o").arg(&object);
    if windres.status().is_ok_and(|status| status.success()) {
        println!("cargo:rustc-link-arg-bins={}", object.display());
    } else {
        println!("cargo:warning=windres unavailable; the program gets no icon and no version");
    }
}
