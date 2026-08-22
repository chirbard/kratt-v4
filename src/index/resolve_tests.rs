use super::*;
use unicode_normalization::UnicodeNormalization;

fn note(path: &str, targets: &[&str]) -> IndexedNote {
    let title = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".md");
    let folder = match path.rsplit_once('/') {
        Some(value) => value.0,
        None => "notes",
    };
    let mut owned_targets = Vec::new();
    for target in targets {
        owned_targets.push((*target).to_string());
    }
    IndexedNote {
        path: path.to_string(),
        title: title.to_string(),
        folder: folder.to_string(),
        body: String::new(),
        embed_input: String::new(),
        embed_hash: String::new(),
        truncated: false,
        created: None,
        modified: String::from("2026-01-01"),
        words: 0,
        targets: owned_targets,
    }
}

#[test]
fn resolves_bare_path_qualified_extension_fallback_and_self_links() {
    let notes = vec![note(
        "notes/Cars/Kruv.md",
        &[
            "Kruv",
            "Cars/Kruv",
            "Cars/Kruv.md",
            "notes/Cars/Kruv",
            "Wrong/Kruv",
        ],
    )];
    let links = resolve(&notes);
    assert_eq!(links.len(), 5);
    for link in links {
        assert_eq!(link.target_path.as_deref(), Some("notes/Cars/Kruv.md"));
    }
}

#[test]
fn leaves_missing_and_ambiguous_targets_unresolved() {
    let notes = vec![
        note("notes/A/Same.md", &["Missing", "Same"]),
        note("notes/B/Same.md", &[]),
    ];
    let links = resolve(&notes);
    assert_eq!(links[0].target_path, None);
    assert_eq!(links[1].target_path, None);
}

#[test]
fn adds_folder_edge_but_not_from_folder_note_to_itself() {
    let notes = vec![
        note("notes/Cars/Cars.md", &[]),
        note("notes/Cars/Kruv.md", &[]),
    ];
    let links = resolve(&notes);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].kind, "folder");
    assert_eq!(links[0].source_path, "notes/Cars/Kruv.md");
    assert_eq!(links[0].target_path.as_deref(), Some("notes/Cars/Cars.md"));
}

// Regression: notes directly under `notes/` built the key `notes/notes` while
// the map holds `notes`, so the root folder note never received its backlinks.
#[test]
fn root_level_notes_link_to_the_root_folder_note() {
    let notes = vec![note("notes/notes.md", &[]), note("notes/Habits.md", &[])];
    let links = resolve(&notes);
    let mut found = false;
    for link in &links {
        if link.source_path == "notes/Habits.md" && link.kind == "folder" {
            assert_eq!(link.target_path, Some(String::from("notes/notes.md")));
            found = true;
        }
    }
    assert!(found, "root note got no folder link: {links:?}");
    for link in &links {
        assert!(
            !(link.source_path == "notes/notes.md" && link.kind == "folder"),
            "root folder note linked to itself"
        );
    }
}

// Regression: macOS spells filenames NFD, notes spell wikilinks NFC. 73 of the
// vault's 306 unresolved links were this mismatch, not missing notes.
#[test]
fn decomposed_filenames_match_composed_wikilinks() {
    let decomposed = "notes/Baka Töö algne idee.md".nfd().collect::<String>();
    let notes = vec![
        note(&decomposed, &[]),
        note("notes/Source.md", &["baka töö algne idee"]),
    ];
    let links = resolve(&notes);
    let mut resolved = None;
    for link in &links {
        if link.source_path == "notes/Source.md" && link.kind == "wikilink" {
            resolved = link.target_path.clone();
        }
    }
    assert_eq!(resolved, Some(decomposed));
}
