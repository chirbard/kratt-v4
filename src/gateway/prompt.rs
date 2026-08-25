use std::error::Error;
use std::path::Path;

pub fn system(
    vault_path: &str,
    conflicts: &[String],
) -> Result<String, Box<dyn Error + Send + Sync>> {
    let mut directories = Vec::new();
    collect_directories(
        &Path::new(vault_path).join("notes"),
        Path::new(vault_path),
        &mut directories,
    )?;
    directories.sort();
    let mut prompt = format!(
        "You read Markus's Obsidian vault and never edit it. Today is {}.\n\nVault directories:\n",
        crate::timeutil::today_iso()
    );
    for directory in directories {
        prompt.push_str(&format!("- {directory}\n"));
    }
    push_conflicts(&mut prompt, conflicts);
    Ok(prompt)
}

fn collect_directories(
    directory: &Path,
    vault: &Path,
    output: &mut Vec<String>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let relative = directory.strip_prefix(vault)?.to_string_lossy().to_string();
    output.push(relative);
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            collect_directories(&entry.path(), vault, output)?;
        }
    }
    Ok(())
}

fn push_conflicts(prompt: &mut String, conflicts: &[String]) {
    prompt.push_str("\nUnresolved sync conflicts:");
    if conflicts.is_empty() {
        prompt.push_str(" none\n");
        return;
    }
    prompt.push('\n');
    for conflict in conflicts {
        prompt.push_str(&format!("- {conflict}\n"));
    }
}

#[cfg(test)]
#[path = "prompt_tests.rs"]
mod tests;
