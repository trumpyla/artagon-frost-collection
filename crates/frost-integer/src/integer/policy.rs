use core::fmt;

/// Requested representation for construction or an explicit operation result.
///
/// This does not expose a backend object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IntSetBackend {
    /// Choose with the bounded, deterministic memory-oriented planner.
    #[default]
    Auto,
    /// Store strictly ascending unsigned codes.
    Sorted,
    /// Store a dense local window, subject to the byte budget.
    Dense,
    /// Use the width-specific Rust Roaring collection, subject to its partition cap.
    Roaring,
    /// Store 2^16-code chunks as immutable shared containers. Algebra results
    /// share untouched containers with their operands.
    Chunked,
}

/// Observed representation, for diagnostics and workload measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IntSetRepr {
    /// Sorted unsigned codes.
    Sorted,
    /// A local window of machine-independent 64-bit bitmap words.
    Dense,
    /// Width-specific Roaring containers.
    Roaring,
    /// Shared immutable chunk containers.
    Chunked,
}

/// Representation limits retained by a frozen integer set and its results.
///
/// These cap dense payload bytes and Roaring upper-32-bit partitions. They do
/// not cap sorted or chunked storage, temporary allocations, or total process memory.
/// Union, intersection, and symmetric difference take the smaller limit from
/// each operand; difference keeps the left operand's limits. Explicit
/// `*_with_policy` operations replace these limits for their returned result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntSetLimits {
    max_dense_bytes: usize,
    max_roaring_partitions: usize,
}

impl IntSetLimits {
    /// Maximum dense bitmap payload in bytes.
    pub const fn max_dense_bytes(self) -> usize {
        self.max_dense_bytes
    }

    /// Maximum distinct upper-32-bit partitions in a Roaring result.
    pub const fn max_roaring_partitions(self) -> usize {
        self.max_roaring_partitions
    }

    pub(crate) fn common(self, other: Self) -> Self {
        Self {
            max_dense_bytes: self.max_dense_bytes.min(other.max_dense_bytes),
            max_roaring_partitions: self
                .max_roaring_partitions
                .min(other.max_roaring_partitions),
        }
    }

    pub(crate) const fn automatic(self) -> IntSetPolicy {
        IntSetPolicy {
            backend: IntSetBackend::Auto,
            max_dense_bytes: self.max_dense_bytes,
            max_roaring_partitions: self.max_roaring_partitions,
        }
    }
}

impl Default for IntSetLimits {
    fn default() -> Self {
        IntSetPolicy::auto().limits()
    }
}

/// Explicit integer freeze plan and bounded storage-selection policy.
///
/// The dense budget limits bitmap payload bytes, not input staging, sorting,
/// allocator overhead, or total process memory. The Roaring cap bounds distinct
/// upper-32-bit partitions; it prevents automatic treemap explosion for scattered
/// `u64` values. These controls are not universal throughput recommendations.
/// Allocation failure follows ordinary Rust allocation behavior.
///
/// Constructed sets retain these two limits for algebra. The requested backend
/// controls this construction only. Result operations may select another legal
/// representation; their `*_with_policy` forms can explicitly override both the
/// representation and limits for one result.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::{TryFreezeWith, integer::IntSetPolicy};
/// let frozen = vec![3_i32, -1, 3].try_freeze_with(IntSetPolicy::auto()).unwrap();
/// assert_eq!(frozen.iter().collect::<Vec<_>>(), [-1, 3]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntSetPolicy {
    pub(crate) backend: IntSetBackend,
    pub(crate) max_dense_bytes: usize,
    pub(crate) max_roaring_partitions: usize,
}

