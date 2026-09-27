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

// The code's map is modules below plus the mode table after them. Both are
// the real thing, not a description of it: the modules are what compiles, and
// the table is what `main` dispatches on and what `--help` prints -- so this
// file cannot drift from what the program does. Read this file first.
mod api; // OpenRouter clients: chat with tools, embeddings, Jev decisions; logs every call
mod config; // Every setting, read once from .env (see .env.example)
mod db; // Turso (SQLite) connection and the write lock
mod gateway; // The Telegram bot: poll loop, tools, conversation lifetime, system prompt
mod git; // The vault's git history, read-only: what changed lately
mod index; // Walks notes/ into notes, links and cached embeddings; also the experimental chunk index
mod paths; // Where kratt keeps its own data (KRATT_DATA_DIR), never the vault
mod retrieve; // Search, read, find and compare: everything that answers "which note?"
mod timeutil; // Dates without a date library
mod vault; // Path confinement: the model can only ever read inside notes/

use std::error::Error;

use api::{ChatClient, EmbeddingClient};
use config::Config;

type MainResult<Output> = Result<Output, Box<dyn Error + Send + Sync>>;

// How many notes a search returns. Enough to give the model somewhere to
// follow wikilinks from, few enough that the whole result set stays readable.
const SEARCH_LIMIT: usize = 8;

const ABOUT: &str = "\
kratt-v4 -- a reader over an Obsidian vault that answers over Telegram.
It points at notes; it never edits them.";

#[derive(PartialEq)]
enum Kind {
    // Runs one piece of the bot on its own and prints what the model would get.
    Tool,
    // A measurement behind a design decision. Costs money per run.
    Experiment,
}

struct Mode {
    flag: &'static str,
    argument: &'static str,
    required: bool,
    kind: Kind,
    summary: &'static str,
    run: fn(&Config, &str) -> MainResult<()>,
}

// Every way to run kratt besides the bot itself. Adding a mode means adding a
// row here; `--help` and dispatch both read this, and a test fails if the two
// ever disagree.
const MODES: &[Mode] = &[
    Mode { flag: "--index", argument: "", required: false, kind: Kind::Tool, summary: "rebuild the index of notes/, then exit", run: run_index },
    Mode { flag: "--search", argument: "<query>", required: true, kind: Kind::Tool, summary: "cosine search, as the bot's search_notes tool sees it", run: run_search },
    Mode { flag: "--read", argument: "<path>", required: true, kind: Kind::Tool, summary: "one note with its backlinks, as read_note sees it", run: run_read },
    Mode { flag: "--recent", argument: "[days]", required: false, kind: Kind::Tool, summary: "notes changed in git lately, as recent_changes sees it", run: run_recent },
    Mode { flag: "--find", argument: "<description>", required: true, kind: Kind::Tool, summary: "the one note that matches, or none: cosine shortlist, Jev picks", run: run_find },
    Mode { flag: "--smoke", argument: "", required: false, kind: Kind::Tool, summary: "one live chat call and one embedding call, to prove the keys work", run: run_smoke },
    Mode { flag: "--index-chunks", argument: "", required: false, kind: Kind::Experiment, summary: "split notes into ~500-char chunks and embed them for --compare (~$0.01 once, cached after)", run: run_index_chunks },
    Mode { flag: "--compare", argument: "<description>", required: true, kind: Kind::Experiment, summary: "RAG vs RAG + Jev (top 10 and 30) vs RAG + Qwen vs pure Jev vs head to head, with time and cost (~$0.05)", run: run_compare },
];

fn main() -> MainResult<()> {
    let arguments: Vec<String> = std::env::args().collect();
    let flag = match arguments.get(1) {
        Some(flag) => flag.as_str(),
        None => "",
    };
    if flag == "--help" || flag == "-h" {
        print!("{}", help());
        return Ok(());
    }
    // Resolved before config is loaded, so a typo fails fast instead of
    // falling through to the bot -- which polls Telegram with the real token.
    let mode = mode_for(flag)?;
    let _ = dotenvy::dotenv();
    let config = Config::from_env()?;
    report_startup(&config)?;
    match mode {
        Some(mode) => run_mode(mode, &config, &rest_of(&arguments, 2)),
        None => gateway::run(&config),
    }
}

