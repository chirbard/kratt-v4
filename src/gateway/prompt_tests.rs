use super::*;

#[test]
fn prompt_lists_directories_not_files_and_conflicts() -> Result<(), Box<dyn Error + Send + Sync>> {
    let temporary = tempfile::tempdir()?;
    std::fs::create_dir_all(temporary.path().join("notes/Cars"))?;
    std::fs::write(temporary.path().join("notes/Cars/Kruv.md"), "secret")?;
    let prompt = system(
        temporary.path().to_str().ok_or("non-utf8 temp path")?,
        &["notes/conflict.md".into()],
    )?;
    assert!(prompt.contains("notes/Cars"));
    assert!(!prompt.contains("Kruv.md"));
    assert!(!prompt.contains("secret"));
    assert!(prompt.contains("notes/conflict.md"));
    Ok(())
}

// The behaviour rules are the product. Without them the model writes consultant
// essays with markdown tables Telegram cannot render, and retells notes Markus
// already wrote instead of pointing him at them.
#[test]
fn prompt_carries_the_behaviour_rules() -> Result<(), Box<dyn Error + Send + Sync>> {
    let temporary = tempfile::tempdir()?;
    std::fs::create_dir_all(temporary.path().join("notes"))?;
    let prompt = system(temporary.path().to_str().ok_or("non-utf8 temp path")?, &[])?;
    assert!(prompt.contains("finder"));
    assert!(prompt.contains("texting"));
    assert!(prompt.contains("tables"));
    assert!(prompt.contains("Connections"));
    assert!(prompt.contains("Do not draw conclusions"));
    // The worked wrong/right example is the part that actually changed
    // behaviour; the abstract rule alone did not.
    assert!(prompt.contains("Wrong:"));
    assert!(prompt.contains("Right:"));
    assert!(prompt.contains("you are explaining"));
    Ok(())
}

#[test]
fn prompt_states_todays_date_for_reasoning_about_old_notes()
-> Result<(), Box<dyn Error + Send + Sync>> {
    let temporary = tempfile::tempdir()?;
    std::fs::create_dir_all(temporary.path().join("notes"))?;
    let prompt = system(temporary.path().to_str().ok_or("non-utf8 temp path")?, &[])?;
    assert!(prompt.contains(&crate::timeutil::today_iso()));
    Ok(())
}

#[test]
fn prompt_directs_recency_questions_to_git() -> Result<(), Box<dyn Error + Send + Sync>> {
    let temporary = tempfile::tempdir()?;
    std::fs::create_dir_all(temporary.path().join("notes"))?;
    let prompt = system(temporary.path().to_str().ok_or("non-utf8 temp path")?, &[])?;
    assert!(prompt.contains("call recent_changes first"));
    assert!(prompt.contains("note_diff"));
    Ok(())
}

// A "did I ever write about X" question has no natural end; without a stated
// budget the model cycled synonyms until the tool loop cut it off.
#[test]
fn prompt_tells_the_model_when_to_give_up() -> Result<(), Box<dyn Error + Send + Sync>> {
    let temporary = tempfile::tempdir()?;
    std::fs::create_dir_all(temporary.path().join("notes"))?;
    let prompt = system(temporary.path().to_str().ok_or("non-utf8 temp path")?, &[])?;
    assert!(prompt.contains("eight rounds"));
    assert!(prompt.contains("name what you tried"));
    Ok(())
}
