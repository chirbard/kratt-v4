use serde_json::json;

use super::*;

// Shape copied from a live response on 2026-09-27: sorted by score, not input.
#[test]
fn scores_come_back_in_input_order() {
    let response = json!({"results": [
        {"index": 1, "relevance_score": 0.9},
        {"index": 0, "relevance_score": 0.2}
    ], "usage": {"cost": 0.0000354}});
    match parse_scores(&response, 2) {
        Ok(scores) => assert_eq!(scores, vec![0.2, 0.9]),
        Err(err) => panic!("parse_scores: {err}"),
    }
}

#[test]
fn a_missing_or_out_of_range_result_is_an_error() {
    let short = json!({"results": [{"index": 0, "relevance_score": 0.5}]});
    assert!(parse_scores(&short, 2).is_err());
    let out_of_range = json!({"results": [{"index": 5, "relevance_score": 0.5}]});
    assert!(parse_scores(&out_of_range, 1).is_err());
    assert!(parse_scores(&json!({}), 1).is_err());
}
