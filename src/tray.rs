//! An otter in the notification area. It types while agents work, asks when one needs the user, and
//! brings the window back. The icon lives on its own thread with a hidden window.
use super::*;

/// What the icon shows. The sessions are listed in its menu.
#[derive(Clone, Default, PartialEq)]
struct State {
    mood: usize,
    tip: String,
    sessions: Vec<(u64, String)>,
}

#[cfg_attr(not(windows), allow(dead_code))]
enum Event {
    Open,
    Session(u64),
    New,
    Quit,
}

#[derive(Default)]
pub struct Tray {
    #[cfg(windows)]
    icon: Option<win::Icon>,
    quitting: bool,
}

/// Remembers the main window, which the icon shows and hides.
pub(super) fn set_window(_window: isize) {
    #[cfg(windows)]
    win::WINDOW.store(_window, std::sync::atomic::Ordering::Relaxed);
}

impl App {
    fn tray_state(&self) -> State {
        let chats = || std::iter::once(&self.chat).chain(self.background.iter().map(|tab| &tab.chat));
        let asking: Vec<_> = chats().filter(|chat| !chat.permissions.is_empty()).collect();
        let working: Vec<_> = chats().filter(|chat| chat.waiting && chat.permissions.is_empty()).collect();
        let (mood, tip) = match (asking.len(), working.len()) {
            (0, 0) => (0, "Revin is on guard".to_owned()),
            (0, 1) => (1, format!("Working: {}", short(&working[0].title, 60))),
            (0, n) => (1, format!("{n} agents are working")),
            (1, _) => (2, format!("Needs you: {}", short(&asking[0].title, 60))),
            (n, _) => (2, format!("{n} sessions need you")),
        };
        let name = |chat: &agent::Chat, note: &str| (chat.tab_id, format!("{} ({note})", short(&chat.title, 44)));
        let sessions = asking.iter().map(|chat| name(chat, "needs you"));
        let sessions = sessions.chain(working.iter().map(|chat| name(chat, "working"))).take(8).collect();
        State { mood, tip, sessions }
    }

