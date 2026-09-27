mod chunk;
mod chunks;
mod embed;
mod hash;
mod parse;
mod resolve;
mod store;
mod walk;

pub const EMBED_MAX_CHARS: usize = 24_000;

pub use chunk::CHUNK_MAX_CHARS;
pub use chunks::rebuild_chunks;

use std::error::Error;
use std::path::Path;

use turso::Connection;

use crate::api::EmbeddingClient;
use crate::config::Config;

#[derive(Debug)]
struct IndexedNote {
    path: String,
    title: String,
    folder: String,
    body: String,
    embed_input: String,
    embed_hash: String,
    truncated: bool,
    created: Option<String>,
    modified: String,
    words: usize,
    targets: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct Link {
    source_path: String,
    target_path: Option<String>,
    target_raw: String,
    kind: &'static str,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub notes: usize,
    pub links: usize,
    pub unresolved: usize,
    pub embedded: usize,
    pub cached: usize,
    pub truncated: usize,
    // Vault problems worth telling Markus about, not silently swallowed.
    pub conflicts: Vec<String>,
}

pub fn rebuild(
    config: &Config,
    client: &dyn EmbeddingClient,
) -> Result<Stats, Box<dyn Error + Send + Sync>> {
    let connection = crate::db::open_connection()?;
    rebuild_with_connection(&connection, config, client)
}

fn rebuild_with_connection(
    connection: &Connection,
    config: &Config,
    client: &dyn EmbeddingClient,
) -> Result<Stats, Box<dyn Error + Send + Sync>> {
    store::ensure_schema(connection)?;
    let walked = walk::walk(Path::new(&config.vault_path))?;
    let mut notes = Vec::new();
    for file in walked.files {
        let mut note = parse::parse(file);
        hash::prepare(&mut note);
        notes.push(note);
    }
    let links = resolve::resolve(&notes);
    let embeddings = embed::collect(connection, &notes, client, &config.embed_model)?;
    store::replace(connection, &notes, &links, &embeddings.new_vectors)?;
    Ok(Stats {
        notes: notes.len(),
        links: links.len(),
        unresolved: count_unresolved(&links),
        embedded: embeddings.embedded,
        cached: embeddings.cached,
        truncated: embeddings.truncated,
        conflicts: walked.conflicts,
    })
}

fn count_unresolved(links: &[Link]) -> usize {
    let mut unresolved = 0usize;
    for link in links {
        if link.target_path.is_none() {
            unresolved += 1;
        }
    }
    unresolved
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
