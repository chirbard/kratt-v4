use serde_json::{Value, json};

// Sliding conversation lifetime. Reset after every accepted text message, so
// this is ten minutes since the last thing Markus said, not since the
// conversation began.
pub const TTL_SECONDS: u64 = 10 * 60;
const CARRIED_PASSES: usize = 2;

pub struct Conversation {
    pub messages: Vec<Value>,
    pub last_message: u64,
}

impl Conversation {
    pub fn fresh(system: &str, now: u64) -> Self {
        Self {
            messages: vec![json!({"role":"system","content":system})],
            last_message: now,
        }
    }

    pub fn prepare(&mut self, system: &str, now: u64) {
        if now.saturating_sub(self.last_message) >= TTL_SECONDS {
            self.messages = carryover(system, &self.messages);
        }
        self.last_message = now;
    }
}

fn carryover(system: &str, messages: &[Value]) -> Vec<Value> {
    let passes = final_passes(messages);
    let start = passes.len().saturating_sub(CARRIED_PASSES);
    let mut carried = vec![json!({"role":"system","content":system})];
    let mut index = start;
    while index < passes.len() {
        carried.push(passes[index].0.clone());
        carried.push(passes[index].1.clone());
        index += 1;
    }
    carried
}

fn final_passes(messages: &[Value]) -> Vec<(Value, Value)> {
    let mut passes = Vec::new();
    let mut user: Option<Value> = None;
    for message in messages {
        match message["role"].as_str() {
            Some("user") => user = Some(message.clone()),
            Some("assistant") if message.get("tool_calls").is_none() => {
                if let Some(user_message) = user.take() {
                    passes.push((user_message, message.clone()));
                }
            }
            _ => {}
        }
    }
    passes
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
