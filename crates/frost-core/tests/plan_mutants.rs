//! Regression tests for diagnostics emitted by fallible freeze plans.
#![forbid(unsafe_code)]

use core::error::Error;
use core::ptr;

use frost_core::__private::{length_mismatch, rejected};
use frost_core::plan::LengthMismatch;

#[test]
fn rejected_display_forwards_the_inner_message() {
    let error = length_mismatch(4, 7);
    let rejection = rejected([3, 5], error);

    let message = rejection.to_string();
    assert_eq!(message, "expected exactly 4 elements, found 7");
    assert_eq!(message, error.to_string());
}

#[test]
fn rejected_debug_shows_error_and_marks_input_omitted() {
    struct Input(u8);

    let rejection = rejected(Input(23), length_mismatch(4, 7));

    // The input need not implement Debug, so the output marks it omitted.
    assert_eq!(
        format!("{rejection:?}"),
        "Rejected { error: LengthMismatch { expected: 4, actual: 7 }, .. }"
    );
    assert_eq!(rejection.into_input().0, 23);
}

#[test]
fn rejected_source_borrows_the_inner_error() {
    let rejection = rejected([3, 5], length_mismatch(4, 7));

    let source = rejection
        .source()
        .and_then(|source| source.downcast_ref::<LengthMismatch>())
        .expect("Rejected exposes its LengthMismatch as the source");
    assert!(ptr::eq(source, &raw const rejection.error));
    assert_eq!(source.to_string(), rejection.error.to_string());
}

#[test]
fn length_mismatch_display_distinguishes_expected_and_actual() {
    for (expected, actual, message) in [
        (4, 7, "expected exactly 4 elements, found 7"),
        (8, 7, "expected exactly 8 elements, found 7"),
        (4, 9, "expected exactly 4 elements, found 9"),
        (7, 4, "expected exactly 7 elements, found 4"),
    ] {
        assert_eq!(length_mismatch(expected, actual).to_string(), message);
    }
}
