use std::collections::HashMap;
use std::error::Error;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::{Value, json};

use super::context::Conversation;
use crate::api::{ChatClient, EmbeddingClient};
use crate::config::Config;
use crate::index::Stats;

const TELEGRAM_MESSAGE_CHARS: usize = 4096;
// Telegram holds a long poll open for this long; the HTTP client must outlast
// it or every idle poll races the client's own timeout.
const POLL_SECONDS: u64 = 30;
const HTTP_TIMEOUT_SECONDS: u64 = POLL_SECONDS + 30;
// After a transport failure, wait before retrying so a persistent outage does
// not spin.
const RETRY_SECONDS: u64 = 3;

#[derive(Deserialize)]
struct TelegramResponse<T> {
    #[serde(rename = "ok")]
    successful: bool,
    result: T,
}

#[derive(Deserialize)]
struct Update {
    update_id: i64,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    chat: Chat,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Chat {
    #[serde(rename = "id")]
    chat_id: i64,
}

struct TelegramClient {
    client: Client,
    base_url: String,
    token: String,
}

struct Gateway<'scope> {
    config: &'scope Config,
    embed: &'scope dyn EmbeddingClient,
    chat: &'scope dyn ChatClient,
    transport: TelegramClient,
    conversations: HashMap<i64, Conversation>,
    stats: Stats,
}

pub fn poll(
    config: &Config,
    embed: &dyn EmbeddingClient,
    stats: Stats,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let transport = TelegramClient::new(&config.telegram_bot_token)?;
    let chat = crate::api::new_chat_client(
        config.openrouter_api_key.clone(),
        config.memory_model.clone(),
    );
    let mut gateway = Gateway {
        config,
        embed,
        chat: &chat,
        transport,
        conversations: HashMap::new(),
        stats,
    };
    println!("  gateway:  polling");
    let mut offset = 0i64;
    loop {
        // A daemon must outlive its errors. A transport blip, a model refusal
        // or one bad note path used to propagate out of here and end the
        // process; the bot then stayed dead until Markus noticed.
        let updates = match gateway.transport.updates(offset) {
            Ok(updates) => updates,
            Err(err) => {
                eprintln!("gateway: getUpdates failed: {}", gateway.transport.redact(&err));
                std::thread::sleep(Duration::from_secs(RETRY_SECONDS));
                continue;
            }
        };
        for update in updates {
            offset = update.update_id + 1;
            gateway.dispatch(update);
        }
    }
}

impl<'scope> Gateway<'scope> {
    // Failing silently would leave Markus watching a bot that never answers, so
    // the error goes to the chat as well as the log.
    fn dispatch(&mut self, update: Update) {
        let chat_id = match &update.message {
            Some(message) => message.chat.chat_id,
            None => return,
        };
        let failure = match self.handle_update(update) {
            Ok(()) => return,
            Err(err) => self.transport.redact(&err),
        };
        eprintln!("gateway: {failure}");
        if let Err(err) = self.transport.send(chat_id, &format!("Failed: {failure}")) {
            eprintln!("gateway: could not report failure: {}", self.transport.redact(&err));
        }
    }

    fn handle_update(&mut self, update: Update) -> Result<(), Box<dyn Error + Send + Sync>> {
        let message = match update.message {
            Some(message) => message,
            None => return Ok(()),
        };
        if !allowed(message.chat.chat_id, &self.config.telegram_allowed_chat_ids) {
            eprintln!(
                "dropped message from non-allowlisted chat {}",
                message.chat.chat_id
            );
            return Ok(());
        }
        let text = match message.text {
            Some(text) => text,
            None => return Ok(()),
        };
        if text.trim() == "/reindex" {
            self.stats = crate::index::rebuild(self.config, self.embed)?;
            return self
                .transport
                .send(message.chat.chat_id, &render_stats(&self.stats));
        }
        self.answer(message.chat.chat_id, &text)
    }

