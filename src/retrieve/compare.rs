use std::collections::HashSet;
use std::error::Error;
use std::time::Instant;

use turso::Connection;

use super::find::{self, Candidate};
use crate::api::{Costed, DecisionClient, EmbeddingClient};
use crate::config::Config;

// An experiment, not the product path: --find stays the cheap everyday search.
// Three strategies on the same question, each with its own measured time and
// the cost the providers reported, so they can be judged against each other.
const SHORTLIST: usize = 10;
const SHOWN: usize = 10;
// Measured 2026-09-27: each request costs a fixed ~260 input tokens, each
// question ~56 more, and Estonian notes run ~2.3 characters per token. 50k
// characters is ~22k tokens -- inside OpenRouter's 32k window with margin.
// Packing saves that fixed overhead once per request instead of once per note,
// ~30% of a full scan; running every request at once makes the scan as slow
// as its slowest request.
const BATCH_CHAR_BUDGET: usize = 50_000;

pub struct Listing {
    pub title: String,
    // (score, path), best first.
    pub entries: Vec<(f64, String)>,
    pub cost: Option<f64>,
    pub millis: u128,
    pub requests: usize,
    pub unscored: usize,
}

pub fn compare(
    config: &Config,
    embed: &dyn EmbeddingClient,
    decider: &dyn DecisionClient,
    description: &str,
) -> Result<Vec<Listing>, Box<dyn Error + Send + Sync>> {
    let started = Instant::now();
    let rag = super::search_costed(config, embed, description, SHORTLIST)?;
    let rag_millis = started.elapsed().as_millis();
    let first = rag_listing(&rag, rag_millis);
    let second = rag_plus_jev(config, decider, description, &rag, rag_millis);
    let third = pure_jev(config, decider, description)?;
    Ok(vec![first, second, third])
}

fn rag_listing(rag: &Costed<Vec<super::Hit>>, millis: u128) -> Listing {
    let mut entries = Vec::new();
    for hit in &rag.value {
        entries.push((f64::from(hit.score), hit.path.clone()));
    }
    Listing {
        title: String::from("RAG -- cosine similarity over every note"),
        entries,
        cost: rag.cost,
        millis,
        requests: 1,
        unscored: 0,
    }
}

// Jev re-scores exactly cosine's shortlist, so its time and cost include the
// RAG step it depends on.
fn rag_plus_jev(
    config: &Config,
    decider: &dyn DecisionClient,
    description: &str,
    rag: &Costed<Vec<super::Hit>>,
    rag_millis: u128,
) -> Listing {
    let started = Instant::now();
    let candidates = find::load_candidates(config, &rag.value);
    let result = score_range(decider, description, &candidates, (0, candidates.len()));
    let mut listing = Listing {
        title: format!("RAG + Jev -- Jev scores cosine's top {}", candidates.len()),
        entries: Vec::new(),
        cost: None,
        millis: 0,
        requests: 2,
        unscored: 0,
    };
    merge_result(&mut listing, &candidates, &result);
    listing.cost = add_cost(rag.cost, result.cost);
    listing.millis = rag_millis + started.elapsed().as_millis();
    sort_best_first(&mut listing.entries);
    listing
}

fn pure_jev(
    config: &Config,
    decider: &dyn DecisionClient,
    description: &str,
) -> Result<Listing, Box<dyn Error + Send + Sync>> {
    let started = Instant::now();
    let connection = crate::db::open_connection()?;
    let candidates = load_every_note(config, &connection)?;
    let batches = pack_batches(&candidates, BATCH_CHAR_BUDGET);
    let results = score_in_parallel(decider, description, &candidates, &batches);
    let mut listing = Listing {
        title: format!(
            "Pure Jev -- Jev scores all {} notes, {} requests at once",
            candidates.len(),
            batches.len()
        ),
        entries: Vec::new(),
        cost: Some(0.0),
        millis: 0,
        requests: batches.len(),
        unscored: 0,
    };
    for result in &results {
        merge_result(&mut listing, &candidates, result);
        listing.cost = add_cost(listing.cost, result.cost);
    }
    sort_best_first(&mut listing.entries);
    listing.millis = started.elapsed().as_millis();
    Ok(listing)
}

fn load_every_note(
    config: &Config,
    connection: &Connection,
) -> Result<Vec<Candidate>, Box<dyn Error + Send + Sync>> {
    let paths = all_note_paths(connection)?;
    let mut candidates = Vec::new();
    for path in paths {
        match super::read(config, &path) {
            Ok(note) => candidates.push(Candidate {
                path: note.path,
                excerpt: find::excerpt(&note.body),
                cosine: 0.0,
            }),
            Err(err) => eprintln!("compare: skipping {path}: {err}"),
        }
    }
    Ok(candidates)
}

fn all_note_paths(connection: &Connection) -> Result<Vec<String>, Box<dyn Error + Send + Sync>> {
    crate::db::block_on(async {
        let mut rows = connection.query("SELECT path FROM notes ORDER BY path", ()).await?;
        let mut paths = Vec::new();
        while let Some(row) = rows.next().await? {
            paths.push(super::required_text(&row, 0)?);
        }
        Ok::<Vec<String>, Box<dyn Error + Send + Sync>>(paths)
    })?
}

