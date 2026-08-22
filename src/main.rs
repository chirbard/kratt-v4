#![deny(clippy::disallowed_methods)]
#![warn(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::wildcard_imports,
    clippy::min_ident_chars
)]

mod api;
mod config;
mod db;
mod index;
mod paths;
mod timeutil;

use std::error::Error;

use api::{ChatClient, EmbeddingClient};
use config::Config;

type MainResult<Output> = Result<Output, Box<dyn Error + Send + Sync>>;

// `kratt-v4` prints the resolved wiring and nothing else -- it stays free of
// network calls so it is worth running to check config. `--smoke` makes one
// live chat and one live embedding call; `--index` rebuilds the vault index.
// Indexing moves to startup in step 3, once there is a gateway to start.
fn main() -> MainResult<()> {
    let _ = dotenvy::dotenv();
    let config = Config::from_env()?;
    report_startup(&config)?;
    for argument in std::env::args() {
        if argument == "--smoke" {
            return run_smoke(&config);
        }
        if argument == "--index" {
            return run_index(&config);
        }
    }
    Ok(())
}

fn run_index(config: &Config) -> MainResult<()> {
    let client = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let stats = index::rebuild(config, &client)?;
    println!(
        "  index:    {} notes, {} links ({} unresolved), {} embedded, {} cached, {} truncated",
        stats.notes, stats.links, stats.unresolved, stats.embedded, stats.cached, stats.truncated
    );
    Ok(())
}

fn report_startup(config: &Config) -> MainResult<()> {
    let _connection = db::open_connection()?;
    println!("kratt-v4 {}", timeutil::timestamp_now());
    println!("  vault:    {}", config.vault_path);
    println!("  data dir: {}", paths::data_dir());
    println!("  chat:     {}", config.memory_model);
    println!("  embed:    {}", config.embed_model);
    println!(
        "  telegram: token set ({} chars)",
        config.telegram_bot_token.len()
    );
    Ok(())
}

fn run_smoke(config: &Config) -> MainResult<()> {
    let chat = api::new_chat_client(
        config.openrouter_api_key.clone(),
        config.memory_model.clone(),
    );
    let answer = chat.complete(Some("Answer with one word."), "Say: ready")?;
    println!("  chat ok:  {}", answer.trim());
    let embed = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let vectors = embed.embed(&[String::from("kratt-v4 smoke test")])?;
    println!("  embed ok: {} vector(s)", vectors.len());
    smoke_write()?;
    Ok(())
}

// Writes through the same lock every future write pass must use, and records
// the day the check ran.
fn smoke_write() -> MainResult<()> {
    let connection = db::open_connection()?;
    db::with_write_lock(|| {
        db::block_on(async {
            connection
                .execute("CREATE TABLE IF NOT EXISTS smoke (day TEXT)", ())
                .await?;
            connection
                .execute(
                    "INSERT INTO smoke (day) VALUES (?1)",
                    [timeutil::today_iso()],
                )
                .await?;
            Ok::<(), Box<dyn Error + Send + Sync>>(())
        })?
    })?;
    println!("  db ok:    {}", paths::data_file("kratt.db"));
    Ok(())
}
