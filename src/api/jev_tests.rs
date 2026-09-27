use serde_json::json;

use super::*;

fn options() -> Vec<(String, String)> {
    vec![
        (String::from("n1"), String::from("notes/Cars/Kruv.md\n\nbody")),
        (String::from("none"), String::from("None of the notes")),
    ]
}

// The body shape is the one typesafe-sdk sends; a drift here fails silently as
// an HTTP 422 at runtime, so it is pinned down field by field.
#[test]
fn choice_request_matches_the_system_one_wire_format() {
    let body = request_body("typesafe/jev-1.13", "winter tyres", choice_question("Which note?", &options()));
    assert_eq!(body["model"], "typesafe/jev-1.13");
    assert_eq!(body["state"], "winter tyres");
    let question = &body["questions"][QUESTION];
    assert_eq!(question["type"], "choice");
    assert_eq!(question["instructions"], "Which note?");
    assert_eq!(question["criteria"]["n1"], "notes/Cars/Kruv.md\n\nbody");
    assert_eq!(question["criteria"]["none"], "None of the notes");
}

#[test]
fn noul_request_passes_structured_instructions_through() {
    let instructions = json!({"task": "Is this the note?", "note": "body"});
    let body = request_body("typesafe/jev-1.13", "query", noul_question(&instructions));
    assert_eq!(body["questions"][QUESTION]["type"], "noul");
    assert_eq!(body["questions"][QUESTION]["instructions"]["task"], "Is this the note?");
}

// Shape copied from a live response on 2026-09-26.
#[test]
fn parses_a_real_choice_response() {
    let response = json!({
        "model": "typesafe/jev-1.13-20260917",
        "answers": {"decision": {"type": "choice", "choice": "n1",
            "probabilities": {"none": 0.14, "n1": 0.86}, "confidence": 0.73}},
        "usage": {"input_tokens": 366, "output_tokens": 50}
    });
    match parse_choice(&response) {
        Ok(label) => assert_eq!(label, "n1"),
        Err(err) => panic!("parse_choice: {err}"),
    }
}

#[test]
fn parses_a_real_noul_response() {
    let response = json!({"answers": {"decision": {"type": "noul", "noul": 0.66}}});
    match parse_noul(&response) {
        Ok(probability) => assert!((probability - 0.66).abs() < 1e-9),
        Err(err) => panic!("parse_noul: {err}"),
    }
}

#[test]
fn a_response_without_the_answer_is_an_error_not_a_default() {
    let response = json!({"answers": {}});
    assert!(parse_choice(&response).is_err());
    assert!(parse_noul(&response).is_err());
}

#[test]
fn a_batch_asks_one_noul_per_instruction_named_by_position() {
    let instructions = vec![json!({"note": "first"}), json!({"note": "second"})];
    let body = batch_body("typesafe/jev-1.13", "query", &instructions);
    assert_eq!(body["questions"]["q1"]["type"], "noul");
    assert_eq!(body["questions"]["q1"]["instructions"]["note"], "first");
    assert_eq!(body["questions"]["q2"]["instructions"]["note"], "second");
}

// Order is the whole point: answer q2 must land in position 2 whatever order
// the JSON object comes back in.
#[test]
fn a_batch_response_parses_back_into_question_order() {
    let response = json!({"answers": {
        "q2": {"type": "noul", "noul": 0.2},
        "q1": {"type": "noul", "noul": 0.9}
    }});
    match parse_batch(&response, 2) {
        Ok(probabilities) => assert_eq!(probabilities, vec![0.9, 0.2]),
        Err(err) => panic!("parse_batch: {err}"),
    }
    assert!(parse_batch(&response, 3).is_err());
}

#[test]
fn a_choice_batch_carries_each_questions_own_options() {
    let questions = vec![
        ChoiceQuestion { instructions: String::from("Which is more relevant?"), options: vec![(String::from("a"), String::from("first")), (String::from("b"), String::from("second"))] },
        ChoiceQuestion { instructions: String::from("Which is more relevant?"), options: vec![(String::from("a"), String::from("second")), (String::from("b"), String::from("first"))] },
    ];
    let body = choice_batch_body("typesafe/jev-1.13", "query", &questions);
    assert_eq!(body["questions"]["q1"]["type"], "choice");
    assert_eq!(body["questions"]["q1"]["criteria"]["a"], "first");
    assert_eq!(body["questions"]["q2"]["criteria"]["a"], "second");
}

#[test]
fn a_choice_batch_response_parses_back_into_question_order() {
    let response = json!({"answers": {
        "q2": {"type": "choice", "choice": "b"},
        "q1": {"type": "choice", "choice": "a"}
    }});
    match parse_choice_batch(&response, 2) {
        Ok(labels) => assert_eq!(labels, vec![String::from("a"), String::from("b")]),
        Err(err) => panic!("parse_choice_batch: {err}"),
    }
    assert!(parse_choice_batch(&response, 3).is_err());
}
