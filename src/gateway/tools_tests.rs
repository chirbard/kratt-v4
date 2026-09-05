use super::*;

#[test]
fn definitions_expose_the_four_vault_tools() {
    let tools = definitions();
    assert_eq!(tools.len(), 4);
    assert_eq!(tools[0]["function"]["name"], "search_notes");
    assert_eq!(tools[1]["function"]["name"], "read_note");
    assert_eq!(tools[2]["function"]["name"], "recent_changes");
    assert_eq!(tools[3]["function"]["name"], "note_diff");
}

#[test]
fn recency_days_default_to_seven() {
    assert_eq!(optional_days(&json!({})), DEFAULT_RECENCY_DAYS);
    assert_eq!(optional_days(&json!({"days":14})), 14);
}

#[test]
fn arguments_require_non_empty_strings() {
    assert!(required_string(&json!({"path":""}), "path").is_err());
    let value = json!({"path":"notes/a.md"});
    let parsed = required_string(&value, "path");
    assert!(matches!(parsed, Ok("notes/a.md")));
}

#[test]
fn search_limit_is_bounded() {
    assert_eq!(optional_limit(&json!({"limit":0})), 1);
    assert_eq!(optional_limit(&json!({"limit":1000})), 20);
}
