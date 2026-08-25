use turso::{Builder, Connection};

use crate::db;

// In-memory fixture shared by the retrieval tests: two notes in one folder plus
// an outsider that links in, which is enough to exercise both backlink kinds.
pub(super) fn seeded_connection() -> Connection {
    let result = db::block_on(async {
        let database = Builder::new_local(":memory:").build().await?;
        let connection = database.connect()?;
        create_schema(&connection).await?;
        seed_rows(&connection).await?;
        Ok::<Connection, Box<dyn std::error::Error + Send + Sync>>(connection)
    });
    match result {
        Ok(Ok(connection)) => connection,
        Ok(Err(err)) => panic!("fixture: {err}"),
        Err(err) => panic!("runtime unavailable: {err}"),
    }
}

async fn create_schema(
    connection: &Connection,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    connection.execute("CREATE TABLE notes (path TEXT PRIMARY KEY, title TEXT NOT NULL, folder TEXT NOT NULL, embed_hash TEXT NOT NULL, created TEXT, modified TEXT NOT NULL, words INTEGER NOT NULL)", ()).await?;
    connection.execute("CREATE TABLE links (source_path TEXT NOT NULL, target_path TEXT, target_raw TEXT NOT NULL, kind TEXT NOT NULL)", ()).await?;
    connection.execute("CREATE TABLE embeddings (hash TEXT NOT NULL, model TEXT NOT NULL, dim INTEGER NOT NULL, vector BLOB NOT NULL, PRIMARY KEY (hash, model))", ()).await?;
    Ok(())
}

async fn seed_rows(
    connection: &Connection,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    seed_notes(connection).await?;
    seed_links(connection).await
}

async fn seed_notes(
    connection: &Connection,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let notes = [
        (
            "notes/Cars/Kruv.md",
            "Kruv",
            "notes/Cars",
            "hash-kruv",
            "2023-01-05",
        ),
        (
            "notes/Cars/Sibling.md",
            "Sibling",
            "notes/Cars",
            "hash-sibling",
            "2026-01-05",
        ),
        (
            "notes/Source.md",
            "Source",
            "notes",
            "hash-source",
            "2026-02-05",
        ),
    ];
    for (path, title, folder, hash, modified) in notes {
        connection.execute("INSERT INTO notes (path, title, folder, embed_hash, created, modified, words) VALUES (?1, ?2, ?3, ?4, NULL, ?5, 10)", (path, title, folder, hash, modified)).await?;
    }
    Ok(())
}

async fn seed_links(
    connection: &Connection,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let links = [
        ("notes/Source.md", "notes/Cars/Kruv.md", "Kruv", "wikilink"),
        (
            "notes/Cars/Sibling.md",
            "notes/Cars/Kruv.md",
            "Cars",
            "folder",
        ),
    ];
    for (source, target, raw, kind) in links {
        connection
            .execute(
                "INSERT INTO links (source_path, target_path, target_raw, kind) VALUES (?1, ?2, ?3, ?4)",
                (source, target, raw, kind),
            )
            .await?;
    }
    Ok(())
}