    pub(crate) fn poll_tray(&mut self) {
        #[cfg(windows)]
        {
            if !self.prefs.desktop.tray_icon || setup::requested() {
                self.desktop.tray.icon = None;
                return;
            }
            let state = self.tray_state();
            let ctx = self.ctx.clone();
            let icon = self.desktop.tray.icon.get_or_insert_with(|| win::Icon::start(ctx));
            icon.show(state);
            let events: Vec<Event> = icon.events.try_iter().collect();
            for event in events {
                match event {
                    Event::Open => {}
                    Event::Session(id) => {
                        if let Some(index) = self.background_index(Some(id)) {
                            self.activate_tab(index);
                        } else {
                            self.goto_view(View::Sessions);
                        }
                    }
                    Event::New => self.open_new(),
                    Event::Quit => {
                        self.desktop.tray.quitting = true;
                        self.ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            }
        }
    }

    /// Closing the window leaves the otter on guard when the user wants that. Returns whether it did.
    pub(crate) fn close_to_tray(&mut self) -> bool {
        let closing = self.ctx.input(|i| i.viewport().close_requested());
        let tray = &mut self.desktop.tray;
        // A quit that is called off, because of unsaved files, does not count for the next time.
        let quitting = tray.quitting && closing;
        tray.quitting &= !closing;
        #[cfg(windows)]
        if closing && !quitting && self.prefs.desktop.close_to_tray && self.desktop.tray.icon.is_some() {
            self.ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            win::hide();
            return true;
        }
        let _ = quitting;
        false
    }
}

#[cfg(windows)]
mod win {
    use super::{Event, State};
    use crate::{mascot, ui::Context};
    use std::{
        cell::RefCell,
        sync::{
            Arc, Mutex,
            atomic::{AtomicIsize, Ordering},
            mpsc::{self, Receiver, Sender},
        },
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
            WindowsAndMessaging::*,
        },
    };

    pub static WINDOW: AtomicIsize = AtomicIsize::new(0);
    const CALL: u32 = WM_APP + 1;
    const CHANGED: u32 = WM_APP + 2;
    const FRAMES: usize = 4;
    const OPEN: usize = 1;
    const NEW: usize = 2;
    const QUIT: usize = 3;
    const FIRST: usize = 100;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn window() -> HWND {
        WINDOW.load(Ordering::Relaxed) as HWND
    }

    pub fn hide() {
        unsafe { ShowWindow(window(), SW_HIDE) };
    }

    fn bring_back() {
        let window = window();
        unsafe {
            ShowWindow(window, if IsIconic(window) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(window);
        }
    }

    pub struct Icon {
        pub events: Receiver<Event>,
        state: Arc<Mutex<State>>,
        /// The hidden window of the icon, once it exists.
        host: Arc<AtomicIsize>,
        shown: State,
    }

    impl Icon {
        pub fn start(ctx: Context) -> Self {
            let (tx, events) = mpsc::channel();
            let (state, host) = (Arc::new(Mutex::new(State::default())), Arc::new(AtomicIsize::new(0)));
            let (theirs, place) = (state.clone(), host.clone());
            std::thread::spawn(move || run(theirs, &place, tx, ctx));
            Self { events, state, host, shown: State::default() }
        }

        pub fn show(&mut self, state: State) {
            let host = self.host.load(Ordering::Acquire);
            if host != 0 && self.shown != state {
                *self.state.lock().unwrap() = state.clone();
                self.shown = state;
                unsafe { PostMessageW(host as HWND, CHANGED, 0, 0) };
            }
        }
    }

    impl Drop for Icon {
        fn drop(&mut self) {
            let host = self.host.load(Ordering::Acquire);
            if host != 0 {
                unsafe { PostMessageW(host as HWND, WM_CLOSE, 0, 0) };
            }
        }
    }

    struct Host {
        state: Arc<Mutex<State>>,
        tx: Sender<Event>,
        ctx: Context,
        icons: Vec<[HICON; FRAMES]>,
        frame: usize,
        mood: usize,
        /// The taskbar says this when it starts again and has lost its icons.
        restarted: u32,
    }

    thread_local! {
        static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    }

    fn picture(mood: usize, frame: usize) -> HICON {
        let image = mascot::badge(mood, frame);
        let mut pixels = image.clone().into_raw();
        pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let (w, h) = (image.width(), image.height());
        let mask = vec![0_u8; (w * h) as usize];
        unsafe { CreateIcon(std::ptr::null_mut(), w as i32, h as i32, 1, 32, mask.as_ptr(), pixels.as_ptr()) }
    }

    impl Host {
        fn tell(&self, host: HWND, action: u32) {
            let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
            data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = host;
            data.uID = 1;
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = CALL;
            data.hIcon = self.icons[self.mood][self.frame];
            let tip = wide(&self.state.lock().unwrap().tip);
            for (to, from) in data.szTip.iter_mut().take(127).zip(tip) {
                *to = from;
            }
            unsafe { Shell_NotifyIconW(action, &data) };
        }
    }

    fn send(event: Event) {
        HOST.with_borrow(|host| {
            if let Some(host) = host {
                let _ = host.tx.send(event);
                host.ctx.request_repaint();
            }
        });
    }

    fn menu(host: HWND) {
        let sessions = HOST.with_borrow(|h| h.as_ref().map(|h| h.state.lock().unwrap().sessions.clone())).unwrap_or_default();
        // While the menu is open other messages arrive here, so nothing may stay borrowed.
        let picked = unsafe {
            let menu = CreatePopupMenu();
            for (i, (_, name)) in sessions.iter().enumerate() {
                AppendMenuW(menu, MF_STRING, FIRST + i, wide(&name.replace('&', "&&")).as_ptr());
            }
            if !sessions.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
            for (id, name) in [(OPEN, "Open Revin"), (NEW, "New session")] {
                AppendMenuW(menu, MF_STRING, id, wide(name).as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, QUIT, wide("Quit Revin").as_ptr());
            SetMenuDefaultItem(menu, OPEN as u32, 0);
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            // Without this the menu stays open after a click elsewhere.
            SetForegroundWindow(host);
            let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, host, std::ptr::null());
            DestroyMenu(menu);
            picked as usize
        };
        let event = match picked {
            OPEN => Event::Open,
            NEW => Event::New,
            QUIT => Event::Quit,
            other => match other.checked_sub(FIRST).and_then(|i| sessions.get(i)) {
                Some((id, _)) => Event::Session(*id),
                None => return,
            },
        };
        bring_back();
        send(event);
    }

    unsafe extern "system" fn handle(host: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match message {
            CALL => match l as u32 {
                WM_LBUTTONUP => {
                    bring_back();
                    send(Event::Open);
                }
                WM_RBUTTONUP => menu(host),
                _ => {}
            },
            CHANGED | WM_TIMER => HOST.with_borrow_mut(|h| {
                if let Some(h) = h {
                    let mood = h.state.lock().unwrap().mood;
                    h.frame = if mood == h.mood && message == WM_TIMER { (h.frame + 1) % FRAMES } else { h.frame };
                    if mood != h.mood || message == CHANGED {
                        h.mood = mood;
                        // A calm otter sits still and costs nothing.
                        unsafe {
                            if mood == 0 {
                                KillTimer(host, 1);
                            } else {
                                SetTimer(host, 1, 420, None);
                            }
                        }
                    }
                    h.tell(host, NIM_MODIFY);
                }
            }),
            WM_CLOSE => unsafe {
                HOST.with_borrow(|h| h.as_ref().map(|h| h.tell(host, NIM_DELETE)));
                DestroyWindow(host);
            },
            WM_DESTROY => unsafe { PostQuitMessage(0) },
            _ => {
                let again = HOST.try_with(|h| h.try_borrow().is_ok_and(|h| h.as_ref().is_some_and(|h| h.restarted == message)));
                if again.unwrap_or(false) {
                    HOST.with_borrow(|h| h.as_ref().map(|h| h.tell(host, NIM_ADD)));
                }
                return unsafe { DefWindowProcW(host, message, w, l) };
            }
        }
        0
    }

    fn run(state: Arc<Mutex<State>>, place: &AtomicIsize, tx: Sender<Event>, ctx: Context) {
        let class = wide("RevinTray");
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(handle);
            kind.hInstance = module;
            kind.lpszClassName = class.as_ptr();
            RegisterClassW(&kind);
            let none = std::ptr::null_mut();
            let host = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, none, none, module, std::ptr::null());
            if host.is_null() {
                return;
            }
            let icons = (0..3).map(|mood| std::array::from_fn(|frame| picture(mood, frame))).collect();
            let restarted = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            state.lock().unwrap().tip = "Revin".into();
            HOST.set(Some(Host { state, tx, ctx, icons, frame: 0, mood: 0, restarted }));
            HOST.with_borrow(|h| h.as_ref().map(|h| h.tell(host, NIM_ADD)));
            place.store(host as isize, Ordering::Release);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, none, 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            for icon in HOST.take().into_iter().flat_map(|h| h.icons).flatten() {
                DestroyIcon(icon);
            }
        }
    }
}
