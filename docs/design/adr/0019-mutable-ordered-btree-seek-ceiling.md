---
id: FROST-DOC-ADR-0019
kind: adr
status: active
owner_crate: frost-stored
superseded_by: null
updated: 2026-12-08
---

# ADR-0019: Mutable ordered engines keep the standard tree and its seek ceiling

Decision date: 2026-12-08. Indexed in
[decisions.md](../decisions.md#mutable-ordered-engines-keep-the-standard-tree-and-its-seek-ceiling-2026-12-08).

Selects Option A for the ordered range seek contract: the sorted-slice engines
meet the binary-search comparison ceiling, and the engines that keep
`std::collections::BTreeMap` meet a separate B-tree comparison ceiling. No
ordered engine is replaced. Package ownership follows
[CRATES.md](../../../CRATES.md).

## Context

- `[verified]` The Phase `E2` design record states one seek ceiling for every
  ordered engine. Section 4.2 of
  [03-domains-encoded-and-intervals.md](../../../openspec/changes/unify-profiles-domains-intervals/design/03-domains-encoded-and-intervals.md)
  requires `<= 2 * ceil(log2(N + 1)) + 4` comparisons for each `range_mut`
  seek. The scenario in
  [profile-type-system/spec.md](../../../openspec/changes/unify-profiles-domains-intervals/specs/profile-type-system/spec.md)
  names `MutableOrderedMap<MeasuredKey<String>, u32>` at `N = 1,000` and
  `N = 10,000`.
- `[verified]` `MutableOrderedMap`, `MutableOrderedSet` and the tree
  representation of `AdaptiveOrderedMap` store their entries in
  `std::collections::BTreeMap` or `BTreeSet` and delegate each range seek to
  it. `FrozenOrderedMap`, `FrozenOrderedSet` and the sorted representation of
  `AdaptiveOrderedMap` store a sorted slice and locate a range with two binary
  searches.
- `[verified]` The standard tree does not meet the binary-search ceiling.
  [`ordered_range_parity.rs`](../../../crates/frost-stored/tests/ordered_range_parity.rs)
  counts `Ord::cmp` calls with a `MeasuredKey` wrapper over 107 bound pairs for
  each size. On `rustc 1.99.1` (`aarch64-apple-darwin`) the worst seek counts
  are:

  | Engine | `N = 1,000` | `N = 10,000` |
  | --- | --- | --- |
  | Binary-search ceiling `2 * ceil(log2(N + 1)) + 4` | `24` | `32` |
  | `FrozenOrderedMap`, `FrozenOrderedSet`, sorted `AdaptiveOrderedMap` | `23` | `31` |
  | `MutableOrderedMap`, `MutableOrderedSet`, built from an iterator | `45` | `56` |
  | `MutableOrderedMap`, `MutableOrderedSet`, built by interleaved inserts | `38` | `53` |
  | Tree `AdaptiveOrderedMap`, built by ascending inserts | `42` | `58` |
  | B-tree ceiling `22 * ceil(log6(N + 1)) + 4` | `92` | `136` |

  The counts are the same for `MeasuredKey<u32>` and `MeasuredKey<String>`
  keys. These numbers are observations of one toolchain and one host. They are
  not a contract; the two ceilings are.
- `[inferred]` The cause is the node search of the standard tree. A node holds
  at most 11 keys and the tree searches a node linearly, once for each of the
  two bounds. A tree of `N` keys in which each node except the root holds at
  least 5 keys has at most `ceil(log6(N + 1))` levels. The seek therefore costs
  at most `2 * 11 * ceil(log6(N + 1))` comparisons, plus the comparisons of the
  bound check. The node capacity is an implementation detail of the standard
  library, not a documented guarantee.
- `[verified]` Before this record, the test suite measured the tree-backed
  engines against the B-tree ceiling, while the design record required the
  binary-search ceiling. No record approved the difference, and no test used
  the `MeasuredKey<String>` key type that the scenario names.
- `[verified]` Frost confines `unsafe` to `crates/frost-buf/src/buf.rs`
  (`CR-BOUND-3`). A replacement tree with a binary node search is a new engine
  with new invariants.

## Decision

1. **Sorted-slice engines (unchanged):** `FrozenOrderedMap`,
   `FrozenOrderedSet` and the sorted representation of `AdaptiveOrderedMap`
   meet the normative binary-search ceiling: a range seek over `N` keys makes
   `<= 2 * ceil(log2(N + 1)) + 4` key comparisons (`24` at `N = 1,000`, `32`
   at `N = 10,000`).
2. **Tree-backed engines (new normative ceiling):** `MutableOrderedMap`,
   `MutableOrderedSet` and the tree representation of `AdaptiveOrderedMap`
   keep `std::collections::BTreeMap` and `BTreeSet`. A range seek over `N` keys
   (`range`, `range_mut`, `range_by_bounds`, `range_mut_by_bounds`, forward or
   reversed) makes `<= 22 * ceil(log6(N + 1)) + 4` key comparisons (`92` at
   `N = 1,000`, `136` at `N = 10,000`). The binary-search ceiling does not
   apply to these engines.
3. **Range argument traits (unchanged, now recorded):** the standard tree
   seeks by bounds, not by predicates. The tree-backed engines therefore keep
   the `OrderedBounds<K>` bound on their range argument, and the sorted-slice
   engines keep the weaker `OrderedRange<K>` bound. Both traits stay open.
   Every range form that Frost provides implements both, so one argument works
   on each side of `freeze` and `thaw`. A range type defined outside Frost
   must implement `OrderedBounds<K>` to be accepted by every ordered engine.
4. **Evidence:** the ceilings are tested with `MeasuredKey<u32>` and
   `MeasuredKey<String>` keys at `N = 1,000` and `N = 10,000`. One test also
   asserts that the tree-backed `range_mut` seek exceeds the binary-search
   ceiling. If the standard tree changes its node search, that test fails and
   this record is revisited.

- **Scope:** `frost-stored` ordered families and `AdaptiveOrderedMap`, and
  their re-exports through the `frost-collections` facade. No type, method,
  bound, feature or representation changes.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`unsafe` remains inside
  `crates/frost-buf/src/buf.rs`) and additive features (`CR-DEP-1`). The
  range results, the rejection rule for invalid bounds, the zero-allocation
  seek and the key lifetime rules of `ORD-RANGE-PARITY` are unchanged. This
  record adds no sealed trait; the seal inventory of
  [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md) is
  unchanged.
