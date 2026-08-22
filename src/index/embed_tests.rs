use super::*;
use std::sync::Mutex;
use turso::Builder;

use crate::index::store;

struct FakeClient {
    calls: Mutex<Vec<Vec<String>>>,
}

impl FakeClient {
    fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
        }
    }

    fn call_count(&self) -> usize {
        match self.calls.lock() {
            Ok(calls) => calls.len(),
            Err(poisoned) => poisoned.into_inner().len(),
        }
    }
}

impl EmbeddingClient for FakeClient {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f64>>, Box<dyn Error + Send + Sync>> {
        match self.calls.lock() {
            Ok(mut calls) => calls.push(texts.to_vec()),
            Err(poisoned) => poisoned.into_inner().push(texts.to_vec()),
        }
        let mut vectors = Vec::new();
        for _text in texts {
            vectors.push(vec![0.25, 0.5]);
        }
        Ok(vectors)
    }
}

fn note(hash: &str, text: &str) -> IndexedNote {
    IndexedNote {
        path: String::from("notes/Test.md"),
        title: String::from("Test"),
        folder: String::from("notes"),
        body: String::new(),
        embed_input: text.to_string(),
        embed_hash: hash.to_string(),
        truncated: false,
        created: None,
        modified: String::from("2026-01-01"),
        words: 1,
        targets: Vec::new(),
    }
}

fn connection() -> (turso::Database, Connection) {
    let result = db::block_on(async {
        let database = Builder::new_local(":memory:").build().await?;
        let connection = database.connect()?;
        Ok::<_, Box<dyn Error + Send + Sync>>((database, connection))
    });
    match result {
        Ok(Ok(value)) => value,
        Ok(Err(err)) => panic!("database failed: {err}"),
        Err(err) => panic!("runtime failed: {err}"),
    }
}

#[test]
fn cache_miss_calls_once_then_cache_hit_skips_call() {
    let (_database, connection) = connection();
    if let Err(err) = store::ensure_schema(&connection) {
        panic!("schema failed: {err}");
    }
    let client = FakeClient::new();
    let notes = vec![note("hash", "text")];
    let first = match collect(&connection, &notes, &client, "model-a") {
        Ok(outcome) => outcome,
        Err(err) => panic!("embed failed: {err}"),
    };
    if let Err(err) = store::replace(&connection, &notes, &[], &first.new_vectors) {
        panic!("store failed: {err}");
    }
    let second = match collect(&connection, &notes, &client, "model-a") {
        Ok(outcome) => outcome,
        Err(err) => panic!("cache lookup failed: {err}"),
    };
    assert_eq!(client.call_count(), 1);
    assert_eq!(second.cached, 1);
    assert_eq!(second.embedded, 0);
}

#[test]
fn model_change_is_a_cache_miss() {
    let (_database, connection) = connection();
    if let Err(err) = store::ensure_schema(&connection) {
        panic!("schema failed: {err}");
    }
    let client = FakeClient::new();
    let notes = vec![note("hash", "text")];
    let first = match collect(&connection, &notes, &client, "model-a") {
        Ok(outcome) => outcome,
        Err(err) => panic!("embed failed: {err}"),
    };
    if let Err(err) = store::replace(&connection, &notes, &[], &first.new_vectors) {
        panic!("store failed: {err}");
    }
    let second = match collect(&connection, &notes, &client, "model-b") {
        Ok(outcome) => outcome,
        Err(err) => panic!("embed failed: {err}"),
    };
    assert_eq!(second.embedded, 1);
    assert_eq!(client.call_count(), 2);
}

#[test]
fn overlong_text_is_truncated_and_reported() {
    let (_database, connection) = connection();
    if let Err(err) = store::ensure_schema(&connection) {
        panic!("schema failed: {err}");
    }
    let client = FakeClient::new();
    let mut long_note = note("long", &"ä".repeat(super::super::EMBED_MAX_CHARS));
    long_note.truncated = true;
    let notes = vec![long_note];
    let outcome = match collect(&connection, &notes, &client, "model") {
        Ok(outcome) => outcome,
        Err(err) => panic!("embed failed: {err}"),
    };
    assert_eq!(outcome.truncated, 1);
    let calls = match client.calls.lock() {
        Ok(calls) => calls,
        Err(poisoned) => poisoned.into_inner(),
    };
    assert_eq!(calls[0][0].chars().count(), super::super::EMBED_MAX_CHARS);
}

#[test]
fn vector_blob_is_little_endian_f32() {
    let blob = vector_blob(&[1.0, -2.5]);
    let mut expected = Vec::new();
    expected.extend_from_slice(&1.0f32.to_le_bytes());
    expected.extend_from_slice(&(-2.5f32).to_le_bytes());
    assert_eq!(blob, expected);
}
