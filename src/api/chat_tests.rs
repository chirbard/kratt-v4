use super::*;
use std::collections::VecDeque;
use std::sync::Mutex;

#[test]
fn build_messages_without_a_system_prompt() {
    let messages = build_messages(None, "hello");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"], "hello");
}

#[test]
fn build_messages_puts_the_system_prompt_first() {
    let messages = build_messages(Some("be terse"), "hello");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[0]["content"], "be terse");
    assert_eq!(messages[1]["role"], "user");
}

struct FakeTransport {
    responses: Mutex<VecDeque<Value>>,
    bodies: Mutex<Vec<Value>>,
}

impl ChatTransport for FakeTransport {
    fn post(&self, _api_key: &str, body: &Value) -> Result<Value, Box<dyn Error + Send + Sync>> {
        let mut bodies = match self.bodies.lock() {
            Ok(bodies) => bodies,
            Err(_) => return Err("fake body lock poisoned".into()),
        };
        bodies.push(body.clone());
        drop(bodies);
        let mut responses = match self.responses.lock() {
            Ok(responses) => responses,
            Err(_) => return Err("fake response lock poisoned".into()),
        };
        match responses.pop_front() {
            Some(response) => Ok(response),
            None => Err("fake response queue empty".into()),
        }
    }
}

struct FakeExecutor;

impl ToolExecutor for FakeExecutor {
    fn execute(
        &self,
        name: &str,
        arguments: &Value,
    ) -> Result<String, Box<dyn Error + Send + Sync>> {
        Ok(format!("{name}:{}", arguments["query"]))
    }
}

fn tool_response() -> Value {
    json!({"choices":[{"message":{"content":null,"tool_calls":[{
        "id":"call-1","type":"function","function":{"name":"search_notes","arguments":"{\"query\":\"cars\"}"}
    }]}}]})
}

#[test]
fn tool_loop_executes_and_appends_results() -> Result<(), Box<dyn Error + Send + Sync>> {
    let fake = FakeTransport {
        responses: Mutex::new(VecDeque::from([
            tool_response(),
            json!({"choices":[{"message":{"content":"answer"}}]} ),
        ])),
        bodies: Mutex::new(Vec::new()),
    };
    let client = OpenRouterChatClient {
        api_key: "key".into(),
        model: "model".into(),
        transport: Box::new(fake),
    };
    let mut messages = vec![json!({"role":"user","content":"question"})];
    let answer = client.complete_with_tools(&mut messages, &[json!({})], &FakeExecutor)?;
    assert_eq!(answer, "answer");
    assert_eq!(messages[2]["role"], "tool");
    assert_eq!(messages[2]["content"], "search_notes:\"cars\"");
    Ok(())
}

#[test]
fn tool_loop_stops_at_eight_iterations() {
    let mut responses = VecDeque::new();
    let mut count = 0usize;
    while count < TOOL_LOOP_LIMIT {
        responses.push_back(tool_response());
        count += 1;
    }
    let client = OpenRouterChatClient {
        api_key: "key".into(),
        model: "model".into(),
        transport: Box::new(FakeTransport {
            responses: Mutex::new(responses),
            bodies: Mutex::new(Vec::new()),
        }),
    };
    let mut messages = Vec::new();
    let error = client.complete_with_tools(&mut messages, &[], &FakeExecutor);
    assert!(error.is_err());
}
