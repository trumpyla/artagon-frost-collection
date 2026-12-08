---
id: FROST-DOC-CONTRACT-INTERVALS
kind: contract
status: active
owner_crate: frost-interval
superseded_by: null
updated: 2026-12-08
---

# Interval collections and regions

Enable `interval` on `frost-collections` to use disjoint interval sets and maps
through `frost::interval`, and interval-backed regions through `frost::region`.
An `IntervalKey` combines `OrderedDomain` and `WordCodec`. The domain supplies
the order, endpoints, and topology. The codec supplies ordered words for
storage and queries. See [the crate standard](../../../CRATES.md) for the
workspace and feature matrix.

## Disjoint sets and maps

| Type | Meaning and ownership |
| --- | --- |
| `FrozenIntervalSet<V>` | Immutable membership over the declared domain. Stores maximal nonempty runs. |
| `IntervalSet<V>` | Mutable membership. Point and range edits update an owning boundary B+tree. |
| `FrozenIntervalMap<V, T>` | Immutable partial function from points to payloads. Adjacent runs with equal payloads coalesce. |
| `RawIntervalMap<V, T>` | Disjoint runs built with a caller-supplied equivalence. Consuming `normalize()` coalesces under `T: Eq` and produces a `FrozenIntervalMap`. |
| `IntervalMap<V, T>` | Mutable partial function. Inserting a range replaces the value on that range and preserves values outside it. |

Frozen storage uses zero-slack boundary and slot arrays sized to the canonical
result. `Discrete` and `Covered` domains store no endpoint side bits.
`Dense` and `Continuum` domains retain the endpoint side when it matters.
Equal or overlapping set spans combine and adjacent spans collapse whenever
there is no gap. Set complement uses the declared domain. Binary set operations
sweep the boundary streams. Point lookup searches encoded boundaries.

Canonical map construction uses input order to resolve overlap in
`from_entries`. The last entry wins on the overlap. Coalescing adjacent equal
segments keeps the left segment's payload, including metadata that `Eq` ignores.
`try_from_disjoint` requires `T: Eq` and accepts move-only payloads. It validates
the overlap before moving payloads. Rejection returns the original entries in
input order and a nonempty overlap interval. Custom equivalence belongs on
`RawIntervalMap` through the `*_by` constructors.

Mutable set and map updates plan comparisons, cloning, and allocation before
committing boundary changes. Displaced data drops after commit. A planning
panic preserves the old contents. A destructor panic during deferred disposal
leaves the committed structure valid. The inherent `freeze(&self)` methods
materialize new frozen storage while borrowing the mutable source. For a map,
that operation requires payload cloning.

`ExtensionalDomain` gates collection equality and set inclusion/disjointness.
`SystemTime` and `Instant` supply `Continuum` domains under `std` and support
construction and point lookup. Counting an interval set requires `Ranked` for
`checked_count()` and `BoundedCardinality` for infallible `count()`.
See [sets](../src/set.rs), [maps](../src/map.rs), and the
[mutable map tests](../tests/disjoint.rs).

## Overlapping interval trees (Phase E3)

Phase `E3` landed overlapping interval trees as concrete types in
`frost-interval` ([`src/overlap_tree.rs`](../src/overlap_tree.rs),
`overlap_tree/index.rs`, `overlap_tree/mutable.rs`), re-exported at
`frost_interval::*` and through the facade at `frost::interval::*`:

