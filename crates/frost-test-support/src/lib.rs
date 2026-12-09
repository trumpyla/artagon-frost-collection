//! Test and benchmark support shared by the Frost packages.
//!
//! [`workload`] generates deterministic set workloads as plain data, with
//! independent oracles. [`mod@bench`] is the dependency-free timing and listing
//! code every benchmark target uses. [`contracts`] provides zero-dependency,
//! expression-position parameterized contract conformance runners and macros
//! shared across all Frost crates. Nothing here depends on a Frost package,
//! and this package is only ever a dev-dependency.
#![forbid(unsafe_code)]

pub mod bench;
pub mod bench_workloads;
pub mod contracts;
pub mod exotic_workloads;
pub mod fpr_bounds;
pub mod trackers;
pub mod workload;

/// Check logical equality, endpoint projections, directional lookups and
/// inversion over one fixture. Supply a constructor and lookup adapters so
/// borrowed and decoded endpoints can share the same suite.
#[macro_export]
macro_rules! assert_bimap_pair_conformance {
    ($pairs:expr, $make:expr, $get_right:expr, $get_left:expr $(,)?) => {{
        fn matches_view<K: PartialEq>(view: impl core::borrow::Borrow<K>, expected: &K) -> bool {
            view.borrow() == expected
        }

        let pairs = $pairs;
        let make = $make;
        let forward = make(pairs.to_vec());
        let reverse = make(pairs.iter().rev().copied().collect());
        assert_eq!(forward, reverse);
        assert_eq!(forward.len(), pairs.len());
        assert_eq!(forward.is_empty(), pairs.is_empty());

        assert_eq!(forward.pair_views().len(), pairs.len());
        for ((left, right), (l, r)) in forward.pair_views().rev().zip(pairs.iter().rev()) {
            assert!(matches_view(left, l));
            assert!(matches_view(right, r));
        }
        let get_right = $get_right;
        let get_left = $get_left;
        for &(left, right) in &pairs {
            assert_eq!(get_right(&forward, left), Some(right));
            assert_eq!(get_left(&forward, right), Some(left));
            assert!(forward.left_set().contains(&left));
            assert!(forward.right_set().contains(&right));
        }

        let swapped = forward.inverse();
        for &(left, right) in &pairs {
            assert!(swapped.left_set().contains(&right));
            assert!(swapped.right_set().contains(&left));
        }
        assert_eq!(swapped.inverse(), reverse);
    }};
}
