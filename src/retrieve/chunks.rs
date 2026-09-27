use std::collections::{HashMap, HashSet};
use std::error::Error;

use turso::{Connection, Value};

use super::vector;

// A note as the chunk index sees it: its best-matching chunk and that chunk's
// cosine score.
pub struct ChunkHit {
    pub path: String,
    pub score: f32,
    pub text: String,
}

// Every note with chunks, best chunk first. Joined against notes so a note
// deleted since --index-chunks ran is not returned. `None` when the chunk index
// was never built -- an experiment that has not run yet, not an error.
pub fn rank_by_chunks(
    connection: &Connection,
    model: &str,
    query_vector: &[f32],
) -> Result<Option<Vec<ChunkHit>>, Box<dyn Error + Send + Sync>> {
    if !chunk_table_exists(connection)? {
        return Ok(None);
    }
    let best = best_chunk_per_note(connection, model, query_vector)?;
    let mut hits = Vec::new();
    for (_, hit) in best {
        hits.push(hit);
    }
    hits.sort_by(|left, right| right.score.partial_cmp(&left.score).unwrap_or(std::cmp::Ordering::Equal));
    Ok(Some(hits))
}

fn chunk_table_exists(connection: &Connection) -> Result<bool, Box<dyn Error + Send + Sync>> {
    crate::db::block_on(async {
        let mut rows = connection
            .query("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'chunks'", ())
            .await?;
        Ok::<bool, Box<dyn Error + Send + Sync>>(rows.next().await?.is_some())
    })?
}

// Three plain scans joined here rather than one SQL join: turso ran the
// three-way join as nested loops -- over two minutes at full CPU on 12k
// chunks -- where each scan alone takes milliseconds.
fn best_chunk_per_note(
    connection: &Connection,
    model: &str,
    query_vector: &[f32],
) -> Result<HashMap<String, ChunkHit>, Box<dyn Error + Send + Sync>> {
    let live = live_notes(connection)?;
    let by_hash = chunks_by_hash(connection, &live)?;
    crate::db::block_on(async {
        let mut rows = connection
            .query("SELECT hash, vector FROM embeddings WHERE model = ?1", [model])
            .await?;
        let mut best: HashMap<String, ChunkHit> = HashMap::new();
        while let Some(row) = rows.next().await? {
            score_chunks_with(&row, &by_hash, query_vector, &mut best)?;
        }
        Ok::<HashMap<String, ChunkHit>, Box<dyn Error + Send + Sync>>(best)
    })?
}

// Notes still in the index, so a note deleted since --index-chunks ran is not
// returned.
fn live_notes(connection: &Connection) -> Result<HashSet<String>, Box<dyn Error + Send + Sync>> {
    crate::db::block_on(async {
        let mut rows = connection.query("SELECT path FROM notes", ()).await?;
        let mut paths = HashSet::new();
        while let Some(row) = rows.next().await? {
            paths.insert(super::required_text(&row, 0)?);
        }
        Ok::<HashSet<String>, Box<dyn Error + Send + Sync>>(paths)
    })?
}

// hash -> (path, text). A hash can repeat when one note holds the same chunk
// twice, so each hash keeps a list.
type ChunksByHash = HashMap<String, Vec<(String, String)>>;

fn chunks_by_hash(
    connection: &Connection,
    live: &HashSet<String>,
) -> Result<ChunksByHash, Box<dyn Error + Send + Sync>> {
    crate::db::block_on(async {
        let mut rows = connection.query("SELECT path, text, embed_hash FROM chunks", ()).await?;
        let mut by_hash: ChunksByHash = HashMap::new();
        while let Some(row) = rows.next().await? {
            let path = super::required_text(&row, 0)?;
            if !live.contains(&path) {
                continue;
            }
            let text = super::required_text(&row, 1)?;
            by_hash.entry(super::required_text(&row, 2)?).or_default().push((path, text));
        }
        Ok::<ChunksByHash, Box<dyn Error + Send + Sync>>(by_hash)
    })?
}

fn score_chunks_with(
    row: &turso::Row,
    by_hash: &ChunksByHash,
    query_vector: &[f32],
    best: &mut HashMap<String, ChunkHit>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let hash = super::required_text(row, 0)?;
    let owners = match by_hash.get(&hash) {
        Some(owners) => owners,
        None => return Ok(()),
    };
    let blob = match row.get_value(1)? {
        Value::Blob(blob) => blob,
        _ => return Err("chunk vector is not a blob".into()),
    };
    let score = vector::cosine(query_vector, &vector::decode(&blob));
    for (path, text) in owners {
        keep_if_better(best, ChunkHit { path: path.clone(), score, text: text.clone() });
    }
    Ok(())
}

fn keep_if_better(best: &mut HashMap<String, ChunkHit>, hit: ChunkHit) {
    let better = match best.get(&hit.path) {
        Some(current) => hit.score > current.score,
        None => true,
    };
    if better {
        best.insert(hit.path.clone(), hit);
    }
}

#[cfg(test)]
#[path = "chunks_tests.rs"]
mod tests;
