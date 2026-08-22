use super::*;

#[test]
fn scans_aliases_headings_and_multiple_links() {
    let links = scan_wikilinks("See [[Kruv|bolt]], [[Füüsika#Lained]] and [[Baka Töö#Osa|alias]].");
    assert_eq!(links, ["Kruv", "Füüsika", "Baka Töö"]);
}

#[test]
fn ignores_empty_and_unclosed_links() {
    let links = scan_wikilinks("[[]] [[valid]] [[unclosed");
    assert_eq!(links, ["valid"]);
}

#[test]
fn title_and_filename_date_are_derived() {
    let note = parse(NoteFile {
        path: String::from("notes/Päevik/2026-08-21 Baka Töö.md"),
        body: String::from("hello world"),
        modified: String::from("2026-08-21"),
    });
    assert_eq!(note.title, "2026-08-21 Baka Töö");
    assert_eq!(note.folder, "notes/Päevik");
    assert_eq!(note.created.as_deref(), Some("2026-08-21"));
    assert_eq!(note.words, 2);
}

#[test]
fn frontmatter_date_is_used_without_filename_date() {
    let body = "---\ncreated: 2024-02-03\nother: value\n---\nText";
    assert_eq!(
        created_date("Evergreen", body).as_deref(),
        Some("2024-02-03")
    );
    assert_eq!(created_date("Evergreen", "Text"), None);
}

// Regression: `&title[..10]` panicked when byte 10 fell inside a multi-byte
// character. The vault is Estonian, so three real notes crashed the indexer.
#[test]
fn non_ascii_titles_do_not_panic_on_the_date_prefix() {
    let titles = [
        "Kuidas täita kuu investeeringute pearaamatu kannet",
        "Sünnipäev 2026",
        "GovSSO Käsud",
        "ää",
        "",
    ];
    for title in titles {
        assert_eq!(created_date(title, "body"), None, "title: {title}");
    }
}

#[test]
fn a_dated_title_still_yields_its_date() {
    assert_eq!(
        created_date("2026-08-19 õhtune mõte", "body"),
        Some(String::from("2026-08-19"))
    );
}

#[test]
fn valid_iso_date_rejects_non_ascii_of_the_same_byte_length() {
    assert!(!valid_iso_date("ääää-ää-ää"));
    assert!(valid_iso_date("2026-08-19"));
}
