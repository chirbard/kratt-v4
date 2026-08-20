use super::*;

#[test]
fn validate_embedding_accepts_the_expected_width() {
    assert!(validate_embedding(&vec![0.0; EMBED_DIM]).is_ok());
}

#[test]
fn validate_embedding_rejects_a_short_vector() {
    assert!(validate_embedding(&[0.0, 1.0]).is_err());
}

#[test]
fn finalize_embeddings_rejects_a_hole() {
    let by_index = vec![Some(vec![0.0; EMBED_DIM]), None];
    assert!(finalize_embeddings(by_index).is_err());
}

#[test]
fn finalize_embeddings_keeps_order() {
    let first = vec![1.0; EMBED_DIM];
    let second = vec![2.0; EMBED_DIM];
    match finalize_embeddings(vec![Some(first), Some(second)]) {
        Ok(embeddings) => {
            assert_eq!(embeddings.len(), 2);
            assert_eq!(embeddings[0][0], 1.0);
            assert_eq!(embeddings[1][0], 2.0);
        }
        Err(err) => panic!("expected embeddings: {err}"),
    }
}
