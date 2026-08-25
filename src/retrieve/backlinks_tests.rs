use super::*;
use crate::retrieve::test_support;

#[test]
fn incoming_returns_wikilink_and_folder_sources() {
    let connection = test_support::seeded_connection();
    match incoming(&connection, "notes/Cars/Kruv.md") {
        Ok(found) => {
            assert_eq!(found.len(), 2);
            assert_eq!(found[0].kind, "folder");
            assert_eq!(found[0].source, "notes/Cars/Sibling.md");
            assert_eq!(found[1].kind, "wikilink");
            assert_eq!(found[1].source, "notes/Source.md");
        }
        Err(err) => panic!("incoming: {err}"),
    }
}

#[test]
fn a_note_nothing_links_to_has_no_backlinks() {
    let connection = test_support::seeded_connection();
    match incoming(&connection, "notes/Source.md") {
        Ok(found) => assert!(found.is_empty()),
        Err(err) => panic!("incoming: {err}"),
    }
}

#[test]
fn folder_note_follows_the_outgoing_folder_edge() {
    let connection = test_support::seeded_connection();
    match folder_note(&connection, "notes/Cars/Sibling.md") {
        Ok(found) => assert_eq!(found, Some(String::from("notes/Cars/Kruv.md"))),
        Err(err) => panic!("folder_note: {err}"),
    }
    match folder_note(&connection, "notes/Source.md") {
        Ok(found) => assert_eq!(found, None),
        Err(err) => panic!("folder_note: {err}"),
    }
}
