//! Records an AI turn into `llm_message` / `llm_message_content` the same way for every
//! provider, so a chat can always be rebuilt from the app DB. What gets replayed (to a
//! fresh session, an OpenAI-compatible endpoint, the UI) is chosen when reading.
//!
//! Messages and their block types (`content` JSON):
//! - the user's prompt (role `user`): `text` {text}, `context` {text} (the `<context>`
//!   block sent with it)
//! - one model step (role `assistant`): `thinking` {thinking, signature?},
//!   `redacted_thinking` {data}, `text` {text}, `tool_use` {id, name, input}
//! - the step's tool results (role `user`): `tool_result` {toolUseId, name, content, isError}
//!
//! Blocks arrive in stream order from the provider's stream and the MCP server. A tool
//! result closes the current step; the next assistant block opens a new one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

pub type SharedRecorder = Arc<Mutex<TurnRecorder>>;

type Sink = Box<dyn FnMut(i64, &str, &[(String, Value)]) + Send>;

pub struct TurnRecorder {
    sink: Sink,
    next_idx: i64,
    role: &'static str,
    pending: Vec<(String, Value)>,
    tool_names: HashMap<String, String>,
    /// Blocks recorded, or streams shown to the user, after the prompt.
    steps: usize,
}

impl TurnRecorder {
    /// `sink(idx, role, blocks)` persists one message; messages start at `first_idx`.
    pub fn new(
        first_idx: i64,
        sink: impl FnMut(i64, &str, &[(String, Value)]) + Send + 'static,
    ) -> Self {
        Self {
            sink: Box::new(sink),
            next_idx: first_idx,
            role: "assistant",
            pending: Vec::new(),
            tool_names: HashMap::new(),
            steps: 0,
        }
    }

    pub fn shared(self) -> SharedRecorder {
        Arc::new(Mutex::new(self))
    }

    /// True until the provider produced anything for this turn.
    pub fn idle(&self) -> bool {
        self.steps == 0
    }

    /// Text reached the user ahead of its block, so the turn is no longer idle.
    pub fn streamed(&mut self) {
        self.steps += 1;
    }

    pub fn prompt(&mut self, text: &str, context: Option<&str>) {
        self.flush();
        self.role = "user";
        self.pending.push(("text".into(), json!({ "text": text })));
        if let Some(c) = context {
            self.pending.push(("context".into(), json!({ "text": c })));
        }
        self.flush();
    }

    fn push(&mut self, role: &'static str, kind: &str, content: Value) {
        if self.role != role {
            self.flush();
            self.role = role;
        }
        self.pending.push((kind.into(), content));
        self.steps += 1;
    }

    /// Appends to the step's last block when it is the same streamed kind.
    fn stream(&mut self, kind: &str, field: &str, delta: &str) {
        if delta.is_empty() {
            return;
        }
        if self.role == "assistant" {
            if let Some((k, v)) = self.pending.last_mut() {
                if k == kind && v.get("signature").is_none() {
                    let joined = format!("{}{}", v[field].as_str().unwrap_or(""), delta);
                    v[field] = json!(joined);
                    return;
                }
            }
        }
        self.push("assistant", kind, json!({ field: delta }));
    }

    pub fn text(&mut self, delta: &str) {
        self.stream("text", "text", delta);
    }

    pub fn thinking(&mut self, delta: &str) {
        self.stream("thinking", "thinking", delta);
    }

    /// A complete thinking block whose signature lets its provider verify it later.
    pub fn signed_thinking(&mut self, thinking: &str, signature: &str) {
        self.push(
            "assistant",
            "thinking",
            json!({ "thinking": thinking, "signature": signature }),
        );
    }

    /// Any other assistant block, kept as the provider sent it (`redacted_thinking`).
    pub fn raw(&mut self, kind: &str, content: Value) {
        self.push("assistant", kind, content);
    }

    pub fn tool_use(&mut self, id: &str, name: &str, input: Value) {
        self.tool_names.insert(id.to_string(), name.to_string());
        self.push(
            "assistant",
            "tool_use",
            json!({ "id": id, "name": name, "input": input }),
        );
    }

    pub fn tool_result(&mut self, tool_use_id: &str, content: &str, is_error: bool) {
        let name = self
            .tool_names
            .get(tool_use_id)
            .cloned()
            .unwrap_or_default();
        self.push(
            "user",
            "tool_result",
            json!({
                "toolUseId": tool_use_id, "name": name, "content": content, "isError": is_error,
            }),
        );
    }

    /// Persists the pending message. Call at the end of the turn, success or not.
    pub fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let blocks = std::mem::take(&mut self.pending);
        (self.sink)(self.next_idx, self.role, &blocks);
        self.next_idx += 1;
    }
}

/// A turn that ends early (an error, a dropped stream) still keeps what it produced.
impl Drop for TurnRecorder {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_alternate_and_streams_merge() {
        let out: Arc<Mutex<Vec<(i64, String, Vec<(String, Value)>)>>> = Default::default();
        let log = out.clone();
        let mut r = TurnRecorder::new(4, move |i, role, b| {
            log.lock().unwrap().push((i, role.into(), b.to_vec()))
        });
        r.prompt("count users", Some("Selected schema: public"));
        assert!(r.idle());
        let mut shown = TurnRecorder::new(0, |_, _, _| {});
        shown.streamed();
        assert!(!shown.idle());
        r.thinking("Let me ");
        r.thinking("check.");
        r.text("Looking");
        r.text(" now.");
        r.tool_use("t1", "run_sql", json!({"sql": "select 1"}));
        r.tool_use("t2", "list_tables", json!({}));
        r.tool_result("t1", "1 row", false);
        r.tool_result("t2", "users", false);
        r.signed_thinking("done", "sig");
        r.text("There is 1 user.");
        r.flush();
        r.flush();

        let out = out.lock().unwrap();
        let shape: Vec<(i64, &str, Vec<&str>)> = out
            .iter()
            .map(|(i, role, b)| {
                (
                    *i,
                    role.as_str(),
                    b.iter().map(|(k, _)| k.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                (4, "user", vec!["text", "context"]),
                (
                    5,
                    "assistant",
                    vec!["thinking", "text", "tool_use", "tool_use"]
                ),
                (6, "user", vec!["tool_result", "tool_result"]),
                (7, "assistant", vec!["thinking", "text"]),
            ]
        );
        assert_eq!(out[1].2[0].1, json!({"thinking": "Let me check."}));
        assert_eq!(out[1].2[1].1, json!({"text": "Looking now."}));
        assert_eq!(out[2].2[1].1["name"], "list_tables");
        assert_eq!(
            out[3].2[0].1,
            json!({"thinking": "done", "signature": "sig"})
        );
    }
}
