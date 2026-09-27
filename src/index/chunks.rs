use std::error::Error;
use std::path::Path;

use turso::{Connection, Value};

use crate::api::EmbeddingClient;
use crate::config::Config;
use crate::db;

use super::embed::{self, EmbedItem, NewVector};

// Chunks are short, so more fit in one embedding request than notes do.
const CHUNK_BATCH_SIZE: usize = 128;

struct Chunk {
    path: String,
    position: usize,
    text: String,
    input: String,
    hash: String,
}

#[derive(Debug, Default)]
pub(crate) struct ChunkStats {
    pub notes: usize,
    pub chunks: usize,
    pub embedded: usize,
    pub cached: usize,
}

// The experimental chunk index: every note split into ~500-character runs of
// lines, each embedded with its path. Built only on request (--index-chunks);
// the bot's search still uses whole notes. Vectors share the notes' cache, so
// a rebuild embeds only chunks whose text changed.
pub fn rebuild_chunks(
    config: &Config,
    client: &dyn EmbeddingClient,
) -> Result<ChunkStats, Box<dyn Error + Send + Sync>> {
    let connection = db::open_connection()?;
    super::store::ensure_schema(&connection)?;
    ensure_chunk_schema(&connection)?;
    let walked = super::walk::walk(Path::new(&config.vault_path))?;
    let mut chunks = Vec::new();
    let mut notes = 0usize;
    for file in walked.files {
        let note = super::parse::parse(file);
        notes += 1;
        chunks.extend(chunks_of(&note.path, &note.body));
    }
    let mut items = Vec::new();
    for chunk in &chunks {
        items.push(EmbedItem { hash: &chunk.hash, input: &chunk.input });
    }
    let outcome = embed::collect_items(&connection, &items, client, &config.embed_model, CHUNK_BATCH_SIZE)?;
    replace_chunks(&connection, &chunks, &outcome.new_vectors)?;
    Ok(ChunkStats { notes, chunks: chunks.len(), embedded: outcome.embedded, cached: outcome.cached })
}

fn chunks_of(path: &str, body: &str) -> Vec<Chunk> {
    let texts = super::chunk::split(body);
    let mut chunks = Vec::new();
    let mut position = 0usize;
    while position < texts.len() {
        let input = format!("{path}\n\n{}", texts[position]);
        chunks.push(Chunk {
            path: path.to_string(),
            position,
            hash: super::hash::sha256(&input),
            text: texts[position].clone(),
            input,
        });
        position += 1;
    }
    chunks
}

fn ensure_chunk_schema(connection: &Connection) -> Result<(), Box<dyn Error + Send + Sync>> {
    db::with_write_lock(|| {
        db::block_on(async {
            connection.execute("CREATE TABLE IF NOT EXISTS chunks (path TEXT NOT NULL, position INTEGER NOT NULL, text TEXT NOT NULL, embed_hash TEXT NOT NULL, PRIMARY KEY (path, position))", ()).await?;
            Ok::<(), Box<dyn Error + Send + Sync>>(())
        })?
    })
}

fn replace_chunks(
    connection: &Connection,
    chunks: &[Chunk],
    vectors: &[NewVector],
) -> Result<(), Box<dyn Error + Send + Sync>> {
    db::with_write_lock(|| {
        db::block_on(async {
            connection.execute("BEGIN IMMEDIATE", ()).await?;
            let result = replace_chunk_rows(connection, chunks, vectors).await;
            match result {
                Ok(()) => connection.execute("COMMIT", ()).await?,
                Err(err) => {
                    let _ = connection.execute("ROLLBACK", ()).await;
                    return Err(err);
                }
            };
            Ok::<(), Box<dyn Error + Send + Sync>>(())
        })?
    })
}

async fn replace_chunk_rows(
    connection: &Connection,
    chunks: &[Chunk],
    vectors: &[NewVector],
) -> Result<(), Box<dyn Error + Send + Sync>> {
    super::store::insert_vectors(connection, vectors).await?;
    connection.execute("DELETE FROM chunks", ()).await?;
    for chunk in chunks {
        let params = vec![
            Value::Text(chunk.path.clone()),
            Value::Integer(chunk.position as i64),
            Value::Text(chunk.text.clone()),
            Value::Text(chunk.hash.clone()),
        ];
        connection.execute("INSERT INTO chunks (path, position, text, embed_hash) VALUES (?1, ?2, ?3, ?4)", params).await?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "chunks_tests.rs"]
mod tests;
