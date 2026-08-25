use super::*;

#[test]
fn definitions_expose_only_the_two_vault_tools() {
    let tools = definitions();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["function"]["name"], "search_notes");
    assert_eq!(tools[1]["function"]["name"], "read_note");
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
