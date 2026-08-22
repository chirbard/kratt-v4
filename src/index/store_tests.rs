use super::*;
use turso::Builder;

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

fn note(path: &str) -> IndexedNote {
    let title = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".md");
    IndexedNote {
        path: path.to_string(),
        title: title.to_string(),
        folder: String::from("notes"),
        body: String::new(),
        embed_input: String::new(),
        embed_hash: format!("hash-{title}"),
        truncated: false,
        created: None,
        modified: String::from("2026-01-01"),
        words: 1,
        targets: Vec::new(),
    }
}

#[test]
fn inserts_notes_and_backlink_query_returns_source() {
    let (_database, connection) = connection();
    if let Err(err) = ensure_schema(&connection) {
        panic!("schema failed: {err}");
    }
    let notes = vec![note("notes/A.md"), note("notes/B.md")];
    let links = vec![Link {
        source_path: String::from("notes/A.md"),
        target_path: Some(String::from("notes/B.md")),
        target_raw: String::from("B"),
        kind: "wikilink",
    }];
    if let Err(err) = replace(&connection, &notes, &links, &[]) {
        panic!("replace failed: {err}");
    }
    let source = db::block_on(async {
        let mut rows = connection
            .query(
                "SELECT source_path FROM links WHERE target_path = ?1",
                ["notes/B.md"],
            )
            .await?;
        let row = match rows.next().await? {
            Some(row) => row,
            None => return Err("backlink missing".into()),
        };
        Ok::<String, Box<dyn Error + Send + Sync>>(row.get::<String>(0)?)
    });
    match source {
        Ok(Ok(path)) => assert_eq!(path, "notes/A.md"),
        Ok(Err(err)) => panic!("query failed: {err}"),
        Err(err) => panic!("runtime failed: {err}"),
    }
}

#[test]
fn replacing_changed_input_leaves_no_orphan_note_or_link_rows() {
    let (_database, connection) = connection();
    if let Err(err) = ensure_schema(&connection) {
        panic!("schema failed: {err}");
    }
    let old_notes = vec![note("notes/A.md"), note("notes/B.md")];
    let old_links = vec![Link {
        source_path: String::from("notes/A.md"),
        target_path: Some(String::from("notes/B.md")),
        target_raw: String::from("B"),
        kind: "wikilink",
    }];
    if let Err(err) = replace(&connection, &old_notes, &old_links, &[]) {
        panic!("first replace failed: {err}");
    }
    if let Err(err) = replace(&connection, &[note("notes/C.md")], &[], &[]) {
        panic!("second replace failed: {err}");
    }
    let counts = db::block_on(async {
        let mut note_rows = connection.query("SELECT COUNT(*) FROM notes", ()).await?;
        let note_row = note_rows.next().await?.ok_or("note count missing")?;
        let mut link_rows = connection.query("SELECT COUNT(*) FROM links", ()).await?;
        let link_row = link_rows.next().await?.ok_or("link count missing")?;
        Ok::<(i64, i64), Box<dyn Error + Send + Sync>>((note_row.get(0)?, link_row.get(0)?))
    });
    match counts {
        Ok(Ok((notes, links))) => assert_eq!((notes, links), (1, 0)),
        Ok(Err(err)) => panic!("count failed: {err}"),
        Err(err) => panic!("runtime failed: {err}"),
    }
}
