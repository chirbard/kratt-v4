use std::error::Error;

use serde_json::{Value, json};

use crate::api::{EmbeddingClient, ToolExecutor};
use crate::config::Config;

const DEFAULT_SEARCH_LIMIT: usize = 8;
const DEFAULT_RECENCY_DAYS: u64 = 7;

pub struct VaultTools<'scope> {
    config: &'scope Config,
    embed: &'scope dyn EmbeddingClient,
}

impl<'scope> VaultTools<'scope> {
    pub fn new(config: &'scope Config, embed: &'scope dyn EmbeddingClient) -> Self {
        Self { config, embed }
    }
}

impl<'scope> ToolExecutor for VaultTools<'scope> {
    fn execute(
        &self,
        name: &str,
        arguments: &Value,
    ) -> Result<String, Box<dyn Error + Send + Sync>> {
        match name {
            "search_notes" => self.search(arguments),
            "read_note" => self.read(arguments),
            "recent_changes" => self.recent(arguments),
            "note_diff" => self.diff(arguments),
            _ => Err(format!("unknown tool: {name}").into()),
        }
    }
}

impl<'scope> VaultTools<'scope> {
    fn search(&self, arguments: &Value) -> Result<String, Box<dyn Error + Send + Sync>> {
        let query = required_string(arguments, "query")?;
        let limit = optional_limit(arguments);
        let hits = crate::retrieve::search(self.config, self.embed, query, limit)?;
        Ok(crate::retrieve::render_results(query, &hits))
    }

    fn read(&self, arguments: &Value) -> Result<String, Box<dyn Error + Send + Sync>> {
        let path = required_string(arguments, "path")?;
        let note = crate::retrieve::read(self.config, path)?;
        Ok(crate::retrieve::render_note(&note))
    }

    fn recent(&self, arguments: &Value) -> Result<String, Box<dyn Error + Send + Sync>> {
        crate::git::recent_changes(&self.config.vault_path, optional_days(arguments))
    }

    fn diff(&self, arguments: &Value) -> Result<String, Box<dyn Error + Send + Sync>> {
        let path = required_string(arguments, "path")?;
        crate::git::note_diff(&self.config.vault_path, path, optional_days(arguments))
    }
}

fn required_string<'scope>(
    value: &'scope Value,
    key: &str,
) -> Result<&'scope str, Box<dyn Error + Send + Sync>> {
    match value.get(key) {
        Some(Value::String(text)) if !text.trim().is_empty() => Ok(text),
        _ => Err(format!("tool argument {key} must be a non-empty string").into()),
    }
}

fn optional_limit(value: &Value) -> usize {
    let limit = match value.get("limit") {
        Some(Value::Number(number)) => match number.as_u64() {
            Some(limit) => usize::try_from(limit).unwrap_or(DEFAULT_SEARCH_LIMIT),
            None => DEFAULT_SEARCH_LIMIT,
        },
        _ => DEFAULT_SEARCH_LIMIT,
    };
    if limit == 0 {
        return 1;
    }
    limit.min(20)
}

fn optional_days(value: &Value) -> u64 {
    match value.get("days") {
        Some(Value::Number(number)) => number.as_u64().unwrap_or(DEFAULT_RECENCY_DAYS),
        _ => DEFAULT_RECENCY_DAYS,
    }
}

pub fn definitions() -> Vec<Value> {
    vec![
        json!({"type":"function","function":{"name":"search_notes","description":"Search the Obsidian vault notes","parameters":{"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":20}},"required":["query"]}}}),
        json!({"type":"function","function":{"name":"read_note","description":"Read one vault note by path, with its backlinks.","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}}),
        json!({"type":"function","function":{"name":"recent_changes","description":"List note files changed in git, grouped by file. Use first for lately, this week, and what-have-I-been-doing questions instead of searching or walking calendar notes.","parameters":{"type":"object","properties":{"days":{"type":"integer","minimum":1,"default":7}}}}}),
        json!({"type":"function","function":{"name":"note_diff","description":"Show added and removed lines for one note from git history, grouped by commit. Use this to see what changed in a file from recent_changes, rather than reading the whole note.","parameters":{"type":"object","properties":{"path":{"type":"string"},"days":{"type":"integer","minimum":1,"default":7}},"required":["path"]}}}),
    ]
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
