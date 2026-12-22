include!("resources.rs");

fn main() {
    println!("cargo:rerun-if-changed=resources.rs");
    embed("Revin.exe", "Revin", env!("CARGO_PKG_VERSION"), std::path::Path::new("assets"));
}