// Greedy, in order: each batch is a contiguous (start, end) range whose
// questions stay under the character budget. A single note never exceeds it,
// because excerpts are capped far below.
fn pack_batches(candidates: &[Candidate], budget: usize) -> Vec<(usize, usize)> {
    let mut batches = Vec::new();
    let mut start = 0usize;
    let mut used = 0usize;
    let mut index = 0usize;
    while index < candidates.len() {
        let size = find::question_chars(&candidates[index]);
        if index > start && used + size > budget {
            batches.push((start, index));
            start = index;
            used = 0;
        }
        used += size;
        index += 1;
    }
    if start < candidates.len() {
        batches.push((start, candidates.len()));
    }
    batches
}

struct BatchResult {
    range: (usize, usize),
    scores: Option<Vec<f64>>,
    cost: Option<f64>,
}

// Every request goes out at once, one thread each, so the scan takes as long
// as its slowest request rather than the sum of them.
fn score_in_parallel(
    decider: &dyn DecisionClient,
    description: &str,
    candidates: &[Candidate],
    batches: &[(usize, usize)],
) -> Vec<BatchResult> {
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for batch in batches {
            let range = *batch;
            handles.push((range, scope.spawn(move || score_range(decider, description, candidates, range))));
        }
        let mut results = Vec::new();
        for (range, handle) in handles {
            match handle.join() {
                Ok(result) => results.push(result),
                Err(_) => results.push(BatchResult { range, scores: None, cost: None }),
            }
        }
        results
    })
}

// A failed request costs its notes, not the whole comparison: they are
// counted as unscored and the error is in the log.
fn score_range(
    decider: &dyn DecisionClient,
    description: &str,
    candidates: &[Candidate],
    range: (usize, usize),
) -> BatchResult {
    match find::score_notes(decider, description, &candidates[range.0..range.1]) {
        Ok(scored) => BatchResult { range, scores: Some(scored.value), cost: scored.cost },
        Err(err) => {
            eprintln!("compare: request for notes {}..{} failed: {err}", range.0, range.1);
            BatchResult { range, scores: None, cost: None }
        }
    }
}

fn merge_result(listing: &mut Listing, candidates: &[Candidate], result: &BatchResult) {
    let (start, end) = result.range;
    let scores = match &result.scores {
        Some(scores) if scores.len() == end - start => scores,
        _ => {
            listing.unscored += end - start;
            return;
        }
    };
    let mut index = start;
    while index < end {
        listing.entries.push((scores[index - start], candidates[index].path.clone()));
        index += 1;
    }
}

fn sort_best_first(entries: &mut [(f64, String)]) {
    entries.sort_by(|left, right| right.0.partial_cmp(&left.0).unwrap_or(std::cmp::Ordering::Equal));
}

// Unknown stays unknown: one unreported part makes the total unknown rather
// than quietly too low.
fn add_cost(total: Option<f64>, part: Option<f64>) -> Option<f64> {
    match (total, part) {
        (Some(total), Some(part)) => Some(total + part),
        _ => None,
    }
}

// The mark is the point of the pure scan: a note Jev ranks highly that cosine
// never shortlisted is one that RAG + Jev could not have found either.
pub fn render_comparison(description: &str, listings: &[Listing]) -> String {
    let mut in_rag = HashSet::new();
    if let Some(rag) = listings.first() {
        for entry in &rag.entries {
            in_rag.insert(entry.1.clone());
        }
    }
    let mut out = format!("\"{description}\"\n");
    for listing in listings {
        out.push_str(&render_listing(listing, &in_rag));
    }
    out
}

fn render_listing(listing: &Listing, in_rag: &HashSet<String>) -> String {
    let mut out = format!(
        "\n{}\n  {:.2} s  ·  {}  ·  {} request{}\n",
        listing.title,
        listing.millis as f64 / 1000.0,
        cost_text(listing.cost),
        listing.requests,
        if listing.requests == 1 { "" } else { "s" }
    );
    if listing.unscored > 0 {
        out.push_str(&format!("  {} notes unscored -- a request failed, see the log\n", listing.unscored));
    }
    let mut index = 0usize;
    while index < listing.entries.len() && index < SHOWN {
        let (score, path) = &listing.entries[index];
        let mark = if in_rag.contains(path) { "" } else { "   <- not in RAG top 10" };
        out.push_str(&format!("  {:>2}. {score:.3}  {path}{mark}\n", index + 1));
        index += 1;
    }
    out
}

// A query embedding costs ~$0.00000001, which prints as $0.000000 and reads
// as free. Below the shown precision it says so instead.
fn cost_text(cost: Option<f64>) -> String {
    match cost {
        Some(cost) if cost > 0.0 && cost < 0.000_001 => String::from("<$0.000001"),
        Some(cost) => format!("${cost:.6}"),
        None => String::from("cost unknown"),
    }
}

#[cfg(test)]
#[path = "compare_tests.rs"]
mod tests;
