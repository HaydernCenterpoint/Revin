include!("../resources.rs");

fn main() {
    println!("cargo:rerun-if-changed=../resources.rs");
    println!("cargo:rerun-if-changed=../Cargo.toml");
    let app = std::fs::read_to_string("../Cargo.toml").expect("the app's manifest");
    let version = app.lines().find_map(|line| line.strip_prefix("version = "));
    let version = version.expect("the app's version").trim_matches('"');
    embed("RevinSetup.exe", "Revin Setup", version, std::path::Path::new("../assets"));
}
