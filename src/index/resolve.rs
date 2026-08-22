use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

use super::{IndexedNote, Link};

// macOS stores filenames decomposed (NFD: "u" + combining diaeresis) while the
// wikilink text typed inside a note is composed (NFC: "ü"). Byte-wise they
// differ, so an Estonian-named note never matched its own inbound links -- 73
// of 306 unresolved links on the real vault were this. Every lookup key goes
// through here; note.path is left exactly as the filesystem spells it, because
// that is what later has to open the file, and ext4 on the server will not
// normalize a mismatched path for us the way APFS does.
fn lookup_key(value: &str) -> String {
    value.nfc().collect::<String>().to_lowercase()
}

pub(super) fn resolve(notes: &[IndexedNote]) -> Vec<Link> {
    let basenames = basename_map(notes);
    let paths = path_map(notes);
    let mut links = Vec::new();
    for note in notes {
        for target in &note.targets {
            let resolved = resolve_target(target, &basenames, &paths);
            warn_resolution(target, &resolved, &basenames);
            links.push(Link {
                source_path: note.path.clone(),
                target_path: resolved,
                target_raw: target.clone(),
                kind: "wikilink",
            });
        }
        add_folder_link(note, &paths, &mut links);
    }
    links
}

fn basename_map(notes: &[IndexedNote]) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for note in notes {
        let key = lookup_key(&note.title);
        match map.get_mut(&key) {
            Some(paths) => paths.push(note.path.clone()),
            None => {
                map.insert(key, vec![note.path.clone()]);
            }
        }
    }
    map
}

fn path_map(notes: &[IndexedNote]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for note in notes {
        let without_root = note.path.strip_prefix("notes/").unwrap_or(&note.path);
        let without_ext = without_root.strip_suffix(".md").unwrap_or(without_root);
        map.insert(lookup_key(without_ext), note.path.clone());
    }
    map
}

fn resolve_target(
    raw: &str,
    basenames: &HashMap<String, Vec<String>>,
    paths: &HashMap<String, String>,
) -> Option<String> {
    let without_ext = raw.strip_suffix(".md").unwrap_or(raw);
    let without_root = without_ext.strip_prefix("notes/").unwrap_or(without_ext);
    let key = lookup_key(without_root);
    if raw.contains('/')
        && let Some(path) = paths.get(&key)
    {
        return Some(path.clone());
    }
    let basename = without_ext.rsplit('/').next().unwrap_or(without_ext);
    unique_basename(basename, basenames)
}

fn unique_basename(raw: &str, basenames: &HashMap<String, Vec<String>>) -> Option<String> {
    let matches = basenames.get(&lookup_key(raw))?;
    if matches.len() == 1 {
        return Some(matches[0].clone());
    }
    None
}

// Dangling links are normal -- they are notes Markus means to write, and there
// are hundreds. Only ambiguity is worth a line each; the rest is a count, so the
// warnings that need acting on are not buried.
fn warn_resolution(raw: &str, resolved: &Option<String>, basenames: &HashMap<String, Vec<String>>) {
    if resolved.is_some() {
        return;
    }
    let basename = raw
        .trim_end_matches(".md")
        .rsplit('/')
        .next()
        .unwrap_or(raw);
    match basenames.get(&lookup_key(basename)) {
        Some(paths) if paths.len() > 1 => {
            eprintln!("index: ambiguous [[{raw}]]: {}", paths.join(", "))
        }
        _ => {}
    }
}

fn add_folder_link(note: &IndexedNote, paths: &HashMap<String, String>, links: &mut Vec<Link>) {
    let folder_name = note.folder.rsplit('/').next().unwrap_or("notes");
    // `paths` is keyed notes-root-relative, so `notes/Cars` becomes `Cars` and
    // the root folder `notes` becomes empty -- in which case the folder note is
    // `notes.md` at the root, keyed simply as `notes`, with no directory prefix.
    let inner = note.folder.strip_prefix("notes/").unwrap_or_default();
    let target_key = if inner.is_empty() {
        folder_name.to_string()
    } else {
        format!("{inner}/{folder_name}")
    };
    let target = match paths.get(&lookup_key(&target_key)) {
        Some(target) => target,
        None => return,
    };
    if target == &note.path {
        return;
    }
    links.push(Link {
        source_path: note.path.clone(),
        target_path: Some(target.clone()),
        target_raw: folder_name.to_string(),
        kind: "folder",
    });
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
