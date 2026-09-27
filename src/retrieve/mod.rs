mod backlinks;
mod chunks;
mod compare;
mod find;
mod format;
#[cfg(test)]
mod test_support;
mod vector;

use std::error::Error;
use std::path::Path;

use turso::{Connection, Value};

use crate::api::EmbeddingClient;
use crate::config::Config;
use crate::vault;

pub use compare::{Readers, compare, render_comparison};
pub use find::{find, render_found};
pub use format::{render_note, render_results};

// How much of a note's body the read tool returns. Notes are not chunked, so a
// long note arrives whole; this only guards against one note eating the whole
// context window. See the truncation note in the roadmap.
const READ_MAX_CHARS: usize = 24_000;

#[derive(Debug, PartialEq, Eq)]
pub struct Backlink {
    pub source: String,
    pub kind: String,
}

#[derive(Debug)]
pub struct Hit {
    pub path: String,
    pub created: Option<String>,
    pub modified: String,
    pub score: f32,
    pub backlinks: Vec<Backlink>,
    pub folder_note: Option<String>,
}

#[derive(Debug)]
pub struct NoteView {
    pub path: String,
    pub created: Option<String>,
    pub modified: String,
    pub body: String,
    pub truncated: bool,
    pub backlinks: Vec<Backlink>,
    pub folder_note: Option<String>,
}

struct Candidate {
    path: String,
    created: Option<String>,
    modified: String,
    score: f32,
}

pub fn search(
    config: &Config,
    client: &dyn EmbeddingClient,
    query: &str,
    limit: usize,
) -> Result<Vec<Hit>, Box<dyn Error + Send + Sync>> {
    Ok(search_costed(config, client, query, limit)?.hits)
}

// A search with everything --compare needs to judge it: the top hits, every
// note's path in cosine order (so a note another method found can be placed --
// 11th and 700th call for different fixes), and what the embedding cost.
pub struct Ranking {
    pub hits: Vec<Hit>,
    pub order: Vec<String>,
    pub cost: Option<f64>,
    // Kept so the chunk index can be searched with the same query embedding.
    pub query_vector: Vec<f32>,
}

