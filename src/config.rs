use std::error::Error;

// Pinned, not the moving `~typesafe/jev-latest` alias: every measurement in
// the roadmap was taken on 1.13, and a silent model change would invalidate
// them without anyone noticing.
const DEFAULT_JEV_MODEL: &str = "typesafe/jev-1.13";
// The reranker --compare sets against Jev.
const DEFAULT_RERANK_MODEL: &str = "qwen/qwen3-reranker-8b";

// Every setting the app needs, resolved once at startup from the environment
// (.env is loaded by dotenvy first). The vault is resolved ONLY from
// VAULT_PATH — never through the repo's `roadmap` symlink, so vault access
// does not depend on repo layout.
pub struct Config {
    pub openrouter_api_key: String,
    pub chat_model: String,
    pub embed_model: String,
    pub jev_model: String,
    pub rerank_model: String,
    pub telegram_bot_token: String,
    pub telegram_allowed_chat_ids: Vec<i64>,
    pub vault_path: String,
}

impl Config {
    pub fn from_env() -> Result<Self, Box<dyn Error + Send + Sync>> {
        let allowed = required("TELEGRAM_ALLOWED_CHAT_IDS")?;
        Ok(Self {
            openrouter_api_key: required("OPENROUTER_API_KEY")?,
            chat_model: required("CHAT_MODEL")?,
            embed_model: required("EMBED_MODEL")?,
            jev_model: optional("JEV_MODEL", DEFAULT_JEV_MODEL),
            rerank_model: optional("RERANK_MODEL", DEFAULT_RERANK_MODEL),
            telegram_bot_token: required("TELEGRAM_BOT_TOKEN")?,
            telegram_allowed_chat_ids: parse_chat_ids(&allowed)?,
            vault_path: required("VAULT_PATH")?,
        })
    }
}

fn parse_chat_ids(value: &str) -> Result<Vec<i64>, Box<dyn Error + Send + Sync>> {
    let mut ids = Vec::new();
    for part in value.split(',') {
        let chat_id = part.trim().parse::<i64>()?;
        ids.push(chat_id);
    }
    if ids.is_empty() {
        return Err("TELEGRAM_ALLOWED_CHAT_IDS must contain a chat ID".into());
    }
    Ok(ids)
}

fn required(key: &str) -> Result<String, Box<dyn Error + Send + Sync>> {
    let value = match std::env::var(key) {
        Ok(value) => value,
        Err(_) => return Err(format!("missing required env var {key} (see .env.example)").into()),
    };
    if value.trim().is_empty() {
        return Err(format!("env var {key} is empty (see .env.example)").into());
    }
    Ok(value)
}

// Optional so an existing .env keeps working when a new setting appears -- a
// new required variable would take down a deployed bot on its next restart.
fn optional(key: &str, default: &str) -> String {
    match std::env::var(key) {
        Ok(value) if !value.trim().is_empty() => value,
        _ => default.to_string(),
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
