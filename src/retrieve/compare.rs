use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::time::Instant;

use turso::Connection;

use super::find::{self, Candidate};
use crate::api::{ChoiceQuestion, Costed, DecisionClient, EmbeddingClient, RerankClient};
use crate::config::Config;

// An experiment, not the product path: --find stays the cheap everyday search.
// Three strategies on the same question, each with its own measured time and
// the cost the providers reported, so they can be judged against each other.
const SHORTLIST: usize = 10;
// The first labelled real-vault query (2026-09-27) found its note at cosine
// #17: outside the top 10, so no reranker of that shortlist could reach it,
// while the full scan did at ~70x the price. A wider shortlist is the cheap
// fix to test.
const WIDE_SHORTLIST: usize = 30;
// Chunks are ~500 characters against a note excerpt's 3,000, so Jev can read
// a far deeper chunk shortlist for the same money. The second labelled query
// sat at chunk #45: the embedding model missed the meaning, not the line, so
// only depth -- or the full scan -- reaches it.
const CHUNK_SHORTLIST: usize = 100;
const SHOWN: usize = 10;
// Measured 2026-09-27: each request costs a fixed ~260 input tokens, each
// question ~56 more, and Estonian notes run ~2.3 characters per token. 50k
// characters is ~22k tokens -- inside OpenRouter's 32k window with margin.
// Packing saves that fixed overhead once per request instead of once per note,
// ~30% of a full scan; running every request at once makes the scan as slow
// as its slowest request.
const BATCH_CHAR_BUDGET: usize = 50_000;

// One piece of work behind a list: its wall-clock time, the cost the provider
// reported, and how many requests it sent.
#[derive(Clone)]
pub struct Step {
    pub name: &'static str,
    pub cost: Option<f64>,
    pub millis: u128,
    pub requests: usize,
}

pub struct Listing {
    pub title: String,
    // (score, path), best first.
    pub entries: Vec<(f64, String)>,
    // Every step this list needed, including the ones it builds on -- so its
    // totals are the real price of getting this list, not just its last step.
    pub steps: Vec<Step>,
    pub unscored: usize,
    // Extra lines worth reading under the header, e.g. how often Jev
    // contradicted itself.
    pub remarks: Vec<String>,
}

pub struct Comparison {
    pub listings: Vec<Listing>,
    // Every note in cosine order, so each listed note can show where cosine put it.
    pub cosine_order: Vec<String>,
    // The same by best chunk; empty when the chunk index was never built.
    pub chunk_order: Vec<String>,
}

pub struct Readers<'clients> {
    pub embed: &'clients dyn EmbeddingClient,
    pub decider: &'clients dyn DecisionClient,
    pub reranker: &'clients dyn RerankClient,
}

pub fn compare(
    config: &Config,
    readers: &Readers,
    description: &str,
) -> Result<Comparison, Box<dyn Error + Send + Sync>> {
    let decider = readers.decider;
    let started = Instant::now();
    let rag = super::search_costed(config, readers.embed, description, SHORTLIST)?;
    let rag_step = Step {
        name: "RAG",
        cost: rag.cost,
        millis: started.elapsed().as_millis(),
        requests: 1,
    };
    let first = rag_listing(&rag, &rag_step);
    let candidates = find::load_candidates(config, &rag.hits);
    let second = rag_plus_jev(decider, description, &candidates, &rag_step, &jev_title(candidates.len()));
    let wide = load_paths(config, &first_paths(&rag.order, WIDE_SHORTLIST));
    let second_wide = rag_plus_jev(decider, description, &wide, &rag_step, &jev_title(wide.len()));
    let qwen = rag_plus_reranker(readers.reranker, description, &candidates, &rag_step);
    let (chunk_lists, chunk_order) = chunk_listings(config, decider, description, &rag, &rag_step)?;
    let third = pure_jev(config, decider, description)?;
    let fourth = head_to_head(config, decider, description, &first, &third);
    let mut listings = vec![first, second, second_wide, qwen];
    listings.extend(chunk_lists);
    listings.push(third);
    listings.push(fourth);
    Ok(Comparison { listings, cosine_order: rag.order, chunk_order })
}

