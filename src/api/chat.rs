use std::error::Error;
use std::time::Instant;

use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ChatClient, OPENROUTER_CHAT_URL, ToolExecutor};

const TOOL_LOOP_LIMIT: usize = 8;
const BUDGET_EXHAUSTED: &str = "Your search budget for this question is used up. Answer now from \
what you have already found. If nothing answered the question, say so and name what you searched \
for and where you looked.";

#[derive(Deserialize)]
struct ChatMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<ToolCall>,
}

#[derive(Deserialize)]
struct ToolCall {
    #[serde(rename = "id")]
    call_id: String,
    function: ToolFunction,
}

#[derive(Deserialize)]
struct ToolFunction {
    name: String,
    arguments: String,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

pub(super) struct OpenRouterChatClient {
    api_key: String,
    model: String,
    transport: Box<dyn ChatTransport>,
}

trait ChatTransport: Send + Sync {
    fn post(&self, api_key: &str, body: &Value) -> Result<Value, Box<dyn Error + Send + Sync>>;
}

struct ReqwestTransport;

impl OpenRouterChatClient {
    pub(super) fn new(api_key: String, model: String) -> Self {
        Self {
            api_key,
            model,
            transport: Box::new(ReqwestTransport),
        }
    }
}

impl ChatClient for OpenRouterChatClient {
    fn complete(
        &self,
        system: Option<&str>,
        prompt: &str,
    ) -> Result<String, Box<dyn Error + Send + Sync>> {
        let messages = build_messages(system, prompt);
        let response = post_chat_request(self, messages)?;
        first_choice(response)
    }

    fn complete_with_tools(
        &self,
        messages: &mut Vec<Value>,
        tools: &[Value],
        executor: &dyn ToolExecutor,
    ) -> Result<String, Box<dyn Error + Send + Sync>> {
        tool_loop(self, messages, tools, executor)
    }
}

fn tool_loop(
    client: &OpenRouterChatClient,
    messages: &mut Vec<Value>,
    tools: &[Value],
    executor: &dyn ToolExecutor,
) -> Result<String, Box<dyn Error + Send + Sync>> {
    let mut iteration = 0usize;
    while iteration < TOOL_LOOP_LIMIT {
        let body = json!({ "model": client.model, "messages": messages, "tools": tools });
        let response = client.transport.post(&client.api_key, &body)?;
        let message = parse_message(response)?;
        if message.tool_calls.is_empty() {
            return final_content(message);
        }
        append_tool_calls(messages, message, executor)?;
        iteration += 1;
    }
    close_without_tools(client, messages, tools)
}

// The model can search for absence forever: a "did I ever note X" question
// has no natural stopping point, and one run burned all eight rounds cycling
// synonyms. Throwing that work away with an error helps nobody, so the last
// word is a call with tool_choice "none" -- the model must answer from what
// it already has, including "I looked in these places and found nothing".
//
// The tools stay declared on purpose. Dropping them entirely put DeepSeek's
// chat template out of tool mode while the transcript was full of tool
// turns, and its tool-call tokens leaked into the content as raw markup.
fn close_without_tools(
    client: &OpenRouterChatClient,
    messages: &mut Vec<Value>,
    tools: &[Value],
) -> Result<String, Box<dyn Error + Send + Sync>> {
    messages.push(json!({ "role": "system", "content": budget_nudge(messages) }));
    let body = json!({
        "model": client.model, "messages": messages, "tools": tools, "tool_choice": "none"
    });
    let response = client.transport.post(&client.api_key, &body)?;
    let message = parse_message(response)?;
    if !message.tool_calls.is_empty() {
        return Err(format!(
            "tool loop reached {TOOL_LOOP_LIMIT} iterations and the model still wanted tools"
        )
        .into());
    }
    let content = final_content(message)?;
    if looks_like_leaked_tool_call(&content) {
        return Err("model emitted raw tool-call markup instead of an answer".into());
    }
    Ok(content)
}

// By the ninth call the question sits behind ~20k tokens of note content,
// mostly Estonian, and the model answers in whatever it read last. Quoting the
// question and saying "the language it is written in" was not enough -- the
// model does not infer, so we detect the language and name it outright.
fn budget_nudge(messages: &[Value]) -> String {
    let mut question = None;
    for message in messages {
        if message["role"] == "user" {
            question = message["content"].as_str();
        }
    }
    match question {
        Some(question) => format!(
            "{BUDGET_EXHAUSTED} The question was: \"{question}\" Reply in {}.",
            language_name(question)
        ),
        None => BUDGET_EXHAUSTED.to_string(),
    }
}

fn language_name(text: &str) -> &'static str {
    match whatlang::detect(text) {
        Some(info) if info.is_reliable() => info.lang().eng_name(),
        _ => "the language the question is written in",
    }
}

