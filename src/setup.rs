//! Revin's own installer screen and uninstaller for Windows. `RevinSetup.exe` unpacks the app and
//! starts it with `--setup`; an update adds `--update`, which installs without asking.
use super::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Progress {
    done: f32,
    step: &'static str,
    result: Option<Result<(), String>>,
}

pub struct Setup {
    update: bool,
    desktop_icon: bool,
    launch: bool,
    since: Option<f64>,
    progress: Option<Arc<Mutex<Progress>>>,
    /// The window can draw once more before it closes. Revin must open only once.
    finished: bool,
}

pub const SIZE: [f32; 2] = [720., 440.];
const FILES: [&str; 10] = [
    "Revin.exe",
    "WebView2Loader.dll",
    "LICENSE-models.txt",
    "LICENSE-freefall.txt",
    "LICENSE-lucide-animated.txt",
    "LICENSE-material-icon-theme.txt",
    "LICENSE-tonal.txt",
    "LICENSE.txt",
    "Geist-OFL.txt",
    "GeistMono-OFL.txt",
];
const UNINSTALL: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Revin";

pub fn requested() -> bool {
    cfg!(windows) && env::args().any(|a| a == "--setup")
}

pub fn from_args() -> Option<Setup> {
    requested().then(|| Setup {
        update: env::args().any(|a| a == "--update"),
        desktop_icon: false,
        launch: true,
        since: None,
        progress: None,
        finished: false,
    })
}

pub fn install_dir() -> PathBuf {
    platform::data_dir().join("Programs").join("Revin")
}

/// Whether this copy was installed, and so can be replaced by an update.
pub fn installed() -> bool {
    env::current_exe().is_ok_and(|exe| exe.starts_with(install_dir()))
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let mut cmd = std::process::Command::new(program);
    let out = platform::background(&mut cmd)
        .args(args)
        .output()
        .map_err(|e| format!("Could not run {program}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// Put a file in place. A running program cannot be overwritten, but it can be renamed.
fn place(from: &Path, to: &Path) -> std::io::Result<()> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let fresh = to.with_file_name(format!("{name}.new"));
    fs::copy(from, &fresh)?;
    if to.exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_millis());
        let old = to.with_file_name(format!("{name}.{stamp}.old"));
        fs::rename(to, &old)?;
        if let Err(e) = fs::rename(&fresh, to) {
            // Keep the version that worked.
            let _ = fs::rename(&old, to);
            return Err(e);
        }
        let _ = fs::remove_file(&old);
        return Ok(());
    }
    fs::rename(&fresh, to)
}

/// Remove programs that were still running when an update replaced them.
pub fn clean_up() {
    if !installed() {
        return;
    }
    std::thread::spawn(|| {
        for entry in fs::read_dir(install_dir()).into_iter().flatten().flatten() {
            if entry.path().extension().is_some_and(|e| e == "old" || e == "new") {
                let _ = fs::remove_file(entry.path());
            }
        }
    });
}

/// The paths travel in the environment, so they cannot become part of the script. It ends with its
/// own exit code, because PowerShell reports a missing old shortcut as a failure.
fn shortcuts(exe: &Path, desktop: bool, menu: Option<&Path>) -> Result<(), String> {
    const SCRIPT: &str = "$ErrorActionPreference='Stop';\
        $menu=if($env:REVIN_MENU){$env:REVIN_MENU}else{[Environment]::GetFolderPath('Programs')};$to=@($menu);\
        if($env:REVIN_DESKTOP){$to+=[Environment]::GetFolderPath('Desktop')};\
        foreach($d in $to){\
        $l=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $d 'Revin.lnk'));\
        $l.TargetPath=$env:REVIN_EXE;$l.WorkingDirectory=$env:USERPROFILE;\
        $l.Description='Revin';$l.Save()};\
        Remove-Item -LiteralPath (Join-Path $menu 'Devin Rust.lnk') -ErrorAction SilentlyContinue;\
        exit 0";
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("REVIN_EXE", exe);
    if let Some(menu) = menu {
        cmd.env("REVIN_MENU", menu);
    }
    if desktop {
        cmd.env("REVIN_DESKTOP", "1");
    }
    let out = platform::background(&mut cmd).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err("The Start menu shortcut could not be created.".into())
    }
}

