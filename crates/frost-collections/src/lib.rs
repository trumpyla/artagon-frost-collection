#![doc = include_str!("../README.md")]
//!
//! # Facade modules
//!
//! Import [`prelude`] for common collection, read, freeze, and profile APIs.
//! Enable `domain` for domains and regions, `int-set` for encoded collections,
//! and `interval` for interval sets, maps, and trees. `std` adds live concurrent
//! traits, and `arc-swap-1` adds atomic snapshot publication. Stored parallel
//! iterators are at `frost::adapters::rayon` with `rayon-1`.
//!
//! The [examples](#examples-and-verification) show profiles, overlapping
//! intervals, snapshots, and the versioned backends.
//!
//! # Profile and family selection crossover guide
//!
//! Choose the query semantics first. The sizes, latencies and hit rates below
//! are observations or hypotheses from the single-host aarch64 lab. Cold-cache
//! crossovers on a second architecture remain `[spike-required]`.
//!
//! | Workload | Select | Evidence or decision point |
//! |---|---|---|
//! | Ordered keys and range scans | `Stored` sets and maps | Sorted storage adds no index and supports borrowed ranges. Start here up to about 16k keys. Consider `AdaptiveOrdered` for mutable collections up to 32 keys. |
//! | Unordered point lookups, 50–100% hits | `Hashed` when table slack fits | The standard hash map baseline measured 6.76–13.62 ns. Direct facade timing remains provisional. |
//! | Dense or clustered integers | `Encoded` with dense, chunked or sorted storage | Dense batches at 0% hits measured 7.34–8.29× faster in the lab comparison. Chunked storage used 2.18 bits/key on the 1M bimodal fixture. |
//! | Monotone IDs with a tight memory budget | `EliasFano` for predecessor, successor and rank/select. Use `FrozenRankSelectBitSet` for bit positions. | At 16k keys and above, test the cache crossover. The lab measured 6.54–10.50 bits/key, but scalar membership in cache took 33 ns versus 19 ns for sorted keys. |
//! | Strings or bytes with shared prefixes | `Prefix` for longest-prefix reads and prefix counts, especially from 256 keys up | On 8k hierarchical URNs the trie used 47% of the memory of sorted strings. Membership at 50% hits was 3.38× as fast. Consider `fst-0_4` for automata. |
//! | Static registries from about 4k keys | Exact `Mphf` set or map for arbitrary queries. For known members use `mphf::FrozenStaticFunc`. | At 100k keys, the lab index used 3.36 bits/key. The keyless function discards keys and can return a stored value for a nonmember. |
//! | Overlapping IP routes | `FrozenLpmMap` for the hierarchy, or compile it to an interval map for point routing | On 10k IPv4 rules lookup took 72.37 ns with the hierarchy and 27.97 ns after compilation. |
//! | Ranges, time windows and regions | `Intervals` for disjoint sets and maps, `FrozenIntervalTree` for overlapping entries | Discrete cuts use no side bits. The tree retains overlapping entries for stabbing and relation queries. |
//! | Negative-heavy membership queries | Use `MayContain` for approximate answers or `Prefiltered` for exact answers. | Try `FrozenXor8` below 4k keys, binary fuse at 4k and above, and blocked Bloom for cold or streaming queries. At 100k keys the lab prefilter was 3.67× as fast as the exact set alone at 0% hits and 0.84× at 50% hits. The proposed L2 crossover below 30–40% hits is `[spike-required]`. |
//!
//! For adversarial input, use a secret deployment seed and confirm every
//! positive against exact storage before making an authorization decision.
//!
//! # Internal packages
//!
//! Depend on `frost-collections` only. The facade explicitly re-exports supported
//! items from internal packages. Their workspace interface stays private:
//!
//! ```compile_fail,E0432
//! use frost::__private;
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// The facade holds no algorithm. It names every re-export explicitly and never
// exposes `frost_core::__private` or any workspace seal.

pub use frost_core::{read, write};

/// Shared core policy vocabulary (`OptimizeFor`, `MemoryBudget`, `TargetFpr`,
/// `Eligibility`, `PolicyReason`, `Availability`, `Candidate`, and
/// `SelectionReceipt`) for adaptive builders and planning receipts.
pub mod policy {
    pub use frost_core::policy::{
        Availability, Candidate, Eligibility, InvalidTargetFpr, MemoryBudget, OptimizeFor,
        PolicyReason, SelectionExplain, SelectionReceipt, TargetFpr,
    };
}

/// Open algebraic traits (`Semigroup`, `Monoid`, `Band`, `FibredSemigroup`,
/// `FibredBand`, `LinearSketch`, `ParamMismatch`) and canonical combinators
/// (`Sum`, `CheckedSum`, `Min`, `Max`, `BitOr`, `BitAnd`, `BitXor`, `First`,
/// `Last`) shared by range folds and mergeable sketches.
pub mod algebra {
    pub use frost_core::algebra::{
        Band, BitAnd, BitOr, BitXor, CheckedSum, FibredBand, FibredSemigroup, First, Last,
        LinearSketch, Max, Min, Monoid, ParamMismatch, Semigroup, Sum,
    };
}

