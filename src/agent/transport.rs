use super::{devin_cmd, init_request};
use crate::ui::Context;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

pub struct Transport {
    child: Option<Child>,
    send: Sender<Value>,
    pub events: Receiver<io::Result<Value>>,
}

impl Drop for Transport {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Transport {
    #[cfg(test)]
    pub fn simulated() -> (Self, Sender<io::Result<Value>>, Receiver<Value>) {
        let (send, outbound) = mpsc::channel();
        let (inbound, events) = mpsc::channel();
        (
            Self {
                child: None,
                send,
                events,
            },
            inbound,
            outbound,
        )
    }

    /// The process of the agent, if it has its own.
    pub fn process(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    pub fn start(ctx: Context, folder: &Path, model: Option<&str>) -> io::Result<Self> {
        let mut cmd = devin_cmd();
        cmd.arg("acp").current_dir(folder);
        if let Some(m) = model
            && !m.trim().is_empty()
        {
            cmd.args(["--model", m.trim()]);
        }
        Self::pipe(ctx, cmd, true)
    }

    pub fn connect_cloud(ctx: Context, org_hint: String) -> Self {
        let (send, rx_out) = mpsc::channel::<Value>();
        let (tx_ev, events) = mpsc::channel();
        thread::spawn(move || {
            const MAX_RETRIES: u32 = 6;
            let mut attempt: u32 = 0;
            let mut queued_out: Vec<Value> = Vec::new();
            let mut was_connected = false;

            'outer: loop {
                let setup = (|| -> io::Result<crate::ws::WsTransport> {
                    let creds = crate::cloud::Credentials::load().ok_or_else(|| {
                        io::Error::other("No Devin credentials found. Sign in first.")
                    })?;
                    let tok =
                        crate::cloud::exchange_devin_token(&creds).map_err(io::Error::other)?;
                    let org = if !org_hint.is_empty() {
                        org_hint.clone()
                    } else {
                        creds.org_id.clone()
                    };
                    let host = creds
                        .devin_api_url
                        .trim_start_matches("https://")
                        .trim_start_matches("http://")
                        .split('/')
                        .next()
                        .unwrap_or("api.devin.ai");
                    let path = format!(
                        "/acp/live?token={}&org_id={}",
                        crate::ws::percent_encode(&tok),
                        crate::ws::percent_encode(&org)
                    );
                    let origin = format!("https://{}", creds.devin_webapp_host);
                    crate::ws::WsTransport::connect(ctx.clone(), host, &path, &origin)
                })();

                let ws = match setup {
                    Ok(ws) => {
                        attempt = 0;
                        ws
                    }
                    Err(e) => {
                        if !was_connected || attempt >= MAX_RETRIES {
                            let _ = tx_ev.send(Err(e));
                            ctx.request_repaint();
                            break 'outer;
                        }
                        attempt += 1;
                        let delay_secs = (1u64 << (attempt - 1)).min(15);
                        let _ = tx_ev.send(Ok(json!({
                            "method": "_revin/reconnecting",
                            "params": { "attempt": attempt, "delaySecs": delay_secs, "reason": e.to_string() }
                        })));
                        ctx.request_repaint();
                        for _ in 0..(delay_secs * 10) {
                            match rx_out.try_recv() {
                                Ok(msg) => queued_out.push(msg),
                                Err(mpsc::TryRecvError::Disconnected) => break 'outer,
                                Err(mpsc::TryRecvError::Empty) => {}
                            }
                            thread::sleep(std::time::Duration::from_millis(100));
                        }
                        continue 'outer;
                    }
                };

                ws.send(json!({
                    "id": 1,
                    "method": "initialize",
                    "params": {
                        "protocolVersion": 1,
                        "clientCapabilities": {
                            "fs": { "readTextFile": false, "writeTextFile": false },
                            "terminal": false,
                            "_meta": {
                                "cognition.ai/messageGrouping": true,
                                "cognition.ai/connectionClosing": true,
                                "cognition.ai/groupedSessionConfigOptions": true
                            }
                        },
                        "clientInfo": { "name": "revin", "version": "0.2.0" }
                    }
                }));
                for msg in queued_out.drain(..) {
                    ws.send(msg);
                }

                let mut planned_close = false;
                let drop_reason;

                loop {
                    while let Ok(msg) = rx_out.try_recv() {
                        ws.send(msg);
                    }
                    match ws.events.recv_timeout(std::time::Duration::from_millis(35)) {
                        Ok(Ok(msg)) => {
                            if msg.get("id") == Some(&json!(1)) && msg.get("result").is_some() {
                                was_connected = true;
                            }
                            if msg["method"].as_str() == Some("_cognition.ai/connection/closing") {
                                planned_close = true;
                                drop_reason = "Server requested planned reconnect".into();
                                break;
                            }
                            if tx_ev.send(Ok(msg)).is_err() {
                                break 'outer;
                            }
                            ctx.request_repaint();
                        }
                        Ok(Err(e)) => {
                            drop_reason = e.to_string();
                            break;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => match rx_out.try_recv() {
                            Ok(msg) => ws.send(msg),
                            Err(mpsc::TryRecvError::Disconnected) => break 'outer,
                            Err(mpsc::TryRecvError::Empty) => {}
                        },
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            drop_reason = "Devin Cloud WebSocket closed".into();
                            break;
                        }
                    }
                }

                drop(ws);
                if !was_connected {
                    let _ = tx_ev.send(Err(io::Error::other(drop_reason)));
                    ctx.request_repaint();
                    break 'outer;
                }
                attempt += 1;
                if attempt > MAX_RETRIES {
                    let _ = tx_ev.send(Err(io::Error::other(format!(
                        "Reconnect failed after {MAX_RETRIES} attempts: {drop_reason}"
                    ))));
                    ctx.request_repaint();
                    break 'outer;
                }
                let delay_secs = if planned_close {
                    0
                } else {
                    (1u64 << (attempt - 1)).min(15)
                };
                if tx_ev
                    .send(Ok(json!({
                        "method": "_revin/reconnecting",
                        "params": { "attempt": attempt, "delaySecs": delay_secs, "reason": drop_reason }
                    })))
                    .is_err()
                {
                    break 'outer;
                }
                ctx.request_repaint();
                let wait_ticks = if delay_secs == 0 { 2 } else { delay_secs * 10 };
                for _ in 0..wait_ticks {
                    match rx_out.try_recv() {
                        Ok(msg) => queued_out.push(msg),
                        Err(mpsc::TryRecvError::Disconnected) => break 'outer,
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                    thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        });
        Self {
            child: None,
            send,
            events,
        }
    }

    /// The aicore agent running on a thread in this process, speaking ACP over channels.
    pub fn aicore(ctx: Context, cfg: aicore::acp::AgentConfig) -> Self {
        let (send, incoming) = mpsc::channel::<Value>();
        let (tx, events) = mpsc::channel();
        let out_tx = std::sync::Mutex::new(tx.clone());
        let wake = ctx.clone();
        thread::spawn(move || {
            let outbox: aicore::acp::Outbox = std::sync::Arc::new(move |msg| {
                let _ = out_tx.lock().unwrap().send(Ok(msg));
                wake.request_repaint();
            });
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                aicore::acp::run(cfg, incoming, outbox)
            }));
            if result.is_err() {
                let _ = tx.send(Err(io::Error::other("aicore stopped unexpectedly.")));
                ctx.request_repaint();
            }
        });
        let transport = Self {
            child: None,
            send,
            events,
        };
        transport.send(json!({
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "revin", "version": "0.2.0" }
            }
        }));
        transport
    }

    pub(super) fn rejected_arguments(&mut self) -> bool {
        self.child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
            .is_some_and(|status| status.code() == Some(2))
    }

    pub fn analysis(
        ctx: Context,
        folder: &Path,
        profile: crate::analysis::Profile,
    ) -> io::Result<Self> {
        let mut cmd = devin_cmd();
        cmd.args([
            "acp",
            "--agent-type",
            profile.agent_type(),
            "--process-model",
            "in-process",
        ])
        .current_dir(folder);
        Self::pipe(ctx, cmd, true)
    }

    pub fn remote(ctx: Context, cmd: Command) -> io::Result<Self> {
        Self::pipe(ctx, cmd, true)
    }

    pub fn acp(
        ctx: Context,
        folder: &Path,
        bin: &str,
        args: &[String],
        env: &[(String, String)],
    ) -> io::Result<Self> {
        let mut cmd = Command::new(bin);
        crate::platform::background(&mut cmd);
        cmd.args(args)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(folder);
        let transport = Self::pipe(ctx, cmd, false)?;
        transport.send(init_request(1, false));
        Ok(transport)
    }

    pub(super) fn pipe(ctx: Context, mut cmd: Command, auto_init: bool) -> io::Result<Self> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (send, rx) = mpsc::channel::<Value>();
        let (tx, events) = mpsc::channel();
        let errors = tx.clone();
        let wake = ctx.clone();
        thread::spawn(move || {
            for msg in rx {
                if let Err(e) = writeln!(input, "{msg}").and_then(|_| input.flush()) {
                    let _ = errors.send(Err(e));
                    wake.request_repaint();
                    break;
                }
            }
        });
        thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let event = line.and_then(|s| Ok(serde_json::from_str(&s)?));
                if tx.send(event).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            let _ = tx.send(Err(io::Error::other(
                "Devin disconnected. Check sign-in and reopen the session.",
            )));
            ctx.request_repaint();
        });
        let transport = Self {
            child: Some(child),
            send,
            events,
        };
        if auto_init {
            transport.send(init_request(1, true));
        }
        Ok(transport)
    }

    pub fn send(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        let _ = self.send.send(message);
    }
}
