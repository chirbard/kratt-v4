use super::*;

fn dummy_config() -> Config {
    Config {
        openrouter_api_key: String::from("unused"),
        chat_model: String::from("unused"),
        embed_model: String::from("unused"),
        jev_model: String::from("unused"),
        rerank_model: String::from("unused"),
        telegram_bot_token: String::from("unused"),
        telegram_allowed_chat_ids: vec![1],
        vault_path: String::from("/nonexistent"),
    }
}

#[test]
fn no_flag_is_the_bot() {
    assert!(matches!(mode_for(""), Ok(None)));
}

// A typo used to fall through to the bot, which polls Telegram with the real
// token. Unknown flags must fail instead.
#[test]
fn an_unknown_flag_is_an_error_not_the_bot() {
    match mode_for("--serach") {
        Err(err) => assert!(err.to_string().contains("--help")),
        Ok(_) => panic!("a typo must not resolve to a mode or to the bot"),
    }
}

#[test]
fn every_mode_resolves_to_itself_and_flags_are_unique() {
    let mut seen = std::collections::HashSet::new();
    for mode in MODES {
        assert!(mode.flag.starts_with("--"), "{} should start with --", mode.flag);
        assert!(seen.insert(mode.flag), "{} is listed twice", mode.flag);
        match mode_for(mode.flag) {
            Ok(Some(found)) => assert_eq!(found.flag, mode.flag),
            _ => panic!("{} does not dispatch", mode.flag),
        }
    }
}

// The anti-drift guarantee: help is generated from the table dispatch uses, and
// every mode with its summary must appear in it.
#[test]
fn help_lists_every_mode_the_program_dispatches() {
    let text = help();
    for mode in MODES {
        assert!(text.contains(mode.flag), "--help is missing {}", mode.flag);
        assert!(text.contains(mode.summary), "--help is missing the summary of {}", mode.flag);
    }
    assert!(text.contains("run the bot"));
}

// A required argument is checked from the table, before the mode runs -- so
// this touches no network, no vault and no database.
#[test]
fn a_missing_required_argument_prints_usage_from_the_table() {
    let config = dummy_config();
    for mode in MODES {
        if !mode.required {
            continue;
        }
        match run_mode(mode, &config, "  ") {
            Err(err) => assert_eq!(err.to_string(), format!("usage: kratt-v4 {} {}", mode.flag, mode.argument)),
            Ok(()) => panic!("{} ran without its argument", mode.flag),
        }
    }
}
