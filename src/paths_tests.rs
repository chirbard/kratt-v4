use super::*;

#[test]
fn data_file_joins_relative_under_data_dir() {
    let path = data_file("kratt.db");
    assert_eq!(path, format!("{}/kratt.db", data_dir()));
}

#[test]
fn data_dir_is_stable_across_calls() {
    assert_eq!(data_dir(), data_dir());
}
