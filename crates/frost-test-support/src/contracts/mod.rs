//! Parameterized contract conformance harness shared by all Frost crates.
//!
//! Every runner in this module tree is parameterized solely by caller-supplied
//! closures, function items, and `core`/`std` traits. It imports zero Frost
//! crates (`CR-BOUND-1`), contains zero `#[cfg(feature = ...)]` branches, and
//! every exported macro is expression-position (`macro_rules!`) that **never**
//! emits `#[test]` so `verification/catalog` discovers each explicit test
//! function in its owning crate cleanly.

pub mod adapters;
pub mod algebra;
pub mod backend_parity;
pub mod batch;
pub mod concurrent;
pub mod domain;
pub mod exotic;
pub mod freeze_thaw;
pub mod ownership;
pub mod policy;
pub mod read;
pub mod value;

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt::Debug;
use std::hash::{BuildHasher, Hash, Hasher};

/// Runtime re-exports used internally by exported contract macros so call sites
/// never depend on ambient `std::`, `vec!`, or `format!` bindings.
#[doc(hidden)]
pub mod __rt {
    pub use crate::fpr_bounds::FprBounds;
    pub use crate::trackers::{
        CountedKey, Counter, DropTracked, DropTracker, MeasuredKey, Operation, PanicProbe,
        PanicSentinel, QueryCounters, WorkCounters,
    };
    pub use crate::workload::{SetOracle, SetPair, SetPairSpec};
    pub use core::borrow::Borrow;
    pub use core::cmp::{Eq, Ord, Ordering, PartialEq, PartialOrd};
    pub use core::fmt::{self, Debug};
    pub use core::hash::{BuildHasher, Hash, Hasher};
    pub use core::iter::{
        DoubleEndedIterator, ExactSizeIterator, FusedIterator, IntoIterator, Iterator,
    };
    pub use core::option::Option::{self, None, Some};
    pub use core::result::Result::{self, Err, Ok};
    pub use std::collections::{BTreeMap, BTreeSet, VecDeque};
    pub use std::format;
    pub use std::panic::{AssertUnwindSafe, catch_unwind};
    pub use std::string::{String, ToString};
    pub use std::vec;
    pub use std::vec::Vec;
}

/// Standard small boundary cardinalities exercised across contract suites:
/// empty, singleton, pair, triple, and non-power-of-two `N = 17`.
pub const BOUNDARY_SIZES: [usize; 5] = [0, 1, 2, 3, 17];

/// Contextual label attached to contract assertion failures so every diagnostic
/// names `(family, profile, n, step, direction)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractScope {
    /// Family or collection name under test.
    pub family: String,
    /// Active feature/profile label at the call site.
    pub profile: String,
}

impl ContractScope {
    /// Construct a scope label for a family and active feature profile.
    pub fn new(family: impl Into<String>, profile: impl Into<String>) -> Self {
        Self {
            family: family.into(),
            profile: profile.into(),
        }
    }

    /// Format a structured context prefix for an assertion failure.
    pub fn label(&self, n: usize, step: &str, direction: &str) -> String {
        format!(
            "[family={} profile={} n={n} step={step} dir={direction}]",
            self.family, self.profile
        )
    }
}

/// Compute deduplicated sorted boundary sizes `{0, 1, 2, 3, 17}` combined with
/// checked `{t - 1, t, t + 1}` neighbors for every declared threshold `t`.
pub fn threshold_neighbors(thresholds: &[usize]) -> Vec<usize> {
    let mut set: BTreeSet<usize> = BOUNDARY_SIZES.into_iter().collect();
    for &t in thresholds {
        if let Some(prev) = t.checked_sub(1) {
            set.insert(prev);
        }
        set.insert(t);
        if let Some(next) = t.checked_add(1) {
            set.insert(next);
        }
    }
    set.into_iter().collect()
}

/// Compute a deduplicated sorted budget sweep `{0, 1, c - 1, c, c + 1, usize::MAX}`
/// using checked arithmetic around a predicted cost `c`.
pub fn budget_sweep(predicted_cost: usize) -> Vec<usize> {
    let mut set = BTreeSet::new();
    set.insert(0);
    set.insert(1);
    if let Some(prev) = predicted_cost.checked_sub(1) {
        set.insert(prev);
    }
    set.insert(predicted_cost);
    if let Some(next) = predicted_cost.checked_add(1) {
        set.insert(next);
    }
    set.insert(usize::MAX);
    set.into_iter().collect()
}

/// Enumerate all `2^u * 2^u` ordered subset pairs `(left, right)` of a small
/// universe (maximum length `6` to keep exhaustive runs fast and bounded).
///
/// # Panics
///
/// Panics if `universe.len() > 6`.
pub fn subset_pairs_of_universe(universe: &[u64]) -> Vec<(Vec<u64>, Vec<u64>)> {
    assert!(
        universe.len() <= 6,
        "exhaustive subset-pair enumeration requires universe.len() <= 6, got {}",
        universe.len()
    );
    let count = 1usize << universe.len();
    let subsets: Vec<Vec<u64>> = (0..count)
        .map(|mask| {
            universe
                .iter()
                .enumerate()
                .filter_map(|(bit, &val)| ((mask & (1usize << bit)) != 0).then_some(val))
                .collect()
        })
        .collect();
    let mut pairs = Vec::with_capacity(count * count);
    for left in &subsets {
        for right in &subsets {
            pairs.push((left.clone(), right.clone()));
        }
    }
    pairs
}

