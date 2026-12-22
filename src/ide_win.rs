//! Windows native child-window host for RSCode (Win32 SetParent + Job Object lifecycle).
use crate::ui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::c_void,
    os::windows::io::AsRawHandle,
    path::Path,
    process::{Child, Command},
    time::{Duration, Instant},
};

type HWND = isize;
type HANDLE = isize;
type BOOL = i32;
type DWORD = u32;
type UINT = u32;
type WPARAM = usize;
type LPARAM = isize;
type LongPtr = isize;

const GWL_STYLE: i32 = -16;
const GWL_EXSTYLE: i32 = -20;
const GW_OWNER: UINT = 4;
const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const WM_CLOSE: UINT = 0x0010;
const SWP_NOZORDER: UINT = 0x0004;
const SWP_NOACTIVATE: UINT = 0x0010;
const SWP_FRAMECHANGED: UINT = 0x0020;
const SWP_SHOWWINDOW: UINT = 0x0040;

const WS_POPUP: u32 = 0x8000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const RSCODE_TITLEBAR_LOGICAL_PX: f32 = 30.0;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;

const WS_EX_DLGMODALFRAME: u32 = 0x0000_0001;
const WS_EX_WINDOWEDGE: u32 = 0x0000_0100;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
const WS_EX_APPWINDOW: u32 = 0x0004_0000;

const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

#[repr(C)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[repr(C)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        dw_ex_style: DWORD,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: DWORD,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        hwnd_parent: HWND,
        h_menu: HANDLE,
        h_instance: HANDLE,
        lp_param: *const c_void,
    ) -> HWND;
    fn DestroyWindow(hwnd: HWND) -> BOOL;
    fn EnumWindows(
        lp_enum_func: extern "system" fn(HWND, LPARAM) -> BOOL,
        lparam: LPARAM,
    ) -> BOOL;
    fn GetWindowThreadProcessId(hwnd: HWND, lpdw_process_id: *mut DWORD) -> DWORD;
    fn IsWindow(hwnd: HWND) -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn GetWindow(hwnd: HWND, u_cmd: UINT) -> HWND;
    fn GetWindowRect(hwnd: HWND, lp_rect: *mut WinRect) -> BOOL;
    fn GetWindowLongPtrW(hwnd: HWND, n_index: i32) -> LongPtr;
    fn SetWindowLongPtrW(hwnd: HWND, n_index: i32, dw_new_long: LongPtr) -> LongPtr;
    fn SetParent(hwnd_child: HWND, hwnd_new_parent: HWND) -> HWND;
    fn SetWindowPos(
        hwnd: HWND,
        hwnd_insert_after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: UINT,
    ) -> BOOL;
    fn ShowWindow(hwnd: HWND, n_cmd_show: i32) -> BOOL;
    fn SetWindowRgn(hwnd: HWND, region: HANDLE, redraw: BOOL) -> i32;
    fn GetForegroundWindow() -> HWND;
    fn SetFocus(hwnd: HWND) -> HWND;
    fn PostMessageW(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> HANDLE;
    fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> HANDLE;
    fn CombineRgn(dest: HANDLE, a: HANDLE, b: HANDLE, mode: i32) -> i32;
    fn DeleteObject(object: HANDLE) -> BOOL;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(lp_job_attributes: *const c_void, lp_name: *const u16) -> HANDLE;
    fn SetInformationJobObject(
        h_job: HANDLE,
        job_object_information_class: u32,
        lp_job_object_information: *const c_void,
        cb_job_object_information_length: DWORD,
    ) -> BOOL;
    fn AssignProcessToJobObject(h_job: HANDLE, h_process: HANDLE) -> BOOL;
    fn CloseHandle(h_object: HANDLE) -> BOOL;
}

struct FindCtx {
    pid: DWORD,
    found: HWND,
}

extern "system" fn enum_find_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let ctx = &mut *(lparam as *mut FindCtx);
        let mut pid: DWORD = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != ctx.pid {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || GetWindow(hwnd, GW_OWNER) != 0 {
            return 1;
        }
        let mut r = WinRect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut r) == 0 || (r.right - r.left) < 100 || (r.bottom - r.top) < 100
        {
            return 1;
        }
        ctx.found = hwnd;
        0
    }
}

fn find_top_window(pid: DWORD) -> Option<HWND> {
    let mut ctx = FindCtx { pid, found: 0 };
    unsafe {
        EnumWindows(enum_find_window, &mut ctx as *mut FindCtx as LPARAM);
    }
    (ctx.found != 0).then_some(ctx.found)
}