/// Borrowed set algebra views (`SetView`, `SetSource`, `view`), lazy
/// consuming stored set iterators (`alloc`), and iterative non-recursive
/// `PreparedSetExpr` evaluation (`alloc`).
pub mod set {
    pub use frost_core::set_view::{
        CountBounds, CountOverflow, Difference, DifferenceIter, Intersection, IntersectionIter,
        Leaf, NodeBounds, NodeContains, NodeItem, SetNode, SetSource, SetView, SetViewIter,
        SortedSetSource, SymmetricDifference, SymmetricDifferenceIter, Union, UnionIter, view,
    };
    #[cfg(feature = "alloc")]
    pub use frost_core::set_view::{
        DEFAULT_MAX_LEAVES, DEFAULT_MAX_NODES, NodeId, PrepareNode, PreparedExprError,
        PreparedExprLimits, PreparedSetExpr, PreparedSetExprBuilder, PreparedSetExprIter,
    };
    #[cfg(feature = "alloc")]
    pub use frost_stored::set_view::{
        IntoSetDifference, IntoSetIntersection, IntoSetSymmetricDifference, IntoSetUnion,
    };
}

/// Borrowed sequence algebra views (`SeqView`, `SeqSource`, `seq_view`,
/// `empty_seq`) with lazy concatenation, slicing, reversal, zipping, and
/// left-biased stable merge (`ADR-0022`).
///
/// Core views over slices and arrays are available without `alloc`; enabling
/// `alloc` adds `SeqViewMaterializeExt` and stored-family [`seq::SeqSource`]
/// implementations.
pub mod seq {
    pub use frost_core::seq_view::{
        Concat, Empty, Leaf, Reverse, SeqNode, SeqNodeLen, SeqSource, SeqView, SeqViewIter, Slice,
        SliceIter, SliceOutOfBounds, StableMerge, StableMergeIter, Zip, ZipExact, ZipIter,
        empty_seq, seq_view,
    };
    #[cfg(feature = "alloc")]
    pub use frost_stored::seq_view::SeqViewMaterializeExt;
}

/// Borrowed map views (`MapView`, `MapSource`, `map_view`), three-way
/// alignment (`Aligned`), and fused lazy joins and key restrictions
/// (`ADR-0022`, `ADR-0027`).
pub mod map {
    pub use frost_core::map_view::{
        AlignWith, Aligned, FullJoin, InnerJoin, KeyDifference, KeyIntersection, LeftJoin,
        MapEntries, MapSource, MapView, TryAlignWith, map_view,
    };
}

/// Computed-set execution substrate (`Knowledge`, `SetFacts`, `PairRelation`,
/// `KnownSetView`, `ContextBound`, and under `alloc`, `DeltaOverlay` and
/// audited `REWRITE-*` simplification plans) under `ADR-0014` and `ADR-0026`.
pub mod computed {
    pub use frost_core::computed::{
        BoundedSymmetricDifference, BoundedUnboundedDifference, Completeness, ContextBound,
        ContextMismatch, EmptySet, ExactUpper, InvalidKnowledgeBounds, Knowledge, KnownExactIter,
        KnownSetView, PairRelation, SetFacts, Unbounded, empty_known_view, empty_view,
    };
    #[cfg(feature = "alloc")]
    pub use frost_stored::computed::{
        ComputedPlanBuilder, ComputedSetPlan, ComputedSetPlanIter, DeltaError, DeltaOverlay,
        DeltaOverlayIter, DeltaOverlayUnorderedIter, ObservationProfile, PlanNodeId,
        REWRITE_CONTRACTS, RewriteContract, RewriteReceipt, RewriteRule, SetEvent, SimplifiedView,
        SimplifiedViewIter, simplify_difference, simplify_intersection,
        simplify_symmetric_difference, simplify_union,
    };
}

/// Freeze plans (`Retain`, `Shrink`, `ExactLen<N>`, and under `alloc`,
/// `Compact` and `Sorted`) and conversion traits.
pub mod plan {
    pub use frost_core::plan::{
        DuplicateElement, DuplicateKey, ExactLen, FreezeWith, LengthMismatch, NotSortedUnique,
        Rejected, Retain, SealExt, Shrink, TryFreezePlan, TryFreezeWith,
    };
    #[cfg(feature = "alloc")]
    pub use frost_stored::plan::{Compact, CompactExt, Sorted};
}

/// Strict Serde decoding, Rayon iterators for stored collections, and adapters
/// for third-party collection backends, each under its versioned feature.
/// The `rayon` module here exposes Frost iterator types. `frost::backend::rayon`
/// exposes the versioned Rayon dependency.
pub mod adapters {
    #[cfg(feature = "serde-1")]
    pub use frost_core::adapters::serde;
    #[cfg(feature = "rayon-1")]
    pub use frost_stored::adapters::rayon;