/// Produce deterministic canonical orderings of `items` for permutation
/// invariance checks without any random number state.
pub fn canonical_permutations<T: Clone>(items: &[T]) -> Vec<(&'static str, Vec<T>)> {
    let mut reversed = items.to_vec();
    reversed.reverse();

    let mut evens_then_odds = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        if idx % 2 == 0 {
            evens_then_odds.push(item.clone());
        }
    }
    for (idx, item) in items.iter().enumerate() {
        if idx % 2 == 1 {
            evens_then_odds.push(item.clone());
        }
    }

    let mut rotated = items.to_vec();
    let mid = rotated.len() / 2;
    rotated.rotate_left(mid);

    let mut interleaved = Vec::with_capacity(items.len());
    let (mut lo, mut hi) = (0usize, items.len());
    while lo < hi {
        interleaved.push(items[lo].clone());
        lo += 1;
        if lo < hi {
            hi -= 1;
            interleaved.push(items[hi].clone());
        }
    }

    vec![
        ("as_given", items.to_vec()),
        ("reversed", reversed),
        ("evens_then_odds", evens_then_odds),
        ("rotated_half", rotated),
        ("interleaved_ends", interleaved),
    ]
}

/// Assert exact parity between an inherent method observation and its
/// corresponding UFCS trait method observation (`<C as Trait>::method`).
///
/// # Panics
///
/// Panics with the formatted scope and method name if the two observations differ.
#[track_caller]
pub fn assert_inherent_trait_parity<T: PartialEq + Debug>(
    scope: &str,
    method: &str,
    inherent: &T,
    ufcs: &T,
) {
    assert_eq!(
        inherent, ufcs,
        "{scope}: inherent vs UFCS trait parity violated for `{method}`"
    );
}

/// An equivalence-class key carrying an independent provenance tag.
///
/// `PartialEq`, `Eq`, `PartialOrd`, `Ord`, and `Hash` inspect **only** `key`,
/// ignoring `tag`. Use this to verify `[SET-REP]`, first-key/last-value, and
/// representative-retention laws where equal keys must preserve a specific
/// original instance.
#[derive(Clone, Copy, Debug)]
pub struct TaggedKey<K, T = (&'static str, usize)> {
    key: K,
    tag: T,
}

impl<K, T> TaggedKey<K, T> {
    /// Construct a tagged key from its equivalence-class key and provenance tag.
    pub const fn new(key: K, tag: T) -> Self {
        Self { key, tag }
    }

    /// Borrow the equivalence-class key.
    pub const fn key(&self) -> &K {
        &self.key
    }

    /// Borrow the provenance tag.
    pub const fn tag(&self) -> &T {
        &self.tag
    }

    /// Split into `(key, tag)` by value.
    pub fn into_parts(self) -> (K, T) {
        (self.key, self.tag)
    }
}

impl<K: PartialEq, T> PartialEq for TaggedKey<K, T> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl<K: Eq, T> Eq for TaggedKey<K, T> {}

impl<K: PartialOrd, T> PartialOrd for TaggedKey<K, T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.key.partial_cmp(&other.key)
    }
}

impl<K: Ord, T> Ord for TaggedKey<K, T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}

impl<K: Hash, T> Hash for TaggedKey<K, T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

/// Deterministic 64-bit stream hasher (SplitMix-mixed FNV-1a) for cross-layout
/// `Hash` conformance checks independent of `RandomState`.
#[derive(Clone, Debug)]
pub struct DeterministicHasher {
    state: u64,
}

impl DeterministicHasher {
    /// Create a fresh hasher initialized from `seed`.
    pub const fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0xcbf2_9ce4_8422_2325,
        }
    }
}

impl Hasher for DeterministicHasher {
    fn finish(&self) -> u64 {
        let mut z = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.state ^= u64::from(b);
            self.state = self.state.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

/// Deterministic [`BuildHasher`] producing identically seeded [`DeterministicHasher`]
/// instances for cross-layout hash parity and reproducible hash-collection fixtures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeterministicBuildHasher {
    seed: u64,
}

impl DeterministicBuildHasher {
    /// Construct a build hasher with explicit `seed`.
    pub const fn new(seed: u64) -> Self {
        Self { seed }
    }
}

impl BuildHasher for DeterministicBuildHasher {
    type Hasher = DeterministicHasher;

    fn build_hasher(&self) -> Self::Hasher {
        DeterministicHasher::new(self.seed)
    }
}

/// A constant-output [`Hasher`] that collides every key into a single bucket.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConstantHasher {
    value: u64,
}

impl Hasher for ConstantHasher {
    fn finish(&self) -> u64 {
        self.value
    }

    fn write(&mut self, _bytes: &[u8]) {}
}

/// A [`BuildHasher`] whose hashers always return the same constant hash word,
/// forcing worst-case bucket collisions across ordinary key types.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConstantBuildHasher {
    value: u64,
}

impl ConstantBuildHasher {
    /// Create a constant build hasher returning `value` for every key.
    pub const fn new(value: u64) -> Self {
        Self { value }
    }
}

impl BuildHasher for ConstantBuildHasher {
    type Hasher = ConstantHasher;

    fn build_hasher(&self) -> Self::Hasher {
        ConstantHasher { value: self.value }
    }
}

/// Hash a value deterministically under `seed` using [`DeterministicBuildHasher`].
pub fn deterministic_hash<T: Hash + ?Sized>(value: &T, seed: u64) -> u64 {
    let mut hasher = DeterministicHasher::new(seed);
    value.hash(&mut hasher);
    hasher.finish()
}
