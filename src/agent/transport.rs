use super::{devin_cmd, init_request};
use crate::ui::Context;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

fn cloud_init() -> Value {
    json!({
        "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": 2,
            "capabilities": { "elicitation": { "form": {} } },
            "info": { "name": "revin", "version": env!("CARGO_PKG_VERSION") }
        }
    })
}

fn scope_request(mut msg: Value, org: &str) -> Value {
    if !org.is_empty() {
        match msg["method"].as_str() {
            Some("session/new") => msg["params"]["_meta"]["cognition.ai/orgId"] = json!(org),
            Some("session/list") => msg["params"]["_meta"]["cognition.ai/orgIds"] = json!([org]),
            _ => {}
        }
    }
    msg
}

fn cloud_connection(
    ctx: &Context,
    org_hint: &str,
    outgoing: Receiver<Value>,
    incoming: &Sender<io::Result<Value>>,
) -> io::Result<()> {
    let access = crate::cloud::api::Access::load(org_hint).map_err(io::Error::other)?;
    let mut connected_once = false;
    let mut failures = 0;
    loop {
        if !crate::cloud::api::configured() {
            return Ok(());
        }
        let result = crate::ws::WsTransport::connect(ctx.clone(), access.authorization());
        let error = match result {
            Ok(ws) => {
                ws.send(cloud_init());
                let mut initialized = false;
                loop {
                    if !crate::cloud::api::configured() {
                        return Ok(());
                    }
                    if initialized {
                        loop {
                            match outgoing.try_recv() {
                                Ok(request) => ws.send(scope_request(request, &access.org)),
                                Err(mpsc::TryRecvError::Empty) => break,
                                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                            }
                        }
                    }
                    let timeout = if initialized { Duration::from_millis(35) } else { Duration::from_secs(20) };
                    match ws.events.recv_timeout(timeout) {
                        Ok(Ok(message)) => {
                            if !initialized && message.get("method").is_some() && message.get("id").is_some() {
                                ws.send(json!({
                                    "id": message["id"],
                                    "error": { "code": -32601, "message": "Unsupported client request" }
                                }));
                                continue;
                            }
                            if message["id"] == 1 && message.get("method").is_none() {
                                if message["result"]["protocolVersion"] != 2 {
                                    return Err(io::Error::other("Devin Cloud did not accept ACP v2."));
                                }
                                initialized = true;
                                connected_once = true;
                                failures = 0;
                            }
                            if incoming.send(Ok(message)).is_err() {
                                return Ok(());
                            }
                            ctx.request_repaint();
                        }
                        Ok(Err(error)) => break error,
                        Err(mpsc::RecvTimeoutError::Timeout) if initialized => continue,
                        Err(error) => break io::Error::other(error),
                    }
                }
            }
            Err(error) => error,
        };
        if !connected_once || failures >= 6 {
            return Err(error);
        }
        let delay = (1u64 << failures).min(15);
        failures += 1;
        let notice = json!({
            "method": "_revin/reconnecting",
            "params": { "attempt": failures, "delaySecs": delay }
        });
        if incoming.send(Ok(notice)).is_err() {
            return Ok(());
        }
        ctx.request_repaint();
        // Requests still in the channel belong to the old connection. A new
        // initialize response will trigger a fresh resume (or list) request.
        loop {
            match outgoing.recv_timeout(Duration::from_secs(delay)) {
                Ok(_) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
    }
}

#[test]
fn cloud_v2_uses_org_metadata_and_identifies_revin() {
    let init = cloud_init();
    assert_eq!(init["params"]["protocolVersion"], 2);
    assert_eq!(init["params"]["info"]["name"], "revin");
    let request = json!({"method":"session/new", "params":{"cwd":"/"}});
    assert_eq!(scope_request(request.clone(), ""), request);
    assert_eq!(scope_request(request, "org-a")["params"]["_meta"]["cognition.ai/orgId"], "org-a");
    let list = scope_request(json!({"method":"session/list","params":{}}), "org-a");
    assert_eq!(list["params"]["_meta"]["cognition.ai/orgIds"], json!(["org-a"]));
}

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
        let (send, outgoing) = mpsc::channel();
        let (incoming, events) = mpsc::channel();
        thread::spawn(move || {
            if let Err(error) = cloud_connection(&ctx, &org_hint, outgoing, &incoming) {
                let _ = incoming.send(Err(error));
                ctx.request_repaint();
            }
        });
        Self { child: None, send, events }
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
        Self::pipe(ctx, cmd, true)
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
            transport.send(init_request(1));
        }
        Ok(transport)
    }

    pub fn send(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        let _ = self.send.send(message);
    }
}
