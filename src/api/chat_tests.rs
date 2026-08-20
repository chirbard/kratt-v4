use super::*;

#[test]
fn build_messages_without_a_system_prompt() {
    let messages = build_messages(None, "hello");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"], "hello");
}

#[test]
fn build_messages_puts_the_system_prompt_first() {
    let messages = build_messages(Some("be terse"), "hello");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[0]["content"], "be terse");
    assert_eq!(messages[1]["role"], "user");
}