    #[cfg(any(
        feature = "arrayvec-0_7",
        feature = "phf-0_14",
        feature = "hashbrown-0_17",
        feature = "indexmap-2",
        feature = "smallvec-1",
        feature = "fixedbitset-0_5",
        feature = "slotmap-1",
        feature = "imbl-7",
        feature = "rpds-1",
        feature = "roaring-0_12",
        feature = "fst-0_4",
    ))]
    pub use frost_adapters::{Adapter, AdapterRef};

    #[cfg(any(feature = "rapidhash-4", feature = "foldhash-0_2"))]
    pub use frost_adapters::hashers;
    #[cfg(feature = "arrayvec-0_7")]
    pub use frost_adapters::{ArrayStringAdapter, ArrayVecAdapter, ArrayVecFrozenExt};
    #[cfg(feature = "slotmap-1")]
    pub use frost_adapters::{
        DenseSlotMapAdapter, SecondaryMapAdapter, SlotMapAdapter, SlotMapFrozenExt,
    };
    #[cfg(feature = "fixedbitset-0_5")]
    pub use frost_adapters::{FixedBitSetAdapter, FixedBitSetOps, FixedBitSetValues};
    #[cfg(feature = "foldhash-0_2")]
    pub use frost_adapters::{
        FoldBuildHasher, FoldHasher, FoldQualityBuildHasher, FoldQualityHasher,
    };
    #[cfg(feature = "fst-0_4")]
    pub use frost_adapters::{FstFrozenExt, FstMap, FstSet};
    #[cfg(feature = "hashbrown-0_17")]
    pub use frost_adapters::{HashbrownMap, HashbrownSet};
    #[cfg(feature = "imbl-7")]
    pub use frost_adapters::{ImblMap, ImblOrdMap, ImblOrdSet, ImblSet, ImblVector};
    #[cfg(feature = "indexmap-2")]
    pub use frost_adapters::{IndexMapAdapter, IndexSetAdapter, IndexSetFrozenExt};
    #[cfg(feature = "phf-0_14")]
    pub use frost_adapters::{PhfMap, PhfOrderedMap, PhfOrderedSet, PhfSet};
    #[cfg(feature = "rapidhash-4")]
    pub use frost_adapters::{
        RapidBuildHasher, RapidHasher, RapidQualityBuildHasher, RapidQualityHasher,
    };
    #[cfg(feature = "roaring-0_12")]
    pub use frost_adapters::{RoaringBitmapAdapter, RoaringSetOps, RoaringTreemapAdapter};
    #[cfg(feature = "rpds-1")]
    pub use frost_adapters::{RpdsHashMap, RpdsHashSet, RpdsOrdMap, RpdsOrdSet, RpdsVector};
    #[cfg(feature = "smallvec-1")]
    pub use frost_adapters::{SmallVecAdapter, SmallVecFrozenExt};
}

/// Option A profiles: sealed profile traits, profile markers, and family
/// aliases that project a marker and a key type to a concrete engine.
///
/// `FrozenSet<K>` (with `alloc`) is `FrozenSet<K, Stored>`, the concrete
/// `FrozenOrderedSet<K>`, in every feature combination. Specialized markers
/// select other engines. `Hashed<S>` (`std`) uses hash lookup. `Intervals`
/// (`interval`) supplies disjoint interval sets and maps, including mutable forms.
/// `Encoded` (`int-set`) implements [`profile::SetProfile`], [`profile::MapProfile`],
/// [`profile::BagProfile`], [`profile::MultimapProfile`] and [`profile::BimapSideProfile`]
/// for integer-coded keys.
///
/// The profile traits are sealed. A crate that depends on `frost` cannot
/// implement them, and the hidden workspace interface is unreachable:
///
/// ```compile_fail,E0433
/// let _ = frost::profile::__private::sealed::SetProfile;
/// ```
#[cfg_attr(
    all(feature = "alloc", feature = "int-set"),
    doc = r"
Frozen-only profiles have no mutable engine; build them with a fallible
freeze plan instead:

```compile_fail,E0277
use frost::profile::{Encoded, MutableSet};
let _: Option<MutableSet<u32, Encoded>> = None;
```

```compile_fail,E0277
use frost::profile::{Encoded, MutableMap};
let _: Option<MutableMap<u32, String, Encoded>> = None;
```

A facade-only crate cannot forge a profile impl for an upstream marker:

```compile_fail,E0277
use frost::profile::{Encoded, SetProfile};
struct Local;
impl SetProfile<Local> for Encoded {
    type Frozen = ();
}
```
"
)]
#[cfg_attr(
    feature = "std",
    doc = r"
Markers whose impls cover every key, such as `Stored` and `Hashed<S>`,
reject a forged impl as a conflicting implementation:

```compile_fail,E0119
use frost::profile::{Hashed, SetProfile};
struct Local;
struct LocalS;
impl SetProfile<Local> for Hashed<LocalS> {
    type Frozen = ();
}
```
"
)]
pub mod profile {
    #[cfg(feature = "mphf")]
    pub use crate::mphf::Mphf;
    #[cfg(feature = "prefix")]
    pub use crate::prefix::Prefix;
    #[cfg(feature = "succinct")]
    pub use crate::succinct::EliasFano;
    pub use frost_core::profile::{
        BagProfile, BimapSideProfile, FrozenMapEngine, FrozenSetEngine, MapProfile,
        MultimapProfile, MutableBagProfile, MutableMapProfile, MutableMultimapProfile,
        MutableSetProfile, SeqProfile, SetProfile,
    };
    #[cfg(feature = "int-set")]
    pub use frost_integer::integer::Encoded;
    #[cfg(feature = "interval")]
    pub use frost_interval::Intervals;
    #[cfg(feature = "std")]
    pub use frost_stored::profile::{AdaptiveHashProfile, Hashed};
    #[cfg(feature = "alloc")]
    pub use frost_stored::profile::{
        AdaptiveOrderedProfile, FrozenBag, FrozenBimap, FrozenList, FrozenMap, FrozenMultimap,
        FrozenSet, FrozenSetMultimap, Inline, MutableBag, MutableList, MutableMap, MutableMultimap,
        MutableSet, MutableSetMultimap, Stored,
    };
}

/// Frozen bimaps composed from two independently chosen sides.
///
/// The side construction protocols and the raw side constructors are
/// internal; only the engine, its views, and its errors are public:
///
/// ```compile_fail,E0433
/// let _ = frost::bimap::__private::sealed::BimapSideBuild;
/// ```
///
/// ```compile_fail,E0433
/// let _ = frost::bimap::__private::from_sides::<(), ()>;
/// ```
pub mod bimap {
    pub use frost_core::bimap::{
        BimapEngine, BimapError, BimapSet, BimapSide, Pairs, SidePlanCause, SidePlanError,
    };
}