impl IntSetPolicy {
    /// Automatic choice, at most 8 MiB dense payload and 4,096 Roaring partitions.
    pub const fn auto() -> Self {
        Self {
            backend: IntSetBackend::Auto,
            max_dense_bytes: 8 * 1024 * 1024,
            max_roaring_partitions: 4096,
        }
    }
    /// Explicit sorted storage.
    pub const fn sorted() -> Self {
        Self {
            backend: IntSetBackend::Sorted,
            ..Self::auto()
        }
    }
    /// Explicit dense storage; an excessive span is a checked error.
    pub const fn dense() -> Self {
        Self {
            backend: IntSetBackend::Dense,
            ..Self::auto()
        }
    }
    /// Explicit Roaring storage; an excessive partition count is a checked error.
    pub const fn roaring() -> Self {
        Self {
            backend: IntSetBackend::Roaring,
            ..Self::auto()
        }
    }
    /// Explicit chunked storage with structurally shared containers.
    ///
    /// Cloning and algebra share untouched 2^16-code containers between
    /// versions, which suits snapshot-style workloads deriving many sets from
    /// a common ancestor. Automatic construction never selects it. Neither the
    /// dense-byte limit nor the Roaring-partition limit caps chunked storage;
    /// each chunk carries index and allocation overhead, so scattered codes may
    /// be better served by sorted storage.
    pub const fn chunked() -> Self {
        Self {
            backend: IntSetBackend::Chunked,
            ..Self::auto()
        }
    }
    /// Set the dense payload allocation limit in bytes.
    #[must_use]
    pub const fn with_dense_budget(self, bytes: usize) -> Self {
        Self {
            max_dense_bytes: bytes,
            ..self
        }
    }
    /// Set the number of upper-32-bit partitions eligible for Roaring storage.
    #[must_use]
    pub const fn with_roaring_partition_limit(self, partitions: usize) -> Self {
        Self {
            max_roaring_partitions: partitions,
            ..self
        }
    }
    /// Requested representation for construction or an explicit operation result.
    pub const fn backend(self) -> IntSetBackend {
        self.backend
    }
    /// Dense payload limit in bytes.
    pub const fn max_dense_bytes(self) -> usize {
        self.max_dense_bytes
    }
    /// Roaring upper-32-bit partition limit.
    pub const fn max_roaring_partitions(self) -> usize {
        self.max_roaring_partitions
    }

    /// Representation limits retained by a set constructed with this policy.
    pub const fn limits(self) -> IntSetLimits {
        IntSetLimits {
            max_dense_bytes: self.max_dense_bytes,
            max_roaring_partitions: self.max_roaring_partitions,
        }
    }
}

impl Default for IntSetPolicy {
    fn default() -> Self {
        Self::auto()
    }
}

/// Checked construction failure. No variant promises recovery from allocator OOM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum IntSetError {
    /// A key did not survive its observed encode/decode round trip.
    CodecRoundTrip {
        /// Zero-based input position.
        index: usize,
    },
    /// An encoded input was rejected by its key type.
    InvalidCode {
        /// Zero-based position in the validation pass: original input, or the
        /// sorted unique sequence if an unstable codec fails revalidation.
        index: usize,
    },
    /// Decoding and re-encoding changed an accepted code.
    NonCanonicalCode {
        /// Zero-based position in the validation pass: original input, or the
        /// sorted unique sequence if an unstable codec fails revalidation.
        index: usize,
    },
    /// Adjacent distinct codes did not decode to strictly ascending keys.
    NonMonotonicEncoding {
        /// Position in the sorted unique code sequence.
        index: usize,
    },
    /// The dense window exceeds its explicit payload limit.
    DenseBudgetExceeded {
        /// Required bitmap payload bytes, computed without narrowing.
        required_bytes: u128,
        /// Effective byte limit, capped by the target's addressable allocation.
        max_bytes: usize,
    },
    /// The Roaring candidate would contain too many upper-32-bit partitions.
    RoaringPartitionLimit {
        /// Number of distinct partitions.
        partitions: u64,
        /// Configured limit.
        max_partitions: usize,
    },
    /// A cardinality would exceed the public `u64` domain.
    CardinalityOverflow,
    /// No ranked layout fits the policy's byte budgets, or the forced layout
    /// does not. The input is returned unchanged.
    ///
    /// `required_bytes` always exceeds `max_bytes`, and the same policy with
    /// a total budget of `required_bytes` passes the budget check (the
    /// staging limits still apply).
    BudgetExceeded {
        /// Storage plus rank bytes of the cheapest candidate that only the
        /// total budget rejects: the forced layout, or under `auto()` every
        /// layout that meets its other limits (a dense layout over its dense
        /// budget is not considered).
        required_bytes: u128,
        /// Effective total byte budget: the configured budget, clamped to
        /// the target's addressable allocation size.
        max_bytes: usize,
    },
    /// One staging allocation, or the bytes live at once in one staging
    /// stage, would exceed the target's addressable allocation size. A
    /// forced layout whose stored size exceeds that size, or whose chunked
    /// rank directory would need more than `u32::MAX` chunk slots, is
    /// reported at stage 4 with its wide size.
    StagingOverflow {
        /// Staging stage, 1 to 5 (see [`IntRankedLedger`]).
        stage: u8,
        /// Bytes required, computed without narrowing.
        required_bytes: u128,
    },
}

