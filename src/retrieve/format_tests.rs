use super::*;

fn backlink(source: &str, kind: &str) -> Backlink {
    Backlink {
        source: source.to_string(),
        kind: kind.to_string(),
    }
}

fn hit(path: &str, created: Option<String>) -> Hit {
    Hit {
        path: path.to_string(),
        created,
        modified: String::from("2026-08-22"),
        score: 0.5,
        backlinks: vec![backlink("notes/Source.md", "wikilink")],
        folder_note: Some(String::from("notes/Cars/Cars.md")),
    }
}

#[test]
fn results_carry_dates_backlinks_and_the_folder_note() {
    let rendered = render_results(
        "kruv",
        &[hit("notes/Cars/Kruv.md", Some(String::from("2023-01-05")))],
    );
    assert!(rendered.contains("notes/Cars/Kruv.md"));
    assert!(rendered.contains("created 2023-01-05, modified 2026-08-22"));
    assert!(rendered.contains("folder note: notes/Cars/Cars.md"));
    assert!(rendered.contains("notes/Source.md"));
}

// V4's date rule: a note with no created date must not silently claim one.
#[test]
fn a_missing_created_date_is_omitted_not_faked() {
    let rendered = render_results("kruv", &[hit("notes/Cars/Kruv.md", None)]);
    assert!(rendered.contains("modified 2026-08-22"));
    assert!(!rendered.contains("created"));
}

#[test]
fn an_empty_result_says_so() {
    let rendered = render_results("nothing", &[]);
    assert!(rendered.contains("No notes found"));
}

#[test]
fn a_note_with_no_backlinks_says_none() {
    let mut only = hit("notes/Cars/Kruv.md", None);
    only.backlinks = Vec::new();
    only.folder_note = None;
    let rendered = render_results("kruv", &[only]);
    assert!(rendered.contains("backlinks: none"));
}

#[test]
fn rendered_note_includes_body_and_flags_truncation() {
    let note = NoteView {
        path: String::from("notes/Cars/Kruv.md"),
        created: None,
        modified: String::from("2026-08-22"),
        body: String::from("the body"),
        truncated: true,
        backlinks: vec![backlink("notes/Source.md", "wikilink")],
        folder_note: None,
    };
    let rendered = render_note(&note);
    assert!(rendered.contains("the body"));
    assert!(rendered.contains("[note truncated]"));
    assert!(rendered.contains("notes/Source.md"));
}

// A folder note is linked by every sibling; that is one fact, not one line per
// sibling. Left unsummarized, a single big folder crowded out real results.
#[test]
fn folder_backlinks_collapse_to_a_count_while_wikilinks_are_listed() {
    let mut folder_note_hit = hit("notes/Cars/Cars.md", None);
    folder_note_hit.backlinks = vec![backlink("notes/Source.md", "wikilink")];
    for index in 0..30 {
        folder_note_hit
            .backlinks
            .push(backlink(&format!("notes/Cars/Child{index}.md"), "folder"));
    }
    let rendered = render_results("cars", &[folder_note_hit]);
    assert!(rendered.contains("folder note for 30 notes in this folder"));
    assert!(rendered.contains("notes/Source.md"));
    assert!(!rendered.contains("Child7.md"));
}

#[test]
fn a_long_wikilink_list_is_capped_with_a_remainder() {
    let mut popular = hit("notes/Cars/Kruv.md", None);
    popular.backlinks = Vec::new();
    for index in 0..25 {
        popular
            .backlinks
            .push(backlink(&format!("notes/Source{index}.md"), "wikilink"));
    }
    let rendered = render_results("kruv", &[popular]);
    assert!(rendered.contains("backlinks (25)"));
    assert!(rendered.contains("... and 15 more"));
}