#[cfg(not(feature = "alloc"))]
pub use frost_core::iter;
#[cfg(feature = "alloc")]
pub use frost_stored::{adaptive, iter, mutable};

/// Family types: stable semantic names with a hidden representation and a
/// crate-defined contract (duplicate policy, equality, order), in
/// mutable/frozen pairs.
///
/// Every name is re-exported explicitly. The bimap side protocols are
/// imported here privately, so naming them through this module fails with
/// `E0603` rather than reaching a workspace seal:
///
/// ```compile_fail,E0603
/// use frost::family::BimapSideBuild;
/// ```
///
/// ```compile_fail,E0603
/// use frost::family::BorrowedBimapSide;
/// ```
#[cfg(feature = "alloc")]
pub mod family {
    // Private imports: they make `frost::family::{BimapSideBuild,
    // BorrowedBimapSide}` resolve to a private item (`E0603`) instead of a
    // public seal-protected protocol.
    #[allow(unused_imports)]
    use frost_core::bimap::{BimapSideBuild, BorrowedBimapSide};

    pub use frost_stored::family::bimap::{BimapThaw, MutableOrderedBimap, OrderedBimapSide};
    #[cfg(feature = "std")]
    pub use frost_stored::family::bimap::{HashedBimapSide, MutableHashBimap};
    pub use frost_stored::family::{
        BagCountOverflow, BagFibers, ClosureError, ClosureStop, DuplicateElement, DuplicateKey,
        FrozenOrderedBag, FrozenOrderedBagMultimap, FrozenOrderedMap, FrozenOrderedMultimap,
        FrozenOrderedSet, FrozenOrderedSetMultimap, FrozenVec, MutableBagFiber, MutableOrderedBag,
        MutableOrderedBagMultimap, MutableOrderedBagMultimapIter, MutableOrderedMap,
        MutableOrderedMultimap, MutableOrderedSet, MutableOrderedSetMultimap, MutableVec,
        NotSortedUnique, OrderedBagMultimapIter, RejectedCounts,
    };
    #[cfg(feature = "std")]
    pub use frost_stored::family::{
        FrozenHashBag, FrozenHashBagMultimap, FrozenHashMap, FrozenHashMultimap, FrozenHashSet,
        FrozenHashSetMultimap, HashBagMultimapIter, MutableHashBag, MutableHashBagMultimap,
        MutableHashBagMultimapIter, MutableHashMap, MutableHashMultimap, MutableHashSet,
        MutableHashSetMultimap,
    };
    pub use frost_stored::family::{bag, bag_multimap, bimap, multimap, ordered, sets, vec};
    #[cfg(feature = "std")]
    pub use frost_stored::family::{hash_map, hash_set};

    #[cfg(feature = "lpm")]
    pub use crate::lpm::{FrozenLpmMap, FrozenLpmSet};
    #[cfg(feature = "mphf")]
    pub use crate::mphf::{FrozenMphfMap, FrozenMphfSet, MphfBimapSide};
    #[cfg(feature = "prefix")]
    pub use crate::prefix::{FrozenPrefixMap, FrozenPrefixSet, PrefixBimapSide};
    #[cfg(feature = "succinct")]
    pub use crate::succinct::{
        EliasFanoBimapSide, FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet,
    };
}

/// Live concurrent map and set capabilities (`std`) and immutable snapshot
/// publication (`arc-swap-1`).
#[cfg(feature = "std")]
#[cfg_attr(
    feature = "arc-swap-1",
    doc = r"
Mutable families and profiles must be frozen before snapshot publication:

```compile_fail,E0277
use frost::concurrent::SnapshotStore;
use frost::family::MutableVec;
let _store = SnapshotStore::new(MutableVec::<u8>::new());
```

```compile_fail,E0277
use frost::concurrent::SnapshotStore;
use frost::adaptive::InlineVec;
let _store = SnapshotStore::new(InlineVec::<u8, 4>::new());
```

```compile_fail,E0277
use frost::concurrent::SnapshotStore;
use frost::adaptive::AdaptiveHashMap;
let _store = SnapshotStore::new(AdaptiveHashMap::<u8, u8>::new());
```

```compile_fail,E0277
use frost::concurrent::SnapshotStore;
use frost::adaptive::AdaptiveOrderedMap;
let _store = SnapshotStore::new(AdaptiveOrderedMap::<u8, u8>::new());
```
"
)]
pub mod concurrent {
    pub use frost_concurrent::concurrent::{
        ConcurrentLookup, ConcurrentSetLookup, ConcurrentUpdate, LiveElementType, LiveMapTypes,
    };
    #[cfg(feature = "arc-swap-1")]
    pub use frost_concurrent::concurrent::{SnapshotGuard, SnapshotStore, SnapshotValue};
}

