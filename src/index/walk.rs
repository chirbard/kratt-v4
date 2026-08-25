use std::error::Error;
use std::path::Path;

use crate::timeutil;
use crate::vault;

// What the walk found and what it refused. Conflicts are reported rather than
// indexed: a Syncthing conflict copy is a divergent version of a note that
// already exists, so embedding it puts two versions of the same text in
// competition and invents backlinks Markus never wrote. Hiding them entirely
// would be worse -- they are a vault problem he should hear about, so they
// travel out as a list for the model to mention.
#[derive(Debug, Default)]
pub(super) struct Walked {
    pub(super) files: Vec<NoteFile>,
    pub(super) conflicts: Vec<String>,
}

#[derive(Debug)]
pub(super) struct NoteFile {
    pub(super) path: String,
    pub(super) body: String,
    pub(super) modified: String,
}

pub(super) fn walk(vault_path: &Path) -> Result<Walked, Box<dyn Error + Send + Sync>> {
    let notes = vault::notes_root(&vault_path.to_string_lossy())?;
    let mut walked = Walked::default();
    // The root must be readable -- an unreadable root means VAULT_PATH is wrong,
    // which is a real error. Everything below it is best-effort: Syncthing
    // rewrites the vault while this runs, so a directory that vanishes mid-walk
    // costs one note, not the whole rebuild.
    let entries = std::fs::read_dir(&notes)?;
    visit_entries(&notes, entries, &mut walked);
    walked
        .files
        .sort_by(|left, right| left.path.cmp(&right.path));
    walked.conflicts.sort();
    Ok(walked)
}

fn walk_directory(notes: &Path, directory: &Path, walked: &mut Walked) {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(err) => {
            eprintln!("index: skipping unreadable {}: {err}", directory.display());
            return;
        }
    };
    visit_entries(notes, entries, walked);
}

fn visit_entries(notes: &Path, entries: std::fs::ReadDir, walked: &mut Walked) {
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
        let name = entry.file_name().to_string_lossy().to_string();
        if name.contains(".sync-conflict-") {
            record_conflict(notes, &path, walked);
            continue;
        }
        if excluded(&name) {
            continue;
        }
        visit_entry(notes, &path, &metadata, walked);
    }
}

fn visit_entry(notes: &Path, path: &Path, metadata: &std::fs::Metadata, walked: &mut Walked) {
    if metadata.is_dir() {
        walk_directory(notes, path, walked);
        return;
    }
    if !metadata.is_file() || !markdown_file(path) {
        return;
    }
    match read_note(notes, path, metadata) {
        Ok(note) => walked.files.push(note),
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

fn record_conflict(notes: &Path, path: &Path, walked: &mut Walked) {
    let canonical = match vault::confined_path(notes, path) {
        Ok(canonical) => canonical,
        Err(_) => return,
    };
    if let Ok(relative) = vault::relative_path(notes, &canonical) {
        walked.conflicts.push(relative);
    }
}

fn read_note(
    notes: &Path,
    path: &Path,
    metadata: &std::fs::Metadata,
) -> Result<NoteFile, Box<dyn Error + Send + Sync>> {
    let canonical = vault::confined_path(notes, path)?;
    let relative = vault::relative_path(notes, &canonical)?;
    let body = std::fs::read_to_string(&canonical)?;
    Ok(NoteFile {
        path: relative,
        body,
        modified: timeutil::iso_date_from(metadata.modified()?),
    })
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
