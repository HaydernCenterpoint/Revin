//! WebSocket client for Devin Cloud (`/acp/live`): WinHTTP on Windows,
//! tungstenite over native TLS on macOS and Linux. Both expose the same `WsTransport`.
#[cfg(not(windows))]
#[path = "ws_unix.rs"]
mod imp;
#[cfg(windows)]
#[path = "ws_win.rs"]
mod imp;

pub use imp::WsTransport;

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

const HOST: &str = "api.devin.ai";
const PATH: &str = "/acp/live";