/// Integer-encoded collections with ranked key storage. The map, bag, multimap,
/// set multimap and bimap side are available with `int-set` alone through
/// this module, alongside [`integer::IntRankedKeys`], [`integer::IntRankedPolicy`]
/// and [`integer::IntBagBuildError`].
#[cfg(feature = "int-set")]
pub mod integer {
    pub use frost_integer::integer::{
        BagCountOverflow, Encoded, EncodedBimapSide, EncodedValues, FrozenIntBag, FrozenIntMap,
        FrozenIntMultimap, FrozenIntSet, FrozenIntSetMultimap, IntBagBuildError, IntBagCountRepr,
        IntBagIter, IntFibers, IntKey, IntMapIter, IntRankRepr, IntRankedKeys, IntRankedLayout,
        IntRankedLedger, IntRankedPolicy, IntRankedPrice, IntRankedPrices, IntSetBackend,
        IntSetCardinalityBounds, IntSetError, IntSetExpr, IntSetExprIter, IntSetIter, IntSetLimits,
        IntSetPolicy, IntSetRepr, IntSetStatistics, IntWord,
    };
}

/// Structural-sharing persistent integer sets (`PersistentIntSet`) with `O(1)`
/// root cloning, copy-on-write point updates, and transactional limits.
#[cfg(feature = "persistent-int-set")]
pub mod persistent {
    pub use frost_integer::persistent::{
        DEFAULT_MAX_CHUNKS, DEFAULT_MAX_PAYLOAD_BYTES, PersistentEncodedValues, PersistentIntSet,
        PersistentIntSetError, PersistentIntSetIter, PersistentIntSetLimits, PersistentIntSetStats,
    };
}

/// Exact frozen prefix tries over byte-string and UTF-8 keys.
///
/// Internal macro support stays hidden from facade dependents:
///
/// ```compile_fail,E0433
/// # #[cfg(feature = "prefix")]
/// # {
/// let _ = core::any::type_name::<frost::prefix::__private::String>();
/// # }
/// # #[cfg(not(feature = "prefix"))]
/// # {
/// #   let _ = nonexistent_mod::Item;
/// # }
/// ```
///
/// Newtypes created through [`prefix::newtype_prefix_key!`] work directly through the
/// facade without exposing internal paths:
///
/// ```
/// # #[cfg(feature = "prefix")]
/// # {
/// use frost::prefix::{FrozenPrefixSet, newtype_prefix_key};
///
/// #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// struct Urn(String);
/// newtype_prefix_key!(Urn(String));
///
/// let set: FrozenPrefixSet<Urn> = [Urn(String::from("urn:a:b")), Urn(String::from("urn:a"))]
///     .into_iter()
///     .collect();
/// assert!(set.contains("urn:a"));
/// assert_eq!(set.longest_prefix("urn:a:c"), Some("urn:a"));
/// # }
/// ```
#[cfg(feature = "prefix")]
pub mod prefix {
    pub use frost_trie::{
        CommonPrefixEntries, CommonPrefixes, FrozenPrefixMap, FrozenPrefixSet, Iter, Keys, Prefix,
        PrefixBimapSide, PrefixBuildError, PrefixBytes, PrefixKey, PrefixQuery, newtype_prefix_key,
    };
}

/// Exact frozen maps and sets backed by a runtime-constructed minimal perfect
/// hash index.
/// [`FrozenStaticFunc`](crate::mphf::FrozenStaticFunc) uses the same index for known-member
/// evaluation. Use an exact map when callers need to distinguish absent keys.
///
/// Internal bimap build-plan types stay unexported from the facade:
///
/// ```compile_fail,E0432
/// # #[cfg(feature = "mphf")]
/// # {
/// use frost::mphf::MphfPlan;
/// # }
/// # #[cfg(not(feature = "mphf"))]
/// # {
/// #   use nonexistent_mod::Item;
/// # }
/// ```
#[cfg(feature = "mphf")]
pub mod mphf {
    pub use frost_mphf::{
        DEFAULT_MAX_PILOT, DEFAULT_MAX_RETRIES, DEFAULT_SEED, FrozenMphfMap, FrozenMphfSet,
        FrozenStaticFunc, Mphf, MphfBimapSide, MphfError, MphfIndex, MphfPolicy,
    };
}

/// Monotone `EliasFano` collections and standalone rank/select bit sets.
#[cfg(feature = "succinct")]
pub mod succinct {
    pub use frost_integer::succinct::{
        CapacityExceeded, EliasFano, EliasFanoBimapSide, EliasFanoError, FrozenEliasFanoMap,
        FrozenEliasFanoSet, FrozenRankSelectBitSet, Iter, ProbeCounts, RankSelectLayout, Values,
    };
}

/// Canonical network prefixes and longest-prefix matching tables.
#[cfg(feature = "lpm")]
pub mod lpm {
    pub use frost_interval::lpm::{
        BatchLpm, BitNet, BitPrefix, BitWord, FrozenLpmMap, FrozenLpmSet, Ipv4Net, Ipv6Net,
        LpmBuildError, LpmPolicy, PrefixError,
    };
}

/// Frozen approximate membership filters, construction policies, and verified
/// prefiltering wrappers.
/// Probe through [`MayContain`](crate::read::MayContain). A definite negative
/// skips lookup. [`Prefiltered`](crate::filter::Prefiltered) confirms positives against
/// the verified exact snapshot, including on borrowed queries.
#[cfg(feature = "filter")]
pub mod filter {
    pub use frost_filter::{
        BlockedBloomConfig, FilterError, FilterPolicy, FrozenBinaryFuse8, FrozenBinaryFuse16,
        FrozenBlockedBloom, FrozenXor8, FrozenXor16, PrefilterError, Prefiltered,
    };
}

