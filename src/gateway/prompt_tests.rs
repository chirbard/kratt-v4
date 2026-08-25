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
