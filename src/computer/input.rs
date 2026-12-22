//! Real mouse and keyboard for Computer Use. Every single event is checked first: the approved
//! app is in front, it owns the place under the pointer, and the user has not touched anything.
//! A banner stays on screen, and Esc ends it at once.
use freefall_client_core::privacy::TargetBinding;
use freefall_windows::{
    keys::{EXTENDED_VKS, Vk, virtual_key},
    win::probe,
};
use std::{
    sync::{
        Mutex, Once,
        atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering::SeqCst},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
        DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW, HMONITOR, InvalidateRect,
        MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor,
        SetWindowRgn, TRANSPARENT,
    },
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
            MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
            MOUSEINPUT, SendInput, VK_ESCAPE,
        },
        WindowsAndMessaging::{
            BringWindowToTop, CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetForegroundWindow,
            GetMessageW, GetSystemMetrics, GetWindowThreadProcessId, HWND_TOPMOST, IsIconic, KBDLLHOOKSTRUCT, LWA_ALPHA, MSG, MSLLHOOKSTRUCT, PostMessageW,
            RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowPos,
            SetWindowsHookExW, ShowWindow, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_LBUTTONDOWN,
            WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WNDCLASSW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            WindowFromPoint,
        },
    },
};

/// Marks our own events, so the watcher can tell them from the user's.
const TAG: usize = 0x5245_5649;
/// After the user did something, the agent waits this long before it touches anything.
const QUIET: u64 = 2500;
/// The banner goes away when nothing happened for this long.
const IDLE: u64 = 20_000;
const MODIFIERS: [u16; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];

/// Windows that run what is typed into them, or that belong to Windows itself. The agent may see
/// these but gets no keyboard there.
const NO_INPUT: &[&str] = &[
    "explorer", "searchhost", "searchapp", "startmenuexperiencehost", "shellexperiencehost", "textinputhost", "code",
    "code - insiders", "cursor", "antigravity", "vscodium", "zed", "devenv", "idea64", "pycharm64", "webstorm64",
    "rider64", "clion64", "goland64", "studio64", "sublime_text", "notepad++", "git-gui", "gitkraken", "steam",
];

pub fn no_input(app: &str) -> bool {
    NO_INPUT.contains(&app)
}

static STOPPED: AtomicBool = AtomicBool::new(false);
/// Set while a question of ours is open. The user has to use the mouse to answer it.
static ASKING: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicBool = AtomicBool::new(false);
static WATCHING: AtomicBool = AtomicBool::new(false);
static TOUCHED: AtomicU64 = AtomicU64::new(0);
static ACTED: AtomicU64 = AtomicU64::new(0);
static BANNER: AtomicIsize = AtomicIsize::new(0);
static AT: [AtomicI32; 2] = [AtomicI32::new(i32::MIN), AtomicI32::new(0)];
static TEXT: Mutex<String> = Mutex::new(String::new());

fn now() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 60_000
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    Escape,
    Touch,
    Move(i32, i32),
}

/// What an event of the user means. Ours carry the tag.
fn seen(message: u32, key: u32, tag: usize, at: (i32, i32)) -> Option<Seen> {
    if tag == TAG {
        return None;
    }
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN if key == u32::from(VK_ESCAPE) => Some(Seen::Escape),
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL => {
            Some(Seen::Touch)
        }
        WM_MOUSEMOVE => Some(Seen::Move(at.0, at.1)),
        _ => None,
    }
}