/// Value domains, order-preserving word codecs, canonical cuts, intervals,
/// Allen interval algebra, borrowed ranges, and temporal domains. This facade
/// path is the supported entry point; internal macro support stays hidden:
///
/// ```compile_fail,E0433
/// # #[cfg(feature = "domain")]
/// # {
/// let _ = core::any::type_name::<frost::domain::__private::True>();
/// # }
/// # #[cfg(not(feature = "domain"))]
/// # {
/// #   let _ = nonexistent_mod::Item;
/// # }
/// ```
#[cfg(feature = "domain")]
pub mod domain {
    #[cfg(feature = "std")]
    pub use frost_domain::EpochNanosError;
    pub use frost_domain::{
        Above64, AffineDomain, Below64, BooleanRegion, BoundedCardinality, BoundedDomain,
        BoundedLattice, ByBounds, ByEndpointBounds, CardClass, Continuum, Convex, CoverPreserving,
        Covered, CoveredDomain, Cut, CyclicDomain, CyclicInterval, Dense, DenseDomain, Density,
        DensityFor, Discrete, DiscreteDomain, Domain, DomainEndpoint, DomainQuery, EpochNanos,
        Exact64, Extensional, ExtensionalDomain, FiniteDomain, FiniteSet, FullU128, Greatest,
        HasCover, IntWord, Interval, IntervalKey, IntoInterval, Lattice, LatticeInterval, Least,
        Lex, LowerBounded, LowerEnd, MAX_DURATION_NANOS, MachineWord, NanError, NoGreatest,
        NoLeast, NotNanF32, NotNanF64, OrderedDomain, OrderedDomainExt, OrderedEndpoint,
        OrderedRange, OutOfRange, OutOfUniverse, Pieces, PiecesIter, Poset, PrefixDomain,
        ProductCardSpec, ProductRankSpec, ProductRegion, ProductTable, QueryRange, Ranked, Region,
        Relation, RelationSet, RelationSetIter, ScopeCarrier, ScopeId, ScopeMismatch, Scoped,
        Singleton, UpperBounded, UpperEnd, WordCodec, allen, bounded_domain, by_bounds,
        by_endpoint_bounds, cut, duration_from_u128_nanos, float, identity_encoding, interval, lex,
        macros, newtype_codec, newtype_domain, query, region, scoped, temporal, traits,
    };
    // `interval`, `int-set`, `succinct`, `persistent-int-set`, and `lpm` enable
    // `frost-domain/alloc` too, so these sets exist in every build that has
    // `frost::region::{DownSet, UpSet}`.
    #[cfg(any(
        feature = "alloc",
        feature = "interval",
        feature = "int-set",
        feature = "succinct",
        feature = "persistent-int-set",
        feature = "lpm",
    ))]
    pub use frost_domain::{DownSet, UpSet};
}

/// Value domains with order-preserving encodings, and interval sets and maps
/// over them. Overlapping records use [`interval::FrozenIntervalTree`] and
/// [`interval::IntervalTree`]. Queries yield [`interval::TreeEntryRef`] through
/// [`interval::TreeMatches`], with [`interval::EntryId`] identifying each record.
/// Checked builds expose [`interval::TreeLimits`], [`interval::TreeError`],
/// and [`interval::TreeRejection`].
#[cfg(feature = "interval")]
pub mod interval {
    #[cfg(feature = "std")]
    pub use crate::domain::EpochNanosError;
    pub use crate::domain::{
        Above64, AffineDomain, Below64, BoundedCardinality, BoundedDomain, BoundedLattice,
        ByBounds, ByEndpointBounds, CardClass, Continuum, CoverPreserving, Covered, CoveredDomain,
        Cut, CyclicDomain, Dense, DenseDomain, Density, DensityFor, Discrete, DiscreteDomain,
        Domain, DomainEndpoint, DomainQuery, EpochNanos, Exact64, Extensional, ExtensionalDomain,
        FiniteDomain, FullU128, Greatest, HasCover, IntWord, Interval, IntervalKey, IntoInterval,
        Lattice, Least, Lex, LowerBounded, LowerEnd, MAX_DURATION_NANOS, MachineWord, NanError,
        NoGreatest, NoLeast, NotNanF32, NotNanF64, OrderedDomain, OrderedDomainExt,
        OrderedEndpoint, OrderedRange, OutOfRange, OutOfUniverse, Pieces, PiecesIter, Poset,
        PrefixDomain, ProductCardSpec, ProductRankSpec, ProductTable, QueryRange, Ranked, Relation,
        RelationSet, RelationSetIter, ScopeCarrier, ScopeId, ScopeMismatch, Scoped, Singleton,
        UpperBounded, UpperEnd, WordCodec, allen, bounded_domain, by_bounds, by_endpoint_bounds,
        cut, duration_from_u128_nanos, float, identity_encoding, interval, lex, macros,
        newtype_codec, newtype_domain, query, scoped, temporal,
    };
    pub use frost_interval::{
        BooleanRegion, Convex, CyclicInterval, CyclicIntervalExt, CyclicSet, DisjointError,
        DownSet, EntryId, FiniteSet, FrozenIntervalMap, FrozenIntervalSet, FrozenIntervalTree,
        IntervalMap, IntervalSet, IntervalTree, Intervals, LatticeInterval, Overlap, ProductFiber,
        ProductRegion, ProductSet, RawIntervalMap, Region, ScopedIntervalExt, TreeEntryRef,
        TreeError, TreeLimits, TreeMatches, TreeRejection, Universe, UpSet, domain, interval_map,
        interval_set, map, overlap_tree, profile, region, set,
    };
    #[cfg(feature = "int-set")]
    pub use frost_interval::{IntBridgeError, IntBridgePolicy, bridge};

