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

    // Prefers whichever option mentions "portugal"; otherwise always answers
    // "a", so swapping the order makes it contradict itself on those pairs.
    fn choose_many(&self, _state: &str, questions: &[ChoiceQuestion]) -> Result<Costed<Vec<String>>, Box<dyn Error + Send + Sync>> {
        if let Ok(mut count) = self.requests.lock() {
            *count += 1;
        }
        let mut labels = Vec::new();
        for question in questions {
            let second_wins = question.options[1].1.contains("portugal") && !question.options[0].1.contains("portugal");
            labels.push(String::from(if second_wins { "b" } else { "a" }));
        }
        Ok(Costed { value: labels, cost: Some(0.001) })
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
    let mut listing = Listing { title: String::new(), entries: Vec::new(), steps: Vec::new(), unscored: 0, remarks: Vec::new() };
    let mut cost = Some(0.0);
    for result in &results {
        merge_result(&mut listing, &candidates, result);
        cost = add_cost(cost, result.cost);
    }
    sort_best_first(&mut listing.entries);
    assert_eq!(listing.entries[0].1, "notes/portugal.md");
    assert!((listing.entries[0].0 - 0.9).abs() < 1e-9);
    match cost {
        Some(cost) => assert!((cost - 0.03).abs() < 1e-9),
        None => panic!("cost should be known"),
    }
}

#[test]
fn a_failed_request_costs_its_notes_not_the_comparison() {
    let decider = KeywordDecider { requests: Mutex::new(0) };
    let candidates = vec![candidate("notes/portugal.md", 5), candidate("notes/broken.md", 5)];
    let results = score_in_parallel(&decider, "trip", &candidates, &[(0, 1), (1, 2)]);
    let mut listing = Listing { title: String::new(), entries: Vec::new(), steps: Vec::new(), unscored: 0, remarks: Vec::new() };
    let mut cost = Some(0.0);
    for result in &results {
        merge_result(&mut listing, &candidates, result);
        cost = add_cost(cost, result.cost);
    }
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.unscored, 1);
    // The failed request reported no cost, so the total is unknown, not low.
    assert!(cost.is_none());
}

#[test]
fn unknown_cost_stays_unknown() {
    assert_eq!(add_cost(Some(0.1), None), None);
    assert_eq!(add_cost(None, Some(0.1)), None);
    assert!(matches!(add_cost(Some(0.1), Some(0.2)), Some(total) if (total - 0.3).abs() < 1e-9));
}

fn step(name: &'static str, cost: Option<f64>, millis: u128, requests: usize) -> Step {
    Step { name, cost, millis, requests }
}

fn sample_render() -> String {
    let rag = Listing {
        title: String::from("RAG"),
        entries: vec![(0.3, String::from("notes/norra.md"))],
        steps: vec![step("RAG", Some(0.000_000_008), 310, 1)],
        unscored: 0,
        remarks: Vec::new(),
    };
    let head_to_head = Listing {
        title: String::from("Head to head"),
        entries: vec![(1.0, String::from("notes/Olecus.md")), (0.2, String::from("notes/norra.md"))],
        steps: vec![step("RAG", Some(0.000_000_008), 310, 1), step("pure Jev", Some(0.029), 2960, 40), step("pairs", Some(0.014), 1730, 23)],
        unscored: 3,
        remarks: vec![String::from("14 of 171 pairs got a different winner when the order was swapped")],
    };
    render_comparison("company with vector search", &[rag, head_to_head])
}

#[test]
fn a_single_step_list_prints_one_line() {
    let rendered = sample_render();
    assert!(rendered.contains("  0.31 s  ·  <$0.000001  ·  1 request\n"));
}

// A list that builds on earlier ones shows every step and the real total.
#[test]
fn a_list_built_on_others_shows_each_step_and_the_sum() {
    let rendered = sample_render();
    assert!(rendered.contains("time:     0.31 s (RAG) + 2.96 s (pure Jev) + 1.73 s (pairs) = 5.00 s"));
    assert!(rendered.contains("cost:     <$0.000001 (RAG) + $0.029000 (pure Jev) + $0.014000 (pairs) = $0.043000"));
    assert!(rendered.contains("requests: 1 (RAG) + 40 (pure Jev) + 23 (pairs) = 64"));
    assert!(rendered.contains("3 notes unscored"));
    assert!(rendered.contains("14 of 171 pairs got a different winner"));
}

