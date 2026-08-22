use std::error::Error;
use std::path::{Path, PathBuf};

use crate::timeutil;

#[derive(Debug)]
pub(super) struct NoteFile {
    pub(super) path: String,
    pub(super) body: String,
    pub(super) modified: String,
}

pub(super) fn walk(vault: &Path) -> Result<Vec<NoteFile>, Box<dyn Error + Send + Sync>> {
    let vault = vault.canonicalize()?;
    let notes = vault.join("notes").canonicalize()?;
    if !notes.starts_with(&vault) {
        return Err("notes directory escapes vault".into());
    }
    let mut files = Vec::new();
    // The root must be readable -- an unreadable root means VAULT_PATH is wrong,
    // which is a real error. Everything below it is best-effort: Syncthing
    // rewrites the vault while this runs, so a directory that vanishes mid-walk
    // costs one note, not the whole rebuild.
    let entries = std::fs::read_dir(&notes)?;
    visit_entries(&notes, entries, &mut files);
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(files)
}

fn walk_directory(notes: &Path, directory: &Path, files: &mut Vec<NoteFile>) {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(err) => {
            eprintln!("index: skipping unreadable {}: {err}", directory.display());
            return;
        }
    };
    visit_entries(notes, entries, files);
}

fn visit_entries(notes: &Path, entries: std::fs::ReadDir, files: &mut Vec<NoteFile>) {
    for entry_result in entries {
        let entry = match entry_result {
            Ok(entry) => entry,
            Err(err) => {
                eprintln!("index: skipping vanished directory entry: {err}");
                continue;
            }
        };
        let path = entry.path();
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(err) => {
                eprintln!("index: skipping unreadable {}: {err}", path.display());
                continue;
            }
        };
        if metadata.file_type().is_symlink() {
            eprintln!("index: skipping symlink {}", path.display());
            continue;
        }
        if excluded(&entry.file_name().to_string_lossy()) {
            continue;
        }
        visit_entry(notes, &path, &metadata, files);
    }
}

fn visit_entry(notes: &Path, path: &Path, metadata: &std::fs::Metadata, files: &mut Vec<NoteFile>) {
    if metadata.is_dir() {
        walk_directory(notes, path, files);
        return;
    }
    if !metadata.is_file() || !markdown_file(path) {
        return;
    }
    match read_note(notes, path, metadata) {
        Ok(note) => files.push(note),
        Err(err) => eprintln!("index: skipping unreadable {}: {err}", path.display()),
    }
}

fn markdown_file(path: &Path) -> bool {
    let extension = match path.extension() {
        Some(extension) => extension,
        None => return false,
    };
    match extension.to_str() {
        Some(extension) => extension == "md",
        None => false,
    }
}

fn excluded(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~syncthing~")
}

fn read_note(
    notes: &Path,
    path: &Path,
    metadata: &std::fs::Metadata,
) -> Result<NoteFile, Box<dyn Error + Send + Sync>> {
    let canonical = confined_path(notes, path)?;
    let relative = canonical.strip_prefix(notes)?;
    let relative = relative.to_string_lossy().replace('\\', "/");
    let body = std::fs::read_to_string(&canonical)?;
    Ok(NoteFile {
        path: format!("notes/{relative}"),
        body,
        modified: timeutil::iso_date_from(metadata.modified()?),
    })
}

pub(super) fn confined_path(
    notes: &Path,
    path: &Path,
) -> Result<PathBuf, Box<dyn Error + Send + Sync>> {
    let canonical = path.canonicalize()?;
    if canonical.starts_with(notes) {
        return Ok(canonical);
    }
    Err(format!("path escapes notes root: {}", path.display()).into())
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