    /// Temporal backends selected by the corresponding versioned feature.
    pub mod backend {
        #[cfg(feature = "jiff-0_2")]
        pub use crate::backend::jiff;
        #[cfg(feature = "time-0_3")]
        pub use crate::backend::time;
    }
}

/// Region algebra traits and carriers: domain regions from `frost-domain`, and
/// under `interval`, cyclic sets, product sets, and runtime universes.
#[cfg(feature = "domain")]
pub mod region {
    pub use frost_domain::region::{
        BooleanRegion, Convex, CyclicInterval, FiniteSet, LatticeInterval, ProductRegion, Region,
    };
    #[cfg(any(
        feature = "alloc",
        feature = "interval",
        feature = "int-set",
        feature = "succinct",
        feature = "persistent-int-set",
        feature = "lpm",
    ))]
    pub use frost_domain::region::{DownSet, UpSet};
    pub use frost_domain::{OutOfUniverse, ScopeCarrier, ScopeId, Scoped};
    #[cfg(feature = "interval")]
    pub use frost_interval::region::{
        CyclicIntervalExt, CyclicSet, ProductFiber, ProductSet, ScopedIntervalExt, Universe,
    };
}

pub use frost_core::BagCountOverflow;
pub use frost_core::{
    DuplicateElement, DuplicateKey, Eligible, ExactLen, FreezeWith, Frozen, LengthMismatch,
    NotSortedUnique, Rejected, Retain, SealExt, Shrink, SnapshotBimapSide, SnapshotValue,
    TryFreezePlan, TryFreezeWith,
};
#[cfg(feature = "alloc")]
pub use frost_stored::profile::{
    FrozenBag, FrozenBimap, FrozenList, FrozenMap, FrozenMultimap, FrozenSet, FrozenSetMultimap,
    MutableBag, MutableList, MutableMap, MutableMultimap, MutableSet, MutableSetMultimap, Stored,
};
#[cfg(feature = "alloc")]
pub use frost_stored::{Compact, CompactExt, Sorted};

/// Public backend and framework dependencies, gated by versioned features.
///
/// Use these re-exports to ensure that the native collection and its Frost
/// adapter use the same dependency version. `roaring` is exposed here strictly
/// under `roaring-0_12` (never under `int-set`).
pub mod backend {
    #[cfg(feature = "arbitrary-1")]
    pub use frost_core::backend::arbitrary;
    #[cfg(feature = "borsh-1")]
    pub use frost_core::backend::borsh;
    #[cfg(feature = "rayon-1")]
    pub use frost_core::backend::rayon;
    #[cfg(feature = "schemars-1")]
    pub use frost_core::backend::schemars;
    #[cfg(feature = "serde-1")]
    pub use frost_core::backend::serde;

    #[cfg(feature = "arrayvec-0_7")]
    pub use frost_adapters::backend::arrayvec;
    #[cfg(feature = "fst-0_4")]
    pub use frost_adapters::backend::fst;
    #[cfg(feature = "hashbrown-0_17")]
    pub use frost_adapters::backend::hashbrown;
    #[cfg(feature = "imbl-7")]
    pub use frost_adapters::backend::imbl;
    #[cfg(feature = "indexmap-2")]
    pub use frost_adapters::backend::indexmap;
    #[cfg(feature = "phf-0_14")]
    pub use frost_adapters::backend::phf;
    #[cfg(feature = "roaring-0_12")]
    pub use frost_adapters::backend::roaring;
    #[cfg(feature = "rpds-1")]
    pub use frost_adapters::backend::rpds;
    #[cfg(feature = "slotmap-1")]
    pub use frost_adapters::backend::slotmap;
    #[cfg(feature = "smallvec-1")]
    pub use frost_adapters::backend::smallvec;
    #[cfg(feature = "fixedbitset-0_5")]
    pub use frost_adapters::backend::{FixedBitSetValues, fixedbitset};

    #[cfg(feature = "arc-swap-1")]
    pub use frost_concurrent::backend::arc_swap;
    #[cfg(feature = "crossbeam-skiplist-0_1")]
    pub use frost_concurrent::backend::crossbeam_skiplist;
    #[cfg(feature = "dashmap-6")]
    pub use frost_concurrent::backend::dashmap;
    #[cfg(feature = "scc-3")]
    pub use frost_concurrent::backend::scc;

    #[cfg(feature = "jiff-0_2")]
    pub use frost_domain::backend::jiff;
    #[cfg(feature = "time-0_3")]
    pub use frost_domain::backend::time;

    #[cfg(feature = "cidr-0_3")]
    pub use frost_interval::backend::cidr;
    #[cfg(feature = "ipnet-2")]
    pub use frost_interval::backend::ipnet;
}

/// Common read and freeze traits, profile bounds, and collection types.
///
/// With `alloc`, import stored family aliases and ordered and inline families.
/// `std` adds hashed and adaptive maps and live concurrent traits.
/// `domain` adds interval construction and ordered queries.
/// `int-set` and `interval` add their concrete collections and markers
/// independently. `arc-swap-1` adds snapshot publication.
pub mod prelude {
    #[cfg(feature = "domain")]
    pub use crate::domain::{
        Domain, Interval, IntervalKey, IntoInterval, OrderedDomain, OrderedDomainExt, OrderedRange,
        Scoped, WordCodec, by_bounds, by_endpoint_bounds,
    };
    #[cfg(feature = "interval")]
    pub use crate::interval::{
        CyclicIntervalExt, CyclicSet, FrozenIntervalMap, FrozenIntervalSet, FrozenIntervalTree,
        IntervalMap, IntervalSet, IntervalTree, Intervals, ProductSet, ScopedIntervalExt, Universe,
    };
    #[cfg(feature = "alloc")]
    pub use crate::profile::AdaptiveOrderedProfile;
    #[cfg(feature = "std")]
    pub use crate::profile::{AdaptiveHashProfile, Hashed};
    pub use crate::profile::{
        BagProfile, BimapSideProfile, FrozenMapEngine, FrozenSetEngine, MapProfile,
        MultimapProfile, MutableBagProfile, MutableMapProfile, MutableMultimapProfile,
        MutableSetProfile, SeqProfile, SetProfile,
    };