// Chunk RAG reuses RAG's query embedding, so it adds local scoring only; Jev
// then reads each shortlisted note's best chunk rather than its first 3,000
// characters -- the part cosine found, wherever it sits in the note.
fn chunk_listings(
    config: &Config,
    decider: &dyn DecisionClient,
    description: &str,
    rag: &super::Ranking,
    rag_step: &Step,
) -> Result<(Vec<Listing>, Vec<String>), Box<dyn Error + Send + Sync>> {
    let started = Instant::now();
    let connection = crate::db::open_connection()?;
    let hits = match super::chunks::rank_by_chunks(&connection, &config.embed_model, &rag.query_vector)? {
        Some(hits) => hits,
        None => return Ok((vec![chunk_index_missing()], Vec::new())),
    };
    let chunk_step = Step { name: "chunk scoring", cost: Some(0.0), millis: started.elapsed().as_millis(), requests: 0 };
    let mut order = Vec::new();
    let mut entries = Vec::new();
    for hit in &hits {
        order.push(hit.path.clone());
        entries.push((f64::from(hit.score), hit.path.clone()));
    }
    let chunk_list = Listing {
        title: format!("Chunk RAG -- each note scored by its best chunk (up to {} characters)", crate::index::CHUNK_MAX_CHARS),
        entries,
        steps: vec![rag_step.clone(), chunk_step.clone()],
        unscored: 0,
        remarks: Vec::new(),
    };
    let candidates = best_chunk_candidates(&hits, CHUNK_SHORTLIST);
    let title = format!("Chunk RAG + Jev -- Jev reads the best chunk of chunk RAG's top {}", candidates.len());
    let mut with_jev = rag_plus_jev(decider, description, &candidates, &chunk_step, &title);
    with_jev.steps.insert(0, rag_step.clone());
    let finals = chunk_finals(decider, description, &candidates, &with_jev);
    Ok((vec![chunk_list, with_jev, finals], order))
}

// Head to head put all three labelled targets first, but over the costly
// full-scan pool. Pairs of ~500-character chunks are small, so running it on
// chunk + Jev's top ten costs about a twentieth. Tried with twenty finalists
// too (2026-09-27): three times the cost, no target gained, and far more pairs
// flipped when swapped -- more near-identical chunks for Jev to split.
const FINALISTS: usize = 10;

fn chunk_finals(
    decider: &dyn DecisionClient,
    description: &str,
    candidates: &[Candidate],
    scored: &Listing,
) -> Listing {
    let finalists = finalists_of(candidates, scored, FINALISTS);
    let title = format!("Chunk RAG + Jev + head to head -- its top {} chunks, every pair both ways", finalists.len());
    let mut listing = pairwise(decider, description, &finalists, &title);
    let pairs_step = listing.steps.clone();
    listing.steps = scored.steps.clone();
    listing.steps.extend(pairs_step);
    listing
}

// The best-scored candidates, in score order, keeping the chunk text Jev read.
fn finalists_of(candidates: &[Candidate], scored: &Listing, count: usize) -> Vec<Candidate> {
    let mut finalists = Vec::new();
    for (_, path) in &scored.entries {
        if finalists.len() >= count {
            break;
        }
        for candidate in candidates {
            if &candidate.path == path {
                finalists.push(Candidate { path: candidate.path.clone(), excerpt: candidate.excerpt.clone(), cosine: candidate.cosine });
                break;
            }
        }
    }
    finalists
}

fn best_chunk_candidates(hits: &[super::chunks::ChunkHit], count: usize) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    let mut index = 0usize;
    while index < hits.len() && index < count {
        candidates.push(Candidate {
            path: hits[index].path.clone(),
            excerpt: hits[index].text.clone(),
            cosine: hits[index].score,
        });
        index += 1;
    }
    candidates
}

fn chunk_index_missing() -> Listing {
    Listing {
        title: String::from("Chunk RAG -- skipped"),
        entries: Vec::new(),
        steps: Vec::new(),
        unscored: 0,
        remarks: vec![String::from("no chunk index yet -- run kratt-v4 --index-chunks once (about a cent)")],
    }
}

fn jev_title(count: usize) -> String {
    format!("RAG + Jev -- Jev scores cosine's top {count}")
}

fn first_paths(order: &[String], count: usize) -> Vec<String> {
    let mut paths = Vec::new();
    let mut index = 0usize;
    while index < order.len() && index < count {
        paths.push(order[index].clone());
        index += 1;
    }
    paths
}

