use std::error::Error;

use serde_json::json;

use crate::api::{Costed, DecisionClient, EmbeddingClient};
use crate::config::Config;

// Cosine finds the topic; Jev decides which note -- or that none fits. Tested
// on synthetic notes: cosine top-5 then Jev scored 41/42 against cosine's
// 33/42, winning on near neighbours, notes described by a decision, and "no
// note" (roadmap: research/jev-test-results). Ten here rather than five,
// because the real vault has far more near-duplicates than the test set.
const SHORTLIST: usize = 10;
// Keeps ten options well inside Jev's 32k window on OpenRouter; the longest
// real notes are ~8k tokens on their own.
pub(super) const OPTION_MAX_CHARS: usize = 3_000;
const NONE_LABEL: &str = "none";
const GUARD_CUTOFF: f64 = 0.5;

// Wording copied from the measured test. A rephrasing is an untested variant.
const CHOICE_INSTRUCTIONS: &str =
    "The user is searching their notes. Which note is about what the user asks?";
const NONE_DESCRIPTION: &str = "None of the notes is about what the user asks.";
// Per-note wording from the same test's "Noul per note" strategy (23/25 there,
// one below the choice) -- used for the ranked list, not for the pick.
const RANK_TASK: &str = "The user is searching their notes. Is this note about what the user asks?";
const GUARD_TASK: &str = "The user is searching their notes. Is this note specifically about \
what the user asks, including the same person, place, object, version and decision? Answer no \
if the note is only about a similar topic.";

pub struct Candidate {
    pub path: String,
    pub excerpt: String,
    pub cosine: f32,
}

pub struct Found {
    pub path: Option<String>,
    // Probability the pick is the specific note, not just the same topic. It
    // flags doubt and never vetoes: as an automatic override it threw away
    // three correct answers per run.
    pub guard: Option<f64>,
    // The cosine shortlist in cosine order, each with Jev's own per-note yes
    // probability when that call succeeded -- two rankings of the same notes,
    // so plain RAG and Jev can be compared on real questions.
    pub shortlist: Vec<Ranked>,
}

pub struct Ranked {
    pub path: String,
    pub cosine: f32,
    pub jev: Option<f64>,
}

pub fn find(
    config: &Config,
    embed: &dyn EmbeddingClient,
    decider: &dyn DecisionClient,
    description: &str,
) -> Result<Found, Box<dyn Error + Send + Sync>> {
    let hits = super::search(config, embed, description, SHORTLIST)?;
    let candidates = load_candidates(config, &hits);
    decide(decider, description, &candidates)
}

// A note that vanished since indexing (Syncthing rewrites the vault while the
// bot runs) costs one candidate, not the whole search.
pub(super) fn load_candidates(config: &Config, hits: &[super::Hit]) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for hit in hits {
        match super::read(config, &hit.path) {
            Ok(note) => candidates.push(Candidate {
                path: note.path,
                excerpt: excerpt(&note.body),
                cosine: hit.score,
            }),
            Err(err) => eprintln!("find: skipping {}: {err}", hit.path),
        }
    }
    candidates
}

pub fn decide(
    decider: &dyn DecisionClient,
    description: &str,
    candidates: &[Candidate],
) -> Result<Found, Box<dyn Error + Send + Sync>> {
    if candidates.is_empty() {
        return Ok(Found {
            path: None,
            guard: None,
            shortlist: Vec::new(),
        });
    }
    let options = build_options(candidates);
    let shortlist = rank_each(decider, description, candidates);
    let label = decider.choose(description, CHOICE_INSTRUCTIONS, &options)?;
    let index = match candidate_index(&label, candidates.len())? {
        Some(index) => index,
        None => return Ok(Found { path: None, guard: None, shortlist }),
    };
    let guard = guard_probability(decider, description, &options[index].1);
    Ok(Found {
        path: Some(candidates[index].path.clone()),
        guard,
        shortlist,
    })
}

// Jev's own ranking: every candidate asked the same yes/no question in one
// call. Advisory like the guard -- if it fails, the list shows cosine alone.
fn rank_each(
    decider: &dyn DecisionClient,
    description: &str,
    candidates: &[Candidate],
) -> Vec<Ranked> {
    let scores = match score_notes(decider, description, candidates) {
        Ok(scores) => Some(scores.value),
        Err(err) => {
            eprintln!("find: per-note ranking failed: {err}");
            None
        }
    };
    pair_scores(candidates, scores)
}

// One yes/no question per note, all in one request. Shared with --compare,
// so every strategy asks about a note in exactly the same words and text.
pub(super) fn score_notes(
    decider: &dyn DecisionClient,
    description: &str,
    candidates: &[Candidate],
) -> Result<Costed<Vec<f64>>, Box<dyn Error + Send + Sync>> {
    let mut instructions = Vec::new();
    for candidate in candidates {
        instructions.push(json!({"task": RANK_TASK, "note": note_text(candidate)}));
    }
    decider.yes_probabilities(description, &instructions)
}