    pub use frost_core::read::{
        BatchContains, BatchMultimapSliceRef, BatchValueRef, Cardinality, ContiguousSlice,
        DequeRead, ElementType, Elements, Entries, IndexOf, IndexedEntries, Len, LookupRef,
        LookupValue, MapTypes, MayContain, MultimapSliceRef, OrderedElements, OrderedEntries,
        PrefixCount, PrefixLookup, PrefixMapLookup, PriorityRead, RangeElements, RangeEntries,
        RankSelect, SetContains, SetGet, StaticFunction, TwoSlices, ValueElements, ValueRef,
    };
    pub use frost_core::{
        Eligible, ExactLen, FreezeWith, Frozen, Retain, SealExt, Shrink, SnapshotValue,
        TryFreezeWith,
    };

    #[cfg(feature = "std")]
    pub use frost_stored::adaptive::{AdaptiveFrozenHashMap, AdaptiveHash, AdaptiveHashMap};
    #[cfg(feature = "alloc")]
    pub use frost_stored::adaptive::{
        AdaptiveOrdered, AdaptiveOrderedMap, Inline, InlineFrozenVec, InlineVec,
    };
    #[cfg(feature = "alloc")]
    pub use frost_stored::family::bimap::BimapThaw;
    #[cfg(feature = "std")]
    pub use frost_stored::family::{FrozenHashMap, FrozenHashSet, MutableHashMap, MutableHashSet};
    #[cfg(feature = "alloc")]
    pub use frost_stored::family::{
        FrozenOrderedMap, FrozenOrderedSet, FrozenVec, MutableOrderedMap, MutableOrderedSet,
        MutableVec,
    };
    #[cfg(feature = "alloc")]
    pub use frost_stored::plan::{Compact, CompactExt, Sorted};
    #[cfg(feature = "alloc")]
    pub use frost_stored::profile::{
        FrozenBag, FrozenBimap, FrozenList, FrozenMap, FrozenMultimap, FrozenSet,
        FrozenSetMultimap, MutableBag, MutableList, MutableMap, MutableMultimap, MutableSet,
        MutableSetMultimap, Stored,
    };

    #[cfg(feature = "arrayvec-0_7")]
    pub use frost_adapters::ArrayVecFrozenExt;
    #[cfg(feature = "fixedbitset-0_5")]
    pub use frost_adapters::FixedBitSetOps;
    #[cfg(feature = "fst-0_4")]
    pub use frost_adapters::FstFrozenExt;
    #[cfg(feature = "indexmap-2")]
    pub use frost_adapters::IndexSetFrozenExt;
    #[cfg(feature = "roaring-0_12")]
    pub use frost_adapters::RoaringSetOps;
    #[cfg(feature = "slotmap-1")]
    pub use frost_adapters::SlotMapFrozenExt;
    #[cfg(feature = "smallvec-1")]
    pub use frost_adapters::SmallVecFrozenExt;
    #[cfg(any(
        feature = "arrayvec-0_7",
        feature = "phf-0_14",
        feature = "hashbrown-0_17",
        feature = "indexmap-2",
        feature = "smallvec-1",
        feature = "fixedbitset-0_5",
        feature = "slotmap-1",
        feature = "imbl-7",
        feature = "roaring-0_12",
        feature = "fst-0_4",
    ))]
    pub use frost_adapters::{Adapter, AdapterRef};

    #[cfg(feature = "std")]
    pub use frost_concurrent::concurrent::{
        ConcurrentLookup, ConcurrentSetLookup, ConcurrentUpdate, LiveElementType, LiveMapTypes,
    };
    #[cfg(feature = "arc-swap-1")]
    pub use frost_concurrent::concurrent::{SnapshotGuard, SnapshotStore};

    #[cfg(feature = "filter")]
    pub use crate::filter::{
        BlockedBloomConfig, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom, FrozenXor8,
        FrozenXor16, PrefilterError, Prefiltered,
    };
    #[cfg(feature = "int-set")]
    pub use crate::integer::{
        Encoded, FrozenIntBag, FrozenIntMap, FrozenIntMultimap, FrozenIntSet, FrozenIntSetMultimap,
        IntKey, IntRankedPolicy, IntSetPolicy,
    };
    #[cfg(feature = "lpm")]
    pub use crate::lpm::{
        BatchLpm, BitNet, BitPrefix, FrozenLpmMap, FrozenLpmSet, Ipv4Net, Ipv6Net,
    };
    #[cfg(feature = "mphf")]
    pub use crate::mphf::{FrozenMphfMap, FrozenMphfSet, FrozenStaticFunc, Mphf};
    #[cfg(feature = "prefix")]
    pub use crate::prefix::{FrozenPrefixMap, FrozenPrefixSet, Prefix, PrefixKey};
    #[cfg(feature = "succinct")]
    pub use crate::succinct::{
        EliasFano, FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet,
    };
}