fn install(desktop: bool, update: bool, report: impl Fn(f32, &'static str)) -> Result<(), String> {
    let source = env::current_exe().map_err(|e| e.to_string())?;
    let source = source.parent().ok_or("No setup folder")?;
    let target = install_dir();
    if source == target {
        return Err("Revin is already running from its install folder.".into());
    }
    report(0.08, "Copying Revin");
    fs::create_dir_all(&target).map_err(|e| format!("Could not create the folder: {e}"))?;
    for (i, name) in FILES.iter().enumerate().rev() {
        let from = source.join(name);
        // Some builds have no separate loader.
        if from.is_file() {
            place(&from, &target.join(name)).map_err(|e| format!("Could not copy {name}: {e}"))?;
        }
        report(0.6 - 0.5 * i as f32 / (FILES.len() - 1) as f32, "Copying Revin");
    }
    let exe = target.join(FILES[0]);
    if !update {
        report(0.7, "Adding shortcuts");
        shortcuts(&exe, desktop, None)?;
    }
    report(0.9, "Finishing");
    let path = exe.to_string_lossy().into_owned();
    let folder = target.to_string_lossy().into_owned();
    let remove = format!("\"{path}\" --uninstall");
    for (name, value) in [
        ("DisplayName", "Revin"),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", "HaydernCenterpoint"),
        ("DisplayIcon", &path),
        ("InstallLocation", &folder),
        ("UninstallString", &remove),
    ] {
        run("reg", &["add", UNINSTALL, "/v", name, "/t", "REG_SZ", "/d", value, "/f"])?;
    }
    #[cfg(windows)]
    for command in characters::register(&path) {
        run("reg", &command.iter().map(String::as_str).collect::<Vec<_>>())?;
    }
    for name in ["NoModify", "NoRepair"] {
        run("reg", &["add", UNINSTALL, "/v", name, "/t", "REG_DWORD", "/d", "1", "/f"])?;
    }
    report(1., "Done");
    Ok(())
}

/// `Revin.exe --uninstall`, from Windows Settings. Sessions and preferences stay.
pub fn uninstall() {
    let sure = rfd::MessageDialog::new()
        .set_title("Uninstall Revin")
        .set_description("Remove Revin from this computer? Your sessions and settings are kept.")
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if sure != rfd::MessageDialogResult::Yes {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const LINKS: &str = "foreach($f in 'Programs','Desktop'){\
            Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath($f)) 'Revin.lnk') \
            -ErrorAction SilentlyContinue}";
        let _ = run("powershell", &["-NoProfile", "-NonInteractive", "-Command", LINKS]);
        let _ = run("reg", &["delete", UNINSTALL, "/f"]);
        let _ = run("reg", &["delete", r"HKCU\Software\Classes\revin", "/f"]);
        // This program is still running, so a helper removes it a moment later. `rmdir` only
        // removes the folder when nothing else is in it.
        let dir = install_dir();
        let mut script = String::from("ping -n 3 127.0.0.1 >nul");
        for name in FILES {
            script += &format!(" & del /q \"{}\"", dir.join(name).display());
        }
        script += &format!(" & rmdir \"{}\"", dir.display());
        let mut cmd = std::process::Command::new("cmd");
        cmd.raw_arg(format!("/d /s /c \"{script}\""))
            .current_dir(env::temp_dir());
        let _ = platform::background(&mut cmd).spawn();
    }
}

impl App {
    fn start_setup(&mut self) {
        let Some(setup) = &mut self.setup else { return };
        let progress = Arc::new(Mutex::new(Progress::default()));
        setup.progress = Some(progress.clone());
        let (desktop, update, ctx) = (setup.desktop_icon, setup.update, self.ctx.clone());
        std::thread::spawn(move || {
            let report = |done, step| {
                let mut p = progress.lock().unwrap();
                (p.done, p.step) = (done, step);
                drop(p);
                ctx.request_repaint();
            };
            let result = install(desktop, update, report);
            progress.lock().unwrap().result = Some(result);
            ctx.request_repaint();
        });
    }

    fn finish_setup(&mut self, launch: bool) {
        if self.setup.as_mut().is_none_or(|setup| std::mem::replace(&mut setup.finished, true)) {
            return;
        }
        if launch {
            let exe = install_dir().join(FILES[0]);
            let home = platform::home();
            if let Err(e) = std::process::Command::new(exe).current_dir(home).spawn() {
                self.notice = format!("Could not start Revin: {e}");
                return;
            }
        }
        self.ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Fills the window while Revin is being installed.
    pub(super) fn setup_screen(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let now = ui.input(|i| i.time);
        self.art.background(ui, area);
        let shade = Rect::from_min_max(area.min, pos2(area.left() + area.width() * 0.56, area.bottom()));
        ui.painter().rect_filled(shade, 0, theme::bg().gamma_multiply(0.86));

        let bar = rect(area.min, area.width() - 46., 40.);
        let drag = ui.interact(bar, Id::unique("setup_drag"), Sense::drag());
        if drag.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let Some(setup) = &mut self.setup else { return };
        let since = *setup.since.get_or_insert(now);
        let state = setup.progress.as_ref().map(|p| {
            let p = p.lock().unwrap();
            (p.done, p.step, p.result.clone())
        });
        let busy = matches!(state, Some((_, _, None)));
        let update = setup.update;
        let close_r = rect(pos2(area.right() - 40., area.top() + 8.), 30., 28.);
        let mut close = false;
        if !busy {
            let resp = hit(ui, close_r, "setup_close").on_hover_text("Close");
            art::icon_resp(ui, close_r.center(), snapicon::Icon::Close, 13., theme::fg2(), &resp);
            close = resp.clicked();
        }

        let left = area.left() + 44.;
        let width = shade.width() - 88.;
        let enter = motion::progress(ui.ctx(), now - since, 0.5);
        let p = ui.painter().clone();
        let logo = pos2(left + 24., area.top() + 92. + (1. - enter) * 14.);
        if busy {
            art::revin_loader_at(&p, logo, 50., theme::fg(), now);
            ui.ctx().request_repaint();
        } else {
            art::revin_logo_sized(&p, logo, 50., theme::fg().gamma_multiply(enter));
        }
        let line = |y: f32, text: &str, font: FontId, ink: Color32| {
            centered_label(ui, pos2(left, area.top() + y), text, font, ink, width);
        };
        let version = env!("CARGO_PKG_VERSION");
        let (title, detail) = match &state {
            Some((_, _, Some(Ok(())))) => ("Revin is ready".to_owned(), format!("Version {version} is installed.")),
            Some((_, _, Some(Err(e)))) => ("Setup stopped".to_owned(), e.clone()),
            Some((_, step, None)) => {
                (if update { "Updating Revin" } else { "Installing Revin" }.to_owned(), (*step).to_owned())
            }
            None => ("Install Revin".to_owned(), "Your coding agents in one fast app.".to_owned()),
        };
        line(152., &title, semi(26.), theme::fg());
        line(182., &detail, FontId::proportional(13.5), theme::fg2());

        let mut start = false;
        let mut finish = None;
        let button = rect(pos2(left, area.bottom() - 84.), 132., 38.);
        match state {
            None => {
                for (i, (label, on)) in [
                    ("Add a desktop icon", &mut setup.desktop_icon),
                    ("Open Revin when done", &mut setup.launch),
                ]
                .into_iter()
                .enumerate()
                {
                    let row = rect(pos2(left, area.top() + 218. + i as f32 * 34.), width, 28.);
                    let slot = rect(row.min + vec2(0., 3.), 38., 21.);
                    let mut toggle = child(ui, slot, label);
                    if model_picker::toggle_switch(&mut toggle, label, *on).clicked() {
                        *on = !*on;
                    }
                    let at = row.left_center() + vec2(50., 0.);
                    centered_label(ui, at, label, FontId::proportional(13.5), theme::fg(), width - 50.);
                }
                start = primary(ui, button, "Install");
                let note = install_dir().display().to_string();
                let at = pos2(left, area.bottom() - 26.);
                centered_label(ui, at, &note, FontId::proportional(11.5), theme::sub(), width);
                // An update was already asked for in the app.
                start |= update;
            }
            Some((done, _, None)) => {
                let shown = ui
                    .ctx()
                    .animate_value_with_time(Id::unique("setup_progress"), done, 0.35);
                let track = rect(pos2(left, area.top() + 228.), width, 6.);
                p.rect_filled(track, 3, theme::tint(28));
                p.rect_filled(rect(track.min, width * shown, 6.), 3, theme::primary());
            }
            Some((_, _, Some(Ok(())))) => {
                if update {
                    finish = Some(true);
                } else if primary(ui, button, if setup.launch { "Open Revin" } else { "Finish" }) {
                    finish = Some(setup.launch);
                }
            }
            Some((_, _, Some(Err(_)))) => start = primary(ui, button, "Try again"),
        }
        if start {
            self.start_setup();
        } else if let Some(launch) = finish {
            self.finish_setup(launch);
        } else if close {
            self.ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

fn primary(ui: &mut Ui, r: Rect, label: &str) -> bool {
    let resp = ui
        .interact(r, Id::unique(label), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let lift = motion::hover(ui.ctx(), &resp);
    let fill = theme::primary().lerp_to_gamma(Color32::WHITE, 0.12 * lift);
    ui.painter().rect_filled(r, 10, fill);
    let ink = theme::current_id().palette().on_primary;
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, label, semi(14.), ink);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn shortcuts_work_with_and_without_an_old_one() {
        let menu = tempfile::tempdir().unwrap();
        let exe = env::current_exe().unwrap();
        let old = menu.path().join("Devin Rust.lnk");
        shortcuts(&exe, false, Some(menu.path())).unwrap();
        assert!(menu.path().join("Revin.lnk").is_file());
        fs::write(&old, "").unwrap();
        shortcuts(&exe, false, Some(menu.path())).unwrap();
        assert!(!old.exists());
        assert!(shortcuts(&exe, false, Some(&menu.path().join("missing"))).is_err());
    }

    #[test]
    fn files_are_replaced_without_leaving_copies() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("Revin.exe"));
        for text in ["one", "two"] {
            fs::write(&from, text).unwrap();
            place(&from, &to).unwrap();
            assert_eq!(fs::read_to_string(&to).unwrap(), text);
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
