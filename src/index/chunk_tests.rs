use super::*;

fn line(fill: char, length: usize) -> String {
    std::iter::repeat_n(fill, length).collect()
}

// Single-newline notes -- how daily notes are written -- still split once
// the chunk would pass the maximum.
#[test]
fn single_newline_lines_are_grouped_up_to_the_maximum() {
    let body = format!("{}\n{}\n{}", line('a', 300), line('b', 150), line('c', 300));
    let chunks = split(&body);
    assert_eq!(chunks.len(), 2);
    assert!(chunks[0].contains('a') && chunks[0].contains('b'));
    assert!(chunks[1].starts_with('c'));
    for chunk in &chunks {
        assert!(chunk.chars().count() <= CHUNK_MAX_CHARS);
    }
}

#[test]
fn a_heading_always_starts_a_new_chunk() {
    let chunks = split("intro line\n# Auto\nAuto otsustas, et ta on nüüd kolme silindriline");
    assert_eq!(chunks.len(), 2);
    assert!(chunks[1].starts_with("# Auto"));
    assert!(chunks[1].contains("kolme silindriline"));
}

// A blank line splits only a chunk that is already long enough; short bits
// stay with their neighbours instead of becoming path-dominated vectors.
#[test]
fn a_blank_line_splits_only_after_the_minimum() {
    assert_eq!(split("- [ ] piim\n\n- [ ] leib").len(), 1);
    let long = format!("{}\n\nnext thought", line('a', CHUNK_MIN_CHARS));
    assert_eq!(split(&long).len(), 2);
}

#[test]
fn an_overlong_line_is_cut_by_character_not_byte() {
    let chunks = split(&line('õ', CHUNK_MAX_CHARS * 2 + 10));
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0].chars().count(), CHUNK_MAX_CHARS);
    assert_eq!(chunks[2].chars().count(), 10);
}

#[test]
fn empty_and_blank_notes_give_no_chunks() {
    assert!(split("").is_empty());
    assert!(split("\n  \n\n").is_empty());
}
