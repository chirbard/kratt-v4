// Vectors are stored as little-endian f32 blobs, so retrieval decodes rather
// than parses. The vault is ~1400 vectors of 1024 floats: a full scan is exact
// and takes milliseconds, which is why there is no vector index.
pub(super) fn decode(blob: &[u8]) -> Vec<f32> {
    let mut values = Vec::with_capacity(blob.len() / size_of::<f32>());
    let mut offset = 0usize;
    while offset + size_of::<f32>() <= blob.len() {
        let mut chunk = [0u8; 4];
        chunk.copy_from_slice(&blob[offset..offset + size_of::<f32>()]);
        values.push(f32::from_le_bytes(chunk));
        offset += size_of::<f32>();
    }
    values
}

// Cosine similarity. Mismatched lengths mean the row was written by a different
// embedding model than the one being queried; score it zero rather than guess.
pub(super) fn cosine(left: &[f32], right: &[f32]) -> f32 {
    if left.len() != right.len() || left.is_empty() {
        return 0.0;
    }
    let mut dot = 0f32;
    let mut left_norm = 0f32;
    let mut right_norm = 0f32;
    let mut index = 0usize;
    while index < left.len() {
        dot += left[index] * right[index];
        left_norm += left[index] * left[index];
        right_norm += right[index] * right[index];
        index += 1;
    }
    if left_norm <= 0.0 || right_norm <= 0.0 {
        return 0.0;
    }
    dot / (left_norm.sqrt() * right_norm.sqrt())
}

#[cfg(test)]
#[path = "vector_tests.rs"]
mod tests;
