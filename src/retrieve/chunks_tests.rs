use super::*;

fn hit(path: &str, score: f32, text: &str) -> ChunkHit {
    ChunkHit { path: path.to_string(), score, text: text.to_string() }
}

// A note is scored by its best chunk: the one-line answer in a long daily
// note is what should count, not the average of the day.
#[test]
fn a_note_keeps_its_best_chunk() {
    let mut best = HashMap::new();
    keep_if_better(&mut best, hit("notes/day.md", 0.2, "groceries"));
    keep_if_better(&mut best, hit("notes/day.md", 0.7, "the car is three-cylinder now"));
    keep_if_better(&mut best, hit("notes/day.md", 0.4, "meeting"));
    match best.get("notes/day.md") {
        Some(kept) => {
            assert!((kept.score - 0.7).abs() < 1e-6);
            assert!(kept.text.contains("three-cylinder"));
        }
        None => panic!("note missing"),
    }
}
