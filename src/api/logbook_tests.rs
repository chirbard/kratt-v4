use super::*;

#[test]
fn a_successful_call_records_prompt_reply_and_usage() {
    let request = json!({
        "model": "test/model",
        "messages": [
            {"role": "system", "content": "you read the vault"},
            {"role": "user", "content": "what did I decide about kratt?"}
        ]
    });
    let response = json!({
        "choices": [{"message": {"content": "You decided to keep it simple."}}],
        "usage": {"total_tokens": 412}
    });
    let summary = call_summary(3, &request, &Ok(response), 850);
    assert!(summary.contains("call 3"));
    assert!(summary.contains("850 ms"));
    assert!(summary.contains("model=test/model"));
    assert!(summary.contains("you read the vault"));
    assert!(summary.contains("what did I decide about kratt?"));
    assert!(summary.contains("You decided to keep it simple."));
    assert!(summary.contains("total_tokens"));
}

// A tool call the model wants must be visible, or the transcript shows a gap
// where the interesting part happened.
#[test]
fn a_tool_call_reply_shows_what_the_model_asked_for() {
    let request = json!({"model": "test/model", "messages": []});
    let response = json!({
        "choices": [{"message": {
            "content": null,
            "tool_calls": [{"function": {"name": "search_notes", "arguments": "{\"query\":\"kratt\"}"}}]
        }}]
    });
    let summary = call_summary(0, &request, &Ok(response), 10);
    assert!(summary.contains("[wants search_notes"));
    assert!(summary.contains("kratt"));
}

#[test]
fn a_failed_call_records_the_error_beside_its_prompt() {
    let request = json!({"model": "test/model", "messages": [{"role": "user", "content": "hi"}]});
    let outcome: Result<Value, String> = Err(String::from("HTTP 429: rate limited"));
    let summary = call_summary(1, &request, &outcome, 25);
    assert!(summary.contains("ERROR"));
    assert!(summary.contains("rate limited"));
    assert!(summary.contains("hi"));
}

#[test]
fn indent_keeps_multi_line_content_readable() {
    assert_eq!(indent("one\ntwo"), "    one\n    two\n");
}

// A Jev call has no chat messages; without its own rendering the transcript
// showed an empty reply, hiding exactly which notes it chose between.
#[test]
fn a_decision_call_shows_state_every_option_and_the_answer() {
    let request = json!({
        "model": "typesafe/jev-1.13",
        "state": "the trip where I decided not to rent a car",
        "questions": {"decision": {"type": "choice", "instructions": "Which note?",
            "criteria": {"n1": "notes/Välismaa/roadtrip.md\n\nno car", "none": "None of the notes"}}}
    });
    let response = json!({
        "answers": {"decision": {"type": "choice", "choice": "n1", "confidence": 0.97}},
        "usage": {"input_tokens": 900}
    });
    let summary = call_summary(4, &request, &Ok(response), 470);
    assert!(summary.contains("-- state"));
    assert!(summary.contains("decided not to rent a car"));
    assert!(summary.contains("-- question decision (choice)"));
    assert!(summary.contains("[n1]"));
    assert!(summary.contains("notes/Välismaa/roadtrip.md"));
    assert!(summary.contains("[none]"));
    assert!(summary.contains("\"choice\":\"n1\""));
    assert!(summary.contains("input_tokens"));
}

#[test]
fn a_rerank_call_shows_query_every_document_and_the_scores() {
    let request = json!({"model": "qwen/qwen3-reranker-8b", "query": "winter tyres",
        "documents": ["notes/Cars/rehvid.md\n\nnaastrehvid", "notes/Toit/supp.md\n\nhernesupp"]});
    let response = json!({"results": [{"index": 0, "relevance_score": 0.91}], "usage": {"cost": 0.00003}});
    let summary = call_summary(5, &request, &Ok(response), 300);
    assert!(summary.contains("-- query"));
    assert!(summary.contains("[document 1]"));
    assert!(summary.contains("notes/Toit/supp.md"));
    assert!(summary.contains("document 0: 0.91"));
    assert!(summary.contains("cost"));
}