fn rag_listing(rag: &super::Ranking, rag_step: &Step) -> Listing {
    let mut entries = Vec::new();
    for hit in &rag.hits {
        entries.push((f64::from(hit.score), hit.path.clone()));
    }
    Listing {
        title: String::from("RAG -- cosine similarity over every note"),
        entries,
        steps: vec![rag_step.clone()],
        unscored: 0,
        remarks: Vec::new(),
    }
}

// Jev re-scores exactly cosine's shortlist, so its time and cost include the
// RAG step it depends on.
fn rag_plus_jev(
    decider: &dyn DecisionClient,
    description: &str,
    candidates: &[Candidate],
    rag_step: &Step,
    title: &str,
) -> Listing {
    let started = Instant::now();
    let batches = pack_batches(candidates, BATCH_CHAR_BUDGET);
    let results = score_in_parallel(decider, description, candidates, &batches);
    let mut listing = Listing {
        title: title.to_string(),
        entries: Vec::new(),
        steps: Vec::new(),
        unscored: 0,
        remarks: Vec::new(),
    };
    let mut cost = Some(0.0);
    for result in &results {
        merge_result(&mut listing, candidates, result);
        cost = add_cost(cost, result.cost);
    }
    listing.steps = vec![
        rag_step.clone(),
        Step {
            name: "Jev re-score",
            cost,
            millis: started.elapsed().as_millis(),
            requests: batches.len(),
        },
    ];
    sort_best_first(&mut listing.entries);
    listing
}

// The baseline Jev must beat: a dedicated reranker on exactly the notes and
// text Jev re-scores. Beating cosine only shows that reading query and note
// together helps, not that the reader should be Jev.
fn rag_plus_reranker(
    reranker: &dyn RerankClient,
    description: &str,
    candidates: &[Candidate],
    rag_step: &Step,
) -> Listing {
    let started = Instant::now();
    let mut documents = Vec::new();
    for candidate in candidates {
        documents.push(find::note_text(candidate));
    }
    let result = match reranker.rerank(description, &documents) {
        Ok(scored) => BatchResult { range: (0, candidates.len()), scores: Some(scored.value), cost: scored.cost },
        Err(err) => {
            eprintln!("compare: rerank failed: {err}");
            BatchResult { range: (0, candidates.len()), scores: None, cost: None }
        }
    };
    let mut listing = Listing {
        title: format!("RAG + Qwen -- a dedicated reranker scores cosine's top {}", candidates.len()),
        entries: Vec::new(),
        steps: Vec::new(),
        unscored: 0,
        remarks: Vec::new(),
    };
    merge_result(&mut listing, candidates, &result);
    sort_best_first(&mut listing.entries);
    listing.steps = vec![
        rag_step.clone(),
        Step { name: "rerank", cost: result.cost, millis: started.elapsed().as_millis(), requests: 1 },
    ];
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
            "Pure Jev -- Jev scores all {} notes, {} request{} at once",
            candidates.len(),
            batches.len(),
            if batches.len() == 1 { "" } else { "s" }
        ),
        entries: Vec::new(),
        steps: Vec::new(),
        unscored: 0,
        remarks: Vec::new(),
    };
    let mut cost = Some(0.0);
    for result in &results {
        merge_result(&mut listing, &candidates, result);
        cost = add_cost(cost, result.cost);
    }
    sort_best_first(&mut listing.entries);
    listing.steps = vec![Step {
        name: "pure Jev",
        cost,
        millis: started.elapsed().as_millis(),
        requests: batches.len(),
    }];
    Ok(listing)
}

// Relative instead of absolute. Asked "is this note about X?" on its own, Jev
// scored every real note near 0.5 -- nothing to measure against. Asked which of
// two fits better, it has a reference. Each pair is asked both ways round, which
// cancels any preference for the first option and counts how often Jev
// contradicts itself: a direct measure of how much of the order is noise.
const PAIR_TASK: &str =
    "The user is searching their notes. Which of these two notes is more about what the user asks?";

type Answers = Result<Costed<Vec<String>>, Box<dyn Error + Send + Sync>>;

