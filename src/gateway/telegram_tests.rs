use super::*;

#[test]
fn allowlist_matches_only_configured_chat_ids() {
    assert!(allowed(42, &[41, 42]));
    assert!(!allowed(43, &[41, 42]));
}

#[test]
fn splitting_respects_unicode_character_boundary() {
    let text = "õ".repeat(TELEGRAM_MESSAGE_CHARS + 1);
    let chunks = split_message(&text);
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].chars().count(), TELEGRAM_MESSAGE_CHARS);
    assert_eq!(chunks[1], "õ");
}

#[test]
fn reindex_stats_include_conflicts() {
    let stats = Stats {
        conflicts: vec!["notes/problem.sync-conflict.md".into()],
        ..Stats::default()
    };
    assert!(render_stats(&stats).contains("notes/problem.sync-conflict.md"));
}

// A reqwest error renders the full request URL, and the URL carries the bot
// token. Unredacted, every transport failure writes the token to the log.
#[test]
fn transport_errors_do_not_leak_the_bot_token() {
    let transport = match TelegramClient::new("8622590237:AAFy9Soq2buQ") {
        Ok(transport) => transport,
        Err(err) => panic!("client: {err}"),
    };
    let raw = "error sending request for url (https://api.telegram.org/bot8622590237:AAFy9Soq2buQ/getUpdates)";
    let redacted = transport.redact(&raw);
    assert!(!redacted.contains("AAFy9Soq2buQ"));
    assert!(redacted.contains("<token>"));
}

// The long poll is held open by Telegram; if the HTTP client gives up first,
// every idle poll fails. The bot died on its first quiet minute this way.
const _: () = assert!(HTTP_TIMEOUT_SECONDS > POLL_SECONDS);
