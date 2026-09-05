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
    // A bare `canonicalize` error says only "No such file or directory" with
    // no path, which reaches the log and the model as an unactionable dead
    // end. A missing note is the ordinary case -- the model guessed a
    // spelling -- and it must read differently from a real escape attempt.
    let canonical = match candidate.canonicalize() {
        Ok(canonical) => canonical,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "no such note: {} -- use search_notes to find the right path",
                spelling(notes, candidate)
            )
            .into());
        }
        Err(err) => {
            return Err(format!("cannot read {}: {err}", spelling(notes, candidate)).into());
        }
    };
    if canonical.starts_with(notes) {
        return Ok(canonical);
    }
    Err(format!("path escapes notes root: {}", spelling(notes, candidate)).into())
}

// Errors go to the model and to the log, so they name the note the way the
// vault does rather than leaking the absolute path of Markus's home directory.
fn spelling(notes: &Path, candidate: &Path) -> String {
    match candidate.strip_prefix(notes) {
        Ok(relative) => format!("notes/{}", relative.to_string_lossy().replace('\\', "/")),
        Err(_) => candidate.display().to_string(),
    }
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
