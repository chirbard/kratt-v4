// Splits a note into chunks of consecutive lines, for the chunk-level index.
//
// A whole-note embedding dilutes a one-line answer in a long, many-topic note
// -- a daily note that mentions the car once is mostly about other things. The
// first labelled query of that shape ranked its answer 36th by whole note.
//
// Markus separates thoughts in daily notes with single newlines, so blank-line
// paragraphs would leave whole days as one chunk. Instead lines are grouped
// until the next one would pass CHUNK_MAX_CHARS. A heading always starts a new
// chunk; a blank line does too, but only once the chunk has CHUNK_MIN_CHARS,
// so a lone "- [ ] milk" is not embedded on its own, where the path prefix
// would dominate its vector. A line is never split, unless it alone exceeds
// the maximum.
pub const CHUNK_MAX_CHARS: usize = 500;
const CHUNK_MIN_CHARS: usize = 100;

pub(super) fn split(body: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if chars(&current) >= CHUNK_MIN_CHARS {
                flush(&mut chunks, &mut current);
            }
            continue;
        }
        if trimmed.starts_with('#') || chars(&current) + chars(trimmed) + 1 > CHUNK_MAX_CHARS {
            flush(&mut chunks, &mut current);
        }
        if chars(trimmed) > CHUNK_MAX_CHARS {
            push_long_line(&mut chunks, trimmed);
            continue;
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(trimmed);
    }
    flush(&mut chunks, &mut current);
    chunks
}

fn flush(chunks: &mut Vec<String>, current: &mut String) {
    if !current.trim().is_empty() {
        chunks.push(std::mem::take(current));
    }
    current.clear();
}

// Cut at character boundaries, so an Estonian letter is never split.
fn push_long_line(chunks: &mut Vec<String>, line: &str) {
    let mut piece = String::new();
    for character in line.chars() {
        piece.push(character);
        if chars(&piece) >= CHUNK_MAX_CHARS {
            chunks.push(std::mem::take(&mut piece));
        }
    }
    if !piece.is_empty() {
        chunks.push(piece);
    }
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

#[cfg(test)]
#[path = "chunk_tests.rs"]
mod tests;
