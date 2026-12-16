//! WebSocket client for Devin Cloud (`/acp/live`, voice calls): WinHTTP on Windows,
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

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Context;
    use serde_json::json;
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


