use std::path::Path;

use super::IndexedNote;
use super::walk::NoteFile;

pub(super) fn parse(file: NoteFile) -> IndexedNote {
    let title = title_from_path(&file.path);
    let folder = folder_from_path(&file.path);
    let created = created_date(&title, &file.body);
    let words = file.body.split_whitespace().count();
    let targets = scan_wikilinks(&file.body);
    IndexedNote {
        path: file.path,
        title,
        folder,
        body: file.body,
        embed_input: String::new(),
        embed_hash: String::new(),
        truncated: false,
        created,
        modified: file.modified,
        words,
        targets,
    }
}

pub(super) fn scan_wikilinks(body: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut remaining = body;
    while let Some(open) = remaining.find("[[") {
        remaining = &remaining[open + 2..];
        let close = match remaining.find("]]") {
            Some(close) => close,
            None => break,
        };
        let raw = &remaining[..close];
        let target = clean_target(raw);
        if !target.is_empty() {
            targets.push(target);
        }
        remaining = &remaining[close + 2..];
    }
    targets
}

fn clean_target(raw: &str) -> String {
    let mut end = raw.len();
    if let Some(alias) = raw.find('|') {
        end = alias;
    }
    if let Some(heading) = raw.find('#')
        && heading < end
    {
        end = heading;
    }
    raw[..end].trim().to_string()
}

fn title_from_path(path: &str) -> String {
    let file_name = match Path::new(path).file_name() {
        Some(name) => name.to_string_lossy(),
        None => return String::new(),
    };
    match file_name.strip_suffix(".md") {
        Some(title) => title.to_string(),
        None => file_name.to_string(),
    }
}

fn folder_from_path(path: &str) -> String {
    match Path::new(path).parent() {
        Some(parent) => parent.to_string_lossy().replace('\\', "/"),
        None => String::from("notes"),
    }
}

fn created_date(title: &str, body: &str) -> Option<String> {
    // `title` is a filename and this vault is Estonian, so it is routinely not
    // ASCII. Slice by byte range only after `get` has confirmed the boundary --
    // `&title[..10]` panics when byte 10 lands inside a multi-byte character.
    if let Some(candidate) = title.get(..10)
        && valid_iso_date(candidate)
    {
        return Some(candidate.to_string());
    }
    frontmatter_created(body)
}

fn frontmatter_created(body: &str) -> Option<String> {
    if !body.starts_with("---\n") && !body.starts_with("---\r\n") {
        return None;
    }
    for line in body.lines().skip(1) {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = line.strip_prefix("created:") {
            let candidate = value.trim().trim_matches('"').trim_matches('\'');
            if valid_iso_date(candidate) {
                return Some(candidate.to_string());
            }
        }
    }
    None
}

fn valid_iso_date(value: &str) -> bool {
    // ASCII check first: every later slice here is a byte range, and a date is
    // ASCII by definition, so this both validates and makes the slices safe.
    if !value.is_ascii() || value.len() != 10 || &value[4..5] != "-" || &value[7..8] != "-" {
        return false;
    }
    let year = value[..4].parse::<u16>();
    let month = value[5..7].parse::<u8>();
    let day = value[8..10].parse::<u8>();
    let (Ok(_), Ok(month), Ok(day)) = (year, month, day) else {
        return false;
    };
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
