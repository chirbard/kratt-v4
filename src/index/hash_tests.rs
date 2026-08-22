use super::*;

fn indexed(path: &str, body: &str) -> IndexedNote {
    IndexedNote {
        path: path.to_string(),
        title: String::from("Same"),
        folder: String::from("notes"),
        body: body.to_string(),
        embed_input: String::new(),
        embed_hash: String::new(),
        truncated: false,
        created: None,
        modified: String::from("2026-01-01"),
        words: 1,
        targets: Vec::new(),
    }
}

#[test]
fn identical_input_has_identical_hash_and_changed_byte_differs() {
    let mut first = indexed("notes/Same.md", "body");
    let mut second = indexed("notes/Same.md", "body");
    let mut changed = indexed("notes/Same.md", "Body");
    prepare(&mut first);
    prepare(&mut second);
    prepare(&mut changed);
    assert_eq!(first.embed_hash, second.embed_hash);
    assert_ne!(first.embed_hash, changed.embed_hash);
}

#[test]
fn same_bytes_at_a_different_path_have_a_different_hash() {
    let mut first = indexed("notes/A/Same.md", "body");
    let mut moved = indexed("notes/B/Same.md", "body");
    prepare(&mut first);
    prepare(&mut moved);
    assert_ne!(first.embed_hash, moved.embed_hash);
}

#[test]
fn normalizes_crlf_and_trailing_whitespace() {
    let mut first = indexed("notes/Same.md", "body\r\n");
    let mut second = indexed("notes/Same.md", "body");
    prepare(&mut first);
    prepare(&mut second);
    assert_eq!(first.embed_hash, second.embed_hash);
}

#[test]
fn hashes_the_exact_truncated_embedding_input() {
    let mut note = indexed("notes/Long.md", &"x".repeat(EMBED_MAX_CHARS + 100));
    prepare(&mut note);
    assert!(note.truncated);
    assert_eq!(note.embed_input.chars().count(), EMBED_MAX_CHARS);
    assert_eq!(note.embed_hash, sha256(&note.embed_input));
}