| Type | Meaning and ownership |
| --- | --- |
| `FrozenIntervalTree<V, T>` | Immutable overlapping interval index backed by parallel boxed cuts/payloads and a median-cut centered index. Implements `SnapshotValue` with ordinary `V`/`T` auto traits. |
| `IntervalTree<V, T>` | Mutable overlapping interval index backed by an owning augmented AVL arena and a sorted sparse `(EntryId, slot)` directory. Does not implement `SnapshotValue`. |
| `EntryId` | Opaque `NonZeroU64` record handle (`EntryId::get() -> u64`) with a monotone high-water mark preserved across `freeze()` and `thaw()`, including empty trees. |
| `TreeLimits` / `TreeError` / `TreeRejection<I>` | Independent caps (`max_records`, `max_nodes`, `max_offsets`, `max_id`) and typed recovery (`Rejected<I, TreeError>`) returning move-only inputs intact with zero premature drops. |
| `TreeEntryRef<'a, V, T>` / `TreeMatches<'a, V, T>` | Borrowed match handle and fixed-stack (`[u32; 64]`, depth bound `32`), zero-allocation, fused query iterator. |

- **Canonical cut queries:** `stab(&V)`, `overlapping(&Interval<V>)`,
  `contained_in(&Interval<V>)`, and `containing(&Interval<V>)` follow exact
  canonical cut inequalities (`overlapping(empty) = empty`,
  `contained_in(empty) = empty`, `containing(empty) = all`), with zero heap
  allocations or reallocations during cursor construction or traversal.
  `entries()` yields records in ascending `EntryId` order.
- **Depth sweep:** `depth() -> Vec<(Interval<V>, u32)>` groups tied open/close
  boundary cuts, emits ascending maximal nonzero-depth intervals, omits
  zero-depth gaps, and counts duplicate intervals.
- **Two-phase mutation and ownership:** Empty inserts return `Ok(None)` without
  consuming an `EntryId`. Duplicate spans receive distinct `EntryId`s and never
  coalesce. Mutable `try_insert`, `remove`, and `remove_entry` preflight
  comparisons, limits, and reservations before committing and defer payload
  disposal, so planning panics in `try_insert`/`remove`/`remove_entry` preserve
  pre-state and destructor panics leave the committed structure valid. By-value
  transitions (`freeze`, `thaw`, `try_from_entries_with_limits`) return their
  input intact on ordinary `TreeError` rejections, while panics during those
  by-value transitions consume their input safely with zero double-drops or
  leaks.
- **Formal specification and verification:** Laws `[ITREE-BAG]` through
  `[ITREE-SNAP]` are specified in
  [docs/design/algebra/interval-trees.md](../../../docs/design/algebra/interval-trees.md)
  and tested in [`tests/overlap_tree.rs`](../tests/overlap_tree.rs)
  (`T-OVERLAP_TREE-001`..`012`). Allen 13-relation algebra proofs live in
  `frost-domain` (`T-DOMAINS_AND_INTERVALS-007`, `-019`..`-022`, `T-LIB-066`,
  `T-LIB-072`, tagged `"allen"`), and the `PROBE-PACKED-06` calibration bench
  harness lives in [`benches/packed_calibration.rs`](../benches/packed_calibration.rs)
  (`B-PACKED_CALIBRATION-001`, awaiting dual-host native `T33` calibration).

## Profile projections and snapshot admission

`frost::profile::Intervals` selects disjoint sets and maps. The frozen engines
are `FrozenIntervalSet` and `FrozenIntervalMap`. Their mutable partners are
`IntervalSet` and `IntervalMap`. Under facade `alloc` the profile also works
with the `FrozenSet`, `MutableSet`, `FrozenMap`, and `MutableMap` aliases.
`Intervals` stays strictly disjoint and rejects `BagProfile`, `MultimapProfile`,
and `BimapSideProfile` (`E0277`); overlapping interval trees ship as concrete
types (`FrozenIntervalTree`, `IntervalTree`) rather than overloading `Intervals`.
[Profile source](../src/profile.rs)

`FrozenIntervalSet`, `FrozenIntervalMap`, `FrozenIntervalTree`, and `CyclicSet`
implement `SnapshotValue`. `ProductSet<V, R>` requires `R: SnapshotValue` for
admission. The marker covers structural immutability. An ordinary frozen map or
tree can still hold payloads with interior mutability. `RawIntervalMap`,
`IntervalSet`, `IntervalMap`, and `IntervalTree` lack the marker. A raw map
must normalize and a mutable collection must freeze before publication through
`SnapshotStore`.
See the [snapshot contract](../../frost-concurrent/docs/snapshots.md).