fn head_to_head(
    config: &Config,
    decider: &dyn DecisionClient,
    description: &str,
    rag: &Listing,
    pure: &Listing,
) -> Listing {
    let candidates = load_paths(config, &pool_paths(rag, pure));
    let title = format!("Head to head -- RAG top 10 + pure Jev top 10 ({} notes), every pair both ways", candidates.len());
    let mut listing = pairwise(decider, description, &candidates, &title);
    // The pool needs both earlier lists, so their steps are part of the price.
    let pairs_step = listing.steps.clone();
    listing.steps = rag.steps.clone();
    listing.steps.extend(pure.steps.clone());
    listing.steps.extend(pairs_step);
    listing
}

// Every pair of candidates asked "which fits better?" both ways round, all at
// once; ranked by share of comparisons won. The listing's one step is the
// pairs themselves -- callers prepend the steps that built the pool.
fn pairwise(decider: &dyn DecisionClient, description: &str, candidates: &[Candidate], title: &str) -> Listing {
    let started = Instant::now();
    let pairs = ordered_pairs(candidates.len());
    let questions = pair_questions(candidates, &pairs);
    let ranges = pack_by_size(&question_sizes(&questions), BATCH_CHAR_BUDGET);
    let finished = in_parallel(&ranges, &|range| {
        decider.choose_many(description, &questions[range.0..range.1])
    });
    let tally = tally(&pairs, &finished, candidates.len());
    let mut listing = head_to_head_listing(candidates, &tally, title);
    listing.steps = vec![Step {
        name: "pairs",
        cost: tally.cost,
        millis: started.elapsed().as_millis(),
        requests: ranges.len(),
    }];
    listing
}

// Both top 10s, RAG first, without repeats: reranking can only reorder what is
// in the pool, and pure Jev's top 10 alone was mostly near-0.5 noise.
fn pool_paths(rag: &Listing, pure: &Listing) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for listing in [rag, pure] {
        let mut index = 0usize;
        while index < listing.entries.len() && index < SHOWN {
            let path = &listing.entries[index].1;
            if seen.insert(path.clone()) {
                paths.push(path.clone());
            }
            index += 1;
        }
    }
    paths
}

// Every unordered pair, asked as (i, j) and then (j, i), always adjacent.
fn ordered_pairs(count: usize) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut first = 0usize;
    while first < count {
        let mut second = first + 1;
        while second < count {
            pairs.push((first, second));
            pairs.push((second, first));
            second += 1;
        }
        first += 1;
    }
    pairs
}

fn pair_questions(candidates: &[Candidate], pairs: &[(usize, usize)]) -> Vec<ChoiceQuestion> {
    let mut questions = Vec::new();
    for (first, second) in pairs {
        questions.push(ChoiceQuestion {
            instructions: PAIR_TASK.to_string(),
            options: vec![
                (String::from("a"), find::note_text(&candidates[*first])),
                (String::from("b"), find::note_text(&candidates[*second])),
            ],
        });
    }
    questions
}

fn question_sizes(questions: &[ChoiceQuestion]) -> Vec<usize> {
    let mut sizes = Vec::new();
    for question in questions {
        let mut size = question.instructions.chars().count();
        for (_, text) in &question.options {
            size += text.chars().count();
        }
        sizes.push(size);
    }
    sizes
}

struct Tally {
    wins: Vec<usize>,
    contradictions: usize,
    both_answered: usize,
    unanswered: usize,
    cost: Option<f64>,
}

fn tally(pairs: &[(usize, usize)], finished: &[((usize, usize), Option<Answers>)], count: usize) -> Tally {
    let mut winners: Vec<Option<usize>> = vec![None; pairs.len()];
    let mut tally = Tally { wins: vec![0; count], contradictions: 0, both_answered: 0, unanswered: 0, cost: Some(0.0) };
    for (range, outcome) in finished {
        match outcome {
            Some(Ok(answers)) if answers.value.len() == range.1 - range.0 => {
                record_winners(&mut winners, pairs, *range, &answers.value);
                tally.cost = add_cost(tally.cost, answers.cost);
            }
            Some(Err(err)) => {
                eprintln!("compare: comparisons {}..{} failed: {err}", range.0, range.1);
                tally.unanswered += range.1 - range.0;
                tally.cost = None;
            }
            _ => {
                tally.unanswered += range.1 - range.0;
                tally.cost = None;
            }
        }
    }
    count_wins(&mut tally, &winners);
    tally
}