impl fmt::Display for IntSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CodecRoundTrip { index } => {
                write!(f, "integer key at input {index} did not round-trip")
            }
            Self::InvalidCode { index } => {
                write!(f, "invalid integer code at validation position {index}")
            }
            Self::NonCanonicalCode { index } => {
                write!(
                    f,
                    "noncanonical integer code at validation position {index}"
                )
            }
            Self::NonMonotonicEncoding { index } => write!(
                f,
                "integer codec violates ascending order at normalized position {index}"
            ),
            Self::DenseBudgetExceeded {
                required_bytes,
                max_bytes,
            } => write!(
                f,
                "dense payload requires {required_bytes} bytes; limit is {max_bytes}"
            ),
            Self::RoaringPartitionLimit {
                partitions,
                max_partitions,
            } => write!(
                f,
                "Roaring requires {partitions} upper-32-bit partitions; limit is {max_partitions}"
            ),
            Self::CardinalityOverflow => f.write_str("integer set cardinality exceeds u64"),
            Self::BudgetExceeded {
                required_bytes,
                max_bytes,
            } => write!(
                f,
                "ranked layout requires {required_bytes} bytes; budget is {max_bytes}"
            ),
            Self::StagingOverflow {
                stage,
                required_bytes,
            } => write!(
                f,
                "ranked staging stage {stage} requires {required_bytes} bytes, beyond the addressable limit"
            ),
        }
    }
}
impl core::error::Error for IntSetError {}

/// Requested rank layout for ranked integer keys.
///
/// Ranked layouts pair a key storage with a sibling rank directory. Roaring
/// storage is not a ranked layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IntRankedLayout {
    /// Choose among the eligible layouts with the `auto()` precedence.
    #[default]
    Auto,
    /// Force sorted codes with binary-search ranks (no rank bytes).
    Sorted,
    /// Force a dense window with 512-bit superblock prefix counts.
    Dense,
    /// Force chunked containers with a base-rank directory.
    Chunked,
}

/// Observed rank layout, for diagnostics and calibration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IntRankRepr {
    /// Sorted codes; the found array index is the rank. No rank buffer.
    SortedZeroCost,
    /// Dense window; exclusive prefix counts every 512 bits, then popcounts.
    DenseSuperblocks,
    /// Chunked containers; `u64` chunk base ranks, `[u16; 128]` prefixes per
    /// bitmap container, binary search in array containers, arithmetic in
    /// full containers.
    ChunkedDirectory,
}

