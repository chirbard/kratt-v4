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
mod gateway;
mod git;
mod index;
mod paths;
mod retrieve;
mod timeutil;
mod vault;

use std::error::Error;

use api::{ChatClient, EmbeddingClient};
use config::Config;

type MainResult<Output> = Result<Output, Box<dyn Error + Send + Sync>>;

// How many notes a search returns. Enough to give the model somewhere to
// follow wikilinks from, few enough that the whole result set stays readable.
const SEARCH_LIMIT: usize = 8;

// `kratt-v4` with no flag indexes the vault and runs the Telegram gateway.
// Each flag instead runs one piece on its own and exits: `--smoke` makes one
// live chat and one live embedding call; `--index` rebuilds the vault index;
// `--search <query>`, `--read <path>`, `--recent [days]` and
// `--find <description>` print exactly what the model would be handed;
// `--compare <description>` sets RAG, RAG + Jev and pure Jev side by side.
fn main() -> MainResult<()> {
    let _ = dotenvy::dotenv();
    let config = Config::from_env()?;
    report_startup(&config)?;
    let arguments: Vec<String> = std::env::args().collect();
    let mut index = 1usize;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--smoke" => return run_smoke(&config),
            "--index" => return run_index(&config),
            "--search" => return run_search(&config, rest_of(&arguments, index + 1)),
            "--read" => return run_read(&config, rest_of(&arguments, index + 1)),
            "--recent" => return run_recent(&config, rest_of(&arguments, index + 1)),
            "--find" => return run_find(&config, rest_of(&arguments, index + 1)),
            "--compare" => return run_compare(&config, rest_of(&arguments, index + 1)),
            _ => index += 1,
        }
    }
    gateway::run(&config)
}

fn rest_of(arguments: &[String], from: usize) -> String {
    let mut joined = String::new();
    let mut index = from;
    while index < arguments.len() {
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(&arguments[index]);
        index += 1;
    }
    joined
}

// Prints what the model would be handed, verbatim. Human-readable
// debuggability is a v1 requirement: if an answer is wrong, the first question
// is always what retrieval actually returned.
fn run_search(config: &Config, query: String) -> MainResult<()> {
    if query.is_empty() {
        return Err("usage: kratt-v4 --search <query>".into());
    }
    let client = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let hits = retrieve::search(config, &client, &query, SEARCH_LIMIT)?;
    println!("{}", retrieve::render_results(&query, &hits));
    Ok(())
}

// `--find <description>` names the one note that matches, or says none does:
// cosine shortlists, Jev picks. Prints the shortlist too, so a miss shows
// whether cosine never found the note or Jev chose wrongly.
fn run_find(config: &Config, description: String) -> MainResult<()> {
    if description.is_empty() {
        return Err("usage: kratt-v4 --find <description>".into());
    }
    let embed = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let decider = api::new_decision_client(
        config.openrouter_api_key.clone(),
        config.jev_model.clone(),
    );
    let found = retrieve::find(config, &embed, &decider, &description)?;
    println!("{}", retrieve::render_found(&found));
    Ok(())
}

// `--compare <description>` runs the experiment behind --find: plain RAG, RAG
// re-scored by Jev, and Jev scoring every note, each with its measured time
// and reported cost. Sends every note's excerpt on each run -- ~$0.04.
fn run_compare(config: &Config, description: String) -> MainResult<()> {
    if description.is_empty() {
        return Err("usage: kratt-v4 --compare <description>".into());
    }
    let embed = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let decider = api::new_decision_client(
        config.openrouter_api_key.clone(),
        config.jev_model.clone(),
    );
    let listings = retrieve::compare(config, &embed, &decider, &description)?;
    println!("{}", retrieve::render_comparison(&description, &listings));
    Ok(())
}

// `--recent [days]` prints the change map the model is handed, so recency can
// be checked without a Telegram round trip -- same purpose as --search/--read.
fn run_recent(config: &Config, days: String) -> MainResult<()> {
    let window = days.trim().parse::<u64>().unwrap_or(7);
    println!("{}", git::recent_changes(&config.vault_path, window)?);
    Ok(())
}

fn run_read(config: &Config, path: String) -> MainResult<()> {
    if path.is_empty() {
        return Err("usage: kratt-v4 --read <path>".into());
    }
    let note = retrieve::read(config, &path)?;
    println!("{}", retrieve::render_note(&note));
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
    report_conflicts(&stats.conflicts);
    Ok(())
}

// Not indexed, but not hidden either: a conflict copy is a divergent version of
// a real note, so it must stay out of retrieval -- while still being something
// Markus wants to hear about.
fn report_conflicts(conflicts: &[String]) {
    if conflicts.is_empty() {
        return;
    }
    println!("  conflicts: {} unresolved sync conflicts", conflicts.len());
    for conflict in conflicts {
        println!("    {conflict}");
    }
}

fn report_startup(config: &Config) -> MainResult<()> {
    let _connection = db::open_connection()?;
    println!("kratt-v4 {}", timeutil::timestamp_now());
    println!("  vault:    {}", config.vault_path);
    println!("  data dir: {}", paths::data_dir());
    println!("  chat:     {}", config.chat_model);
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
        config.chat_model.clone(),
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
