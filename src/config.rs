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
    pub vault_path: String,
}

impl Config {
    pub fn from_env() -> Result<Self, Box<dyn Error + Send + Sync>> {
        Ok(Self {
            openrouter_api_key: required("OPENROUTER_API_KEY")?,
            memory_model: required("MEMORY_MODEL")?,
            embed_model: required("EMBED_MODEL")?,
            telegram_bot_token: required("TELEGRAM_BOT_TOKEN")?,
            vault_path: required("VAULT_PATH")?,
        })
    }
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
