// Included by both build scripts: the icon and the details Windows shows for a program.
fn embed(file: &str, about: &str, version: &str, assets: &std::path::Path) {
    let set = |name: &str| std::env::var(name).unwrap_or_default();
    if set("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    println!("cargo:rerun-if-changed={}", assets.join("revin.ico").display());
    let out = std::path::PathBuf::from(set("OUT_DIR"));
    let script = out.join("details.rc");
    let numbers = version.split('-').next().unwrap_or(version).replace('.', ",");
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
    let (mut compiler, object) = if set("CARGO_CFG_TARGET_ENV") == "gnu" {
        let object = out.join("details.o");
        let mut windres = std::process::Command::new("windres");
        windres.arg("-I").arg(assets).args(["-O", "coff", "-i"]).arg(&script).arg("-o").arg(&object);
        (windres, object)
    } else {
        let object = out.join("details.res");
        let mut rc = std::process::Command::new(sdk_compiler());
        rc.args(["/nologo", "/i"]).arg(assets).arg("/fo").arg(&object).arg(&script);
        (rc, object)
    };
    if compiler.status().is_ok_and(|status| status.success()) {
        println!("cargo:rustc-link-arg-bins={}", object.display());
    } else {
        println!("cargo:warning=no resource compiler; the program gets no icon and no version");
    }
}

/// The resource compiler of the newest Windows SDK. It is rarely on the PATH.
fn sdk_compiler() -> std::path::PathBuf {
    let programs = std::env::var("ProgramFiles(x86)").unwrap_or_default();
    let versions = std::fs::read_dir(std::path::Path::new(&programs).join(r"Windows Kits\10\bin"));
    let tool = if cfg!(target_arch = "aarch64") { r"arm64\rc.exe" } else { r"x64\rc.exe" };
    let found = versions.into_iter().flatten().flatten().map(|version| version.path().join(tool));
    found.filter(|path| path.is_file()).max().unwrap_or_else(|| "rc.exe".into())
}
