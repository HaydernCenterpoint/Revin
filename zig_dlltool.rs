use std::{env, process::Command};

fn main() {
    let status = Command::new(env::var_os("ZIG_EXE").unwrap())
        .arg("dlltool")
        .args(env::args_os().skip(1))
        .status()
        .expect("run Zig dlltool");
    std::process::exit(status.code().unwrap_or(1));
}