## Cyclic regions, products, and universes

- `CyclicSet<V>` stores linear runs over a cyclic domain. A closed arc with
  `lo > hi` wraps through the seam. `arcs()` joins the two end runs into a
  single wrapping arc when both meet at the seam. It reports maximal disjoint
  arcs. Membership and Boolean operations act over the entire cycle.
- `ProductSet<V, R>` represents pairs `(key, value)`. An interval of first
  coordinates indexes a fiber of valid second coordinates. Adjacent equal
  fibers coalesce. Disjoint construction selects nonempty intervals and fibers
  using indices before moving payloads. An overlap among retained entries
  returns every input, including empty fibers, with no premature payload drops.
  `ProductFiber` supplies the emptiness test for move-only fibers. `Region`
  fibers supply it automatically. Boolean algebra requires Boolean region
  fibers, and operations omit empty result fibers.
- `Universe<V>` shares an allowed `FrozenIntervalSet<V>` using `Arc` on targets
  with pointer atomics and `Rc` elsewhere. Equal universes have matching
  canonical cuts, with a pointer-identity fast path for shared clones.
  `ScopedIntervalExt` makes `Scoped::try_in_universe` available when imported.
  `Universe::try_scope` offers the same check as an inherent method. Both
  require `V: ExtensionalDomain` so the reported interval contains a value.
  `OutOfUniverse<V>::outside` is the first canonical run outside the allowed
  set. With allowed tails `(-∞, x]` and `[y, +∞)`, the difference from the
  whole dense domain gives `(x, y)`. The witness requires no discrete rank or
  point extraction. Binary scope-aware operations compare scope before any
  empty or identity shortcut.

See the [region oracles](../tests/region_ops.rs) for membership, ownership,
and scope cases.

## Bounded discrete integer bridge

Enable both `interval` and `int-set` on the facade. The bridge requires
`K: IntKey + DiscreteDomain + BoundedDomain`.

- `FrozenIntervalSet::from_int_set(&set)` streams encoded runs through the
  internal `word_runs` helper and joins adjacent runs by domain successor.
  `FreezeWith<Intervals>` and `From` support borrowed and owned integer sets.
- `FrozenIntervalSet::try_to_int_set(policy)` checks the member limit over
  borrowed cuts before allocating output storage. It then streams valid domain
  members into the selected integer-set policy. `IntBridgePolicy` supplies the
  maximum member count and the target `IntSetPolicy`. The default cap is
  65,536 members.
- `IntBridgeError::MemberLimitExceeded` covers the expansion cap and addressable
  layout limits. This rejection performs no heap allocations or reallocations.
  `IntBridgeError::IntSet` carries an error from target integer-set
  construction. The owned `TryFreezeWith<IntBridgePolicy>` form returns the
  original interval set on failure.

For `char`, the successor of `'\u{D7FF}'` is `'\u{E000}'`. These two
members can occupy a single interval without including UTF-16 surrogates.
A singleton `u64::MAX` is representable. The full `u64` domain is rejected
under a finite expansion cap. See the
[bridge tests](../tests/int_bridge.rs) and the
[integer profile contract](../../frost-integer/docs/integer-sets.md).

## Feature boundaries and verification

The package uses `no_std + alloc`. Its normal workspace dependencies are
`frost-core` and `frost-domain`. The optional `int-set` feature adds
`frost-integer` on the interval side of the bridge. The facade activates that
edge only when both profiles are enabled. `std` forwards standard-library
support to the active dependencies.

The [interval fuzz workspace](../fuzz/README.md) owns the disjoint interval
algebra and integer bridge targets and their seed corpora. It stays outside the
normal dependency graph. `make fuzz-check` replays the interval corpus on
stable Rust. Catalog registration describes discovery, and each recorded run
defines its own execution scope. See [CRATES.md](../../../CRATES.md).
