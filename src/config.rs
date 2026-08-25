use std::error::Error;

// Every setting the app needs, resolved once at startup from the environment
// (.env is loaded by dotenvy first). The vault is resolved ONLY from
// VAULT_PATH — never through the repo's `roadmap` symlink, so vault access
// does not depend on repo layout.
pub struct Config {
    pub openrouter_api_key: String,
    pub memory_model: String,
    pub embed_model: String,
    pub telegram_bot_token: String,
    pub telegram_allowed_chat_ids: Vec<i64>,
    pub vault_path: String,
}

impl Config {
    pub fn from_env() -> Result<Self, Box<dyn Error + Send + Sync>> {
        let allowed = required("TELEGRAM_ALLOWED_CHAT_IDS")?;
        Ok(Self {
            openrouter_api_key: required("OPENROUTER_API_KEY")?,
            memory_model: required("MEMORY_MODEL")?,
            embed_model: required("EMBED_MODEL")?,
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

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
