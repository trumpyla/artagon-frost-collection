//! Contract tests for the isolated Criterion 0.5.1 pilot (`frost-d1s`).
#![forbid(unsafe_code)]

#[path = "../../../crates/frost-stored/benches/support/ordered_set_pilot.rs"]
mod pilot;

#[test]
fn pilot_fixture_matches_exact_btree_oracle() {
    let fixture = pilot::build_and_verify();
    assert_eq!(pilot::PILOT_CASE_NAME, "ordered.balanced_65536.frost_count");
    assert_eq!(fixture.expected, 21_846);
    assert_eq!(pilot::kernel(&fixture), 21_846);
}
