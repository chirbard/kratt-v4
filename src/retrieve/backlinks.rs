use std::error::Error;

use turso::{Connection, Value};

use crate::db;

use super::Backlink;

// Backlinks are the point of the index: every note handed to the model arrives
// with what links to it. V4 treats an inbound link as Markus's own usefulness
// signal, so this is retrieval, not decoration.
pub(super) fn incoming(
    connection: &Connection,
    path: &str,
) -> Result<Vec<Backlink>, Box<dyn Error + Send + Sync>> {
    let sql = "SELECT source_path, kind FROM links WHERE target_path = ?1 \
               ORDER BY kind, source_path";
    collect(connection, sql, path)
}

// The folder note of the note's own directory, reached through the outgoing
// 'folder' edge the indexer wrote. Notes in one folder are siblings, so the
// folder note is the cheapest available "what is this about" context.
pub(super) fn folder_note(
    connection: &Connection,
    path: &str,
) -> Result<Option<String>, Box<dyn Error + Send + Sync>> {
    db::block_on(async {
        let sql = "SELECT target_path FROM links \
                   WHERE source_path = ?1 AND kind = 'folder' LIMIT 1";
        let mut rows = connection.query(sql, [path]).await?;
        let row = match rows.next().await? {
            Some(row) => row,
            None => return Ok(None),
        };
        match row.get_value(0)? {
            Value::Text(target) => Ok(Some(target)),
            _ => Ok(None),
        }
    })?
}

fn collect(
    connection: &Connection,
    sql: &str,
    path: &str,
) -> Result<Vec<Backlink>, Box<dyn Error + Send + Sync>> {
    db::block_on(async {
        let mut rows = connection.query(sql, [path]).await?;
        let mut backlinks = Vec::new();
        while let Some(row) = rows.next().await? {
            let source = text_at(&row, 0)?;
            let kind = text_at(&row, 1)?;
            backlinks.push(Backlink { source, kind });
        }
        Ok::<Vec<Backlink>, Box<dyn Error + Send + Sync>>(backlinks)
    })?
}

fn text_at(row: &turso::Row, column: usize) -> Result<String, Box<dyn Error + Send + Sync>> {
    match row.get_value(column)? {
        Value::Text(text) => Ok(text),
        other => Err(format!("expected text at column {column}, got {other:?}").into()),
    }
}

#[cfg(test)]
#[path = "backlinks_tests.rs"]
mod tests;
