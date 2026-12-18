use super::{Chat, ChatItem, Transport, conversation::ToolCallState};
use crate::byom::AicorePrefs;
use eframe::egui::Context;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Pump transport events through `Chat::handle` like `poll_background` does, until `done`.
fn drive(t: &Transport, chat: &mut Chat, folder: &Path, deny: bool, done: impl Fn(&Chat) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(180);
    while !done(chat) {
        assert!(
            Instant::now() < deadline,
            "timed out; items: {:?}",
            chat.items
        );
        let Ok(ev) = t.events.recv_timeout(Duration::from_millis(200)) else {
            continue;
        };
        for reply in chat
            .handle(ev.expect("transport error"), folder)
            .expect("chat error")
        {
            t.send(reply);
        }
        while deny && !chat.permissions.is_empty() {
            t.send(chat.answer(Some("reject_once")));
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("devin-rust-aicore-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Keep test transcripts out of the user's real session list.
    unsafe {
        std::env::set_var(
            "AICORE_HOME",
            std::env::temp_dir().join("devin-rust-aicore-home"),
        )
    };
    dir
}

#[test]
fn handshake_and_failed_prompt_keep_session_alive() {
    let folder = scratch("offline");
    let prefs = AicorePrefs {
        base_url: "http://127.0.0.1:9".into(),
        model: "m".into(),
        ..Default::default()
    };
    let t = Transport::aicore(Context::default(), prefs.agent_config());
    let mut chat = Chat::new(
        None,
        "t".into(),
        false,
        "hello".into(),
        vec![],
        "ask".into(),
        "m".into(),
    );
    chat.is_aicore = true;
    drive(&t, &mut chat, &folder, true, |c| c.connected && !c.waiting);
    assert!(chat.id.is_some());
    assert_eq!(
        chat.config.mode.choices.len(),
        4,
        "aicore advertises its permission modes"
    );
    assert!(
        matches!(chat.items.last(), Some(ChatItem::Notice(n)) if n.starts_with("Error:")),
        "{:?}",
        chat.items
    );
    // Still connected: a mode change round-trips through set_config_option.
    t.send(chat.set_config("mode", "read-only").unwrap());
    drive(&t, &mut chat, &folder, true, |c| {
        c.config.mode.current == "read-only"
    });
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
#[ignore = "needs a model gateway: set AICORE_TEST_BASE_URL and AICORE_TEST_MODEL"]
fn live_turn_with_tool_and_denied_command() {
    let (Ok(base), Ok(model)) = (
        std::env::var("AICORE_TEST_BASE_URL"),
        std::env::var("AICORE_TEST_MODEL"),
    ) else {
        return;
    };
    let folder = scratch("live");
    std::fs::write(folder.join("notes.txt"), "alpha\nbeta\n").unwrap();
    let prefs = AicorePrefs {
        base_url: base,
        model: model.clone(),
        mode: "ask".into(),
        ..Default::default()
    };
    let t = Transport::aicore(Context::default(), prefs.agent_config());
    let prompt = "Read notes.txt with read_file, then try `type notes.txt` with run_command, then tell me the second line.";
    let mut chat = Chat::new(
        None,
        "t".into(),
        false,
        prompt.into(),
        vec![],
        "ask".into(),
        model,
    );
    chat.is_aicore = true;
    drive(&t, &mut chat, &folder, true, |c| c.connected && !c.waiting);
    let tools: Vec<&ToolCallState> = chat
        .items
        .iter()
        .filter_map(|i| {
            if let ChatItem::Tool(t) = i {
                Some(t)
            } else {
                None
            }
        })
        .collect();
    assert!(
        tools
            .iter()
            .any(|t| t.kind == "read" && t.status == "completed"),
        "{tools:?}"
    );
    assert!(
        tools
            .iter()
            .any(|t| t.kind == "execute" && t.status == "failed"),
        "denied command shows as failed: {tools:?}"
    );
    let answer = chat
        .items
        .iter()
        .filter_map(|i| {
            if let ChatItem::Assistant(a) = i {
                Some(a.as_str())
            } else {
                None
            }
        })
        .collect::<String>();
    assert!(answer.contains("beta"), "{answer}");
    let _ = std::fs::remove_dir_all(&folder);
}
