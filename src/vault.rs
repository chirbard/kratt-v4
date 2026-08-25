use std::error::Error;
use std::path::{Path, PathBuf};

// Where the app is allowed to read. `notes/` is the whole corpus; `files/`,
// `Templates/` and `kratt/` are out of scope, and nothing here ever writes.
pub fn notes_root(vault_path: &str) -> Result<PathBuf, Box<dyn Error + Send + Sync>> {
    let vault = Path::new(vault_path).canonicalize()?;
    let notes = vault.join("notes").canonicalize()?;
    if !notes.starts_with(&vault) {
        return Err("notes directory escapes vault".into());
    }
    Ok(notes)
}

// The model picks the path for the read tool, so every candidate is
// canonicalized and required to stay under the notes root. Without this, a
// prompt injection sitting in an inbox note can ask for ~/.ssh and have it
// read back over Telegram.
pub fn confined_path(
    notes: &Path,
    candidate: &Path,
) -> Result<PathBuf, Box<dyn Error + Send + Sync>> {
    let canonical = candidate.canonicalize()?;
    if canonical.starts_with(notes) {
        return Ok(canonical);
    }
    Err(format!("path escapes notes root: {}", candidate.display()).into())
}

// Vault-relative `notes/...` form, the spelling used everywhere in the DB.
pub fn relative_path(
    notes: &Path,
    canonical: &Path,
) -> Result<String, Box<dyn Error + Send + Sync>> {
    let relative = canonical.strip_prefix(notes)?;
    Ok(format!(
        "notes/{}",
        relative.to_string_lossy().replace('\\', "/")
    ))
}

#[cfg(test)]
#[path = "vault_tests.rs"]
mod tests;