// How a note is shown to Jev everywhere: path first, because in Obsidian the
// title is the filename and many notes have no `# Title` heading.
pub(super) fn note_text(candidate: &Candidate) -> String {
    format!("{}\n\n{}", candidate.path, candidate.excerpt)
}

// Characters one note's question adds to a request -- what --compare packs by.
pub(super) fn question_chars(candidate: &Candidate) -> usize {
    note_text(candidate).chars().count() + RANK_TASK.chars().count()
}

fn pair_scores(candidates: &[Candidate], scores: Option<Vec<f64>>) -> Vec<Ranked> {
    let mut ranked = Vec::new();
    let mut index = 0usize;
    while index < candidates.len() {
        let jev = match &scores {
            Some(scores) if index < scores.len() => Some(scores[index]),
            _ => None,
        };
        ranked.push(Ranked {
            path: candidates[index].path.clone(),
            cosine: candidates[index].cosine,
            jev,
        });
        index += 1;
    }
    ranked
}

// The guard is advisory, so its failure costs the flag, never the answer.
fn guard_probability(decider: &dyn DecisionClient, description: &str, note: &str) -> Option<f64> {
    let instructions = json!({"task": GUARD_TASK, "note": note});
    match decider.yes_probability(description, &instructions) {
        Ok(probability) => Some(probability),
        Err(err) => {
            eprintln!("find: guard failed: {err}");
            None
        }
    }
}

// Options are labelled n1..nN rather than by path: the test found opaque
// labels scored the same, and a label never has to survive unicode or the
// 255-option limit. The path still leads each description, because in
// Obsidian the title is the filename -- many real notes have no `# Title`.
fn build_options(candidates: &[Candidate]) -> Vec<(String, String)> {
    let mut options = Vec::new();
    let mut index = 0usize;
    while index < candidates.len() {
        let candidate = &candidates[index];
        options.push((format!("n{}", index + 1), note_text(candidate)));
        index += 1;
    }
    options.push((NONE_LABEL.to_string(), NONE_DESCRIPTION.to_string()));
    options
}

// Jev can only answer with a label it was given, so anything else means the
// wire contract broke -- worth an error, not a silent "none".
fn candidate_index(
    label: &str,
    count: usize,
) -> Result<Option<usize>, Box<dyn Error + Send + Sync>> {
    if label == NONE_LABEL {
        return Ok(None);
    }
    let number = match label.strip_prefix('n') {
        Some(digits) => digits.parse::<usize>().unwrap_or(0),
        None => 0,
    };
    if number == 0 || number > count {
        return Err(format!("decision model returned an unknown option: {label}").into());
    }
    Ok(Some(number - 1))
}

pub(super) fn excerpt(body: &str) -> String {
    let mut clipped = String::new();
    for character in body.chars().take(OPTION_MAX_CHARS) {
        clipped.push(character);
    }
    clipped
}

pub fn render_found(found: &Found) -> String {
    let mut out = match &found.path {
        Some(path) => format!("Jev's pick: {path}\n{}", guard_line(found.guard)),
        // Jev saw only the shortlist, so "none" is about those notes -- not
        // proof that the vault has nothing.
        None => format!(
            "Jev's pick: none -- none of the {} shortlisted notes matched.\n",
            found.shortlist.len()
        ),
    };
    out.push_str(&render_jev_ranking(&found.shortlist));
    out.push_str(&render_cosine_ranking(&found.shortlist));
    out
}

// Sorted by Jev's per-note yes probability. Same notes as the cosine list --
// Jev only ever sees what cosine shortlisted.
fn render_jev_ranking(shortlist: &[Ranked]) -> String {
    let mut scored = Vec::new();
    for ranked in shortlist {
        if let Some(probability) = ranked.jev {
            scored.push((probability, ranked.path.clone()));
        }
    }
    if scored.is_empty() {
        return String::from("\nJev ranking: unavailable\n");
    }
    scored.sort_by(|left, right| right.0.partial_cmp(&left.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = String::from("\nJev ranking (each note judged on its own):\n");
    let mut index = 0usize;
    while index < scored.len() {
        out.push_str(&format!("  {:>2}. {:.2}  {}\n", index + 1, scored[index].0, scored[index].1));
        index += 1;
    }
    out
}

fn render_cosine_ranking(shortlist: &[Ranked]) -> String {
    let mut out = format!("\nCosine ranking (plain RAG, top {}):\n", shortlist.len());
    let mut index = 0usize;
    while index < shortlist.len() {
        out.push_str(&format!(
            "  {:>2}. {:.3}  {}\n",
            index + 1,
            shortlist[index].cosine,
            shortlist[index].path
        ));
        index += 1;
    }
    out
}

fn guard_line(guard: Option<f64>) -> String {
    match guard {
        Some(probability) if probability < GUARD_CUTOFF => format!(
            "  doubtful ({probability:.2}) -- may only share the topic, check before trusting it\n"
        ),
        Some(probability) => format!("  specific match ({probability:.2})\n"),
        None => String::from("  (guard unavailable)\n"),
    }
}

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