fn note(event: Option<Seen>) {
    let touched = match event {
        None => return,
        Some(_) if ASKING.load(SeqCst) => return,
        Some(Seen::Escape) => {
            if SHOWN.load(SeqCst) {
                STOPPED.store(true, SeqCst);
                hide();
            }
            true
        }
        Some(Seen::Touch) => true,
        // A bumped desk moves the mouse by a pixel or two.
        Some(Seen::Move(x, y)) => {
            let (from_x, from_y) = (AT[0].load(SeqCst), AT[1].load(SeqCst));
            let far = from_x == i32::MIN || (x - from_x).abs() + (y - from_y).abs() > 10;
            if far {
                AT[0].store(x, SeqCst);
                AT[1].store(y, SeqCst);
            }
            far && from_x != i32::MIN
        }
    };
    if touched {
        TOUCHED.store(now(), SeqCst);
    }
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == 0 {
        // SAFETY: Windows passes a KBDLLHOOKSTRUCT with this code.
        let k = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        note(seen(wparam as u32, k.vkCode, k.dwExtraInfo, (0, 0)));
    }
    // SAFETY: the event always goes on to the other programs.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == 0 {
        // SAFETY: Windows passes an MSLLHOOKSTRUCT with this code.
        let m = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        note(seen(wparam as u32, 0, m.dwExtraInfo, (m.pt.x, m.pt.y)));
    }
    // SAFETY: as above.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe extern "system" fn on_banner(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: plain drawing on our own window, on the thread that owns it.
    unsafe {
        match message {
            WM_PAINT => {
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(window, &mut paint);
                let mut r = RECT::default();
                windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(window, &mut r);
                let back = CreateSolidBrush(0x0038_2A1B);
                FillRect(dc, &r, back);
                DeleteObject(back);
                let mut dot = RECT { left: 0, top: 0, right: (r.bottom / 8).max(4), bottom: r.bottom };
                let accent = CreateSolidBrush(0x003C_80F0);
                FillRect(dc, &dot, accent);
                DeleteObject(accent);
                dot.left = dot.right;
                let font = CreateFontW(
                    -(r.bottom * 2 / 5), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr(),
                );
                let old = SelectObject(dc, font);
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, 0x00FF_FFFF);
                let text = wide(&TEXT.lock().map(|t| t.clone()).unwrap_or_default());
                r.left = dot.right;
                DrawTextW(dc, text.as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                SelectObject(dc, old);
                DeleteObject(font);
                EndPaint(window, &paint);
                0
            }
            WM_APP => {
                ShowWindow(window, SW_HIDE);
                0
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

/// Starts the watcher thread, which also owns the banner. Without it nothing may be sent.
fn watch() -> Result<(), String> {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        now();
        std::thread::spawn(|| {
            // SAFETY: the hooks and the window belong to this thread, which runs their messages.
            unsafe {
                let module = GetModuleHandleW(std::ptr::null());
                let class = wide("RevinComputerUse");
                let info = WNDCLASSW {
                    lpfnWndProc: Some(on_banner),
                    hInstance: module,
                    lpszClassName: class.as_ptr(),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&info);
                // Clicks go through it, and it never takes the focus.
                let style = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT;
                let title = wide("Revin Computer Use");
                let window = CreateWindowExW(
                    style, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 10, 10, std::ptr::null_mut(),
                    std::ptr::null_mut(), module, std::ptr::null(),
                );
                let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0);
                let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
                if window.is_null() || keys.is_null() || mouse.is_null() {
                    return;
                }
                SetLayeredWindowAttributes(window, 0, 240, LWA_ALPHA);
                BANNER.store(window as isize, SeqCst);
                WATCHING.store(true, SeqCst);
                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
                WATCHING.store(false, SeqCst);
            }
        });
        std::thread::spawn(|| {
            loop {
                sleep(Duration::from_secs(1));
                if SHOWN.load(SeqCst) && now() > ACTED.load(SeqCst) + IDLE {
                    hide();
                }
            }
        });
    });
    let limit = Instant::now();
    while !WATCHING.load(SeqCst) {
        if limit.elapsed() > Duration::from_secs(3) {
            return Err("Windows did not allow watching for Esc, so nothing was sent.".into());
        }
        sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn hide() {
    SHOWN.store(false, SeqCst);
    let window = BANNER.load(SeqCst) as HWND;
    // SAFETY: a message to our own window. Its thread hides it.
    unsafe { PostMessageW(window, WM_APP, 0, 0) };
}

/// The rectangle of the banner at the top of a screen.
fn place(screen: [i32; 4], scale: f32, letters: usize) -> [i32; 4] {
    let width = ((letters as f32 * 8.6 + 60.) * scale).min((screen[2] - screen[0]) as f32 * 0.9) as i32;
    let height = (40. * scale) as i32;
    [(screen[0] + screen[2] - width) / 2, screen[1] + (14. * scale) as i32, width, height]
}

fn show(text: String, over: HWND) {
    let window = BANNER.load(SeqCst) as HWND;
    let letters = text.chars().count();
    if let Ok(mut current) = TEXT.lock() {
        *current = text;
    }
    // SAFETY: queries on a window handle, then calls on our own window.
    unsafe {
        let monitor: HMONITOR = MonitorFromWindow(over, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
        GetMonitorInfoW(monitor, &mut info);
        let m = info.rcMonitor;
        let scale = GetDpiForWindow(over).max(96) as f32 / 96.;
        let [x, y, w, h] = place([m.left, m.top, m.right, m.bottom], scale, letters);
        SetWindowRgn(window, CreateRoundRectRgn(0, 0, w + 1, h + 1, h / 2, h / 2), 1);
        SetWindowPos(window, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(window, std::ptr::null(), 1);
    }
    SHOWN.store(true, SeqCst);
}

/// Whether a program runs with more rights than we have. Windows drops input to those.
fn elevated(pid: u32) -> bool {
    // SAFETY: handles are opened, read and closed here.
    let level = |own: bool| unsafe {
        let process = if own {
            GetCurrentProcess()
        } else {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)
        };
        let mut token = std::ptr::null_mut();
        let mut info = TOKEN_ELEVATION { TokenIsElevated: 1 };
        let mut size = 0;
        if !process.is_null() && OpenProcessToken(process, TOKEN_QUERY, &mut token) != 0 {
            let into = (&raw mut info).cast();
            if GetTokenInformation(token, TokenElevation, into, size_of::<TOKEN_ELEVATION>() as u32, &mut size) == 0 {
                info.TokenIsElevated = 1;
            }
            CloseHandle(token);
        }
        if !own && !process.is_null() {
            CloseHandle(process);
        }
        info.TokenIsElevated != 0
    };
    level(false) && !level(true)
}

fn belongs(window: HWND, target: TargetBinding) -> bool {
    // SAFETY: a query on a handle that may be stale.
    let top = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetAncestor(
            window,
            windows_sys::Win32::UI::WindowsAndMessaging::GA_ROOT,
        )
    };
    !top.is_null()
        && probe::owner_of(probe::hwnd(top as isize)).0 == target.pid
        && probe::start_time(target.pid) == Some(target.start_time)
}

/// Windows only lets the program in front hand over its place, so we join its input for a moment.
/// Whether it worked is checked before anything is sent.
fn bring_forward(window: HWND) {
    // SAFETY: plain calls on window handles that may be stale. The threads are always parted again.
    unsafe {
        let ours = GetCurrentThreadId();
        let front = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        let joined = front != 0 && front != ours && AttachThreadInput(ours, front, 1) != 0;
        BringWindowToTop(window);
        SetForegroundWindow(window);
        if joined {
            AttachThreadInput(ours, front, 0);
        }
    }
    sleep(Duration::from_millis(200));
}

/// Runs a question to the user. Their answer must not count as taking over.
pub fn while_asking<T>(ask: impl FnOnce() -> T) -> T {
    ASKING.store(true, SeqCst);
    let answer = ask();
    sleep(Duration::from_millis(250));
    AT[0].store(i32::MIN, SeqCst);
    ASKING.store(false, SeqCst);
    answer
}

/// One action. It is over when this is dropped, and nothing stays held down.
pub struct Hands {
    target: TargetBinding,
    began: u64,
    held: Option<u32>,
}

impl Hands {
    /// Brings the app forward and shows the banner.
    pub fn new(target: TargetBinding, window: isize, agent: &str, app: &str) -> Result<Self, String> {
        watch()?;
        if elevated(target.pid) {
            return Err(format!("{app} runs as administrator, so it is off limits."));
        }
        let quiet = now().saturating_sub(TOUCHED.load(SeqCst));
        if quiet < QUIET && !STOPPED.load(SeqCst) {
            sleep(Duration::from_millis(QUIET - quiet));
            if now().saturating_sub(TOUCHED.load(SeqCst)) < QUIET {
                return Err("The user is using the computer. Nothing was sent. Wait a while, then try again.".into());
            }
        }
        if super::full_screen() {
            return Err("The user is in a full-screen app. Nothing was sent.".into());
        }
        // SAFETY: a query.
        if !belongs(unsafe { GetForegroundWindow() }, target) {
            bring_forward(window as HWND);
        }
        let hands = Self { target, began: now(), held: None };
        hands.check()?;
        show(format!("{agent} is using your mouse and keyboard in {app}. Press Esc to stop"), window as HWND);
        ACTED.store(now(), SeqCst);
        sleep(Duration::from_millis(250));
        Ok(hands)
    }

    fn check(&self) -> Result<(), String> {
        if STOPPED.load(SeqCst) {
            return Err("The user pressed Esc. Stop using the computer and tell them what is left to do.".into());
        }
        if !WATCHING.load(SeqCst) {
            return Err("Esc can no longer be seen, so nothing more was sent.".into());
        }
        if TOUCHED.load(SeqCst) > self.began {
            STOPPED.store(true, SeqCst);
            hide();
            return Err("The user took over the mouse or keyboard. Stop and ask before you go on.".into());
        }
        // SAFETY: plain queries.
        let (front, held) = unsafe {
            let down = |key: &u16| GetAsyncKeyState(i32::from(*key)) < 0;
            (GetForegroundWindow(), MODIFIERS.iter().any(down))
        };
        if held {
            return Err("The user is holding a key. Nothing was sent.".into());
        }
        if super::full_screen() {
            return Err("The user is in a full-screen app. Nothing was sent.".into());
        }
        // SAFETY: a query. Nobody can see what happens in a minimized window.
        if !belongs(front, self.target) || unsafe { IsIconic(front) } != 0 {
            return Err("The app is not in front any more, so nothing more was sent. Ask the user to bring it forward.".into());
        }
        Ok(())
    }

    fn check_at(&self, x: i32, y: i32) -> Result<(), String> {
        self.check()?;
        // SAFETY: a query.
        let under = unsafe { WindowFromPoint(POINT { x, y }) };
        if belongs(under, self.target) {
            Ok(())
        } else {
            Err("Something else covers that place, so nothing was sent there. Take a new screenshot.".into())
        }
    }

    fn send(&self, events: &[INPUT]) -> Result<(), String> {
        ACTED.store(now(), SeqCst);
        // SAFETY: the array is valid for the call.
        let sent = unsafe { SendInput(events.len() as u32, events.as_ptr(), size_of::<INPUT>() as i32) };
        if sent as usize == events.len() { Ok(()) } else { Err("Windows blocked the input.".into()) }
    }

    /// Glides the pointer, so the user can follow it.
    fn glide(&self, x: i32, y: i32) -> Result<(), String> {
        let mut from = POINT::default();
        // SAFETY: a valid out pointer, and system queries.
        let desk = unsafe {
            GetCursorPos(&mut from);
            [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m))
        };
        const STEPS: i32 = 14;
        for i in 1..=STEPS {
            self.check()?;
            let t = i as f32 / STEPS as f32;
            let t = t * t * (3. - 2. * t);
            let step = |a: i32, b: i32| a + ((b - a) as f32 * t).round() as i32;
            let (at_x, at_y) = (step(from.x, x), step(from.y, y));
            AT[0].store(at_x, SeqCst);
            AT[1].store(at_y, SeqCst);
            let (dx, dy) = absolute(at_x, at_y, desk);
            self.send(&[mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, dx, dy, 0)])?;
            sleep(Duration::from_millis(14));
        }
        Ok(())
    }

    pub fn click(&mut self, x: i32, y: i32, right: bool, count: u32) -> Result<(), String> {
        self.check_at(x, y)?;
        self.glide(x, y)?;
        let (down, up) = if right {
            (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        } else {
            (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
        };
        for _ in 0..count {
            self.check_at(x, y)?;
            // Both together, so the button cannot stay down.
            self.send(&[mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)])?;
            sleep(Duration::from_millis(70));
        }
        Ok(())
    }

    pub fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<(), String> {
        self.check_at(from.0, from.1)?;
        self.check_at(to.0, to.1)?;
        self.glide(from.0, from.1)?;
        self.check_at(from.0, from.1)?;
        self.held = Some(MOUSEEVENTF_LEFTUP);
        self.send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0)])?;
        sleep(Duration::from_millis(80));
        self.glide(to.0, to.1)?;
        sleep(Duration::from_millis(80));
        self.let_go();
        Ok(())
    }

    pub fn scroll(&mut self, x: i32, y: i32, notches: i32) -> Result<(), String> {
        self.check_at(x, y)?;
        self.glide(x, y)?;
        for _ in 0..notches.abs() {
            self.check_at(x, y)?;
            self.send(&[mouse(MOUSEEVENTF_WHEEL, 0, 0, 120 * notches.signum())])?;
            sleep(Duration::from_millis(35));
        }
        Ok(())
    }

    /// Types letter by letter and says how far it got when it has to stop.
    pub fn write(&mut self, text: &str) -> Result<(), String> {
        for (done, letter) in text.chars().filter(|c| *c != '\r').enumerate() {
            let stopped = |error: String| if done == 0 { error } else { format!("{error} {done} characters were typed.") };
            self.check().map_err(stopped)?;
            let events = match letter {
                '\n' => tap(0x0D, false),
                '\t' => tap(0x09, false),
                _ => {
                    let mut units = [0; 2];
                    letter.encode_utf16(&mut units).iter().flat_map(|unit| tap(*unit, true)).collect()
                }
            };
            self.send(&events).map_err(stopped)?;
            sleep(Duration::from_millis(12));
        }
        Ok(())
    }

    pub fn press(&mut self, combination: &[u16]) -> Result<(), String> {
        self.check()?;
        let down = combination.iter().map(|code| key(*code, false, false));
        let up = combination.iter().rev().map(|code| key(*code, false, true));
        // One call, so no key can stay down.
        self.send(&down.chain(up).collect::<Vec<_>>())?;
        sleep(Duration::from_millis(60));
        Ok(())
    }

    fn let_go(&mut self) {
        if let Some(up) = self.held.take() {
            let _ = self.send(&[mouse(up, 0, 0, 0)]);
        }
    }
}