/// Construction policy for ranked integer keys and the families built on them.
///
/// The budgets cap the stored layout: the shared key storage plus its rank
/// directory. They do not cap input staging, payload values, allocator
/// overhead, or process memory; staging is checked separately against the
/// target's addressable allocation size (see [`IntRankedLedger`]). In
/// particular, the pair columns of an encoded bimap side (the pair-ordered
/// codes and the rank-to-pair permutation) are not priced against them.
///
/// A budget above `isize::MAX` is clamped to `isize::MAX`. Budget errors
/// report the clamped value.
///
/// The budgets apply to the construction that receives the policy. A
/// collection does not keep its total budget: the results of bag operations
/// and of multimap composition are built under `auto()` with the operands'
/// dense budget and no total budget.
///
/// `auto()` first removes every layout that exceeds a budget, then applies
/// a deterministic precedence among the eligible layouts. Its constants are
/// provisional until the T33 calibration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntRankedPolicy {
    pub(crate) layout: IntRankedLayout,
    pub(crate) max_dense_bytes: usize,
    pub(crate) max_total_bytes: usize,
}

impl IntRankedPolicy {
    /// Automatic choice; at most 8 MiB dense payload, no total cap below the
    /// target's addressable allocation size.
    pub const fn auto() -> Self {
        Self {
            layout: IntRankedLayout::Auto,
            max_dense_bytes: IntSetPolicy::auto().max_dense_bytes,
            max_total_bytes: usize::MAX,
        }
    }
    /// Forced sorted layout.
    pub const fn sorted() -> Self {
        Self {
            layout: IntRankedLayout::Sorted,
            ..Self::auto()
        }
    }
    /// Forced dense layout; an excessive span is a checked error.
    pub const fn dense() -> Self {
        Self {
            layout: IntRankedLayout::Dense,
            ..Self::auto()
        }
    }
    /// Forced chunked layout.
    pub const fn chunked() -> Self {
        Self {
            layout: IntRankedLayout::Chunked,
            ..Self::auto()
        }
    }
    /// Set the dense bitmap payload limit in bytes.
    #[must_use]
    pub const fn with_dense_budget(self, bytes: usize) -> Self {
        Self {
            max_dense_bytes: bytes,
            ..self
        }
    }
    /// Set the limit on key storage plus rank-directory bytes.
    ///
    /// The limit covers the shared key storage and its rank directory only,
    /// not the values, fiber offsets or count columns stored beside them,
    /// and not the pair columns of an encoded bimap side. It holds for this
    /// construction only: bag operations and multimap composition build
    /// their results without a total budget.
    #[must_use]
    pub const fn with_total_budget(self, bytes: usize) -> Self {
        Self {
            max_total_bytes: bytes,
            ..self
        }
    }
    /// Requested layout.
    pub const fn layout(self) -> IntRankedLayout {
        self.layout
    }
    /// Dense bitmap payload limit in bytes.
    pub const fn max_dense_bytes(self) -> usize {
        self.max_dense_bytes
    }
    /// Key storage plus rank-directory limit in bytes.
    pub const fn max_total_bytes(self) -> usize {
        self.max_total_bytes
    }
    /// Set limits retained by projected key sets: this dense budget and the
    /// default Roaring partition limit.
    pub const fn limits(self) -> IntSetLimits {
        IntSetLimits {
            max_dense_bytes: self.max_dense_bytes,
            max_roaring_partitions: IntSetPolicy::auto().max_roaring_partitions,
        }
    }
}

impl Default for IntRankedPolicy {
    fn default() -> Self {
        Self::auto()
    }
}

/// Exact price of one ranked layout candidate, in logical bytes.
///
/// Logical bytes are the sizes of the Rust allocations the layout makes,
/// computed from the target's type sizes. They exclude allocator bookkeeping
/// and resident-memory effects. A part beyond the target's addressable
/// allocation size is reported by its exact wide size, and the candidate is
/// ineligible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntRankedPrice {
    pub(crate) storage_bytes: u128,
    pub(crate) rank_bytes: u128,
    pub(crate) eligible: bool,
}

