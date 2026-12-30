//! Notification policy only. An unanswered request stays in its originating session.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    #[default]
    Automatic,
    Background,
    Off,
}

#[derive(Default)]
pub(crate) struct Focus {
    pub quiet: bool,
    automatic: bool,
    sessions: HashMap<u64, &'static str>,
    pub leaders: HashSet<String>,
    pub jobs: HashSet<(String, String)>,
    #[cfg(windows)]
    detector: win::Detector,
    #[cfg(windows)]
    signal: Option<std::os::windows::io::OwnedHandle>,
}

impl Focus {
    fn update(&mut self, policy: Policy, manual: bool, here: bool, busy: bool) {
        // Loading screens, Alt+Tab and brief switches to the desktop aren't a return.
        self.automatic = !here
            && match policy {
                Policy::Off => false,
                Policy::Background => true,
                Policy::Automatic => busy || self.automatic,
            };
        self.quiet = manual || self.automatic;
    }

    pub fn record(&mut self, tab: u64, status: &'static str) {
        // A session that asked and later finished should not still be counted as blocked.
        self.sessions.insert(tab, status);
    }

    fn summary(&self) -> String {
        let mut parts = Vec::new();
        let mut done = 0;
        let mut errors = 0;
        for status in self.sessions.values() {
            match *status {
                "Finished" => done += 1,
                "Error" => errors += 1,
                _ => {}
            }
        }
        let waiting = self.sessions.len() - done - errors + self.leaders.len() + self.jobs.len();
        if waiting > 0 {
            parts.push(format!("{waiting} awaiting input"));
        }
        if done > 0 {
            parts.push(format!("{done} finished"));
        }
        if errors > 0 {
            parts.push(count_label(errors as u64, "error", "errors"));
        }
        parts.join("   /   ")
    }
}

impl App {
    pub(crate) fn poll_focus(&mut self) {
        let prefs = &self.prefs.desktop;
        let focus = &mut self.desktop.focus;
        let here = self.ctx.input(|i| i.focused);
        #[cfg(windows)]
        let (here, busy) = focus.detector.sample(here, prefs.focus_policy);
        #[cfg(not(windows))]
        let busy = false;
        let was_quiet = focus.quiet;
        focus.update(prefs.focus_policy, prefs.quiet_now, here, busy);
        if was_quiet == focus.quiet {
            return;
        }
        #[cfg(windows)]
        {
            focus.signal = if focus.quiet { win::hold() } else { None };
        }
        if focus.quiet {
            self.speaker.stop();
            self.desktop.merge_effect = None;
        }
        self.ctx.request_repaint();
    }

    pub(crate) fn toggle_focus(&mut self) {
        self.prefs.desktop.quiet_now ^= true;
        self.poll_focus();
        self.save_prefs();
    }

    pub(crate) fn focus_settings(&mut self, ui: &mut Ui) {
        let prefs = &mut self.prefs.desktop;
        let mut changed = app_settings::switch(
            ui,
            "Focus mode",
            "Mute alerts and pause Computer Use. Sessions still run and approvals wait.",
            &mut prefs.quiet_now,
        );
        let slot = desktop::settings_row(
            ui,
            "Automatic focus",
            "Hold alerts until you return to Revin. Choose Background for other work.",
            176.,
        );
        let mut picker = child(ui, slot, "focus_policy");
        let mut choices = vec![(Policy::Background, "Background"), (Policy::Off, "Off")];
        if cfg!(windows) {
            choices.insert(0, (Policy::Automatic, "Games & fullscreen"));
        }
        let label = choices
            .iter()
            .find(|(p, _)| *p == prefs.focus_policy)
            .map_or("Off", |(_, name)| *name);
        let before = prefs.focus_policy;
        ComboBox::from_id_salt("automatic_focus")
            .width(slot.width())
            .selected_text(label)
            .show_ui(&mut picker, |ui| {
                for (value, name) in choices {
                    ui.selectable_value(&mut prefs.focus_policy, value, name);
                }
            });
        changed |= prefs.focus_policy != before;
        if changed {
            self.poll_focus();
            self.save_prefs();
        }
    }