// Same search, with what the query embedding cost -- so the RAG list in
// --compare carries a measured price like the Jev lists do.
pub fn search_costed(
    config: &Config,
    client: &dyn EmbeddingClient,
    query: &str,
    limit: usize,
) -> Result<Ranking, Box<dyn Error + Send + Sync>> {
    let connection = crate::db::open_connection()?;
    let embedded = client.embed_costed(&[query.to_string()])?;
    let query_vector = match embedded.value.first() {
        Some(vector) => to_f32(vector),
        None => return Err("embedding response was empty".into()),
    };
    let mut candidates = score_all(&connection, &config.embed_model, &query_vector)?;
    candidates.sort_by(|left, right| {
        right
            .score
            .partial_cmp(&left.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut order = Vec::new();
    for candidate in &candidates {
        order.push(candidate.path.clone());
    }
    candidates.truncate(limit);
    Ok(Ranking {
        hits: attach_backlinks(&connection, candidates)?,
        order,
        cost: embedded.cost,
        query_vector,
    })
}

pub fn read(config: &Config, requested: &str) -> Result<NoteView, Box<dyn Error + Send + Sync>> {
    let notes = vault::notes_root(&config.vault_path)?;
    let canonical = resolve_request(&notes, requested)?;
    let path = vault::relative_path(&notes, &canonical)?;
    let body = std::fs::read_to_string(&canonical)?;
    let connection = crate::db::open_connection()?;
    let (created, modified) = dates_for(&connection, &path)?;
    let (body, truncated) = clamp(body);
    Ok(NoteView {
        path: path.clone(),
        created,
        modified,
        body,
        truncated,
        backlinks: backlinks::incoming(&connection, &path)?,
        folder_note: backlinks::folder_note(&connection, &path)?,
    })
}

// The model supplies this path, so it is treated as untrusted input: accepted
// either vault-relative ("notes/Cars/Kruv.md") or notes-relative, then
// canonicalized and required to stay under the notes root.
fn resolve_request(
    notes: &Path,
    requested: &str,
) -> Result<std::path::PathBuf, Box<dyn Error + Send + Sync>> {
    let trimmed = requested.trim();
    if trimmed.is_empty() {
        return Err("empty path".into());
    }
    let relative = trimmed.strip_prefix("notes/").unwrap_or(trimmed);
    vault::confined_path(notes, &notes.join(relative))
}

fn clamp(body: String) -> (String, bool) {
    if body.chars().count() <= READ_MAX_CHARS {
        return (body, false);
    }
    let mut clamped = String::new();
    for character in body.chars().take(READ_MAX_CHARS) {
        clamped.push(character);
    }
    (clamped, true)
}

fn to_f32(values: &[f64]) -> Vec<f32> {
    let mut converted = Vec::with_capacity(values.len());
    for value in values {
        converted.push(*value as f32);
    }
    converted
}

// Full scan: ~1400 vectors of 1024 floats is a few milliseconds and exactly
// right, which is why V4 skips the vector index entirely. The model filter
// matters -- a table mid-migration holds vectors from two models, and only the
// current one is comparable.
fn score_all(
    connection: &Connection,
    model: &str,
    query_vector: &[f32],
) -> Result<Vec<Candidate>, Box<dyn Error + Send + Sync>> {
    crate::db::block_on(async {
        let sql = "SELECT n.path, n.title, n.created, n.modified, e.vector \
                   FROM notes n JOIN embeddings e \
                   ON e.hash = n.embed_hash AND e.model = ?1";
        let mut rows = connection.query(sql, [model]).await?;
        let mut candidates = Vec::new();
        while let Some(row) = rows.next().await? {
            candidates.push(candidate_from(&row, query_vector)?);
        }
        Ok::<Vec<Candidate>, Box<dyn Error + Send + Sync>>(candidates)
    })?
}

fn candidate_from(
    row: &turso::Row,
    query_vector: &[f32],
) -> Result<Candidate, Box<dyn Error + Send + Sync>> {
    let blob = match row.get_value(4)? {
        Value::Blob(blob) => blob,
        _ => return Err("embedding vector is not a blob".into()),
    };
    Ok(Candidate {
        path: required_text(row, 0)?,
        created: optional_text(row, 2)?,
        modified: required_text(row, 3)?,
        score: vector::cosine(query_vector, &vector::decode(&blob)),
    })
}

// Backlinks are fetched only for the notes actually returned: two indexed
// lookups per hit, rather than per note in the vault.
fn attach_backlinks(
    connection: &Connection,
    candidates: Vec<Candidate>,
) -> Result<Vec<Hit>, Box<dyn Error + Send + Sync>> {
    let mut hits = Vec::new();
    for candidate in candidates {
        hits.push(Hit {
            backlinks: backlinks::incoming(connection, &candidate.path)?,
            folder_note: backlinks::folder_note(connection, &candidate.path)?,
            path: candidate.path,
            created: candidate.created,
            modified: candidate.modified,
            score: candidate.score,
        });
    }
    Ok(hits)
}

fn dates_for(
    connection: &Connection,
    path: &str,
) -> Result<(Option<String>, String), Box<dyn Error + Send + Sync>> {
    crate::db::block_on(async {
        let sql = "SELECT created, modified FROM notes WHERE path = ?1";
        let mut rows = connection.query(sql, [path]).await?;
        let row = match rows.next().await? {
            Some(row) => row,
            None => return Ok((None, String::from("unindexed"))),
        };
        Ok((optional_text(&row, 0)?, required_text(&row, 1)?))
    })?
}

fn required_text(row: &turso::Row, column: usize) -> Result<String, Box<dyn Error + Send + Sync>> {
    match row.get_value(column)? {
        Value::Text(text) => Ok(text),
        other => Err(format!("expected text at column {column}, got {other:?}").into()),
    }
}

fn optional_text(
    row: &turso::Row,
    column: usize,
) -> Result<Option<String>, Box<dyn Error + Send + Sync>> {
    match row.get_value(column)? {
        Value::Text(text) => Ok(Some(text)),
        Value::Null => Ok(None),
        other => Err(format!("expected text or null at column {column}, got {other:?}").into()),
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
