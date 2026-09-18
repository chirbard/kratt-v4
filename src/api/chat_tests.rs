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

fn exhausted_client(closing: Vec<Value>) -> (OpenRouterChatClient, std::sync::Arc<FakeTransport>) {
    let mut responses = VecDeque::new();
    let mut count = 0usize;
    while count < TOOL_LOOP_LIMIT {
        responses.push_back(tool_response());
        count += 1;
    }
    for response in closing {
        responses.push_back(response);
    }
    let fake = std::sync::Arc::new(FakeTransport {
        responses: Mutex::new(responses),
        bodies: Mutex::new(Vec::new()),
    });
    let client = OpenRouterChatClient {
        api_key: "key".into(),
        model: "model".into(),
        transport: Box::new(SharedTransport(fake.clone())),
    };
    (client, fake)
}

struct SharedTransport(std::sync::Arc<FakeTransport>);

impl ChatTransport for SharedTransport {
    fn post(&self, api_key: &str, body: &Value) -> Result<Value, Box<dyn Error + Send + Sync>> {
        self.0.post(api_key, body)
    }
}

// Eight rounds of searching is not wasted: the ninth call forbids tool use,
// so the model has to answer from what it found.
#[test]
fn tool_loop_closes_with_tool_choice_none_after_eight_iterations()
-> Result<(), Box<dyn Error + Send + Sync>> {
    let (client, fake) = exhausted_client(vec![
        json!({"choices":[{"message":{"content":"nothing found"}}]}),
    ]);
    let mut messages = vec![json!({"role":"user","content":"Did I note X?"})];
    let answer = client.complete_with_tools(&mut messages, &[json!({})], &FakeExecutor)?;
    assert_eq!(answer, "nothing found");
    let bodies = match fake.bodies.lock() {
        Ok(bodies) => bodies,
        Err(_) => return Err("fake body lock poisoned".into()),
    };
    assert_eq!(bodies.len(), TOOL_LOOP_LIMIT + 1);
    assert!(bodies[TOOL_LOOP_LIMIT - 1].get("tools").is_some());
    assert!(bodies[TOOL_LOOP_LIMIT].get("tools").is_some());
    assert_eq!(bodies[TOOL_LOOP_LIMIT]["tool_choice"], "none");
    Ok(())
}

fn closing_nudge(fake: &FakeTransport) -> Result<Value, Box<dyn Error + Send + Sync>> {
    let bodies = match fake.bodies.lock() {
        Ok(bodies) => bodies,
        Err(_) => return Err("fake body lock poisoned".into()),
    };
    match bodies[TOOL_LOOP_LIMIT]["messages"].as_array() {
        Some(last) => Ok(last[last.len() - 1].clone()),
        None => Err("closing body had no messages".into()),
    }
}

// The question is quoted so the last thing the model sees fixes the task and
// the language, not the Estonian notes it just read.
#[test]
fn closing_nudge_restates_the_question_and_its_language()
-> Result<(), Box<dyn Error + Send + Sync>> {
    let (client, fake) =
        exhausted_client(vec![json!({"choices":[{"message":{"content":"nothing found"}}]})]);
    let question = "Did I write a note anywhere about automating the monthly bookkeeping?";
    let mut messages = vec![json!({"role":"user","content":question})];
    client.complete_with_tools(&mut messages, &[json!({})], &FakeExecutor)?;
    let nudge = closing_nudge(&fake)?;
    assert_eq!(nudge["role"], "system");
    let content = nudge["content"].as_str().unwrap_or_default();
    assert!(content.starts_with(BUDGET_EXHAUSTED));
    assert!(content.contains(&format!("\"{question}\"")), "{content}");
    // "The language it is written in" was ignored; the concrete name is not.
    assert!(content.ends_with("Reply in English."), "{content}");
    Ok(())
}

#[test]
fn language_name_detects_estonian_and_hedges_on_short_text() {
    assert_eq!(
        language_name("Kas ma kirjutasin kuskile märkme igakuise raamatupidamise automatiseerimisest?"),
        "Estonian"
    );
    assert_eq!(language_name("ok"), "the language the question is written in");
}

#[test]
fn tool_loop_fails_if_the_model_still_wants_tools_after_the_budget() {
    let (client, _fake) = exhausted_client(vec![tool_response()]);
    let mut messages = Vec::new();
    let error = client.complete_with_tools(&mut messages, &[], &FakeExecutor);
    assert!(error.is_err());
}

// Seen in production: with tools withheld, DeepSeek printed its tool-call
// tokens as text and the gateway sent that to Telegram as the answer.
#[test]
fn tool_loop_rejects_leaked_tool_markup_in_the_closing_answer() {
    let leaked = "<｜DSML｜tool_calls>\n<｜DSML｜invoke name=\"read_note\">";
    let (client, _fake) =
        exhausted_client(vec![json!({"choices":[{"message":{"content":leaked}}]})]);
    let mut messages = Vec::new();
    let error = client.complete_with_tools(&mut messages, &[json!({})], &FakeExecutor);
    assert!(error.is_err());
}
