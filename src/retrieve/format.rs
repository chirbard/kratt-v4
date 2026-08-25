use super::{Backlink, Hit, NoteView};

// A folder note is linked by every note in its folder, which is one fact, not
// fifty lines. Wikilinks are different: V4 treats a link Markus wrote by hand
// as the usefulness signal, so those are listed individually up to this cap.
const MAX_LISTED_WIKILINKS: usize = 10;

// Dates ride along with every note rather than being scored. V4's rule: my
// beliefs from 2023 are not my beliefs, and the cheap version is to put the
// date in the context and let the model reason about drift itself.
pub fn render_results(query: &str, hits: &[Hit]) -> String {
    if hits.is_empty() {
        return format!("No notes found for \"{query}\".");
    }
    let mut out = format!("{} notes for \"{query}\":\n", hits.len());
    for hit in hits {
        out.push_str(&format!(
            "\n{} ({:.3})\n  {}\n",
            hit.path,
            hit.score,
            dateline(&hit.created, &hit.modified)
        ));
        push_context(&mut out, &hit.backlinks, &hit.folder_note);
    }
    out
}

pub fn render_note(note: &NoteView) -> String {
    let mut out = format!(
        "{}\n{}\n",
        note.path,
        dateline(&note.created, &note.modified)
    );
    push_context(&mut out, &note.backlinks, &note.folder_note);
    out.push_str("\n---\n");
    out.push_str(&note.body);
    if note.truncated {
        out.push_str("\n\n[note truncated]");
    }
    out
}

// A note's neighbourhood: what links here, and the folder note it sits under.
// Both are paths the model can follow with the read tool.
fn push_context(out: &mut String, backlinks: &[Backlink], folder_note: &Option<String>) {
    if let Some(folder) = folder_note {
        out.push_str(&format!("  folder note: {folder}\n"));
    }
    let mut wikilinks = Vec::new();
    let mut folder_children = 0usize;
    for backlink in backlinks {
        if backlink.kind == "folder" {
            folder_children += 1;
        } else {
            wikilinks.push(backlink.source.clone());
        }
    }
    push_wikilinks(out, &wikilinks);
    if folder_children > 0 {
        out.push_str(&format!(
            "  folder note for {folder_children} notes in this folder\n"
        ));
    }
}

fn push_wikilinks(out: &mut String, wikilinks: &[String]) {
    if wikilinks.is_empty() {
        out.push_str("  backlinks: none\n");
        return;
    }
    out.push_str(&format!("  backlinks ({}):\n", wikilinks.len()));
    let mut shown = 0usize;
    while shown < wikilinks.len() && shown < MAX_LISTED_WIKILINKS {
        out.push_str(&format!("    {}\n", wikilinks[shown]));
        shown += 1;
    }
    if shown < wikilinks.len() {
        out.push_str(&format!("    ... and {} more\n", wikilinks.len() - shown));
    }
}

fn dateline(created: &Option<String>, modified: &str) -> String {
    match created {
        Some(created) => format!("created {created}, modified {modified}"),
        None => format!("modified {modified}"),
    }
}

#[cfg(test)]
#[path = "format_tests.rs"]
mod tests;