fn record_winners(winners: &mut [Option<usize>], pairs: &[(usize, usize)], range: (usize, usize), labels: &[String]) {
    let mut index = range.0;
    while index < range.1 {
        let (first, second) = pairs[index];
        winners[index] = match labels[index - range.0].as_str() {
            "a" => Some(first),
            "b" => Some(second),
            _ => None,
        };
        index += 1;
    }
}

// Adjacent questions are the same pair both ways round; a consistent judge
// picks the same note in both.
fn count_wins(tally: &mut Tally, winners: &[Option<usize>]) {
    for winner in winners.iter().flatten() {
        tally.wins[*winner] += 1;
    }
    let mut index = 0usize;
    while index + 1 < winners.len() {
        if let (Some(first), Some(second)) = (winners[index], winners[index + 1]) {
            tally.both_answered += 1;
            if first != second {
                tally.contradictions += 1;
            }
        }
        index += 2;
    }
}

fn head_to_head_listing(candidates: &[Candidate], tally: &Tally, title: &str) -> Listing {
    let comparisons_each = 2 * candidates.len().saturating_sub(1);
    let mut entries = Vec::new();
    let mut index = 0usize;
    while index < candidates.len() && comparisons_each > 0 {
        let share = tally.wins[index] as f64 / comparisons_each as f64;
        entries.push((share, candidates[index].path.clone()));
        index += 1;
    }
    sort_best_first(&mut entries);
    let mut remarks = vec![
        format!("score = share of its {comparisons_each} comparisons won"),
        format!(
            "{} of {} pairs got a different winner when the order was swapped",
            tally.contradictions, tally.both_answered
        ),
    ];
    if tally.unanswered > 0 {
        remarks.push(format!("{} comparisons unanswered -- a request failed, see the log", tally.unanswered));
    }
    Listing {
        title: title.to_string(),
        entries,
        steps: Vec::new(),
        unscored: 0,
        remarks,
    }
}

fn load_every_note(
    config: &Config,
    connection: &Connection,
) -> Result<Vec<Candidate>, Box<dyn Error + Send + Sync>> {
    let paths = all_note_paths(connection)?;
    Ok(load_paths(config, &paths))
}

fn load_paths(config: &Config, paths: &[String]) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for path in paths {
        match super::read(config, path) {
            Ok(note) => candidates.push(Candidate {
                path: note.path,
                excerpt: find::excerpt(&note.body),
                cosine: 0.0,
            }),
            Err(err) => eprintln!("compare: skipping {path}: {err}"),
        }
    }
    candidates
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
    let mut sizes = Vec::new();
    for candidate in candidates {
        sizes.push(find::question_chars(candidate));
    }
    pack_by_size(&sizes, budget)
}

