use sha2::{Digest, Sha256};

use super::{EMBED_MAX_CHARS, IndexedNote};

pub(super) fn prepare(note: &mut IndexedNote) {
    let normalized = normalize(&note.body);
    let input = format!("{}\n{}\n\n{normalized}", note.path, note.title);
    note.embed_input = truncate(input, note);
    note.embed_hash = sha256(&note.embed_input);
}

fn truncate(input: String, note: &mut IndexedNote) -> String {
    if input.chars().count() <= EMBED_MAX_CHARS {
        return input;
    }
    note.truncated = true;
    eprintln!("index: truncating embedding input for {}", note.path);
    let mut truncated = String::new();
    for character in input.chars().take(EMBED_MAX_CHARS) {
        truncated.push(character);
    }
    truncated
}

fn normalize(body: &str) -> String {
    body.replace("\r\n", "\n").trim_end().to_string()
}

pub(super) fn sha256(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    format!("{digest:x}")
}

#[cfg(test)]
#[path = "hash_tests.rs"]
mod tests;
