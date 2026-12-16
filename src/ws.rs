use eframe::egui::Context;
use serde_json::{Value, json};
use std::{
    ffi::{c_char, c_void},
    io,
    ptr::null_mut,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

type HInternet = *mut c_void;
type HModule = *mut c_void;
type Dword = u32;
type Bool = i32;

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: Dword = 4;
const WINHTTP_FLAG_SECURE: Dword = 0x0080_0000;
const WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET: Dword = 114;
const WINHTTP_ADDREQ_FLAG_ADD: Dword = 0x2000_0000;
const WINHTTP_ADDREQ_FLAG_REPLACE: Dword = 0x8000_0000;

const WS_UTF8_MESSAGE: Dword = 2;
const WS_UTF8_FRAGMENT: Dword = 3;
const WS_CLOSE: Dword = 4;
const WS_SUCCESS_CLOSE_STATUS: u16 = 1000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const c_char) -> HModule;
    fn GetProcAddress(module: HModule, name: *const c_char) -> *const c_void;
    fn GetLastError() -> Dword;
}

struct WinHttpApi {
    open: unsafe extern "system" fn(*const u16, Dword, *const u16, *const u16, Dword) -> HInternet,
    connect: unsafe extern "system" fn(HInternet, *const u16, u16, Dword) -> HInternet,
    open_request: unsafe extern "system" fn(
        HInternet,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        *const *const u16,
        Dword,
    ) -> HInternet,
    set_option: unsafe extern "system" fn(HInternet, Dword, *const c_void, Dword) -> Bool,
    add_headers: unsafe extern "system" fn(HInternet, *const u16, Dword, Dword) -> Bool,
    send_request:
        unsafe extern "system" fn(HInternet, *const u16, Dword, *const c_void, Dword, Dword, usize) -> Bool,
    receive_response: unsafe extern "system" fn(HInternet, *mut c_void) -> Bool,
    complete_upgrade: unsafe extern "system" fn(HInternet, usize) -> HInternet,
    ws_send: unsafe extern "system" fn(HInternet, Dword, *const c_void, Dword) -> Dword,
    ws_receive:
        unsafe extern "system" fn(HInternet, *mut c_void, Dword, *mut Dword, *mut Dword) -> Dword,
    ws_close: unsafe extern "system" fn(HInternet, u16, *const c_void, Dword) -> Dword,
    ws_close_status: unsafe extern "system" fn(HInternet, *mut u16, *mut c_void, Dword, *mut Dword) -> Dword,
    close_handle: unsafe extern "system" fn(HInternet) -> Bool,
}

unsafe impl Sync for WinHttpApi {}
unsafe impl Send for WinHttpApi {}

fn api() -> io::Result<&'static WinHttpApi> {
    static API: OnceLock<Result<WinHttpApi, String>> = OnceLock::new();
    let res = API.get_or_init(|| unsafe {
        let h = LoadLibraryA(c"winhttp.dll".as_ptr());
        if h.is_null() {
            return Err("Could not load winhttp.dll".into());
        }
        macro_rules! load {
            ($sym:literal) => {{
                let p = GetProcAddress(h, concat!($sym, "\0").as_ptr() as *const c_char);
                if p.is_null() {
                    return Err(format!("Missing winhttp symbol: {}", $sym));
                }
                std::mem::transmute(p)
            }};
        }
        Ok(WinHttpApi {
            open: load!("WinHttpOpen"),
            connect: load!("WinHttpConnect"),
            open_request: load!("WinHttpOpenRequest"),
            set_option: load!("WinHttpSetOption"),
            add_headers: load!("WinHttpAddRequestHeaders"),
            send_request: load!("WinHttpSendRequest"),
            receive_response: load!("WinHttpReceiveResponse"),
            complete_upgrade: load!("WinHttpWebSocketCompleteUpgrade"),
            ws_send: load!("WinHttpWebSocketSend"),
            ws_receive: load!("WinHttpWebSocketReceive"),
            ws_close: load!("WinHttpWebSocketClose"),
            ws_close_status: load!("WinHttpWebSocketQueryCloseStatus"),
            close_handle: load!("WinHttpCloseHandle"),
        })
    });
    res.as_ref().map_err(|e| io::Error::other(e.clone()))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn win_err(step: &str) -> io::Error {
    let code = unsafe { GetLastError() };
    io::Error::other(format!("WinHTTP {step} failed (error {code})"))
}

