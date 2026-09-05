use super::*;

fn git(directory: &Path, arguments: &[&str]) -> Result<(), Box<dyn Error + Send + Sync>> {
    let status = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .status()?;
    if !status.success() {
        return Err(format!("fixture git command failed: {arguments:?}").into());
    }
    Ok(())
}

#[test]
fn parser_groups_files_and_preserves_estonian_paths() {
    let fixture = "commit\t2026-09-05T12:00:00+03:00\nM\tnotes/Välismaa/Töö õues.md\nM\tnotes/a.md\ncommit\t2026-09-03T12:00:00+03:00\nM\tnotes/a.md\n";
    let changes = parse_changes(fixture);
    assert!(changes.contains_key("notes/Välismaa/Töö õues.md"));
    assert_eq!(changes["notes/a.md"].len(), 2);
}

#[test]
fn parser_skips_dotted_paths_and_keeps_deletes_and_renames() {
    let fixture = "commit\t2026-09-05T12:00:00+03:00\nM\tnotes/.DS_Store\nR100\tnotes/.old.md\tnotes/new-from-hidden.md\nD\tnotes/gone.md\nR100\tnotes/old.md\tnotes/new.md\n";
    let changes = parse_changes(fixture);
    assert!(!changes.contains_key("notes/.DS_Store"));
    assert!(!changes.contains_key("notes/new-from-hidden.md"));
    assert!(changes["notes/gone.md"].contains("2026-09-05 D"));
    assert!(changes["notes/new.md"].contains("2026-09-05 renamed from notes/old.md"));
}

#[test]
fn diff_keeps_only_added_and_removed_lines() {
    let fixture = "diff --git a/notes/a.md b/notes/a.md\n--- a/notes/a.md\n+++ b/notes/a.md\n@@ -1 +1 @@\n-old\n+new\n context\n";
    let rendered = render_diff("notes/a.md", 7, fixture);
    assert!(rendered.contains("-old\n+new"));
    assert!(!rendered.contains("--- a/"));
    assert!(!rendered.contains("context"));
}

#[test]
fn diff_paths_are_confined_without_requiring_a_live_file() {
    let path = note_path("notes/Välismaa/käik.md");
    assert!(matches!(path.as_deref(), Ok("notes/Välismaa/käik.md")));
    assert!(note_path("../kratt/recap.md").is_err());
    assert!(note_path("notes/.hidden.md").is_err());
}

#[test]
fn real_git_command_preserves_unicode_and_scopes_activity()
-> Result<(), Box<dyn Error + Send + Sync>> {
    let temporary = tempfile::tempdir()?;
    std::fs::create_dir_all(temporary.path().join("notes/Välismaa"))?;
    std::fs::create_dir_all(temporary.path().join("kratt"))?;
    std::fs::write(temporary.path().join("notes/Välismaa/Töö õues.md"), "note")?;
    std::fs::write(temporary.path().join("notes/.DS_Store"), "metadata")?;
    std::fs::write(temporary.path().join("kratt/recap.md"), "machine")?;
    git(temporary.path(), &["init", "--quiet"])?;
    git(
        temporary.path(),
        &["config", "user.email", "fixture@example.com"],
    )?;
    git(temporary.path(), &["config", "user.name", "Fixture"])?;
    git(temporary.path(), &["add", "notes", "kratt"])?;
    git(temporary.path(), &["commit", "--quiet", "-m", "fixture"])?;

    let rendered = recent_changes(temporary.path().to_str().ok_or("non-utf8 path")?, 7)?;
    assert!(rendered.contains("notes/Välismaa/Töö õues.md"));
    assert!(!rendered.contains(".DS_Store"));
    assert!(!rendered.contains("kratt/recap.md"));
    Ok(())
}

#[test]
fn non_git_vault_degrades_clearly() -> Result<(), Box<dyn Error + Send + Sync>> {
    let temporary = tempfile::tempdir()?;
    let rendered = recent_changes(temporary.path().to_str().ok_or("non-utf8 path")?, 7)?;
    assert!(rendered.contains("not a git repository"));
    Ok(())
}

// Flattening commits together loses which change came first: a line added in
// one commit and removed in a later one reads as both, so the model reports
// something as current that was undone days ago.
#[test]
fn diff_keeps_commit_boundaries_so_order_survives() {
    let fixture = "commit\t2026-09-05T12:00:00+03:00\n@@ -1 +1 @@\n+newest\ncommit\t2026-09-01T12:00:00+03:00\n@@ -1 +1 @@\n-oldest\n";
    let rendered = render_diff("notes/a.md", 7, fixture);
    assert!(rendered.contains("2026-09-05:"));
    assert!(rendered.contains("2026-09-01:"));
    assert!(rendered.find("2026-09-05:") < rendered.find("+newest"));
    assert!(rendered.find("+newest") < rendered.find("2026-09-01:"));
}
