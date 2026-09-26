use std::error::Error;
use std::sync::Mutex;

use serde_json::Value;

use super::*;

// Fake Jev: answers with a fixed label and guard, and records what it was asked
// so a test can check the options it was handed.
struct FakeDecider {
    label: String,
    guard: Option<f64>,
    seen_options: Mutex<Vec<(String, String)>>,
    guard_calls: Mutex<usize>,
}

impl FakeDecider {
    fn new(label: &str, guard: Option<f64>) -> Self {
        Self {
            label: label.to_string(),
            guard,
            seen_options: Mutex::new(Vec::new()),
            guard_calls: Mutex::new(0),
        }
    }

    fn guard_call_count(&self) -> usize {
        match self.guard_calls.lock() {
            Ok(count) => *count,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }
}

impl DecisionClient for FakeDecider {
    fn choose(
        &self,
        _state: &str,
        _instructions: &str,
        options: &[(String, String)],
    ) -> Result<String, Box<dyn Error + Send + Sync>> {
        if let Ok(mut seen) = self.seen_options.lock() {
            *seen = options.to_vec();
        }
        Ok(self.label.clone())
    }

    fn yes_probability(&self, _state: &str, _instructions: &Value) -> Result<f64, Box<dyn Error + Send + Sync>> {
        if let Ok(mut count) = self.guard_calls.lock() {
            *count += 1;
        }
        match self.guard {
            Some(probability) => Ok(probability),
            None => Err("guard offline".into()),
        }
    }
}

fn candidates() -> Vec<Candidate> {
    vec![
        Candidate { path: String::from("notes/Välismaa/reis_norra.md"), excerpt: String::from("rendime auto") },
        Candidate { path: String::from("notes/Välismaa/reis_portugal.md"), excerpt: String::from("autot ei rendi") },
    ]
}

#[test]
fn returns_the_note_jev_picked() {
    let decider = FakeDecider::new("n2", Some(0.82));
    let found = match decide(&decider, "the trip without a rental car", &candidates()) {
        Ok(found) => found,
        Err(err) => panic!("decide: {err}"),
    };
    assert_eq!(found.path, Some(String::from("notes/Välismaa/reis_portugal.md")));
    assert_eq!(found.guard, Some(0.82));
    assert_eq!(found.shortlist.len(), 2);
}

// "none" is a real answer -- the thing cosine cannot say -- and there is no
// pick to guard, so the guard must not be asked.
#[test]
fn none_means_no_note_and_skips_the_guard() {
    let decider = FakeDecider::new("none", Some(0.9));
    let found = match decide(&decider, "learning the guitar", &candidates()) {
        Ok(found) => found,
        Err(err) => panic!("decide: {err}"),
    };
    assert_eq!(found.path, None);
    assert_eq!(decider.guard_call_count(), 0);
    assert!(render_found(&found).starts_with("No note about that."));
}

#[test]
fn an_empty_shortlist_answers_none_without_calling_jev() {
    let decider = FakeDecider::new("n1", Some(0.9));
    let found = match decide(&decider, "anything", &[]) {
        Ok(found) => found,
        Err(err) => panic!("decide: {err}"),
    };
    assert_eq!(found.path, None);
    let seen = match decider.seen_options.lock() {
        Ok(seen) => seen.len(),
        Err(_) => panic!("poisoned"),
    };
    assert_eq!(seen, 0);
}

// Every option leads with its path, since in Obsidian the title is the
// filename; and `none` is always offered, or Jev is forced to pick something.
#[test]
fn options_are_numbered_lead_with_the_path_and_end_with_none() {
    let decider = FakeDecider::new("n1", Some(0.9));
    if let Err(err) = decide(&decider, "trip", &candidates()) {
        panic!("decide: {err}");
    }
    let seen = match decider.seen_options.lock() {
        Ok(seen) => seen.clone(),
        Err(_) => panic!("poisoned"),
    };
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0].0, "n1");
    assert!(seen[0].1.starts_with("notes/Välismaa/reis_norra.md\n\n"));
    assert_eq!(seen[2].0, "none");
}

// The guard only flags. A low value keeps the answer and says it is doubtful.
#[test]
fn a_low_guard_flags_the_pick_but_keeps_it() {
    let decider = FakeDecider::new("n1", Some(0.31));
    let found = match decide(&decider, "my cat's vet appointment", &candidates()) {
        Ok(found) => found,
        Err(err) => panic!("decide: {err}"),
    };
    assert!(found.path.is_some());
    assert!(render_found(&found).contains("doubtful (0.31)"));
}

#[test]
fn a_failed_guard_costs_the_flag_not_the_answer() {
    let decider = FakeDecider::new("n1", None);
    let found = match decide(&decider, "trip", &candidates()) {
        Ok(found) => found,
        Err(err) => panic!("decide: {err}"),
    };
    assert_eq!(found.path, Some(String::from("notes/Välismaa/reis_norra.md")));
    assert_eq!(found.guard, None);
}

#[test]
fn an_unknown_label_is_an_error_not_a_silent_none() {
    assert!(candidate_index("n3", 2).is_err());
    assert!(candidate_index("n0", 2).is_err());
    assert!(candidate_index("note", 2).is_err());
    assert!(matches!(candidate_index("n2", 2), Ok(Some(1))));
    assert!(matches!(candidate_index("none", 2), Ok(None)));
}

// Char-based, so a clip can never split an Estonian letter.
#[test]
fn excerpt_clips_by_character_not_byte() {
    let long = "õ".repeat(OPTION_MAX_CHARS + 50);
    let clipped = excerpt(&long);
    assert_eq!(clipped.chars().count(), OPTION_MAX_CHARS);
}
