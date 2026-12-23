//! Subagents of a Devin session. They report through the session of the main agent, all at the same
//! time. Each one keeps its work in its own row, so that the conversation stays the main agent's.
use super::conversation::{Chat, ChatItem, ToolCallState};
use crate::mascot::Helper;
use serde_json::Value;

const STARTED: &str = "cognition.ai/subagent_started";
const COMPLETED: &str = "cognition.ai/subagent_completed";
const CONTEXT: &str = "cognition.ai/subagent_context";
const TOOL: &str = "cognition.ai/inferenceToolName";

impl Chat {
    fn agent_row(&mut self, agent: &str) -> Option<&mut ToolCallState> {
        let id = self.agent_rows.get(agent)?;
        self.items.iter_mut().rev().find_map(|item| match item {
            ChatItem::Tool(tool) if tool.id == *id => Some(tool),
            _ => None,
        })
    }

    /// Takes in what belongs to a subagent. Returns whether the update was one of those.
    pub(super) fn subagent_update(&mut self, u: &Value) -> bool {
        let meta = &u["_meta"];
        if let Some(agent) = meta[STARTED]["agentId"].as_str() {
            self.subagent_started(agent, &meta[STARTED]);
            return true;
        }
        if let Some(agent) = meta[COMPLETED]["agentId"].as_str() {
            self.subagents.retain(|helper| helper.id != agent);
            let done = meta[COMPLETED]["success"] != false;
            let summary = meta[COMPLETED]["summary"].as_str().unwrap_or_default();
            if let Some(row) = self.agent_row(agent) {
                row.status = if done { "completed" } else { "failed" }.into();
                if row.output.is_empty() {
                    row.output = summary.to_owned();
                }
            }
            return true;
        }
        if let Some(agent) = meta[CONTEXT]["parentAgentId"].as_str().filter(|agent| *agent != "root") {
            self.subagent_works(agent, u);
            return true;
        }
        // Waiting for a subagent shows in its row, and starting one in the background is not its end.
        let id = u["toolCallId"].as_str();
        meta[TOOL] == "read_subagent" || id.is_some_and(|id| self.agent_rows.values().any(|row| row == id))
    }

    fn subagent_started(&mut self, agent: &str, about: &Value) {
        let name = about["title"].as_str().unwrap_or("Subagent").to_owned();
        self.subagents.retain(|helper| helper.id != agent);
        self.subagents.push(Helper { id: agent.to_owned(), name: name.clone() });
        if self.agent_rows.contains_key(agent) {
            return;
        }
        let taken = &self.agent_rows;
        let call = self.items.iter_mut().rev().find_map(|item| match item {
            ChatItem::Tool(tool)
                if tool.kind == "run_subagent"
                    && tool.title.contains(&name)
                    && !taken.values().any(|row| *row == tool.id) =>
            {
                Some(tool)
            }
            _ => None,
        });
        let id = if let Some(call) = call {
            call.title = name;
            call.status = "in_progress".into();
            call.output.clear();
            call.id.clone()
        } else {
            self.items.push(ChatItem::Tool(ToolCallState {
                id: agent.to_owned(),
                title: name,
                kind: "run_subagent".into(),
                status: "in_progress".into(),
                input: String::new(),
                output: String::new(),
                live: String::new(),
                file: None,
                expanded: false,
            }));
            agent.to_owned()
        };
        self.agent_rows.insert(agent.to_owned(), id);
    }

    fn subagent_works(&mut self, agent: &str, u: &Value) {
        let text = match u["sessionUpdate"].as_str() {
            Some("agent_message_chunk" | "agent_message") => {
                u["content"]["text"].as_str().unwrap_or_default().to_owned()
            }
            // A call is announced twice, before and while it runs.
            Some("tool_call") => {
                let id = u["toolCallId"].as_str().unwrap_or_default();
                if !self.agent_steps.insert(id.to_owned()) {
                    return;
                }
                format!("\n> {}\n", u["title"].as_str().unwrap_or("Tool"))
            }
            _ => return,
        };
        if let Some(row) = self.agent_row(agent) {
            let text = if row.live.is_empty() || row.live.ends_with('\n') { text.trim_start_matches('\n') } else { &text };
            row.live.push_str(text);
            row.output.clone_from(&row.live);
        }
    }

    /// The turn was stopped, and the subagents with it.
    pub fn stop_subagents(&mut self) {
        for helper in std::mem::take(&mut self.subagents) {
            if let Some(row) = self.agent_row(&helper.id) {
                row.status = "completed".into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn subagents_that_talk_at_once_stay_out_of_the_conversation() {
        let mut chat = Chat::default();
        let mut send = |kind: &str, id: &str, title: &str, text: &str, meta: Value| {
            chat.handle_update(&json!({"sessionUpdate":kind,"toolCallId":id,"title":title,
                "status":if kind == "tool_call_update" { "completed" } else { "in_progress" },
                "content":{"type":"text","text":text},"_meta":meta}));
        };
        let within = |agent: &str| json!({CONTEXT:{"parentAgentId":agent}});
        for (call, agent) in [("c1", "a"), ("c2", "b")] {
            send("tool_call", call, &format!("Running explore subagent Otter {agent}"), "", json!({TOOL:"run_subagent"}));
            send("tool_call_update", agent, "", "", json!({STARTED:{"agentId":agent,"title":format!("Otter {agent}")}}));
            // Starting it in the background reports success at once.
            send("tool_call_update", call, "", "", json!({TOOL:"run_subagent"}));
        }
        send("agent_message_chunk", "", "", "Main one", json!({}));
        for i in 0..3 {
            send("agent_message_chunk", "", "", &format!("a{i} "), within("a"));
            send("agent_thought_chunk", "", "", "hm", within("b"));
            send("agent_message_chunk", "", "", &format!("b{i} "), within("b"));
        }
        send("tool_call", "r", "Reading x.txt", "", within("b"));
        send("tool_call", "r", "Read file", "", within("b"));
        send("tool_call", "w", "Checked on subagent Otter a", "", json!({TOOL:"read_subagent"}));
        send("agent_message_chunk", "", "", " talks", json!({CONTEXT:{"parentAgentId":"root"}}));
        send("tool_call_update", "a", "", "", json!({COMPLETED:{"agentId":"a","success":true,"summary":"s"}}));

        let [ChatItem::Tool(a), ChatItem::Tool(b), ChatItem::Assistant(main)] = &chat.items[..] else {
            panic!("{:?}", chat.items)
        };
        assert_eq!((a.title.as_str(), a.output.as_str(), a.running()), ("Otter a", "a0 a1 a2 ", false));
        assert_eq!((b.output.as_str(), b.running()), ("b0 b1 b2 \n> Reading x.txt\n", true));
        assert_eq!(main, "Main one talks");
        assert_eq!(chat.subagents.iter().map(|helper| helper.name.as_str()).collect::<Vec<_>>(), ["Otter b"]);
        chat.stop_subagents();
        assert!(chat.subagents.is_empty());
        assert!(matches!(&chat.items[1], ChatItem::Tool(row) if !row.running()));
    }
}
