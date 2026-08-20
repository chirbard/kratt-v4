use super::*;

#[test]
fn required_rejects_a_missing_var() {
    let error = required("KRATT_V4_DEFINITELY_UNSET_VAR");
    assert!(error.is_err());
}

#[test]
fn required_rejects_a_blank_var() {
    // SAFETY: single-threaded test process for this key; no other test reads it.
    unsafe { std::env::set_var("KRATT_V4_BLANK_TEST_VAR", "   ") };
    let error = required("KRATT_V4_BLANK_TEST_VAR");
    assert!(error.is_err());
}

#[test]
fn required_returns_a_set_var() {
    // SAFETY: see above.
    unsafe { std::env::set_var("KRATT_V4_SET_TEST_VAR", "value") };
    match required("KRATT_V4_SET_TEST_VAR") {
        Ok(value) => assert_eq!(value, "value"),
        Err(err) => panic!("expected a value: {err}"),
    }
}