// No flag is the bot. Anything else must be a known mode.
fn mode_for(flag: &str) -> MainResult<Option<&'static Mode>> {
    if flag.is_empty() {
        return Ok(None);
    }
    for mode in MODES {
        if mode.flag == flag {
            return Ok(Some(mode));
        }
    }
    Err(format!("unknown mode {flag} -- kratt-v4 --help lists them").into())
}

fn run_mode(mode: &Mode, config: &Config, argument: &str) -> MainResult<()> {
    if mode.required && argument.trim().is_empty() {
        return Err(format!("usage: kratt-v4 {} {}", mode.flag, mode.argument).into());
    }
    (mode.run)(config, argument)
}

fn help() -> String {
    let mut out = format!("{ABOUT}\n\n  kratt-v4{:<24}run the bot: index notes/, then answer on Telegram\n", "");
    out.push_str("\nTools -- one piece of the bot, printing what the model would be handed:\n");
    out.push_str(&help_rows(&Kind::Tool));
    out.push_str("\nExperiments -- measurements behind design decisions, cost money per run:\n");
    out.push_str(&help_rows(&Kind::Experiment));
    out.push_str("\nSettings: .env (see .env.example). Why things are the way they are: roadmap/roadmap.md\n");
    out
}

fn help_rows(kind: &Kind) -> String {
    let mut rows = String::new();
    for mode in MODES {
        if &mode.kind == kind {
            let usage = format!("{} {}", mode.flag, mode.argument);
            rows.push_str(&format!("  {:<32}{}\n", usage.trim_end(), mode.summary));
        }
    }
    rows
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
fn run_search(config: &Config, query: &str) -> MainResult<()> {
    let client = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let hits = retrieve::search(config, &client, query, SEARCH_LIMIT)?;
    println!("{}", retrieve::render_results(query, &hits));
    Ok(())
}

// `--find <description>` names the one note that matches, or says none does:
// cosine shortlists, Jev picks. Prints the shortlist too, so a miss shows
// whether cosine never found the note or Jev chose wrongly.
fn run_find(config: &Config, description: &str) -> MainResult<()> {
    let embed = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let decider = api::new_decision_client(
        config.openrouter_api_key.clone(),
        config.jev_model.clone(),
    );
    let found = retrieve::find(config, &embed, &decider, description)?;
    println!("{}", retrieve::render_found(&found));
    Ok(())
}

// `--compare <description>` runs the experiment behind --find: plain RAG, RAG
// re-scored by Jev and by a dedicated reranker, Jev scoring every note, and a
// head-to-head of the leaders -- each with measured time and reported cost.
// Sends every note's excerpt on each run -- ~$0.05.
fn run_compare(config: &Config, description: &str) -> MainResult<()> {
    let embed = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let decider = api::new_decision_client(
        config.openrouter_api_key.clone(),
        config.jev_model.clone(),
    );
    let reranker = api::new_rerank_client(
        config.openrouter_api_key.clone(),
        config.rerank_model.clone(),
    );
    let readers = retrieve::Readers {
        embed: &embed,
        decider: &decider,
        reranker: &reranker,
    };
    let comparison = retrieve::compare(config, &readers, description)?;
    println!("{}", retrieve::render_comparison(description, &comparison));
    Ok(())
}

// `--recent [days]` prints the change map the model is handed, so recency can
// be checked without a Telegram round trip -- same purpose as --search/--read.
fn run_recent(config: &Config, days: &str) -> MainResult<()> {
    let window = days.trim().parse::<u64>().unwrap_or(7);
    println!("{}", git::recent_changes(&config.vault_path, window)?);
    Ok(())
}

fn run_read(config: &Config, path: &str) -> MainResult<()> {
    let note = retrieve::read(config, path)?;
    println!("{}", retrieve::render_note(&note));
    Ok(())
}

fn run_index(config: &Config, _no_argument: &str) -> MainResult<()> {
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

// The chunk index is an experiment beside the whole-note one: --compare reads
// it, the bot does not. Rerun after notes change; unchanged chunks are cached.
fn run_index_chunks(config: &Config, _no_argument: &str) -> MainResult<()> {
    let client = api::new_embed_client(
        config.openrouter_api_key.clone(),
        config.embed_model.clone(),
    );
    let stats = index::rebuild_chunks(config, &client)?;
    println!(
        "  chunks:   {} notes into {} chunks, {} embedded, {} cached",
        stats.notes, stats.chunks, stats.embedded, stats.cached
    );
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

fn run_smoke(config: &Config, _no_argument: &str) -> MainResult<()> {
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

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
