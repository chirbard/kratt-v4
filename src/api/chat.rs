use std::error::Error;

use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ChatClient, OPENROUTER_CHAT_URL};

#[derive(Deserialize)]
struct ChatMessage {
    content: String,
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
}

impl OpenRouterChatClient {
    pub(super) fn new(api_key: String, model: String) -> Self {
        Self { api_key, model }
    }
}

impl ChatClient for OpenRouterChatClient {
    fn complete(
        &self,
        system: Option<&str>,
        prompt: &str,
    ) -> Result<String, Box<dyn Error + Send + Sync>> {
        let messages = build_messages(system, prompt);
        let response = post_chat_request(&self.api_key, &self.model, messages)?;
        first_choice(response)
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
    api_key: &str,
    model: &str,
    messages: Vec<Value>,
) -> Result<reqwest::blocking::Response, Box<dyn Error + Send + Sync>> {
    let response = Client::new()
        .post(OPENROUTER_CHAT_URL)
        .bearer_auth(api_key)
        .json(&json!({ "model": model, "messages": messages }))
        .send()?;
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    let body = response.text().unwrap_or_default();
    Err(format!("HTTP {status}: {body}").into())
}

fn first_choice(
    response: reqwest::blocking::Response,
) -> Result<String, Box<dyn Error + Send + Sync>> {
    let mut parsed: ChatResponse = response.json()?;
    if parsed.choices.is_empty() {
        return Err("chat response had no choices".into());
    }
    Ok(parsed.choices.swap_remove(0).message.content)
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
