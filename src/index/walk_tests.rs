use super::*;
use std::os::unix::fs::PermissionsExt;
use tempfile::TempDir;

fn fixture() -> TempDir {
    let temp = match TempDir::new() {
        Ok(temp) => temp,
        Err(err) => panic!("tempdir failed: {err}"),
    };
    if let Err(err) = std::fs::create_dir(temp.path().join("notes")) {
        panic!("notes fixture failed: {err}");
    }
    temp
}

#[test]
fn walks_only_markdown_under_notes() {
    let temp = fixture();
    if let Err(err) = std::fs::write(temp.path().join("notes/One.md"), "one") {
        panic!("fixture write failed: {err}");
    }
    if let Err(err) = std::fs::write(temp.path().join("notes/skip.txt"), "skip") {
        panic!("fixture write failed: {err}");
    }
    let files = match walk(temp.path()) {
        Ok(files) => files,
        Err(err) => panic!("walk failed: {err}"),
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "notes/One.md");
}

#[test]
fn skips_dotted_directories() {
    let temp = fixture();
    let hidden = temp.path().join("notes/.private");
    if let Err(err) = std::fs::create_dir(&hidden) {
        panic!("fixture directory failed: {err}");
    }
    if let Err(err) = std::fs::write(hidden.join("Secret.md"), "secret") {
        panic!("fixture write failed: {err}");
    }
    let files = match walk(temp.path()) {
        Ok(files) => files,
        Err(err) => panic!("walk failed: {err}"),
    };
    assert!(files.is_empty());
}

#[cfg(unix)]
#[test]
fn skips_symlinked_file_and_directory() {
    use std::os::unix::fs::symlink;

    let temp = fixture();
    let outside = temp.path().join("outside");
    if let Err(err) = std::fs::create_dir(&outside) {
        panic!("outside fixture failed: {err}");
    }
    if let Err(err) = std::fs::write(outside.join("Secret.md"), "secret") {
        panic!("fixture write failed: {err}");
    }
    if let Err(err) = symlink(outside.join("Secret.md"), temp.path().join("notes/File.md")) {
        panic!("file symlink failed: {err}");
    }
    if let Err(err) = symlink(&outside, temp.path().join("notes/Folder")) {
        panic!("directory symlink failed: {err}");
    }
    let files = match walk(temp.path()) {
        Ok(files) => files,
        Err(err) => panic!("walk failed: {err}"),
    };
    assert!(files.is_empty());
}

#[cfg(unix)]
#[test]
fn rejects_a_path_escaping_notes_root() {
    let temp = fixture();
    let outside = temp.path().join("outside.md");
    if let Err(err) = std::fs::write(&outside, "outside") {
        panic!("fixture write failed: {err}");
    }
    let notes = match temp.path().join("notes").canonicalize() {
        Ok(notes) => notes,
        Err(err) => panic!("canonical notes failed: {err}"),
    };
    assert!(confined_path(&notes, &outside).is_err());
}

fn build_locked_tree(notes: &std::path::Path, locked: &std::path::Path) {
    if let Err(err) = std::fs::create_dir(notes) {
        panic!("create notes: {err}");
    }
    if let Err(err) = std::fs::write(notes.join("Keeper.md"), "keeper") {
        panic!("write note: {err}");
    }
    if let Err(err) = std::fs::create_dir(locked) {
        panic!("create locked: {err}");
    }
    if let Err(err) = std::fs::write(locked.join("Hidden.md"), "hidden") {
        panic!("write hidden: {err}");
    }
    if let Err(err) = std::fs::set_permissions(locked, std::fs::Permissions::from_mode(0o000)) {
        panic!("chmod: {err}");
    }
}

// Syncthing rewrites the vault while the walk runs, so a directory that cannot
// be read must cost one subtree, not the whole rebuild.
#[test]
fn an_unreadable_subdirectory_does_not_abort_the_walk() {
    let temp = match tempfile::tempdir() {
        Ok(temp) => temp,
        Err(err) => panic!("tempdir: {err}"),
    };
    let notes = temp.path().join("notes");
    let locked = notes.join("locked");
    build_locked_tree(&notes, &locked);
    let result = walk(temp.path());
    let restored = std::fs::Permissions::from_mode(0o755);
    let _ = std::fs::set_permissions(&locked, restored);
    match result {
        Ok(files) => {
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].path, "notes/Keeper.md");
        }
        Err(err) => panic!("walk aborted on an unreadable subdirectory: {err}"),
    }
}
