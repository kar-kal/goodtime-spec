use gts_model::format_time;

#[test]
fn timestamps_are_second_precision_rfc3339() {
    let epoch = time::OffsetDateTime::from_unix_timestamp(0).unwrap();
    assert_eq!(format_time(epoch), "1970-01-01T00:00:00Z");
    let value = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
    assert_eq!(format_time(value), "2023-11-14T22:13:20Z");
}
