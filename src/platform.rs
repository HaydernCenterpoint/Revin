//! Everything that differs between Windows, macOS and Linux: folders, launching other
//! programs, fonts and keyboard labels. The rest of the app calls these instead of OS APIs.
use std::{
    env, fs, io,
    path::PathBuf,
    process::Command,
};

/// Label for the primary shortcut modifier (`Modifiers::COMMAND`).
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

/// Where Revin keeps its data. The app was called Devin Rust before, and that folder stays in use
/// when it exists: Git worktrees inside it record absolute paths, so moving it would break them.
pub fn app_dir() -> PathBuf {
    let old = data_dir().join("DevinRust");
    let new = data_dir().join("Revin");
    if old.is_dir() && !new.is_dir() { old } else { new }
}

/// Whether an agent runs more than its MCP servers, such as a build or a web server that it started.
/// The servers start with the agent, and what it runs for the user comes later or is a shell.
#[cfg(windows)]
pub fn runs_work(agent: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
            },
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
    };
    const STARTUP: u64 = 90 * 10_000_000;
    let started = |id: u32| unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let mut times = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
        let [created, exited, kernel, user] = &mut times;
        let known = GetProcessTimes(process, created, exited, kernel, user) != 0;
        CloseHandle(process);
        known.then(|| u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime))
    };
    let Some(agent_started) = started(agent) else { return true };
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return true;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry) != 0;
        let mut works = false;
        while more && !works {
            if entry.th32ParentProcessID == agent {
                let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
                let name = String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase();
                // A number can belong to a process that was there before the agent.
                works = started(entry.th32ProcessID).is_some_and(|at| {
                    let shell = ["bash.exe", "sh.exe", "zsh.exe", "pwsh.exe", "powershell.exe"].contains(&name.as_str());
                    at >= agent_started && (shell || at - agent_started > STARTUP)
                });
            }
            more = Process32NextW(list, &mut entry) != 0;
        }
        CloseHandle(list);
        works
    }
}

#[cfg(not(windows))]
pub fn runs_work(_agent: u32) -> bool {
    true
}

/// Where sessions run that belong to no project. Agents need some folder, and this one is empty.
pub fn no_project() -> PathBuf {
    app_dir().join("no-project")
}

/// Whether a folder is something to work on, and not where the system or Revin keeps its files.
pub fn is_project(path: &std::path::Path) -> bool {
    let system = env_dir("SystemRoot").is_some_and(|root| {
        let lower = |path: &std::path::Path| path.to_string_lossy().replace('/', "\\").to_lowercase();
        std::path::Path::new(&lower(path)).starts_with(lower(&root))
    });
    let program = env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir == path));
    let swarm = path.components().any(|part| part.as_os_str().to_string_lossy().starts_with("swarm-"));
    let own = path.starts_with(app_dir().join("leaders")) || path.starts_with(app_dir().join("groups")) || path == no_project() || path == home() || path.parent().is_none();
    !system && !swarm && !own && program != Some(true)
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

/// Shows a folder in the file manager. Never opens a file, which could be a program.
pub fn open_folder(folder: &std::path::Path) {
    if folder.is_dir() {
        let tool = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let _ = Command::new(tool).arg(folder).spawn();
    }
}

/// Opens a web page in the default browser.
pub fn open_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    // Links come from agents and web pages. They must never pass through a command shell, where
    // everything after an "&" would run as a command.
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let url = wide(url);
        std::thread::spawn(move || {
            let (none, verb) = (std::ptr::null(), wide("open"));
            // SAFETY: both strings are NUL-terminated and outlive the call.
            unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), url.as_ptr(), none, none, SW_SHOWNORMAL) };
        });
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        use std::process::Stdio;
        let _ = cmd.arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
}

/// The system's name and version, as people would write it in a bug report.
pub fn system() -> String {
    let read = |program: &str, args: &[&str]| {
        let mut cmd = Command::new(program);
        let out = background(&mut cmd).args(args).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|text| !text.is_empty())
    };
    let name = if cfg!(windows) {
        read("cmd", &["/C", "ver"])
    } else if cfg!(target_os = "macos") {
        read("sw_vers", &["-productVersion"]).map(|version| format!("macOS {version}"))
    } else {
        let about = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let name = about.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="));
        name.map(|name| name.trim_matches('"').to_owned())
    };
    format!("{} ({})", name.unwrap_or_else(|| env::consts::OS.to_owned()), env::consts::ARCH)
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