    pub(crate) fn focus_strip(&mut self, ui: &mut Ui, area: &mut Rect) {
        if !ui.input(|i| i.focused) || self.desktop.focus.automatic {
            return;
        }
        let manual = self.prefs.desktop.quiet_now;
        let review = !self.desktop.focus.sessions.is_empty()
            || !self.desktop.focus.leaders.is_empty()
            || !self.desktop.focus.jobs.is_empty();
        if !manual && !review {
            return;
        }
        let bar = rect(area.min, area.width(), 40.);
        area.min.y += bar.height();
        let p = ui.painter().clone();
        p.rect_filled(bar, 0, theme::surface());
        p.hline(bar.x_range(), bar.bottom(), Stroke::new(1., theme::border_subtle()));
        let mut x = bar.right() - 12.;
        let mut action = |label: &str, primary: bool| {
            let width = text_width(ui, label, semi(12.5)) + 20.;
            x -= width;
            let r = rect(pos2(x, bar.top() + 6.), width, 28.);
            let resp = hit(ui, r, label);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                semi(12.5),
                if primary { theme::primary() } else { theme::fg2() },
            );
            x -= 4.;
            resp.clicked()
        };
        let dismiss = review && action("Dismiss", false);
        let toggle =
            (manual || bar.width() > 480.) && action(if manual { "End focus" } else { "Stay quiet" }, !review);
        let open = review && action("Review", true);
        let summary = self.desktop.focus.summary();
        let title = match (manual, review, bar.width() > 620.) {
            (true, false, _) => "Focus mode".to_owned(),
            (true, true, true) => format!("Focus mode   /   {summary}"),
            (false, _, true) => format!("While you were away   /   {summary}"),
            _ => summary,
        };
        centered_label(
            ui,
            bar.left_center() + vec2(14., 0.),
            &title,
            semi(13.),
            theme::fg(),
            (x - bar.left() - 20.).max(0.),
        );
        if toggle {
            self.toggle_focus();
        }
        if dismiss || open {
            let focus = &mut self.desktop.focus;
            if open {
                if let Some(key) = focus.jobs.iter().next().cloned() {
                    focus.jobs.remove(&key);
                    self.open_live_job(key.0, key.1);
                    return;
                }
                if let Some(id) = focus.leaders.iter().next().cloned() {
                    focus.leaders.remove(&id);
                    self.open_leader(&id, false);
                    return;
                }
                self.desktop.inbox_filter = 0;
                self.desktop.inbox = true;
            }
            focus.sessions.clear();
            focus.leaders.clear();
            focus.jobs.clear();
        }
    }
}