struct HandleBox(usize);

impl HandleBox {
    fn as_ptr(&self) -> HInternet {
        self.0 as HInternet
    }
}

/// Close code and reason the server sent, e.g. "1008 Voice mode is not enabled".
fn close_status(a: &WinHttpApi, ws: HInternet) -> Option<String> {
    let mut code: u16 = 0;
    let mut reason = [0u8; 123];
    let mut len: Dword = 0;
    let rc = unsafe {
        (a.ws_close_status)(ws, &mut code, reason.as_mut_ptr() as *mut c_void, reason.len() as Dword, &mut len)
    };
    (rc == 0 && code != 0).then(|| {
        let text = String::from_utf8_lossy(&reason[..len as usize]).to_string();
        format!("{code} {text}").trim().to_string()
    })
}

pub struct WsTransport {
    send: Sender<Value>,
    pub events: Receiver<io::Result<Value>>,
    closed: Arc<AtomicBool>,
    ws_handle: usize,
    conn_handle: usize,
    sess_handle: usize,
}

impl Drop for WsTransport {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Ok(a) = api() {
            unsafe {
                if self.ws_handle != 0 {
                    let _ = (a.ws_close)(
                        self.ws_handle as HInternet,
                        WS_SUCCESS_CLOSE_STATUS,
                        null_mut(),
                        0,
                    );
                    let _ = (a.close_handle)(self.ws_handle as HInternet);
                }
                if self.conn_handle != 0 {
                    let _ = (a.close_handle)(self.conn_handle as HInternet);
                }
                if self.sess_handle != 0 {
                    let _ = (a.close_handle)(self.sess_handle as HInternet);
                }
            }
        }
    }
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl WsTransport {
    pub fn connect(ctx: Context, host: &str, path: &str, origin: &str) -> io::Result<Self> {
        let a = api()?;
        let ua = wide("DevinRust/0.2");
        let host_w = wide(host);
        let path_w = wide(path);
        let get_w = wide("GET");
        let origin_hdr = wide(&format!("Origin: {origin}\r\n"));

        let (sess, conn, ws) = unsafe {
            let sess = (a.open)(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null_mut(),
                null_mut(),
                0,
            );
            if sess.is_null() {
                return Err(win_err("WinHttpOpen"));
            }
            let conn = (a.connect)(sess, host_w.as_ptr(), 443, 0);
            if conn.is_null() {
                let err = win_err("WinHttpConnect");
                let _ = (a.close_handle)(sess);
                return Err(err);
            }
            let req = (a.open_request)(
                conn,
                get_w.as_ptr(),
                path_w.as_ptr(),
                null_mut(),
                null_mut(),
                null_mut(),
                WINHTTP_FLAG_SECURE,
            );
            if req.is_null() {
                let err = win_err("WinHttpOpenRequest");
                let _ = (a.close_handle)(conn);
                let _ = (a.close_handle)(sess);
                return Err(err);
            }
            if (a.set_option)(req, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, null_mut(), 0) == 0 {
                let err = win_err("WinHttpSetOption(WebSocket)");
                let _ = (a.close_handle)(req);
                let _ = (a.close_handle)(conn);
                let _ = (a.close_handle)(sess);
                return Err(err);
            }
            let _ = (a.add_headers)(
                req,
                origin_hdr.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
            if (a.send_request)(req, null_mut(), 0, null_mut(), 0, 0, 0) == 0 {
                let err = win_err("WinHttpSendRequest");
                let _ = (a.close_handle)(req);
                let _ = (a.close_handle)(conn);
                let _ = (a.close_handle)(sess);
                return Err(err);
            }
            if (a.receive_response)(req, null_mut()) == 0 {
                let err = win_err("WinHttpReceiveResponse");
                let _ = (a.close_handle)(req);
                let _ = (a.close_handle)(conn);
                let _ = (a.close_handle)(sess);
                return Err(err);
            }
            let ws = (a.complete_upgrade)(req, 0);
            let _ = (a.close_handle)(req);
            if ws.is_null() {
                let err = win_err("WinHttpWebSocketCompleteUpgrade");
                let _ = (a.close_handle)(conn);
                let _ = (a.close_handle)(sess);
                return Err(err);
            }
            (sess as usize, conn as usize, ws as usize)
        };

        let closed = Arc::new(AtomicBool::new(false));
        let (send, rx) = mpsc::channel::<Value>();
        let (tx, events) = mpsc::channel();

        // Writer thread
        let ws_w = HandleBox(ws);
        let closed_w = closed.clone();
        let err_tx = tx.clone();
        let wake_w = ctx.clone();
        thread::spawn(move || {
            let Ok(a) = api() else {
                return;
            };
            for msg in rx {
                if closed_w.load(Ordering::SeqCst) {
                    break;
                }
                let payload = msg.to_string();
                let rc = unsafe {
                    (a.ws_send)(
                        ws_w.as_ptr(),
                        WS_UTF8_MESSAGE,
                        payload.as_ptr() as *const c_void,
                        payload.len() as Dword,
                    )
                };
                if rc != 0 && !closed_w.load(Ordering::SeqCst) {
                    let _ = err_tx.send(Err(io::Error::other(format!(
                        "Cloud WebSocket send failed (error {rc})"
                    ))));
                    wake_w.request_repaint();
                    break;
                }
            }
        });

        // Reader thread
        let ws_r = HandleBox(ws);
        let closed_r = closed.clone();
        thread::spawn(move || {
            let Ok(a) = api() else {
                return;
            };
            let mut chunk = vec![0u8; 65_536];
            let mut msg_buf = Vec::new();
            loop {
                let mut read: Dword = 0;
                let mut buf_type: Dword = 0;
                let rc = unsafe {
                    (a.ws_receive)(
                        ws_r.as_ptr(),
                        chunk.as_mut_ptr() as *mut c_void,
                        chunk.len() as Dword,
                        &mut read,
                        &mut buf_type,
                    )
                };
                if rc != 0 {
                    if !closed_r.load(Ordering::SeqCst) {
                        let detail = close_status(a, ws_r.as_ptr()).unwrap_or(format!("error {rc}"));
                        let _ = tx.send(Err(io::Error::other(format!(
                            "Devin Cloud WebSocket disconnected ({detail})"
                        ))));
                        ctx.request_repaint();
                    }
                    break;
                }
                if buf_type == WS_CLOSE {
                    if !closed_r.load(Ordering::SeqCst) {
                        let detail = close_status(a, ws_r.as_ptr()).unwrap_or_default();
                        let _ = tx.send(Err(io::Error::other(format!(
                            "Devin Cloud WebSocket closed by server. {detail}"
                        ))));
                        ctx.request_repaint();
                    }
                    break;
                }
                msg_buf.extend_from_slice(&chunk[..read as usize]);
                if buf_type == WS_UTF8_FRAGMENT {
                    continue;
                }
                if buf_type == WS_UTF8_MESSAGE {
                    let parsed = serde_json::from_slice::<Value>(&msg_buf)
                        .map_err(io::Error::other);
                    msg_buf.clear();
                    if tx.send(parsed).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                } else {
                    msg_buf.clear();
                }
            }
        });

        Ok(Self {
            send,
            events,
            closed,
            ws_handle: ws,
            conn_handle: conn,
            sess_handle: sess,
        })
    }

    pub fn send(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        self.send_raw(message);
    }

    /// Sends the message as-is, for non JSON-RPC sockets such as voice calls.
    pub fn send_raw(&self, message: Value) {
        let _ = self.send.send(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn percent_encodes_tokens_safely() {
        assert_eq!(percent_encode("devin-session-token$a+b/c=1"), "devin-session-token%24a%2Bb%2Fc%3D1");
    }

    #[test]
    #[ignore = "requires live Devin Cloud credentials"]
    fn live_cloud_ws_acp_handshake() {
        let creds = crate::cloud::Credentials::load().expect("credentials.toml");
        let tok = crate::cloud::exchange_devin_token(&creds).expect("token");
        let host = creds
            .devin_api_url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("api.devin.ai");
        let path = format!(
            "/acp/live?token={}&org_id={}",
            percent_encode(&tok),
            percent_encode(&creds.org_id)
        );
        let ws = WsTransport::connect(
            Context::default(),
            host,
            &path,
            &format!("https://{}", creds.devin_webapp_host),
        )
        .expect("WinHTTP WebSocket connect");
        ws.send(json!({
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "devin-rust", "version": "0.2.0" }
            }
        }));
        let init = ws
            .events
            .recv_timeout(Duration::from_secs(10))
            .expect("init timeout")
            .expect("init error");
        assert_eq!(init["id"], 1);
        assert!(init["result"]["_meta"]["cognition.ai/connectionId"].is_string());
    }
}

