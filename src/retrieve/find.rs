use std::error::Error;

use serde_json::json;

use crate::api::{DecisionClient, EmbeddingClient};
use crate::config::Config;

// Cosine finds the topic; Jev decides which note -- or that none fits. Tested
// on synthetic notes: cosine top-5 then Jev scored 41/42 against cosine's
// 33/42, winning on near neighbours, notes described by a decision, and "no
// note" (roadmap: research/jev-test-results). Ten here rather than five,
// because the real vault has far more near-duplicates than the test set.
const SHORTLIST: usize = 10;
// Keeps ten options well inside Jev's 32k window on OpenRouter; the longest
// real notes are ~8k tokens on their own.
const OPTION_MAX_CHARS: usize = 3_000;
const NONE_LABEL: &str = "none";
const GUARD_CUTOFF: f64 = 0.5;

// Wording copied from the measured test. A rephrasing is an untested variant.
const CHOICE_INSTRUCTIONS: &str =
    "The user is searching their notes. Which note is about what the user asks?";
const NONE_DESCRIPTION: &str = "None of the notes is about what the user asks.";
const GUARD_TASK: &str = "The user is searching their notes. Is this note specifically about \
what the user asks, including the same person, place, object, version and decision? Answer no \
if the note is only about a similar topic.";

pub struct Candidate {
    pub path: String,
    pub excerpt: String,
}

pub struct Found {
    pub path: Option<String>,
    // Probability the pick is the specific note, not just the same topic. It
    // flags doubt and never vetoes: as an automatic override it threw away
    // three correct answers per run.
    pub guard: Option<f64>,
    pub shortlist: Vec<String>,
}

pub fn find(
    config: &Config,
    embed: &dyn EmbeddingClient,
    decider: &dyn DecisionClient,
    description: &str,
) -> Result<Found, Box<dyn Error + Send + Sync>> {
    let hits = super::search(config, embed, description, SHORTLIST)?;
    let mut paths = Vec::new();
    for hit in hits {
        paths.push(hit.path);
    }
    let candidates = load_candidates(config, &paths);
    decide(decider, description, &candidates)
}

// A note that vanished since indexing (Syncthing rewrites the vault while the
// bot runs) costs one candidate, not the whole search.
fn load_candidates(config: &Config, paths: &[String]) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for path in paths {
        match super::read(config, path) {
            Ok(note) => candidates.push(Candidate {
                path: note.path,
                excerpt: excerpt(&note.body),
            }),
            Err(err) => eprintln!("find: skipping {path}: {err}"),
        }
    }
    candidates
}

pub fn decide(
    decider: &dyn DecisionClient,
    description: &str,
    candidates: &[Candidate],
) -> Result<Found, Box<dyn Error + Send + Sync>> {
    let shortlist = shortlist_paths(candidates);
    if candidates.is_empty() {
        return Ok(Found { path: None, guard: None, shortlist });
    }
    let options = build_options(candidates);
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
        options.push((
            format!("n{}", index + 1),
            format!("{}\n\n{}", candidate.path, candidate.excerpt),
        ));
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

fn excerpt(body: &str) -> String {
    let mut clipped = String::new();
    for character in body.chars().take(OPTION_MAX_CHARS) {
        clipped.push(character);
    }
    clipped
}

fn shortlist_paths(candidates: &[Candidate]) -> Vec<String> {
    let mut paths = Vec::new();
    for candidate in candidates {
        paths.push(candidate.path.clone());
    }
    paths
}

pub fn render_found(found: &Found) -> String {
    let mut out = match &found.path {
        Some(path) => format!("{path}\n{}", guard_line(found.guard)),
        None => String::from("No note about that.\n"),
    };
    out.push_str(&format!("\nshortlist (cosine top {}):\n", found.shortlist.len()));
    let mut index = 0usize;
    while index < found.shortlist.len() {
        out.push_str(&format!("  {}. {}\n", index + 1, found.shortlist[index]));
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
