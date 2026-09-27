use std::error::Error;

use turso::Connection;

use crate::api::EmbeddingClient;
use crate::db;

use super::IndexedNote;

const BATCH_SIZE: usize = 32;

pub(super) struct NewVector {
    pub(super) hash: String,
    pub(super) model: String,
    pub(super) vector: Vec<f64>,
}

// One text to embed and the hash it is cached under. Notes and chunks share
// the cache, so a chunk whose text did not change is never embedded again.
pub(super) struct EmbedItem<'text> {
    pub(super) hash: &'text str,
    pub(super) input: &'text str,
}

pub(super) struct Outcome {
    pub(super) new_vectors: Vec<NewVector>,
    pub(super) embedded: usize,
    pub(super) cached: usize,
    pub(super) truncated: usize,
}

pub(super) fn collect(
    connection: &Connection,
    notes: &[IndexedNote],
    client: &dyn EmbeddingClient,
    model: &str,
) -> Result<Outcome, Box<dyn Error + Send + Sync>> {
    let mut items = Vec::new();
    let mut truncated = 0usize;
    for note in notes {
        if note.truncated {
            truncated += 1;
        }
        items.push(EmbedItem { hash: &note.embed_hash, input: &note.embed_input });
    }
    let mut outcome = collect_items(connection, &items, client, model, BATCH_SIZE)?;
    outcome.truncated = truncated;
    Ok(outcome)
}

pub(super) fn collect_items(
    connection: &Connection,
    items: &[EmbedItem],
    client: &dyn EmbeddingClient,
    model: &str,
    batch_size: usize,
) -> Result<Outcome, Box<dyn Error + Send + Sync>> {
    let mut missing = Vec::new();
    let mut cached = 0usize;
    for item in items {
        if cache_contains(connection, item.hash, model)? {
            cached += 1;
        } else {
            missing.push(item);
        }
    }
    embed_batches(&missing, client, model, cached, batch_size)
}

fn cache_contains(
    connection: &Connection,
    hash: &str,
    model: &str,
) -> Result<bool, Box<dyn Error + Send + Sync>> {
    db::block_on(async {
        let mut rows = connection
            .query(
                "SELECT 1 FROM embeddings WHERE hash = ?1 AND model = ?2 LIMIT 1",
                [hash, model],
            )
            .await?;
        Ok::<bool, Box<dyn Error + Send + Sync>>(rows.next().await?.is_some())
    })?
}

fn embed_batches(
    missing: &[&EmbedItem],
    client: &dyn EmbeddingClient,
    model: &str,
    cached: usize,
    batch_size: usize,
) -> Result<Outcome, Box<dyn Error + Send + Sync>> {
    let mut outcome = Outcome {
        new_vectors: Vec::new(),
        embedded: 0,
        cached,
        truncated: 0,
    };
    let mut start = 0usize;
    while start < missing.len() {
        let end = usize::min(start + batch_size, missing.len());
        embed_batch(&missing[start..end], client, model, &mut outcome)?;
        start = end;
    }
    Ok(outcome)
}

fn embed_batch(
    items: &[&EmbedItem],
    client: &dyn EmbeddingClient,
    model: &str,
    outcome: &mut Outcome,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut texts = Vec::new();
    for item in items {
        texts.push(item.input.to_string());
    }
    let vectors = client.embed(&texts)?;
    if vectors.len() != items.len() {
        return Err("embedding response count does not match request".into());
    }
    let mut index = 0usize;
    while index < items.len() {
        outcome.new_vectors.push(NewVector {
            hash: items[index].hash.to_string(),
            model: model.to_string(),
            vector: vectors[index].clone(),
        });
        index += 1;
    }
    outcome.embedded += items.len();
    Ok(())
}

pub(super) fn vector_blob(vector: &[f64]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vector.len() * size_of::<f32>());
    for value in vector {
        bytes.extend_from_slice(&(*value as f32).to_le_bytes());
    }
    bytes
}

#[cfg(test)]
#[path = "embed_tests.rs"]
mod tests;