impl IntRankedPrice {
    /// Key storage bytes.
    pub const fn storage_bytes(self) -> u128 {
        self.storage_bytes
    }
    /// Rank-directory bytes.
    pub const fn rank_bytes(self) -> u128 {
        self.rank_bytes
    }
    /// Storage plus rank bytes (saturating).
    pub const fn total_bytes(self) -> u128 {
        self.storage_bytes.saturating_add(self.rank_bytes)
    }
    /// Whether the layout fits every budget and the addressable limit.
    pub const fn is_eligible(self) -> bool {
        self.eligible
    }
}

/// Bytes live at once in each of the five ranked construction stages.
///
/// 1. Input and encoded order staging: the owned input and one
///    `(code, input index)` pair per entry.
/// 2. Ordering and unique-code selection: stage 1, plus the unique codes and
///    the per-key plan (winning index, or entry order and fiber offsets).
/// 3. Unique codes and plan: the pairs are freed; input, codes and plan stay.
/// 4. Storage and rank build: stage 3 plus the stored layout and its rank
///    directory (sorted storage reuses the code buffer).
/// 5. Commit: the stored layout, the plan, an input-to-slot map, one
///    `Option` slot per output value, and the output values, while the input
///    is consumed.
///
/// The size of every single allocation is also checked against `isize::MAX`
/// (the size rule of `Layout::array`); no `Layout::array` call is made, and
/// alignment rounding is not added. Allocator bookkeeping is not included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct IntRankedLedger {
    pub(crate) stages: [u128; 5],
}

impl IntRankedLedger {
    /// Live bytes of stage `stage` (1 to 5), or `None` for another number.
    pub const fn stage(self, stage: usize) -> Option<u128> {
        if stage >= 1 && stage <= 5 {
            Some(self.stages[stage - 1])
        } else {
            None
        }
    }
    /// Largest stage total.
    pub const fn peak(self) -> u128 {
        let [s0, s1, s2, s3, s4] = self.stages;
        max_u128(max_u128(max_u128(max_u128(s0, s1), s2), s3), s4)
    }
}

/// Larger of two `u128` values, branch-free and usable in `const fn`.
///
/// `a.saturating_sub(b)` is `a - b` when `a > b` and `0` otherwise, so the sum
/// is exactly `max(a, b)` and never overflows.
#[inline]
const fn max_u128(a: u128, b: u128) -> u128 {
    b + a.saturating_sub(b)
}

/// Every ranked candidate price, the selected layout, and the staging ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntRankedPrices {
    pub(crate) distinct_keys: u64,
    pub(crate) payload_bytes: u128,
    pub(crate) bitmap_or_full_members: u64,
    pub(crate) sorted: IntRankedPrice,
    pub(crate) dense: IntRankedPrice,
    pub(crate) chunked: IntRankedPrice,
    pub(crate) selected: IntRankRepr,
    pub(crate) ledger: IntRankedLedger,
}

impl IntRankedPrices {
    /// Number of distinct keys after normalization.
    pub const fn distinct_keys(self) -> u64 {
        self.distinct_keys
    }
    /// Bytes of the values stored beside the ranks (zero for keys only).
    pub const fn payload_bytes(self) -> u128 {
        self.payload_bytes
    }
    /// Members the chunked layout would store in bitmap or full containers.
    pub const fn bitmap_or_full_members(self) -> u64 {
        self.bitmap_or_full_members
    }
    /// Price of one candidate.
    pub const fn price(self, layout: IntRankRepr) -> IntRankedPrice {
        match layout {
            IntRankRepr::SortedZeroCost => self.sorted,
            IntRankRepr::DenseSuperblocks => self.dense,
            IntRankRepr::ChunkedDirectory => self.chunked,
        }
    }
    /// The layout that construction under the same policy commits.
    pub const fn selected(self) -> IntRankRepr {
        self.selected
    }
    /// Staging bytes for the selected layout.
    pub const fn ledger(self) -> IntRankedLedger {
        self.ledger
    }
}

