use super::*;

#[test]
fn civil_from_days_maps_epoch_day_zero() {
    assert_eq!(civil_from_days(0), (1970, 1, 1));
}

#[test]
fn civil_from_days_handles_leap_day() {
    // 2020-02-29 is 18_321 days after the epoch.
    assert_eq!(civil_from_days(18_321), (2020, 2, 29));
}

#[test]
fn today_iso_is_the_date_prefix_of_timestamp_now() {
    let timestamp = timestamp_now();
    assert!(timestamp.starts_with(&today_iso()));
    assert_eq!(timestamp.len(), 19);
}
