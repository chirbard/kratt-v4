use super::*;

#[test]
fn ttl_is_sliding() {
    let mut conversation = Conversation::fresh("old", 100);
    conversation.prepare("new", 100 + TTL_SECONDS - 1);
    assert_eq!(conversation.messages[0]["content"], "old");
    assert_eq!(conversation.last_message, 100 + TTL_SECONDS - 1);
}

#[test]
fn expiry_carries_exactly_two_final_passes_without_tools() {
    let mut conversation = Conversation::fresh("old", 0);
    for number in 1..=3 {
        conversation
            .messages
            .push(json!({"role":"user","content":format!("u{number}")}));
        conversation
            .messages
            .push(json!({"role":"assistant","content":null,"tool_calls":[]}));
        conversation
            .messages
            .push(json!({"role":"tool","content":"large"}));
        conversation
            .messages
            .push(json!({"role":"assistant","content":format!("a{number}")}));
    }
    conversation.prepare("fresh", TTL_SECONDS);
    assert_eq!(conversation.messages.len(), 5);
    assert_eq!(conversation.messages[0]["content"], "fresh");
    assert_eq!(conversation.messages[1]["content"], "u2");
    assert_eq!(conversation.messages[4]["content"], "a3");
}
