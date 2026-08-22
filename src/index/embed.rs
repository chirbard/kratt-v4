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
    let mut missing = Vec::new();
    let mut cached = 0usize;
    let mut truncated = 0usize;
    for note in notes {
        if note.truncated {
            truncated += 1;
        }
        if cache_contains(connection, &note.embed_hash, model)? {
            cached += 1;
        } else {
            missing.push(note);
        }
    }
    embed_batches(missing, client, model, cached, truncated)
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
    missing: Vec<&IndexedNote>,
    client: &dyn EmbeddingClient,
    model: &str,
    cached: usize,
    truncated: usize,
) -> Result<Outcome, Box<dyn Error + Send + Sync>> {
    let mut outcome = Outcome {
        new_vectors: Vec::new(),
        embedded: 0,
        cached,
        truncated,
    };
    let mut start = 0usize;
    while start < missing.len() {
        let end = usize::min(start + BATCH_SIZE, missing.len());
        embed_batch(&missing[start..end], client, model, &mut outcome)?;
        start = end;
    }
    Ok(outcome)
}

fn embed_batch(
    notes: &[&IndexedNote],
    client: &dyn EmbeddingClient,
    model: &str,
    outcome: &mut Outcome,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut texts = Vec::new();
    for note in notes {
        texts.push(note.embed_input.clone());
    }
    let vectors = client.embed(&texts)?;
    if vectors.len() != notes.len() {
        return Err("embedding response count does not match request".into());
    }
    let mut index = 0usize;
    while index < notes.len() {
        outcome.new_vectors.push(NewVector {
            hash: notes[index].embed_hash.clone(),
            model: model.to_string(),
            vector: vectors[index].clone(),
        });
        index += 1;
    }
    outcome.embedded += notes.len();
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
