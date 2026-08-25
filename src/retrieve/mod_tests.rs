use super::*;

fn vault_fixture() -> tempfile::TempDir {
    let temp = match tempfile::tempdir() {
        Ok(temp) => temp,
        Err(err) => panic!("tempdir: {err}"),
    };
    let notes = temp.path().join("notes");
    if let Err(err) = std::fs::create_dir(&notes) {
        panic!("create notes: {err}");
    }
    if let Err(err) = std::fs::write(notes.join("Kruv.md"), "body") {
        panic!("write: {err}");
    }
    if let Err(err) = std::fs::write(temp.path().join("Secret.md"), "secret") {
        panic!("write: {err}");
    }
    temp
}

#[test]
fn resolve_request_accepts_both_spellings_of_the_same_note() {
    let temp = vault_fixture();
    let notes = match vault::notes_root(&temp.path().to_string_lossy()) {
        Ok(notes) => notes,
        Err(err) => panic!("notes_root: {err}"),
    };
    let with_prefix = resolve_request(&notes, "notes/Kruv.md");
    let without_prefix = resolve_request(&notes, "Kruv.md");
    match (with_prefix, without_prefix) {
        (Ok(left), Ok(right)) => assert_eq!(left, right),
        _ => panic!("both spellings should resolve to the same note"),
    }
}

// The model chooses this path, so traversal out of the vault must fail even
// when the target exists and is readable.
#[test]
fn resolve_request_refuses_to_escape_the_notes_root() {
    let temp = vault_fixture();
    let notes = match vault::notes_root(&temp.path().to_string_lossy()) {
        Ok(notes) => notes,
        Err(err) => panic!("notes_root: {err}"),
    };
    assert!(resolve_request(&notes, "../Secret.md").is_err());
    assert!(resolve_request(&notes, "notes/../../etc/passwd").is_err());
    assert!(resolve_request(&notes, "  ").is_err());
}

#[test]
fn clamp_leaves_short_bodies_alone_and_flags_long_ones() {
    let (body, truncated) = clamp(String::from("short"));
    assert_eq!(body, "short");
    assert!(!truncated);
    let long = "x".repeat(READ_MAX_CHARS + 10);
    let (clamped, truncated) = clamp(long);
    assert_eq!(clamped.chars().count(), READ_MAX_CHARS);
    assert!(truncated);
}

// Regression guard for the whole point of step 2: a search hit must arrive
// with its backlinks and folder note attached, not as a bare path.
#[test]
fn attach_backlinks_populates_neighbourhood_for_each_hit() {
    let connection = test_support::seeded_connection();
    let candidates = vec![Candidate {
        path: String::from("notes/Cars/Kruv.md"),
        created: None,
        modified: String::from("2026-08-22"),
        score: 0.9,
    }];
    match attach_backlinks(&connection, candidates) {
        Ok(hits) => {
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].backlinks.len(), 2);
            assert_eq!(hits[0].folder_note, None);
        }
        Err(err) => panic!("attach_backlinks: {err}"),
    }
}

#[test]
fn dates_for_reports_unindexed_rather_than_failing() {
    let connection = test_support::seeded_connection();
    match dates_for(&connection, "notes/Nowhere.md") {
        Ok((created, modified)) => {
            assert_eq!(created, None);
            assert_eq!(modified, "unindexed");
        }
        Err(err) => panic!("dates_for: {err}"),
    }
}