// A reply that is really an unparsed tool call must never reach Telegram.
fn looks_like_leaked_tool_call(content: &str) -> bool {
    content.contains("<｜DSML｜") || content.contains("<tool_call>") || content.contains("tool_calls>")
}

fn append_tool_calls(
    messages: &mut Vec<Value>,
    message: ChatMessage,
    executor: &dyn ToolExecutor,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let assistant = serde_json::to_value(message_to_wire(&message))?;
    messages.push(assistant);
    for call in message.tool_calls {
        let arguments: Value = serde_json::from_str(&call.function.arguments)?;
        let result = executor.execute(&call.function.name, &arguments)?;
        super::logbook::record_tool(&call.function.name, &arguments, &result);
        messages.push(json!({
            "role": "tool", "tool_call_id": call.call_id, "content": result
        }));
    }
    Ok(())
}

fn message_to_wire(message: &ChatMessage) -> Value {
    let mut calls = Vec::new();
    for call in &message.tool_calls {
        calls.push(json!({
            "id": call.call_id, "type": "function",
            "function": { "name": call.function.name, "arguments": call.function.arguments }
        }));
    }
    json!({ "role": "assistant", "content": message.content, "tool_calls": calls })
}

fn final_content(message: ChatMessage) -> Result<String, Box<dyn Error + Send + Sync>> {
    match message.content {
        Some(content) => Ok(content),
        None => Err("chat response had neither content nor tool calls".into()),
    }
}

fn build_messages(system: Option<&str>, prompt: &str) -> Vec<Value> {
    let mut messages = Vec::new();
    if let Some(system) = system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    messages.push(json!({ "role": "user", "content": prompt }));
    messages
}

fn post_chat_request(
    client: &OpenRouterChatClient,
    messages: Vec<Value>,
) -> Result<Value, Box<dyn Error + Send + Sync>> {
    let body = json!({ "model": client.model, "messages": messages });
    client.transport.post(&client.api_key, &body)
}

impl ChatTransport for ReqwestTransport {
    fn post(&self, api_key: &str, body: &Value) -> Result<Value, Box<dyn Error + Send + Sync>> {
        let started = Instant::now();
        let outcome = send_chat(api_key, body);
        let recorded = match &outcome {
            Ok(response) => Ok(response.clone()),
            Err(err) => Err(err.to_string()),
        };
        // Logging must never take the call down with it: a failed write is
        // worth a warning, not a lost answer.
        if let Err(err) =
            super::logbook::record_call(body, &recorded, started.elapsed().as_millis())
        {
            eprintln!("logbook: could not record call: {err}");
        }
        outcome
    }
}

fn send_chat(api_key: &str, body: &Value) -> Result<Value, Box<dyn Error + Send + Sync>> {
    let response = Client::new()
        .post(OPENROUTER_CHAT_URL)
        .bearer_auth(api_key)
        .json(body)
        .send()?;
    parse_http_response(response)
}

fn parse_http_response(
    response: reqwest::blocking::Response,
) -> Result<Value, Box<dyn Error + Send + Sync>> {
    if response.status().is_success() {
        return Ok(response.json()?);
    }
    let status = response.status();
    let body = response.text().unwrap_or_default();
    Err(format!("HTTP {status}: {body}").into())
}

fn parse_message(response: Value) -> Result<ChatMessage, Box<dyn Error + Send + Sync>> {
    let mut parsed: ChatResponse = serde_json::from_value(response)?;
    if parsed.choices.is_empty() {
        return Err("chat response had no choices".into());
    }
    Ok(parsed.choices.swap_remove(0).message)
}

fn first_choice(response: Value) -> Result<String, Box<dyn Error + Send + Sync>> {
    final_content(parse_message(response)?)
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
