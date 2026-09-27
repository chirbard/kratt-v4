use super::*;

#[test]
fn every_chunk_carries_its_path_and_a_hash_of_what_is_embedded() {
    let chunks = chunks_of("notes/Daily Notes/2026-07-30.md", "# Auto\nAuto otsustas, et ta on nüüd kolme silindriline");
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].position, 0);
    assert!(chunks[0].input.starts_with("notes/Daily Notes/2026-07-30.md\n\n# Auto"));
    assert_eq!(chunks[0].hash, crate::index::hash::sha256(&chunks[0].input));
}

// Same text in two notes is two chunks: the path is part of what is embedded,
// so the hashes differ and each note keeps its own vector.
#[test]
fn identical_text_in_different_notes_gets_different_hashes() {
    let first = chunks_of("notes/a.md", "same line");
    let second = chunks_of("notes/b.md", "same line");
    assert_ne!(first[0].hash, second[0].hash);
}
