//! Regression tests for integer policy diagnostics and storage limits.
#![cfg(feature = "int-set")]
#![forbid(unsafe_code)]

use frost_integer::integer::{FrozenIntSet, IntSetError, IntSetPolicy, IntSetRepr};

#[test]
fn int_set_error_display_identifies_each_variant_and_fields() {
    for (error, message) in [
        (
            IntSetError::CodecRoundTrip { index: 11 },
            "integer key at input 11 did not round-trip",
        ),
        (
            IntSetError::InvalidCode { index: 12 },
            "invalid integer code at validation position 12",
        ),
        (
            IntSetError::NonCanonicalCode { index: 13 },
            "noncanonical integer code at validation position 13",
        ),
        (
            IntSetError::NonMonotonicEncoding { index: 14 },
            "integer codec violates ascending order at normalized position 14",
        ),
        (
            IntSetError::DenseBudgetExceeded {
                required_bytes: 88,
                max_bytes: 48,
            },
            "dense payload requires 88 bytes; limit is 48",
        ),
        (
            IntSetError::RoaringPartitionLimit {
                partitions: 9,
                max_partitions: 3,
            },
            "Roaring requires 9 upper-32-bit partitions; limit is 3",
        ),
        (
            IntSetError::CardinalityOverflow,
            "integer set cardinality exceeds u64",
        ),
        (
            IntSetError::BudgetExceeded {
                required_bytes: 176,
                max_bytes: 80,
            },
            "ranked layout requires 176 bytes; budget is 80",
        ),
        (
            IntSetError::StagingOverflow {
                stage: 4,
                required_bytes: 18_446_744_073_709_551_617,
            },
            "ranked staging stage 4 requires 18446744073709551617 bytes, beyond the addressable limit",
        ),
    ] {
        assert_eq!(error.to_string(), message, "{error:?}");
    }
}

#[test]
fn roaring_partition_caps_are_reported_and_enforced() {
    assert_eq!(IntSetPolicy::auto().max_roaring_partitions(), 4_096);
    assert_eq!(IntSetPolicy::default().max_roaring_partitions(), 4_096);

    // These keys have the same low word, in three distinct upper words.
    let keys = [7_u64, (1_u64 << 32) | 7, (2_u64 << 32) | 7];
    for limit in [0, 1, 2, 3] {
        let policy = IntSetPolicy::roaring().with_roaring_partition_limit(limit);
        assert_eq!(policy.max_roaring_partitions(), limit);
        for partitions in 0..=keys.len() {
            let input = &keys[..partitions];
            let result = FrozenIntSet::try_from_iter(input.iter().copied(), policy);
            if partitions > limit {
                assert_eq!(
                    result.unwrap_err(),
                    IntSetError::RoaringPartitionLimit {
                        partitions: partitions as u64,
                        max_partitions: limit,
                    }
                );
            } else {
                let set = result.unwrap();
                assert_eq!(set.iter().collect::<Vec<_>>(), input);
                assert_eq!(set.limits().max_roaring_partitions(), limit);
                if partitions != 0 {
                    assert_eq!(set.representation(), IntSetRepr::Roaring);
                }
            }
        }
    }
}

#[test]
fn auto_and_default_dense_budget_is_eight_mib() {
    assert_eq!(IntSetPolicy::auto().max_dense_bytes(), 8_388_608);
    assert_eq!(IntSetPolicy::default().max_dense_bytes(), 8_388_608);
}