impl Drop for Hands {
    fn drop(&mut self) {
        self.let_go();
        ACTED.store(now(), SeqCst);
    }
}

/// Whether the user stopped the agent. Asking clears it, because every app must be approved again.
pub fn take_stop() -> bool {
    STOPPED.swap(false, SeqCst)
}

fn absolute(x: i32, y: i32, [left, top, width, height]: [i32; 4]) -> (i32, i32) {
    let unit = |v: i32, from: i32, size: i32| {
        // The middle of the pixel, or rounding lands next to it.
        (((v - from) as f64 + 0.5) * 65536. / f64::from(size.max(1))) as i32
    };
    (unit(x, left, width), unit(y, top, height))
}

fn mouse(flags: u32, dx: i32, dy: i32, data: i32) -> INPUT {
    let mi = MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: TAG };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}

fn key(code: u16, unicode: bool, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
    let (vk, scan) = if unicode { (0, code) } else { (code, 0) };
    if unicode {
        flags |= KEYEVENTF_UNICODE;
    } else if EXTENDED_VKS.contains(&code) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: TAG };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn tap(code: u16, unicode: bool) -> Vec<INPUT> {
    vec![key(code, unicode, false), key(code, unicode, true)]
}

/// "ctrl+shift+s" as key codes, modifiers first. Combinations that leave the app are refused.
pub fn combination(text: &str) -> Result<Vec<u16>, String> {
    let text = text.trim().to_lowercase();
    let names: Vec<&str> = text.split('+').map(str::trim).collect();
    let (last, modifiers) = names.split_last().ok_or("Name a key.")?;
    let mut codes = Vec::new();
    for name in modifiers {
        codes.push(match *name {
            "ctrl" | "control" => 0xA2,
            "shift" => 0xA0,
            "alt" => 0xA4,
            "win" | "cmd" | "super" | "meta" => return Err("The Windows key is off limits.".into()),
            _ => return Err(format!("{name} is not ctrl, shift or alt.")),
        });
    }
    let main = match *last {
        // The names of the library follow a Mac, where Delete goes backwards.
        "delete" | "del" => 0x2E,
        name => match virtual_key(name) {
            Ok(Vk::Code(code)) => code,
            _ => return Err(format!("There is no key named {name}. Use type_text for text and symbols.")),
        },
    };
    let with = |code: u16| codes.contains(&code);
    let (ctrl, alt) = (with(0xA2), with(0xA4));
    let leaves = MODIFIERS.contains(&main)
        || alt && matches!(main, 0x09 | 0x1B | 0x20 | 0x73)
        || ctrl && (main == 0x1B || alt)
        || matches!(main, 0x14 | 0xAD..=0xAF);
    if leaves {
        return Err(format!("{text} acts on Windows, not on the app, so it is off limits."));
    }
    codes.push(main);
    Ok(codes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_user_stops_the_agent() {
        assert_eq!(seen(WM_KEYDOWN, 0x1B, 0, (0, 0)), Some(Seen::Escape));
        assert_eq!(seen(WM_KEYDOWN, 0x1B, TAG, (0, 0)), None);
        assert_eq!(seen(WM_KEYDOWN, 0x41, 0, (0, 0)), Some(Seen::Touch));
        assert_eq!(seen(WM_LBUTTONDOWN, 0, TAG, (3, 4)), None);
        assert_eq!(seen(WM_MOUSEMOVE, 0, 0, (3, 4)), Some(Seen::Move(3, 4)));
        // Letting go of a key is not a new action.
        assert_eq!(seen(0x0101, 0x1B, 0, (0, 0)), None);
    }

    #[test]
    fn combinations_stay_inside_the_app() {
        assert_eq!(combination("Ctrl+S").unwrap(), [0xA2, 0x53]);
        assert_eq!(combination("ctrl + shift + end").unwrap(), [0xA2, 0xA0, 0x23]);
        assert_eq!(combination("delete").unwrap(), [0x2E]);
        assert_eq!(combination("backspace").unwrap(), [0x08]);
        for keys in [
            "win+r", "alt+f4", "alt+tab", "ctrl+esc", "ctrl+alt+delete", "ctrl+shift+esc", "alt+space", "win", "shift",
            "capslock", "volumeup", "ctrl+", "hyper+a", "",
        ] {
            assert!(combination(keys).is_err(), "{keys}");
        }
    }

    #[test]
    fn places_map_to_the_whole_desktop() {
        let desk = [-1920, 0, 3840, 1080];
        for (x, y) in [(-1920, 0), (0, 540), (1919, 1079), (-7, 13)] {
            let (dx, dy) = absolute(x, y, desk);
            // How Windows turns it back into a pixel.
            let back = (dx as i64 * 3840 / 65536 - 1920, dy as i64 * 1080 / 65536);
            assert_eq!(back, (i64::from(x), i64::from(y)));
        }
    }

    #[test]
    fn the_banner_fits_its_screen() {
        let [x, y, w, h] = place([1920, 0, 3840, 1080], 1.5, 70);
        assert!(x > 1920 && x + w < 3840 && y > 0 && h == 60);
        let [x, _, w, _] = place([0, 0, 800, 600], 2., 90);
        assert!(x >= 0 && x + w <= 800);
    }

    #[test]
    fn programs_that_run_what_is_typed_get_no_keyboard() {
        assert!(no_input("explorer") && no_input("code"));
        assert!(!no_input("notepad"));
    }
}
