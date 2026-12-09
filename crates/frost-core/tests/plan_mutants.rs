//! Regression tests for diagnostics emitted by fallible freeze plans.
#![forbid(unsafe_code)]

use core::error::Error;
use core::ptr;

use frost_core::__private::{length_mismatch, rejected};
use frost_core::plan::{DuplicateElement, DuplicateKey, LengthMismatch, NotSortedUnique};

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

#[test]
fn duplicate_key_debug_and_display_are_exact_and_omit_the_payload() {
    // Neither K nor V needs Debug: the witness never prints its payload.
    struct Opaque;

    let error = DuplicateKey::new(Opaque, Opaque);
    let debug = format!("{error:?}");
    let display = error.to_string();
    assert_eq!(debug, "DuplicateKey { .. }");
    assert_eq!(display, "duplicate key in strict construction");
    assert_ne!(debug, display);

    let typed = DuplicateKey::new(3_u8, "three");
    assert_eq!((typed.key, typed.value), (3, "three"));
    assert_eq!(format!("{typed:?}"), "DuplicateKey { .. }");
    assert!(typed.source().is_none());
}

#[test]
fn duplicate_element_debug_and_display_are_exact_and_omit_the_payload() {
    struct Opaque;

    let error = DuplicateElement::new(Opaque);
    let debug = format!("{error:?}");
    let display = error.to_string();
    assert_eq!(debug, "DuplicateElement { .. }");
    assert_eq!(display, "duplicate element in strict set construction");
    assert_ne!(debug, display);

    let typed = DuplicateElement::new(41_u32);
    assert_eq!(typed.item, 41);
    assert!(typed.source().is_none());
}

#[test]
fn not_sorted_unique_debug_and_display_name_the_index() {
    for index in [1_usize, 2, 17, usize::MAX] {
        let error = NotSortedUnique::new(index);
        assert_eq!(error.index, index);
        assert_eq!(
            format!("{error:?}"),
            format!("NotSortedUnique {{ index: {index} }}")
        );
        assert_eq!(
            error.to_string(),
            format!("input is not strictly ascending at index {index}")
        );
    }
    assert_ne!(
        NotSortedUnique::new(1).to_string(),
        NotSortedUnique::new(2).to_string()
    );
}

#[test]
fn plan_error_messages_are_distinct_and_non_empty() {
    let messages = [
        DuplicateKey::new((), ()).to_string(),
        DuplicateElement::new(()).to_string(),
        NotSortedUnique::new(1).to_string(),
        length_mismatch(1, 2).to_string(),
    ];
    for (i, left) in messages.iter().enumerate() {
        assert_ne!(left, "");
        for right in &messages[i + 1..] {
            assert_ne!(left, right);
        }
    }
    let debugs = [
        format!("{:?}", DuplicateKey::new((), ())),
        format!("{:?}", DuplicateElement::new(())),
        format!("{:?}", NotSortedUnique::new(1)),
    ];
    for (i, left) in debugs.iter().enumerate() {
        assert_ne!(left, "");
        for right in &debugs[i + 1..] {
            assert_ne!(left, right);
        }
    }
}
