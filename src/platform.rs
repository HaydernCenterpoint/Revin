//! Everything that differs between Windows, macOS and Linux: folders, launching other
//! programs, fonts and keyboard labels. The rest of the app calls these instead of OS APIs.
use std::{
    env, fs, io,
    path::PathBuf,
    process::{Command, Stdio},
};

/// Label for the primary shortcut modifier (egui's `Modifiers::COMMAND`).
pub const SHORTCUT: &str = if cfg!(target_os = "macos") { "Cmd+" } else { "Ctrl+" };

#[cfg(windows)]
pub fn high_contrast() -> bool {
    use windows_sys::Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW},
    };
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: SPI_GETHIGHCONTRAST writes to the supplied HIGHCONTRASTW for this call only.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            std::ptr::from_mut(&mut info).cast(),
            0,
        )
    };
    ok != 0 && info.dwFlags & HCF_HIGHCONTRASTON != 0
}

#[cfg(target_os = "macos")]
pub fn high_contrast() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn high_contrast() -> bool {
    env::var("GTK_THEME").is_ok_and(|name| name.to_lowercase().starts_with("highcontrast"))
}

/// Starts the command without flashing a console window (Windows); a no-op elsewhere.
#[cfg(windows)]
pub fn background(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
pub fn background(cmd: &mut Command) -> &mut Command {
    cmd
}

/// Gives the command its own console window (Windows) for interactive CLIs like `devin auth login`.
#[cfg(windows)]
pub fn own_console(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x10)
}
#[cfg(not(windows))]
pub fn own_console(cmd: &mut Command) -> &mut Command {
    cmd
}

pub fn home() -> PathBuf {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
}

fn env_dir(var: &str) -> Option<PathBuf> {
    env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Per-user data: %LOCALAPPDATA%, ~/Library/Application Support, or $XDG_DATA_HOME (~/.local/share).
pub fn data_dir() -> PathBuf {
    if cfg!(windows) {
        env_dir("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData/Local"))
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        env_dir("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
    }
}

/// Per-user settings, where Electron apps like Devin keep their files: %APPDATA%,
/// ~/Library/Application Support, or $XDG_CONFIG_HOME (~/.config).
pub fn config_dir() -> PathBuf {
    if cfg!(windows) {
        env_dir("APPDATA").unwrap_or_else(|| home().join("AppData/Roaming"))
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
    }
}

/// Folder of the Devin desktop app install, whose resources include the `devin` agent.
fn devin_app_resources() -> Vec<PathBuf> {
    if cfg!(windows) {
        vec![data_dir().join("Programs/Devin/resources")]
    } else if cfg!(target_os = "macos") {
        vec![
            PathBuf::from("/Applications/Devin.app/Contents/Resources"),
            home().join("Applications/Devin.app/Contents/Resources"),
        ]
    } else {
        vec![
            PathBuf::from("/usr/share/devin/resources"),
            PathBuf::from("/opt/Devin/resources"),
            home().join(".local/share/devin/resources"),
        ]
    }
}

/// The `devin` agent CLI: bundled with the Devin desktop app, installed standalone, or on PATH.
pub fn devin_binary() -> PathBuf {
    let exe = if cfg!(windows) { "devin.exe" } else { "devin" };
    devin_app_resources()
        .into_iter()
        .map(|res| res.join("app/extensions/windsurf/devin/bin").join(exe))
        .chain([data_dir().join("devin/cli/bin").join(exe), home().join(".local/bin").join(exe)])
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(exe))
}

/// The Devin desktop app itself, for display in Settings.
pub fn devin_desktop_app() -> PathBuf {
    if cfg!(windows) {
        data_dir().join("Programs/Devin/Devin.exe")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/Applications/Devin.app")
    } else {
        devin_app_resources()
            .into_iter()
            .filter_map(|res| res.parent().map(|dir| dir.join("devin")))
            .find(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from("/usr/share/devin/devin"))
    }
}

pub fn open_devin_desktop() -> io::Result<()> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut open = Command::new("open");
        open.args(["-a", "Devin"]);
        open
    } else {
        Command::new(devin_desktop_app())
    };
    background(&mut cmd).spawn().map(drop)
}

/// Opens a web page in the default browser.
pub fn open_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    let mut cmd = if cfg!(windows) {
        let mut start = Command::new("cmd");
        start.args(["/C", "start", "", url]);
        start
    } else if cfg!(target_os = "macos") {
        let mut open = Command::new("open");
        open.arg(url);
        open
    } else {
        let mut open = Command::new("xdg-open");
        open.arg(url);
        open
    };
    let _ = background(&mut cmd).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// curl, which every supported OS ships (Windows 10+ in System32).
pub fn curl() -> Command {
    let system = PathBuf::from("C:/Windows/System32/curl.exe");
    let mut cmd = if cfg!(windows) && system.is_file() { Command::new(system) } else { Command::new("curl") };
    background(&mut cmd);
    cmd
}

pub fn shell() -> portable_pty::CommandBuilder {
    if cfg!(windows) {
        let mut ps = portable_pty::CommandBuilder::new("powershell.exe");
        ps.arg("-NoProfile");
        ps
    } else {
        let mut sh = portable_pty::CommandBuilder::new(
            env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()),
        );
        sh.env("TERM", "xterm-256color");
        sh.arg("-i");
        sh
    }
}

/// Name of the system terminal, for tooltips.
pub const TERMINAL_NAME: &str = if cfg!(windows) {
    "Command Prompt"
} else if cfg!(target_os = "macos") {
    "Terminal"
} else {
    "a terminal"
};

/// Opens the system terminal in `folder`.
pub fn open_terminal(folder: &std::path::Path) -> io::Result<()> {
    if cfg!(windows) {
        let cmd_exe = env_dir("SystemRoot").unwrap_or_else(|| "C:/Windows".into()).join("System32/cmd.exe");
        return own_console(Command::new(cmd_exe).current_dir(folder)).spawn().map(drop);
    }
    if cfg!(target_os = "macos") {
        return Command::new("open").args(["-a", "Terminal"]).arg(folder).spawn().map(drop);
    }
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no terminal emulator found");
    for term in ["x-terminal-emulator", "gnome-terminal", "konsole", "xfce4-terminal", "kitty", "alacritty", "xterm"] {
        match Command::new(term).current_dir(folder).spawn() {
            Ok(_) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// System UI fonts as (regular, semibold) candidates; the first file that exists wins.
pub fn ui_fonts() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
    if cfg!(windows) {
        (paths(&["C:/Windows/Fonts/segoeui.ttf"]), paths(&["C:/Windows/Fonts/seguisb.ttf"]))
    } else if cfg!(target_os = "macos") {
        (
            paths(&["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf"]),
            paths(&["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/Supplemental/Arial Bold.ttf"]),
        )
    } else {
        (
            paths(&[
                "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
            ]),
            paths(&[
                "/usr/share/fonts/truetype/ubuntu/Ubuntu-M.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            ]),
        )
    }
}

/// The UI's icons are Segoe MDL2 Assets codepoints, drawn with that font on Windows. Every system
/// also loads assets/devin-icons.ttf after it: the same codepoints from Fluent UI System Icons, plus
/// icons Segoe lacks (see scripts/subset_fluent_icons.py).
pub fn icon_font() -> Option<Vec<u8>> {
    if cfg!(windows) {
        fs::read("C:/Windows/Fonts/segmdl2.ttf").ok()
    } else {
        None
    }
}
