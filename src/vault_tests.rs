use super::*;

fn fixture() -> tempfile::TempDir {
    let temp = match tempfile::tempdir() {
        Ok(temp) => temp,
        Err(err) => panic!("tempdir: {err}"),
    };
    if let Err(err) = std::fs::create_dir(temp.path().join("notes")) {
        panic!("create notes: {err}");
    }
    temp
}

#[test]
fn notes_root_resolves_under_the_vault() {
    let temp = fixture();
    match notes_root(&temp.path().to_string_lossy()) {
        Ok(notes) => assert!(notes.ends_with("notes")),
        Err(err) => panic!("notes_root: {err}"),
    }
}

#[test]
fn confined_path_accepts_inside_and_rejects_outside() {
    let temp = fixture();
    let notes = match notes_root(&temp.path().to_string_lossy()) {
        Ok(notes) => notes,
        Err(err) => panic!("notes_root: {err}"),
    };
    let inside = notes.join("Inside.md");
    if let Err(err) = std::fs::write(&inside, "inside") {
        panic!("write: {err}");
    }
    let outside = temp.path().join("Outside.md");
    if let Err(err) = std::fs::write(&outside, "outside") {
        panic!("write: {err}");
    }
    assert!(confined_path(&notes, &inside).is_ok());
    assert!(confined_path(&notes, &outside).is_err());
}

// The read tool takes a model-supplied path; traversal must not escape.
#[test]
fn confined_path_rejects_dot_dot_traversal() {
    let temp = fixture();
    let notes = match notes_root(&temp.path().to_string_lossy()) {
        Ok(notes) => notes,
        Err(err) => panic!("notes_root: {err}"),
    };
    let escape = notes.join("../Outside.md");
    if let Err(err) = std::fs::write(temp.path().join("Outside.md"), "outside") {
        panic!("write: {err}");
    }
    assert!(confined_path(&notes, &escape).is_err());
}

#[test]
fn relative_path_uses_the_vault_relative_spelling() {
    let temp = fixture();
    let notes = match notes_root(&temp.path().to_string_lossy()) {
        Ok(notes) => notes,
        Err(err) => panic!("notes_root: {err}"),
    };
    let canonical = notes.join("Cars").join("Kruv.md");
    match relative_path(&notes, &canonical) {
        Ok(relative) => assert_eq!(relative, "notes/Cars/Kruv.md"),
        Err(err) => panic!("relative_path: {err}"),
    }
}

// A missing note is the model guessing a spelling, not an attack: the error
// must name the path and point at the way out.
#[test]
fn confined_path_reports_a_missing_note_by_name() {
    let temp = fixture();
    let notes = match notes_root(&temp.path().to_string_lossy()) {
        Ok(notes) => notes,
        Err(err) => panic!("notes_root: {err}"),
    };
    let missing = notes.join("Cars").join("Kruv.md");
    let message = match confined_path(&notes, &missing) {
        Ok(path) => panic!("expected failure, got {}", path.display()),
        Err(err) => err.to_string(),
    };
    assert!(message.contains("no such note: notes/Cars/Kruv.md"), "{message}");
    assert!(message.contains("search_notes"), "{message}");
    assert!(!message.contains("os error 2"), "{message}");
}

// The escape case keeps its own wording, so the log can tell the two apart.
#[test]
fn confined_path_escape_error_is_not_the_missing_note_error() {
    let temp = fixture();
    let notes = match notes_root(&temp.path().to_string_lossy()) {
        Ok(notes) => notes,
        Err(err) => panic!("notes_root: {err}"),
    };
    let outside = temp.path().join("Outside.md");
    if let Err(err) = std::fs::write(&outside, "outside") {
        panic!("write: {err}");
    }
    let message = match confined_path(&notes, &outside) {
        Ok(path) => panic!("expected failure, got {}", path.display()),
        Err(err) => err.to_string(),
    };
    assert!(message.contains("escapes notes root"), "{message}");
    assert!(!message.contains("no such note"), "{message}");
}
