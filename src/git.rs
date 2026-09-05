use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::{Component, Path};
use std::process::{Command, Output};

const DEFAULT_DAYS: u64 = 7;

pub fn recent_changes(vault_path: &str, days: u64) -> Result<String, Box<dyn Error + Send + Sync>> {
    let window = window(days);
    let output = run_git(
        vault_path,
        &[
            "log",
            "--name-status",
            "--format=commit%x09%cI",
            &window,
            "--",
            "notes/",
        ],
    )?;
    if !output.status.success() {
        return command_failure(output);
    }
    Ok(render_changes(days, &String::from_utf8(output.stdout)?))
}

pub fn note_diff(
    vault_path: &str,
    requested: &str,
    days: u64,
) -> Result<String, Box<dyn Error + Send + Sync>> {
    let path = note_path(requested)?;
    let window = window(days);
    let literal_path = format!(":(literal){path}");
    let output = run_git(
        vault_path,
        &[
            "log",
            "--format=commit%x09%cI",
            "--patch",
            "--unified=0",
            &window,
            "--",
            &literal_path,
        ],
    )?;
    if !output.status.success() {
        return command_failure(output);
    }
    Ok(render_diff(&path, days, &String::from_utf8(output.stdout)?))
}

fn run_git(vault_path: &str, arguments: &[&str]) -> std::io::Result<Output> {
    Command::new("git")
        .arg("-C")
        .arg(vault_path)
        .args(["-c", "core.quotepath=false"])
        .args(arguments)
        .output()
}

fn command_failure(output: Output) -> Result<String, Box<dyn Error + Send + Sync>> {
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("not a git repository") {
        return Ok(String::from(
            "Recent activity is unavailable because the configured vault is not a git repository.",
        ));
    }
    Err(format!("git command failed: {}", stderr.trim()).into())
}

fn window(days: u64) -> String {
    format!("--since={} days ago", normalized_days(days))
}

fn normalized_days(days: u64) -> u64 {
    if days == 0 { DEFAULT_DAYS } else { days }
}

fn note_path(requested: &str) -> Result<String, Box<dyn Error + Send + Sync>> {
    let trimmed = requested.trim();
    let relative = trimmed.strip_prefix("notes/").unwrap_or(trimmed);
    if relative.is_empty() {
        return Err("note path must name a file under notes/".into());
    }
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(name) if !name.to_string_lossy().starts_with('.') => {}
            _ => return Err("note path must be a non-dotted path under notes/".into()),
        }
    }
    Ok(format!("notes/{relative}"))
}

fn render_changes(days: u64, stdout: &str) -> String {
    let changes = parse_changes(stdout);
    if changes.is_empty() {
        return format!(
            "No note changes found in the last {} days.",
            normalized_days(days)
        );
    }
    let mut rendered = format!("Note changes in the last {} days:\n", normalized_days(days));
    for (path, events) in changes {
        rendered.push_str(&format!("- {path} — {}\n", join(&events)));
    }
    rendered
}

fn parse_changes(stdout: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut changes = BTreeMap::new();
    let mut date = String::from("unknown date");
    for line in stdout.lines() {
        if let Some(commit_date) = line.strip_prefix("commit\t") {
            date = date_of(commit_date);
            continue;
        }
        parse_status_line(line, &date, &mut changes);
    }
    changes
}

fn parse_status_line(line: &str, date: &str, changes: &mut BTreeMap<String, BTreeSet<String>>) {
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() < 2 {
        return;
    }
    let status = fields[0];
    let path = fields[fields.len() - 1];
    let mut hidden = false;
    for changed_path in &fields[1..] {
        if dotted(changed_path) {
            hidden = true;
        }
    }
    if hidden {
        return;
    }
    let detail = if status.starts_with('R') && fields.len() == 3 {
        format!("{date} renamed from {}", fields[1])
    } else {
        format!("{date} {status}")
    };
    changes.entry(path.to_string()).or_default().insert(detail);
}

fn date_of(committer_date: &str) -> String {
    match committer_date.get(..10) {
        Some(date) => date.to_string(),
        None => committer_date.to_string(),
    }
}

fn dotted(path: &str) -> bool {
    for component in Path::new(path).components() {
        if let Component::Normal(name) = component
            && name.to_string_lossy().starts_with('.')
        {
            return true;
        }
    }
    false
}

fn join(values: &BTreeSet<String>) -> String {
    let mut joined = String::new();
    for value in values {
        if !joined.is_empty() {
            joined.push_str(", ");
        }
        joined.push_str(value);
    }
    joined
}

// Commit boundaries are kept. Flattening every commit into one pile of +/-
// lines loses which change came first, so a line added in one commit and
// removed in a later one reads as both -- and the model reports a thing as
// current that was undone days ago. Newest commit first, as git returns them.
fn render_diff(path: &str, days: u64, stdout: &str) -> String {
    let mut rendered = format!(
        "Changed lines in {path} over the last {} days, newest first:\n",
        normalized_days(days)
    );
    let mut found = false;
    for line in stdout.lines() {
        if let Some(commit_date) = line.strip_prefix("commit\t") {
            rendered.push_str(&format!("\n{}:\n", date_of(commit_date)));
            continue;
        }
        if changed_line(line) {
            rendered.push_str(line);
            rendered.push('\n');
            found = true;
        }
    }
    if found {
        return rendered;
    }
    format!(
        "No changed lines found for {path} in the last {} days.",
        normalized_days(days)
    )
}

fn changed_line(line: &str) -> bool {
    (line.starts_with('+') && !line.starts_with("+++"))
        || (line.starts_with('-') && !line.starts_with("---"))
}

#[cfg(test)]
#[path = "git_tests.rs"]
mod tests;
