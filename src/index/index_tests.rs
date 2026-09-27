use super::*;
use std::sync::Mutex;
use tempfile::TempDir;
use turso::Builder;

use crate::db;

struct FakeClient {
    calls: Mutex<usize>,
}

struct FailingClient;

impl EmbeddingClient for FailingClient {
    fn embed(&self, _texts: &[String]) -> Result<Vec<Vec<f64>>, Box<dyn Error + Send + Sync>> {
        Err("deliberate embedding failure".into())
    }
}

impl EmbeddingClient for FakeClient {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f64>>, Box<dyn Error + Send + Sync>> {
        let mut calls = match self.calls.lock() {
            Ok(calls) => calls,
            Err(poisoned) => poisoned.into_inner(),
        };
        *calls += 1;
        let mut vectors = Vec::new();
        for _text in texts {
            vectors.push(vec![0.1, 0.2, 0.3]);
        }
        Ok(vectors)
    }
}

fn fixture() -> TempDir {
    let temp = match TempDir::new() {
        Ok(temp) => temp,
        Err(err) => panic!("tempdir failed: {err}"),
    };
    let cars = temp.path().join("notes/Cars");
    if let Err(err) = std::fs::create_dir_all(&cars) {
        panic!("fixture directory failed: {err}");
    }
    let files = [
        ("notes/Home.md", "[[Cars]] [[Missing]]"),
        ("notes/Cars/Cars.md", "folder"),
        ("notes/Cars/Kruv.md", "[[Home]]"),
        ("notes/Cars/Ratas.md", "wheel"),
        ("notes/Füüsika.md", "unicode"),
        ("notes/2026-08-21 Daily.md", "daily"),
    ];
    for (path, body) in files {
        if let Err(err) = std::fs::write(temp.path().join(path), body) {
            panic!("fixture write failed: {err}");
        }
    }
    temp
}

fn config(vault: &TempDir) -> Config {
    Config {
        openrouter_api_key: String::from("unused"),
        chat_model: String::from("unused"),
        embed_model: String::from("fake-model"),
        jev_model: String::from("unused"),
        rerank_model: String::from("unused"),
        telegram_bot_token: String::from("unused"),
        telegram_allowed_chat_ids: vec![1],
        vault_path: vault.path().to_string_lossy().to_string(),
    }
}

fn memory_connection() -> (turso::Database, Connection) {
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

fn rebuild_ok(connection: &Connection, config: &Config, client: &dyn EmbeddingClient) -> Stats {
    match rebuild_with_connection(connection, config, client) {
        Ok(stats) => stats,
        Err(err) => panic!("rebuild failed: {err}"),
    }
}

#[test]
fn rebuild_indexes_fixture_end_to_end_and_reuses_cache() {
    let vault = fixture();
    let (_database, connection) = memory_connection();
    let client = FakeClient {
        calls: Mutex::new(0),
    };
    let first = rebuild_ok(&connection, &config(&vault), &client);
    assert_eq!(first.notes, 6);
    assert_eq!(first.links, 5);
    assert_eq!(first.embedded, 6);
    assert_eq!(first.cached, 0);
    assert_eq!(first.truncated, 0);
    let second = rebuild_ok(&connection, &config(&vault), &client);
    assert_eq!(second.embedded, 0);
    assert_eq!(second.cached, 6);
}

#[test]
fn embedding_failure_leaves_previous_index_intact() {
    let vault = fixture();
    let (_database, connection) = memory_connection();
    let client = FakeClient {
        calls: Mutex::new(0),
    };
    let _stats = rebuild_ok(&connection, &config(&vault), &client);
    if let Err(err) = std::fs::write(vault.path().join("notes/New.md"), "new") {
        panic!("fixture update failed: {err}");
    }
    assert!(rebuild_with_connection(&connection, &config(&vault), &FailingClient).is_err());
    let count = db::block_on(async {
        let mut rows = connection.query("SELECT COUNT(*) FROM notes", ()).await?;
        let row = match rows.next().await? {
            Some(row) => row,
            None => return Err("count missing".into()),
        };
        Ok::<i64, Box<dyn Error + Send + Sync>>(row.get(0)?)
    });
    match count {
        Ok(Ok(value)) => assert_eq!(value, 6),
        Ok(Err(err)) => panic!("count failed: {err}"),
        Err(err) => panic!("runtime failed: {err}"),
    }
}
