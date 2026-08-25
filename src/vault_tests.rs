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
