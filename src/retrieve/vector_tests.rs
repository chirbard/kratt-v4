use super::*;

#[test]
fn decode_round_trips_little_endian_floats() {
    let mut blob = Vec::new();
    for value in [1.0f32, -2.5, 0.25] {
        blob.extend_from_slice(&value.to_le_bytes());
    }
    assert_eq!(decode(&blob), vec![1.0, -2.5, 0.25]);
}

#[test]
fn decode_ignores_a_trailing_partial_float() {
    let mut blob = 1.0f32.to_le_bytes().to_vec();
    blob.push(9);
    assert_eq!(decode(&blob), vec![1.0]);
}

#[test]
fn cosine_scores_identical_opposite_and_orthogonal() {
    let vector = vec![1.0f32, 2.0, 3.0];
    assert!((cosine(&vector, &vector) - 1.0).abs() < 1e-6);
    let opposite = vec![-1.0f32, -2.0, -3.0];
    assert!((cosine(&vector, &opposite) + 1.0).abs() < 1e-6);
    assert!(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
}

// A row embedded by a different model has a different width. Scoring it zero
// keeps a half-migrated table from silently ranking nonsense.
#[test]
fn cosine_rejects_mismatched_widths_and_zero_vectors() {
    assert_eq!(cosine(&[1.0, 2.0], &[1.0, 2.0, 3.0]), 0.0);
    assert_eq!(cosine(&[0.0, 0.0], &[1.0, 2.0]), 0.0);
    assert_eq!(cosine(&[], &[]), 0.0);
}