#[cfg(windows)]
pub(crate) mod win {
    use super::Policy;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow},
        System::Threading::{
            CreateEventW, OpenEventW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            SYNCHRONIZATION_SYNCHRONIZE,
        },
        UI::{
            Shell::{
                QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
                SHQueryUserNotificationState,
            },
            WindowsAndMessaging::{
                GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect, GetWindowThreadProcessId,
                IsIconic,
            },
        },
    };

    // Computer Use and toast delivery run in separate processes. The marker disappears
    // when the last quiet workspace closes, even if its process crashes.
    pub(crate) const MARKER: &str = r"Local\Revin.FocusMode.v1";

    fn marker(create: bool) -> Option<OwnedHandle> {
        let name: Vec<_> = MARKER.encode_utf16().chain([0]).collect();
        // SAFETY: the name is terminated, and each successful call owns one handle.
        unsafe {
            let h = if create {
                CreateEventW(std::ptr::null(), 1, 1, name.as_ptr())
            } else {
                OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr())
            };
            (!h.is_null()).then(|| OwnedHandle::from_raw_handle(h))
        }
    }

    pub(super) fn hold() -> Option<OwnedHandle> {
        marker(true)
    }
    pub(crate) fn quiet() -> bool {
        marker(false).is_some()
    }

    #[derive(Default)]
    pub(super) struct Detector {
        last: Option<(usize, Instant, bool)>,
    }

    impl Detector {
        pub(super) fn sample(&mut self, active: bool, policy: Policy) -> (bool, bool) {
            // SAFETY: read-only foreground window queries.
            let window = unsafe { GetForegroundWindow() };
            let mut pid = 0;
            if !window.is_null() {
                unsafe {
                    GetWindowThreadProcessId(window, &mut pid);
                }
            }
            let here = active && pid == std::process::id();
            if here || policy != Policy::Automatic {
                self.last = None;
                return (here, false);
            }
            if let Some((id, at, busy)) = self.last
                && id == window as usize
                && at.elapsed() < Duration::from_millis(350)
            {
                return (false, busy);
            }
            let busy = fullscreen(window) || game(pid);
            self.last = Some((window as usize, Instant::now(), busy));
            (false, busy)
        }
    }

    pub(crate) fn occupied() -> bool {
        // SAFETY: a read-only window query.
        let window = unsafe { GetForegroundWindow() };
        fullscreen(window) || quiet()
    }

    fn fullscreen(window: HWND) -> bool {
        let mut state = 0;
        // SAFETY: Win32 writes to stack-owned outputs. A foreground window that
        // disappears between the queries simply fails the bounds check.
        unsafe {
            if SHQueryUserNotificationState(&mut state) == 0
                && matches!(
                    state,
                    QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_NOT_PRESENT
                )
            {
                return true;
            }
            if window.is_null()
                || window == GetShellWindow()
                || window == GetDesktopWindow()
                || IsIconic(window) != 0
            {
                return false;
            }
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mut r = RECT::default();
            if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(window, &mut r) == 0 {
                return false;
            }
            let m = info.rcMonitor;
            r.left == m.left && r.top == m.top && r.right == m.right && r.bottom == m.bottom
        }
    }

    // A few games also run in ordinary, non-fullscreen windows.
    fn game(pid: u32) -> bool {
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        let mut path = [0u16; 1024];
        let mut size = path.len() as u32;
        // SAFETY: only the foreground executable path is queried, never window contents.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let _handle = OwnedHandle::from_raw_handle(h);
            if QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut size) == 0 {
                return false;
            }
        }
        let path = String::from_utf16_lossy(&path[..size as usize]);
        matches!(
            path.rsplit('\\')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "deadlock.exe"
                | "project8.exe"
                | "cs2.exe"
                | "dota2.exe"
                | "valorant-win64-shipping.exe"
                | "league of legends.exe"
                | "fortniteclient-win64-shipping.exe"
                | "r5apex.exe"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_waits_for_revin_not_just_the_end_of_fullscreen() {
        let mut f = Focus::default();
        f.update(Policy::Automatic, false, false, false);
        assert!(!f.quiet);
        f.update(Policy::Automatic, false, false, true);
        assert!(f.quiet);
        f.update(Policy::Automatic, false, false, false);
        assert!(f.quiet);
        f.record(1, "Has a question");
        f.record(1, "Finished");
        f.record(2, "Needs permission");
        f.update(Policy::Automatic, false, true, false);
        assert!(!f.quiet);
        assert_eq!(f.summary(), "1 awaiting input   /   1 finished");
    }

    #[test]
    fn manual_survives_return_and_background_does_not_require_a_game() {
        let mut f = Focus::default();
        f.update(Policy::Background, false, false, false);
        assert!(f.quiet);
        f.update(Policy::Background, true, true, false);
        assert!(f.quiet);
        f.update(Policy::Off, false, false, true);
        assert!(!f.quiet);
    }
}