/// Run a program in a new terminal window, for sign-ins that ask questions.
pub fn run_in_terminal(
    program: &str,
    args: &[String],
    env: &[(String, String)],
    folder: &std::path::Path,
) -> std::io::Result<()> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        let mut cmd = std::process::Command::new(program);
        cmd.args(args).creation_flags(CREATE_NEW_CONSOLE);
        cmd
    };
    #[cfg(not(windows))]
    let quoted = std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(|part| format!("'{}'", part.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ");
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let script = quoted.replace('\\', "\\\\").replace('"', "\\\"");
        let mut cmd = std::process::Command::new("osascript");
        cmd.arg("-e").arg(format!(
            "tell application \"Terminal\" to do script \"{script}\""
        ));
        cmd
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut cmd = std::process::Command::new("x-terminal-emulator");
        cmd.arg("-e").arg("sh").arg("-c").arg(quoted);
        cmd
    };
    cmd.envs(env.iter().map(|(k, v)| (k, v)))
        .current_dir(folder)
        .spawn()
        .map(|_| ())
}

/// Show a system notification. It never blocks, and a failure only means no notification.
pub fn notify(title: &str, body: &str, sound: bool) {
    #[cfg(windows)]
    let mut cmd = {
        if crate::focus_mode::win::quiet() { return; }
        // The text travels in the environment, so it cannot become part of the script.
        const SCRIPT: &str = r#"
[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]>$null
[Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom,ContentType=WindowsRuntime]>$null
$x=New-Object Windows.Data.Xml.Dom.XmlDocument
$x.LoadXml('<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual><audio silent="'+$env:DEVIN_SILENT+'"/></toast>')
$t=$x.GetElementsByTagName('text')
$t.Item(0).AppendChild($x.CreateTextNode($env:DEVIN_TITLE))>$null
$t.Item(1).AppendChild($x.CreateTextNode($env:DEVIN_BODY))>$null
$id='{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
$event=$null
if ([Threading.EventWaitHandle]::TryOpenExisting($env:REVIN_FOCUS,[ref]$event)) { $event.Dispose(); exit }
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show([Windows.UI.Notifications.ToastNotification]::new($x))
"#;
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .env("DEVIN_TITLE", title)
            .env("REVIN_FOCUS", crate::focus_mode::win::MARKER)
            .env("DEVIN_BODY", body)
            .env("DEVIN_SILENT", if sound { "false" } else { "true" });
        cmd
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let sound = if sound { " sound name \"Glass\"" } else { "" };
        let mut cmd = std::process::Command::new("osascript");
        cmd.arg("-e")
            .arg("on run argv")
            .arg("-e")
            .arg(format!(
                "display notification (item 2 of argv) with title (item 1 of argv){sound}"
            ))
            .args(["-e", "end run", title, body]);
        cmd
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut cmd = std::process::Command::new("notify-send");
        if !sound {
            cmd.args(["-h", "boolean:suppress-sound:true"]);
        }
        cmd.args(["-a", "Revin", "--", title, body]);
        cmd
    };
    background(&mut cmd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    std::thread::spawn(move || {
        let _ = cmd.status();
    });
}

/// The browser must ask for the whole address. With a command shell in between, it would end at
/// the "&" and the rest would run as a command.
#[test]
#[ignore = "opens a page in the default browser"]
fn a_link_reaches_the_browser_whole() {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    open_url(&format!("http://{}/page?a=1&ver&b=%26c", server.local_addr().unwrap()));
    let mut page = server.accept().unwrap().0;
    let mut asked = [0; 512];
    let size = page.read(&mut asked).unwrap();
    let _ = page.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 38\r\nConnection: close\r\n\r\nRevin link test. You can close this tab");
    let asked = String::from_utf8_lossy(&asked[..size]).into_owned();
    assert!(asked.starts_with("GET /page?a=1&ver&b=%26c HTTP"), "{asked}");
}

#[test]
fn system_and_own_folders_are_no_projects() {
    let folder = tempfile::tempdir().unwrap();
    assert!(is_project(folder.path()));
    assert!(!is_project(&no_project()));
    assert!(!is_project(&home()));
    assert!(!is_project(&folder.path().join("swarm-6942/task-1")));
    if cfg!(windows) {
        assert!(!is_project("C:/WINDOWS/system32".as_ref()) && !is_project(r"c:\windows".as_ref()));
    }
}

#[cfg(windows)]
#[test]
fn a_shell_of_the_agent_counts_as_work() {
    let run = |program: &str, args: &[&str]| background(Command::new(program).args(args)).spawn().unwrap();
    let mut quiet = run("ping", &["-n", "20", "127.0.0.1"]);
    assert!(!runs_work(quiet.id()));
    let mut busy = run("cmd", &["/c", "powershell -NoProfile -Command Start-Sleep 20"]);
    let found = (0..50).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        runs_work(busy.id())
    });
    for child in [&mut quiet, &mut busy] {
        let _ = child.kill();
    }
    assert!(found && runs_work(0));
}
