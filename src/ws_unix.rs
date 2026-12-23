//! WebSocket client on tungstenite and native TLS (macOS, Linux).
use crate::ui::Context;
use serde_json::{Value, json};
use std::{
    io,
    net::TcpStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};
use tungstenite::{Connector, Message, client::IntoClientRequest, http::HeaderValue, stream::MaybeTlsStream};

pub struct WsTransport {
    send: Sender<Value>,
    pub events: Receiver<io::Result<Value>>,
    closed: Arc<AtomicBool>,
}

impl Drop for WsTransport {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

fn is_timeout(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(io) if matches!(io.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut))
}

fn upgrade_request(authorization: &str) -> io::Result<tungstenite::http::Request<()>> {
    let mut request = format!("wss://{}{}", super::HOST, super::PATH)
        .into_client_request().map_err(io::Error::other)?;
    let mut header = HeaderValue::from_str(authorization).map_err(io::Error::other)?;
    header.set_sensitive(true);
    request.headers_mut().insert("Authorization", header);
    Ok(request)
}

#[test]
fn authenticates_only_in_the_upgrade_header() {
    let request = upgrade_request("Bearer cog_example").unwrap();
    assert_eq!(request.uri(), "wss://api.devin.ai/acp/live");
    assert_eq!(request.headers()["Authorization"], "Bearer cog_example");
    assert!(request.headers()["Authorization"].is_sensitive());
    assert!(!request.headers().contains_key("Origin"));
}

impl WsTransport {
    pub fn connect(ctx: Context, authorization: &str) -> io::Result<Self> {
        let request = upgrade_request(authorization)?;
        let tcp = TcpStream::connect((super::HOST, 443))?;
        let tls = native_tls::TlsConnector::new().map_err(io::Error::other)?;
        let (mut socket, _) = tungstenite::client_tls_with_config(request, tcp, None, Some(Connector::NativeTls(tls)))
            .map_err(|e| io::Error::other(format!("Devin Cloud WebSocket handshake failed: {e}")))?;
        // A short read timeout lets one thread both read incoming frames and send queued ones.
        if let MaybeTlsStream::NativeTls(stream) = socket.get_mut() {
            stream.get_mut().set_read_timeout(Some(Duration::from_millis(40)))?;
        }

        let closed = Arc::new(AtomicBool::new(false));
        let (send, outgoing) = mpsc::channel::<Value>();
        let (tx, events) = mpsc::channel();
        let closed_thread = closed.clone();
        thread::spawn(move || {
            let report = |message: String| {
                if !closed_thread.load(Ordering::SeqCst) {
                    let _ = tx.send(Err(io::Error::other(message)));
                    ctx.request_repaint();
                }
            };
            let mut last_ping = std::time::Instant::now();
            loop {
                if closed_thread.load(Ordering::SeqCst) {
                    let _ = socket.close(None);
                    let _ = socket.flush();
                    break;
                }
                if last_ping.elapsed() >= Duration::from_secs(30) {
                    if socket.send(Message::Ping(Default::default())).is_err() {
                        report("Devin Cloud WebSocket ping failed".into());
                        break;
                    }
                    last_ping = std::time::Instant::now();
                }
                while let Ok(message) = outgoing.try_recv() {
                    if let Err(e) = socket.send(Message::text(message.to_string())) {
                        report(format!("Cloud WebSocket send failed ({e})"));
                        return;
                    }
                }
                match socket.read() {
                    Ok(Message::Text(text)) => {
                        let parsed = serde_json::from_str::<Value>(text.as_str()).map_err(io::Error::other);
                        if tx.send(parsed).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                    Ok(Message::Close(frame)) => {
                        let detail = frame.map(|f| format!("{} {}", u16::from(f.code), f.reason)).unwrap_or_default();
                        report(format!("Devin Cloud WebSocket closed by server. {detail}").trim().to_string());
                        break;
                    }
                    Ok(_) => {}
                    // Timeouts are the idle tick; flush any automatic pong replies.
                    Err(e) if is_timeout(&e) => {
                        let _ = socket.flush();
                    }
                    Err(e) => {
                        report(format!("Devin Cloud WebSocket disconnected ({e})"));
                        break;
                    }
                }
            }
        });

        Ok(Self { send, events, closed })
    }

    pub fn send(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        let _ = self.send.send(message);
    }
}