fn create_kill_job() -> HANDLE {
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job == 0 {
            return 0;
        }
        let mut info: JobObjectExtendedLimitInformation = std::mem::zeroed();
        info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
            &info as *const _ as *const c_void,
            std::mem::size_of::<JobObjectExtendedLimitInformation>() as DWORD,
        );
        job
    }
}

pub struct Host {
    child: Option<Child>,
    job: HANDLE,
    clip_hwnd: Option<HWND>,
    child_hwnd: Option<HWND>,
    parent_hwnd: HWND,
    visible: bool,
    last_bounds: Option<(i32, i32, i32, i32, i32)>,
    launched_at: Option<Instant>,
    /// Window size and openings last applied, in pixels.
    holes: (i32, i32, Vec<[i32; 4]>),
}

impl Default for Host {
    fn default() -> Self {
        Self {
            child: None,
            job: 0,
            clip_hwnd: None,
            child_hwnd: None,
            parent_hwnd: 0,
            visible: false,
            last_bounds: None,
            launched_at: None,
            holes: Default::default(),
        }
    }
}

impl Host {
    pub fn is_running(&mut self) -> bool {
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(Some(_)) => {
                    self.child = None;
                    self.child_hwnd = None;
                    self.visible = false;
                    self.last_bounds = None;
                    false
                }
                _ => true,
            }
        } else {
            false
        }
    }

    pub fn launch(
        &mut self,
        bin: &Path,
        user_data: &Path,
        extensions_dir: &Path,
        folder: &Path,
        bridge_port: u16,
        bridge_token: &str,
    ) -> Result<(), String> {
        self.stop();
        let mut cmd = Command::new(bin);
        cmd.arg("--user-data-dir")
            .arg(user_data)
            .arg("--extensions-dir")
            .arg(extensions_dir)
            .arg("--reuse-window")
            .arg(folder)
            .env("GPUI_DISABLE_DIRECT_COMPOSITION", "true")
            .env("REVIN_BRIDGE_PORT", bridge_port.to_string())
            .env("REVIN_BRIDGE_TOKEN", bridge_token);
        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start Devin IDE: {e}"))?;
        let job = create_kill_job();
        if job != 0 {
            unsafe {
                AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE);
            }
        }
        self.job = job;
        self.child = Some(child);
        self.child_hwnd = None;
        self.visible = false;
        self.last_bounds = None;
        self.launched_at = Some(Instant::now());
        Ok(())
    }

    pub fn sync_bounds(&mut self, frame: &gpui_kit::Window, ctx: &ui::Context, rect: ui::Rect) {
        let parent = match HasWindowHandle::window_handle(frame) {
            Ok(handle) => match handle.as_raw() {
                RawWindowHandle::Win32(w) => w.hwnd.get() as HWND,
                _ => 0,
            },
            Err(_) => 0,
        };
        if parent == 0 {
            return;
        }
        self.parent_hwnd = parent;

        if self.child_hwnd.is_some_and(|h| unsafe { IsWindow(h) == 0 }) {
            self.child_hwnd = None;
            self.last_bounds = None;
        }
        if self.clip_hwnd.is_some_and(|h| unsafe { IsWindow(h) == 0 }) {
            self.clip_hwnd = None;
            self.last_bounds = None;
        }

        let ppp = ctx.pixels_per_point();
        let x = (rect.left() * ppp).round() as i32;
        let y = (rect.top() * ppp).round() as i32;
        let w = (rect.width() * ppp).round().max(1.) as i32;
        let h = (rect.height() * ppp).round().max(1.) as i32;
        let crop = (RSCODE_TITLEBAR_LOGICAL_PX * ppp).round() as i32;

        if self.child_hwnd.is_none() {
            if let Some(child) = &self.child {
                if let Some(hwnd) = find_top_window(child.id()) {
                    unsafe {
                        let parent_style = GetWindowLongPtrW(parent, GWL_STYLE) as u32;
                        if parent_style & WS_CLIPCHILDREN == 0 {
                            SetWindowLongPtrW(
                                parent,
                                GWL_STYLE,
                                (parent_style | WS_CLIPCHILDREN) as LongPtr,
                            );
                        }
                        let class: Vec<u16> = "STATIC".encode_utf16().chain(std::iter::once(0)).collect();
                        let title: [u16; 1] = [0];
                        let clip = CreateWindowExW(
                            0,
                            class.as_ptr(),
                            title.as_ptr(),
                            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                            x,
                            y,
                            w,
                            h,
                            parent,
                            0,
                            0,
                            std::ptr::null(),
                        );
                        let host_parent = if clip != 0 { clip } else { parent };
                        if clip != 0 {
                            self.clip_hwnd = Some(clip);
                        }
                        let style = (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32)
                            & !(WS_POPUP
                                | WS_CAPTION
                                | WS_THICKFRAME
                                | WS_SYSMENU
                                | WS_MINIMIZEBOX
                                | WS_MAXIMIZEBOX)
                            | WS_CHILD
                            | WS_CLIPSIBLINGS
                            | WS_CLIPCHILDREN;
                        SetWindowLongPtrW(hwnd, GWL_STYLE, style as LongPtr);
                        let ex = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32)
                            & !(WS_EX_APPWINDOW
                                | WS_EX_WINDOWEDGE
                                | WS_EX_DLGMODALFRAME
                                | WS_EX_CLIENTEDGE);
                        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as LongPtr);
                        SetParent(hwnd, host_parent);
                        let (cx, cy, cw, ch) = if clip != 0 {
                            (0, -crop, w, h + crop)
                        } else {
                            (x, y, w, h)
                        };
                        SetWindowPos(
                            hwnd,
                            0,
                            cx,
                            cy,
                            cw,
                            ch,
                            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                        );
                    }
                    self.child_hwnd = Some(hwnd);
                    self.visible = true;
                    self.last_bounds = Some((x, y, w, h, crop));
                } else if self
                    .launched_at
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(20))
                {
                    ctx.request_repaint_after(Duration::from_millis(60));
                }
            }
            return;
        }

        if let Some(hwnd) = self.child_hwnd
            && self.last_bounds != Some((x, y, w, h, crop))
        {
            unsafe {
                if let Some(clip) = self.clip_hwnd {
                    SetWindowPos(clip, 0, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                    SetWindowPos(hwnd, 0, 0, -crop, w, h + crop, SWP_NOZORDER | SWP_NOACTIVATE);
                } else {
                    SetWindowPos(hwnd, 0, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
            self.last_bounds = Some((x, y, w, h, crop));
        }
    }

    /// Leave openings where menus of the app overlap the IDE.
    pub fn cut_out(&mut self, menus: &[ui::Rect], scale: f32) {
        let (Some(clip), Some((_, _, w, h, _))) = (self.clip_hwnd, self.last_bounds) else {
            self.holes = Default::default();
            return;
        };
        let holes: Vec<[i32; 4]> = menus
            .iter()
            .map(|r| {
                [r.left(), r.top(), r.right(), r.bottom()].map(|v| (v * scale).round() as i32)
            })
            .collect();
        if holes.is_empty() && self.holes.2.is_empty() {
            return;
        }
        let wanted = (w, h, holes);
        if wanted == self.holes {
            return;
        }
        const RGN_DIFF: i32 = 4;
        let round = (20. * scale) as i32;
        // SAFETY: the window takes ownership of `region`; the other regions are deleted here.
        unsafe {
            if wanted.2.is_empty() {
                SetWindowRgn(clip, 0, 1);
            } else {
                let region = CreateRectRgn(0, 0, w, h);
                for &[x1, y1, x2, y2] in &wanted.2 {
                    let hole = CreateRoundRectRgn(x1, y1, x2 + 1, y2 + 1, round, round);
                    CombineRgn(region, region, hole, RGN_DIFF);
                    DeleteObject(hole);
                }
                SetWindowRgn(clip, region, 1);
            }
        }
        self.holes = wanted;
    }

    pub fn set_visible(&mut self, visible: bool) {
        if visible == self.visible {
            return;
        }
        let target = self.clip_hwnd.or(self.child_hwnd);
        if let Some(hwnd) = target {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
                    if !visible
                        && self.parent_hwnd != 0
                        && GetForegroundWindow() == self.parent_hwnd
                    {
                        SetFocus(self.parent_hwnd);
                    }
                }
            }
            self.visible = visible;
        }
    }

    pub fn stop(&mut self) {
        if let Some(hwnd) = self.child_hwnd.take() {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
        }
        if let Some(clip) = self.clip_hwnd.take() {
            unsafe {
                if IsWindow(clip) != 0 {
                    DestroyWindow(clip);
                }
            }
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if self.job != 0 {
            unsafe {
                CloseHandle(self.job);
            }
            self.job = 0;
        }
        self.visible = false;
        self.last_bounds = None;
        self.launched_at = None;
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop();
    }
}