- **Supersession:** Amends the seek ceiling of section 4.2 of
  [03-domains-encoded-and-intervals.md](../../../openspec/changes/unify-profiles-domains-intervals/design/03-domains-encoded-and-intervals.md)
  and of the ordered-range requirement in
  [profile-type-system/spec.md](../../../openspec/changes/unify-profiles-domains-intervals/specs/profile-type-system/spec.md)
  for the tree-backed engines only. Where those documents state the
  binary-search ceiling for `MutableOrderedMap::range_mut`, this record
  governs. Supersedes no earlier ADR.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Option B: replace the standard tree | Implement a Frost B-tree, or an arena tree, with a binary search in each node so that the mutable engines meet the binary-search ceiling | A new mutable engine needs new invariants, a new iterator set and new `Miri` evidence. A node layout as compact as the standard one needs `unsafe` outside `crates/frost-buf/src/buf.rs`. The gain is a constant factor on a seek that is already logarithmic. |
| Option C: sorted vector for the mutable engines | Store mutable ordered data in a sorted vector, as the frozen engines do | Insert and remove become O(n). `AdaptiveOrderedMap` already provides this representation below its size limit. |
| Option D: keep the test ceiling without a record | Leave the tree-backed tests on the B-tree ceiling and leave the design record as written | The normative text and the tests disagree, and the difference has no owner. |
| Option E: one range trait | Seal `OrderedRange<K>`, or require `OrderedBounds<K>` from the frozen engines too | Sealing adds a sealed trait to `frost-domain` against the inventory of ADR-0015 and stops range types defined outside Frost. Requiring bounds from the frozen engines removes predicate-only range types and gives the sorted-slice seek nothing. |

## Consequences and verification

- **Consequences:** A caller that needs the binary-search ceiling on a seek
  freezes the collection, or uses the sorted representation of
  `AdaptiveOrderedMap`. The B-tree ceiling depends on the node capacity of the
  standard library; a toolchain update that changes it fails the ceiling test
  instead of changing the contract silently.
- **Co-updates in this change:** rustdoc of `MutableOrderedMap::range`,
  `MutableOrderedSet::range`, `FrozenOrderedMap::range`, the `OrderedBounds`
  trait and the `family::ordered` module; the seek and range-trait tests in
  [`ordered_range_parity.rs`](../../../crates/frost-stored/tests/ordered_range_parity.rs)
  with their records in
  `crates/frost-stored/verification/metadata/catalog.json`;
  [sets.md](../algebra/sets.md); [decisions.md](../decisions.md); and
  [docs/README.md](../../README.md).
- **Co-updates still required:** the two OpenSpec documents named under
  Supersession still state one ceiling. Edit them to cite this record when
  the `unify-profiles-domains-intervals` change is next revised.
- **Verification gates:** `cargo test -p frost-stored --all-features --locked`,
  `make doc-links`, `make doc-check` and `make check`. Tested commit SHAs
  belong in `frost-receipt/v1` JSON receipts rather than prose.