/// Distribution of encoded members. Querying this scans the encoded values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntSetStatistics {
    /// Number of members, independent of the logical span.
    pub cardinality: u64,
    /// Inclusive encoded bounds, or `None` for an empty set.
    pub encoded_bounds: Option<(u64, u64)>,
    /// Inclusive span; `u128` represents the complete `u64` universe.
    pub span: u128,
    /// Number of maximal consecutive runs of encoded members.
    pub runs: u64,
    /// Number of distinct upper-32-bit partitions.
    pub high32_partitions: u64,
}

#[cfg(test)]
mod tests {
    use super::{IntRankedLedger, max_u128};

    const fn ledger(stages: [u128; 5]) -> IntRankedLedger {
        IntRankedLedger { stages }
    }

    #[test]
    fn max_u128_is_exact_for_every_order_and_extreme() {
        let cases: [(u128, u128, u128); 9] = [
            (0, 0, 0),
            (0, 1, 1),
            (1, 0, 1),
            (7, 7, 7),
            (3, 10, 10),
            (10, 3, 10),
            (u128::MAX, 0, u128::MAX),
            (0, u128::MAX, u128::MAX),
            (u128::MAX - 1, u128::MAX, u128::MAX),
        ];
        for (a, b, expected) in cases {
            assert_eq!(max_u128(a, b), expected, "max_u128({a}, {b})");
        }
        assert_eq!(max_u128(u128::MAX, u128::MAX - 1), u128::MAX);
        assert_eq!(max_u128(u128::MAX, u128::MAX), u128::MAX);
    }

    #[test]
    fn peak_finds_the_maximum_at_every_stage() {
        for position in 0..5 {
            let mut stages = [11_u128, 13, 17, 19, 23];
            stages[position] = 1_000;
            assert_eq!(
                ledger(stages).peak(),
                1_000,
                "maximum at stage index {position}"
            );
            // Every other stage is below the maximum and nonzero.
            let mut ascending = [1_u128, 2, 3, 4, 5];
            ascending[position] = 6;
            assert_eq!(ledger(ascending).peak(), 6, "maximum at {position}");
        }
    }

    #[test]
    fn peak_handles_zeros_ties_and_large_values() {
        assert_eq!(ledger([0; 5]).peak(), 0);
        assert_eq!(IntRankedLedger::default().peak(), 0);
        assert_eq!(ledger([9, 9, 9, 9, 9]).peak(), 9);
        assert_eq!(ledger([2, 9, 3, 9, 4]).peak(), 9);
        assert_eq!(ledger([9, 2, 9, 3, 9]).peak(), 9);
        assert_eq!(ledger([5, 4, 3, 2, 1]).peak(), 5);
        assert_eq!(ledger([1, 2, 3, 4, 5]).peak(), 5);

        let big = u128::MAX;
        for position in 0..5 {
            let mut stages = [big - 5, big - 4, big - 3, big - 2, big - 1];
            stages[position] = big;
            assert_eq!(ledger(stages).peak(), big, "u128::MAX at {position}");
            let mut near = [u128::from(u64::MAX); 5];
            near[position] = u128::from(u64::MAX) + 1;
            assert_eq!(ledger(near).peak(), u128::from(u64::MAX) + 1);
        }
        assert_eq!(ledger([big, big, big, big, big]).peak(), big);
        assert_eq!(ledger([big, 0, 0, 0, 0]).peak(), big);
        assert_eq!(ledger([0, 0, 0, 0, big]).peak(), big);
    }

    #[test]
    fn peak_is_usable_in_const_context() {
        const PEAK: u128 = ledger([4, 40, 400, 40, 4]).peak();
        assert_eq!(PEAK, 400);
    }
}