#[test]
fn one_unknown_step_makes_the_total_unknown() {
    let totals = step_totals(&[step("RAG", Some(0.1), 10, 1), step("pairs", None, 20, 2)]);
    assert!(totals.cost.is_none());
    assert_eq!(totals.millis, 30);
    assert_eq!(totals.requests, 3);
}

// The mark is what the pure scan is for: a note cosine never shortlisted.
#[test]
fn render_marks_notes_that_cosine_never_shortlisted() {
    let rendered = sample_render();
    assert!(rendered.contains("notes/Olecus.md   <- not in RAG top 10"));
    assert!(!rendered.contains("notes/norra.md   <-"));
}

#[test]
fn a_tiny_cost_is_shown_as_below_precision_not_as_zero() {
    assert_eq!(cost_text(Some(0.000_000_008)), "<$0.000001");
    assert_eq!(cost_text(Some(0.000_075)), "$0.000075");
    assert_eq!(cost_text(None), "cost unknown");
}

fn listing_of(paths: &[&str]) -> Listing {
    let mut entries = Vec::new();
    for path in paths {
        entries.push((0.5, path.to_string()));
    }
    Listing { title: String::new(), entries, steps: Vec::new(), unscored: 0, remarks: Vec::new() }
}

#[test]
fn every_pair_is_asked_both_ways_adjacently() {
    assert_eq!(ordered_pairs(3), vec![(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)]);
    assert!(ordered_pairs(1).is_empty());
}

#[test]
fn the_pool_is_both_top_lists_without_repeats() {
    let rag = listing_of(&["notes/a.md", "notes/b.md"]);
    let pure = listing_of(&["notes/b.md", "notes/c.md"]);
    assert_eq!(pool_paths(&rag, &pure), vec!["notes/a.md", "notes/b.md", "notes/c.md"]);
}

// A consistent winner is counted once per ordering; a judge that always says
// "a" wins each pair once and contradicts itself on every pair.
#[test]
fn wins_and_self_contradictions_are_counted_per_pair() {
    let pairs = ordered_pairs(2);
    let mut tally = Tally { wins: vec![0, 0], contradictions: 0, both_answered: 0, unanswered: 0, cost: Some(0.0) };
    count_wins(&mut tally, &[Some(1), Some(1)]);
    assert_eq!(tally.wins, vec![0, 2]);
    assert_eq!(tally.contradictions, 0);
    let mut flip = Tally { wins: vec![0, 0], contradictions: 0, both_answered: 0, unanswered: 0, cost: Some(0.0) };
    let mut winners = vec![None; pairs.len()];
    record_winners(&mut winners, &pairs, (0, 2), &[String::from("a"), String::from("a")]);
    count_wins(&mut flip, &winners);
    assert_eq!(flip.wins, vec![1, 1]);
    assert_eq!(flip.contradictions, 1);
    assert_eq!(flip.both_answered, 1);
}

// End to end with the fake judge: the "portugal" note wins every comparison it
// is in, whichever side it is shown on, and ends on top with a full score.
#[test]
fn head_to_head_ranks_the_note_that_wins_its_comparisons_first() {
    let decider = KeywordDecider { requests: Mutex::new(0) };
    let candidates = vec![candidate("notes/norra.md", 5), candidate("notes/portugal.md", 5), candidate("notes/ema.md", 5)];
    let pairs = ordered_pairs(candidates.len());
    let questions = pair_questions(&candidates, &pairs);
    let ranges = pack_by_size(&question_sizes(&questions), 100);
    let finished = in_parallel(&ranges, &|range| decider.choose_many("trip", &questions[range.0..range.1]));
    let tally = tally(&pairs, &finished, candidates.len());
    let listing = head_to_head_listing(&candidates, &tally);
    assert_eq!(listing.entries[0].1, "notes/portugal.md");
    assert!((listing.entries[0].0 - 1.0).abs() < 1e-9);
    // norra vs ema has no portugal: the fake always answers "a", so that one
    // pair contradicts itself when swapped.
    assert_eq!(tally.contradictions, 1);
    assert_eq!(tally.both_answered, 3);
    assert!(tally.cost.is_some());
}
