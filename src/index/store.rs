use std::error::Error;

use turso::{Connection, Value};

use crate::db;

use super::embed::{NewVector, vector_blob};
use super::{IndexedNote, Link};

pub(super) fn ensure_schema(connection: &Connection) -> Result<(), Box<dyn Error + Send + Sync>> {
    db::with_write_lock(|| {
        db::block_on(async {
            connection.execute("CREATE TABLE IF NOT EXISTS notes (path TEXT PRIMARY KEY, title TEXT NOT NULL, folder TEXT NOT NULL, embed_hash TEXT NOT NULL, created TEXT, modified TEXT NOT NULL, words INTEGER NOT NULL)", ()).await?;
            connection.execute("CREATE TABLE IF NOT EXISTS links (source_path TEXT NOT NULL, target_path TEXT, target_raw TEXT NOT NULL, kind TEXT NOT NULL)", ()).await?;
            connection.execute("CREATE TABLE IF NOT EXISTS embeddings (hash TEXT NOT NULL, model TEXT NOT NULL, dim INTEGER NOT NULL, vector BLOB NOT NULL, PRIMARY KEY (hash, model))", ()).await?;
            connection
                .execute(
                    "CREATE INDEX IF NOT EXISTS links_target ON links (target_path)",
                    (),
                )
                .await?;
            connection
                .execute(
                    "CREATE INDEX IF NOT EXISTS links_source ON links (source_path)",
                    (),
                )
                .await?;
            Ok::<(), Box<dyn Error + Send + Sync>>(())
        })?
    })
}

pub(super) fn replace(
    connection: &Connection,
    notes: &[IndexedNote],
    links: &[Link],
    vectors: &[NewVector],
) -> Result<(), Box<dyn Error + Send + Sync>> {
    db::with_write_lock(|| {
        db::block_on(async {
            connection.execute("BEGIN IMMEDIATE", ()).await?;
            let result = replace_rows(connection, notes, links, vectors).await;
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

async fn replace_rows(
    connection: &Connection,
    notes: &[IndexedNote],
    links: &[Link],
    vectors: &[NewVector],
) -> Result<(), Box<dyn Error + Send + Sync>> {
    insert_vectors(connection, vectors).await?;
    connection.execute("DELETE FROM links", ()).await?;
    connection.execute("DELETE FROM notes", ()).await?;
    for note in notes {
        insert_note(connection, note).await?;
    }
    for link in links {
        insert_link(connection, link).await?;
    }
    Ok(())
}

pub(super) async fn insert_vectors(
    connection: &Connection,
    vectors: &[NewVector],
) -> Result<(), Box<dyn Error + Send + Sync>> {
    for vector in vectors {
        let params = vec![
            Value::Text(vector.hash.clone()),
            Value::Text(vector.model.clone()),
            Value::Integer(vector.vector.len() as i64),
            Value::Blob(vector_blob(&vector.vector)),
        ];
        connection.execute("INSERT OR IGNORE INTO embeddings (hash, model, dim, vector) VALUES (?1, ?2, ?3, ?4)", params).await?;
    }
    Ok(())
}

async fn insert_note(
    connection: &Connection,
    note: &IndexedNote,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let created = match &note.created {
        Some(created) => Value::Text(created.clone()),
        None => Value::Null,
    };
    let params = vec![
        Value::Text(note.path.clone()),
        Value::Text(note.title.clone()),
        Value::Text(note.folder.clone()),
        Value::Text(note.embed_hash.clone()),
        created,
        Value::Text(note.modified.clone()),
        Value::Integer(note.words as i64),
    ];
    connection.execute("INSERT INTO notes (path, title, folder, embed_hash, created, modified, words) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params).await?;
    Ok(())
}

async fn insert_link(
    connection: &Connection,
    link: &Link,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let target = match &link.target_path {
        Some(path) => Value::Text(path.clone()),
        None => Value::Null,
    };
    let params = vec![
        Value::Text(link.source_path.clone()),
        target,
        Value::Text(link.target_raw.clone()),
        Value::Text(link.kind.to_string()),
    ];
    connection.execute("INSERT INTO links (source_path, target_path, target_raw, kind) VALUES (?1, ?2, ?3, ?4)", params).await?;
    Ok(())
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
