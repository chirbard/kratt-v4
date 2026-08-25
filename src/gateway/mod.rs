mod context;
mod prompt;
mod telegram;
mod tools;

use std::error::Error;

use crate::config::Config;

pub fn run(config: &Config) -> Result<(), Box<dyn Error + Send + Sync>> {
    let embed = crate::api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let stats = crate::index::rebuild(config, &embed)?;
    telegram::poll(config, &embed, stats)
}