    fn answer(&mut self, chat_id: i64, text: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
        let system = super::prompt::system(&self.config.vault_path, &self.stats.conflicts)?;
        let now = epoch_seconds()?;
        let conversation = conversation_for(&mut self.conversations, chat_id, &system, now);
        conversation.prepare(&system, now);
        conversation
            .messages
            .push(json!({"role":"user","content":text}));
        let executor = super::tools::VaultTools::new(self.config, self.embed);
        let reply = self.chat.complete_with_tools(
            &mut conversation.messages,
            &super::tools::definitions(),
            &executor,
        )?;
        conversation
            .messages
            .push(json!({"role":"assistant","content":reply}));
        self.transport.send(chat_id, &reply)
    }
}

fn conversation_for<'scope>(
    conversations: &'scope mut HashMap<i64, Conversation>,
    chat_id: i64,
    system: &str,
    now: u64,
) -> &'scope mut Conversation {
    conversations
        .entry(chat_id)
        .or_insert_with(|| Conversation::fresh(system, now))
}

fn allowed(chat_id: i64, allowed_ids: &[i64]) -> bool {
    for allowed_id in allowed_ids {
        if *allowed_id == chat_id {
            return true;
        }
    }
    false
}

fn render_stats(stats: &Stats) -> String {
    let mut out = format!(
        "Indexed {} notes and {} links ({} unresolved); {} embedded, {} cached, {} truncated.",
        stats.notes, stats.links, stats.unresolved, stats.embedded, stats.cached, stats.truncated
    );
    if stats.conflicts.is_empty() {
        return out;
    }
    out.push_str(&format!("\nSync conflicts ({}):", stats.conflicts.len()));
    for conflict in &stats.conflicts {
        out.push_str(&format!("\n{conflict}"));
    }
    out
}

impl TelegramClient {
    fn new(token: &str) -> Result<Self, Box<dyn Error + Send + Sync>> {
        // reqwest's blocking client defaults to a 30s timeout, which is exactly
        // the long-poll duration: the bot died on its first idle poll.
        let client = Client::builder()
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECONDS))
            .build()?;
        Ok(Self {
            client,
            base_url: format!("https://api.telegram.org/bot{token}"),
            token: token.to_string(),
        })
    }

    // Every reqwest error renders the full URL, and the URL carries the bot
    // token -- so an unredacted error puts the token in the logs.
    fn redact(&self, err: &dyn std::fmt::Display) -> String {
        err.to_string().replace(&self.token, "<token>")
    }

    fn updates(&self, offset: i64) -> Result<Vec<Update>, Box<dyn Error + Send + Sync>> {
        let response = self
            .client
            .get(format!(
                "{}/getUpdates?offset={offset}&timeout={POLL_SECONDS}",
                self.base_url
            ))
            .send()?;
        let parsed: TelegramResponse<Vec<Update>> = response.error_for_status()?.json()?;
        if !parsed.successful {
            return Err("Telegram getUpdates returned ok=false".into());
        }
        Ok(parsed.result)
    }

    fn send(&self, chat_id: i64, text: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
        for chunk in split_message(text) {
            let response = self
                .client
                .post(format!("{}/sendMessage", self.base_url))
                .json(&json!({"chat_id":chat_id,"text":chunk}))
                .send()?;
            let parsed: TelegramResponse<Value> = response.error_for_status()?.json()?;
            if !parsed.successful {
                return Err("Telegram sendMessage returned ok=false".into());
            }
        }
        Ok(())
    }
}

fn split_message(text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut chunks = Vec::new();
    let mut chunk = String::new();
    for character in text.chars() {
        if chunk.chars().count() == TELEGRAM_MESSAGE_CHARS {
            chunks.push(chunk);
            chunk = String::new();
        }
        chunk.push(character);
    }
    if !chunk.is_empty() {
        chunks.push(chunk);
    }
    chunks
}

fn epoch_seconds() -> Result<u64, Box<dyn Error + Send + Sync>> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

#[cfg(test)]
#[path = "telegram_tests.rs"]
mod tests;
