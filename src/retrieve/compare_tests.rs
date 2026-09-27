use std::error::Error;
use std::sync::Mutex;

use serde_json::Value;

use super::*;

// Scores a note 0.9 if its text mentions "portugal", else 0.1; fails any
// request whose notes mention "broken". Counts requests, so parallel batching
// can be checked.
struct KeywordDecider {
    requests: Mutex<usize>,
}

impl DecisionClient for KeywordDecider {
    fn choose(&self, _state: &str, _instructions: &str, _options: &[(String, String)]) -> Result<String, Box<dyn Error + Send + Sync>> {
        Ok(String::from("none"))
    }

    fn yes_probability(&self, _state: &str, _instructions: &Value) -> Result<f64, Box<dyn Error + Send + Sync>> {
        Ok(0.5)
    }

    fn yes_probabilities(&self, _state: &str, instructions: &[Value]) -> Result<Costed<Vec<f64>>, Box<dyn Error + Send + Sync>> {
        if let Ok(mut count) = self.requests.lock() {
            *count += 1;
        }
        let mut scores = Vec::new();
        for instruction in instructions {
            let note = instruction["note"].as_str().unwrap_or("");
            if note.contains("broken") {
                return Err("request failed".into());
            }
            scores.push(if note.contains("portugal") { 0.9 } else { 0.1 });
        }
        Ok(Costed { value: scores, cost: Some(0.01) })
    }
}

fn candidate(path: &str, chars: usize) -> Candidate {
    Candidate { path: path.to_string(), excerpt: "x".repeat(chars), cosine: 0.0 }
}

fn request_count(decider: &KeywordDecider) -> usize {
    match decider.requests.lock() {
        Ok(count) => *count,
        Err(poisoned) => *poisoned.into_inner(),
    }
}

#[test]
fn packing_keeps_every_batch_under_budget_and_covers_every_note() {
    let candidates = vec![candidate("notes/a.md", 400), candidate("notes/b.md", 400), candidate("notes/c.md", 400)];
    let one = find::question_chars(&candidates[0]);
    let batches = pack_batches(&candidates, one * 2);
    assert_eq!(batches, vec![(0, 2), (2, 3)]);
}

#[test]
fn a_note_larger_than_the_budget_still_gets_its_own_batch() {
    let candidates = vec![candidate("notes/big.md", 900), candidate("notes/small.md", 10)];
    let batches = pack_batches(&candidates, 100);
    assert_eq!(batches, vec![(0, 1), (1, 2)]);
}

#[test]
fn packing_nothing_is_no_requests() {
    assert!(pack_batches(&[], 1000).is_empty());
}

// Every batch goes out, results come back in batch order, and scores land on
// the right notes whichever thread finished first.
#[test]
fn parallel_scoring_sends_one_request_per_batch_and_keeps_scores_on_their_notes() {
    let decider = KeywordDecider { requests: Mutex::new(0) };
    let candidates = vec![candidate("notes/norra.md", 5), candidate("notes/portugal.md", 5), candidate("notes/ema.md", 5)];
    let batches = vec![(0, 1), (1, 2), (2, 3)];
    let results = score_in_parallel(&decider, "trip", &candidates, &batches);
    assert_eq!(request_count(&decider), 3);
    let mut listing = Listing { title: String::new(), entries: Vec::new(), cost: Some(0.0), millis: 0, requests: 3, unscored: 0 };
    for result in &results {
        merge_result(&mut listing, &candidates, result);
        listing.cost = add_cost(listing.cost, result.cost);
    }
    sort_best_first(&mut listing.entries);
    assert_eq!(listing.entries[0].1, "notes/portugal.md");
    assert!((listing.entries[0].0 - 0.9).abs() < 1e-9);
    match listing.cost {
        Some(cost) => assert!((cost - 0.03).abs() < 1e-9),
        None => panic!("cost should be known"),
    }
}

#[test]
fn a_failed_request_costs_its_notes_not_the_comparison() {
    let decider = KeywordDecider { requests: Mutex::new(0) };
    let candidates = vec![candidate("notes/portugal.md", 5), candidate("notes/broken.md", 5)];
    let results = score_in_parallel(&decider, "trip", &candidates, &[(0, 1), (1, 2)]);
    let mut listing = Listing { title: String::new(), entries: Vec::new(), cost: Some(0.0), millis: 0, requests: 2, unscored: 0 };
    for result in &results {
        merge_result(&mut listing, &candidates, result);
        listing.cost = add_cost(listing.cost, result.cost);
    }
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.unscored, 1);
    // The failed request reported no cost, so the total is unknown, not low.
    assert!(listing.cost.is_none());
}

#[test]
fn unknown_cost_stays_unknown() {
    assert_eq!(add_cost(Some(0.1), None), None);
    assert_eq!(add_cost(None, Some(0.1)), None);
    assert!(matches!(add_cost(Some(0.1), Some(0.2)), Some(total) if (total - 0.3).abs() < 1e-9));
}

// The mark is what the pure scan is for: a note cosine never shortlisted.
#[test]
fn render_marks_notes_that_cosine_never_shortlisted() {
    let rag = Listing {
        title: String::from("RAG"),
        entries: vec![(0.3, String::from("notes/norra.md"))],
        cost: Some(0.00000001),
        millis: 310,
        requests: 1,
        unscored: 0,
    };
    let pure = Listing {
        title: String::from("Pure Jev"),
        entries: vec![(0.93, String::from("notes/Olecus.md")), (0.2, String::from("notes/norra.md"))],
        cost: None,
        millis: 1900,
        requests: 41,
        unscored: 3,
    };
    let rendered = render_comparison("company with vector search", &[rag, pure]);
    assert!(rendered.contains("0.31 s"));
    assert!(rendered.contains("1.90 s"));
    assert!(rendered.contains("cost unknown"));
    assert!(rendered.contains("41 requests"));
    assert!(rendered.contains("1 request\n"));
    assert!(rendered.contains("3 notes unscored"));
    assert!(rendered.contains("notes/Olecus.md   <- not in RAG top 10"));
    assert!(!rendered.contains("notes/norra.md   <-"));
}

#[test]
fn a_tiny_cost_is_shown_as_below_precision_not_as_zero() {
    assert_eq!(cost_text(Some(0.000_000_008)), "<$0.000001");
    assert_eq!(cost_text(Some(0.000_075)), "$0.000075");
    assert_eq!(cost_text(None), "cost unknown");
}