fn pack_by_size(sizes: &[usize], budget: usize) -> Vec<(usize, usize)> {
    let mut batches = Vec::new();
    let mut start = 0usize;
    let mut used = 0usize;
    let mut index = 0usize;
    while index < sizes.len() {
        let size = sizes[index];
        if index > start && used + size > budget {
            batches.push((start, index));
            start = index;
            used = 0;
        }
        used += size;
        index += 1;
    }
    if start < sizes.len() {
        batches.push((start, sizes.len()));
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
    let finished = in_parallel(batches, &|range| score_range(decider, description, candidates, range));
    let mut results = Vec::new();
    for (range, outcome) in finished {
        match outcome {
            Some(result) => results.push(result),
            None => results.push(BatchResult { range, scores: None, cost: None }),
        }
    }
    results
}

// Every range on its own thread, all at once, so the work takes as long as its
// slowest request. `None` marks a range whose thread panicked.
fn in_parallel<T: Send>(
    ranges: &[(usize, usize)],
    work: &(dyn Fn((usize, usize)) -> T + Sync),
) -> Vec<((usize, usize), Option<T>)> {
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for range in ranges {
            let range = *range;
            handles.push((range, scope.spawn(move || work(range))));
        }
        let mut finished = Vec::new();
        for (range, handle) in handles {
            match handle.join() {
                Ok(value) => finished.push((range, Some(value))),
                Err(_) => finished.push((range, None)),
            }
        }
        finished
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

// Every note shows where cosine ranked it: a note another method found at
// cosine #14 is fixed by a wider shortlist; one at #700 needs the full scan.
pub fn render_comparison(description: &str, comparison: &Comparison) -> String {
    let ranks = Ranks {
        cosine: rank_map(&comparison.cosine_order),
        chunk: rank_map(&comparison.chunk_order),
    };
    let mut out = format!(
        "\"{description}\"\n\nJev and Qwen read each note's path and first {} characters; cosine embedded up to {}.\n",
        find::OPTION_MAX_CHARS,
        crate::index::EMBED_MAX_CHARS
    );
    let mut first = true;
    for listing in &comparison.listings {
        out.push_str(&render_listing(listing, &ranks, first));
        first = false;
    }
    out
}

struct Ranks {
    cosine: HashMap<String, usize>,
    chunk: HashMap<String, usize>,
}

fn rank_map(order: &[String]) -> HashMap<String, usize> {
    let mut ranks = HashMap::new();
    let mut index = 0usize;
    while index < order.len() {
        ranks.insert(order[index].clone(), index + 1);
        index += 1;
    }
    ranks
}

fn render_listing(listing: &Listing, ranks: &Ranks, is_cosine: bool) -> String {
    let mut out = format!("\n{}\n", listing.title);
    out.push_str(&render_steps(&listing.steps));
    if listing.unscored > 0 {
        out.push_str(&format!("  {} notes unscored -- a request failed, see the log\n", listing.unscored));
    }
    for remark in &listing.remarks {
        out.push_str(&format!("  {remark}\n"));
    }
    let mut index = 0usize;
    while index < listing.entries.len() && index < SHOWN {
        let (score, path) = &listing.entries[index];
        let rank = rank_label(&listing.entries, index);
        let cosine = if is_cosine { String::new() } else { rank_labels(ranks, path) };
        out.push_str(&format!("  {rank:>3} {score:.3}  {path}{cosine}\n"));
        index += 1;
    }
    out
}

// Equal scores share a place, printed "2=": a tie is not an order.
fn rank_label(entries: &[(f64, String)], index: usize) -> String {
    let mut place = index;
    while place > 0 && (entries[place - 1].0 - entries[index].0).abs() < 1e-9 {
        place -= 1;
    }
    let tied_after = index + 1 < entries.len() && (entries[index + 1].0 - entries[index].0).abs() < 1e-9;
    if place < index || tied_after {
        return format!("{}=", place + 1);
    }
    format!("{}.", place + 1)
}

fn rank_labels(ranks: &Ranks, path: &str) -> String {
    let chunk = match ranks.chunk.get(path) {
        Some(rank) => format!(", chunk #{rank}"),
        None => String::new(),
    };
    match ranks.cosine.get(path) {
        Some(rank) if *rank > SHORTLIST => format!("   <- cosine #{rank}, outside RAG top {SHORTLIST}{chunk}"),
        Some(rank) => format!("   (cosine #{rank}{chunk})"),
        None => String::from("   <- not in the cosine index"),
    }
}

// One step prints on one line. Several print as sums, so a list that builds on
// earlier ones shows what each part cost and what the whole path cost.
fn render_steps(steps: &[Step]) -> String {
    if steps.len() == 1 {
        let step = &steps[0];
        return format!(
            "  {} s  ·  {}  ·  {} request{}\n",
            seconds(step.millis),
            cost_text(step.cost),
            step.requests,
            if step.requests == 1 { "" } else { "s" }
        );
    }
    let mut times = Vec::new();
    let mut costs = Vec::new();
    let mut requests = Vec::new();
    for step in steps {
        times.push(format!("{} s ({})", seconds(step.millis), step.name));
        costs.push(format!("{} ({})", cost_text(step.cost), step.name));
        requests.push(format!("{} ({})", step.requests, step.name));
    }
    let totals = step_totals(steps);
    format!(
        "  time:     {} = {} s\n  cost:     {} = {}\n  requests: {} = {}\n",
        times.join(" + "),
        seconds(totals.millis),
        costs.join(" + "),
        cost_text(totals.cost),
        requests.join(" + "),
        totals.requests
    )
}

// The steps run one after another today, so the time adds up.
fn step_totals(steps: &[Step]) -> Step {
    let mut total = Step { name: "total", cost: Some(0.0), millis: 0, requests: 0 };
    for step in steps {
        total.cost = add_cost(total.cost, step.cost);
        total.millis += step.millis;
        total.requests += step.requests;
    }
    total
}

fn seconds(millis: u128) -> String {
    format!("{:.2}", millis as f64 / 1000.0)
}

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
