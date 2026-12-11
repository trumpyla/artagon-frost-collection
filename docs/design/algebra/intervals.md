---
id: FROST-ALG-INTERVALS
kind: spec
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Interval sets, interval maps and regions

Read [the formal model](formal-model.md) and [value domains](domains.md) first.
This chapter specifies the interval families that Phase `E2` landed in
`frost-interval`: disjoint interval sets, interval maps, the `Intervals` profile
marker, region carriers, and the bridge to encoded integer sets. Package roles
and test counts are in [CRATES.md](../../../CRATES.md). Names follow the
[2026-12-01 decision](../decisions.md#unified-option-a-profiles-layout-f1a-and-interval-architecture-2026-12-01).

Status labels in this chapter:

- **Source-backed**: the behavior is in `crates/frost-interval/src/` or
  `crates/frost-domain/src/`, and a catalogued test asserts it.
- **Proposed**: a contract for a later phase. No source implements it.
- **Design name**: a label from the design record that is not a Rust item.

Section 9 lists the proposed items. Everything else is source-backed.

## 1. Domains, cuts and convex intervals

An ordered domain V is an admitted carrier with a total order ≤
([domains](domains.md)). `IntervalKey` is the `frost-domain` bound for a domain
whose values can be interval boundaries. Each domain declares one density class:

| Class | Property | Equality of interval values |
|---|---|---|
| `Discrete` | every non-maximal value has a successor `succ` | available |
| `Covered` | every non-maximal value has a least greater value | available |
| `Dense` | between two distinct values there is a third value | available |
| `Continuum` | order and membership only | not available |

`ExtensionalDomain` is sealed to the first three classes. A `Continuum` domain
(`SystemTime`, `Instant`) admits construction, `contains` and `intersects`. It
rejects `==` (`E0369`) and `is_subset` (`E0277`) at compile time, because two
representations cannot be proved to denote the same point set.

A cut is a position between values. `Cut<V>` has four forms with the order

    Bottom < Below(v) < Above(v) < Below(w) < Above(w) < Top      for v < w.

A cut c denotes a lower set L(c): L(Bottom)=∅, L(Below(v))={x | x<v},
L(Above(v))={x | x≤v}, L(Top)=V. A convex interval is a pair of cuts (lo, hi)
with denotation

    ⟦(lo, hi)⟧ = L(hi) \ L(lo).

`Interval<V>` in `frost-domain` is this pair. The observations are `contains`,
`is_empty`, `is_all`, the two cuts, and on extensional domains equality, order
and hash.

[IV-CANON] `Cut::canonicalize` is idempotent and preserves L(c). It maps
`Below(v)` to `Bottom` when v is the least value or has no predecessor on a
`Discrete` domain. It maps `Above(v)` to `Top` when v is the greatest value. On
`Discrete` and `Covered` domains it maps every other `Above(v)` to
`Below(next)` where next is the least value greater than v, or to `Top` when no
such value exists. After canonicalization the empty interval has one
representation (`lo = Top`, `hi = Bottom`, also the `Default` value), and on an
extensional domain two intervals are equal iff they denote the same point set.
`Hash` agrees with that equality.

[ALLEN-PARTITION] On every `ExtensionalDomain`, `Interval::relate(&self, other)`
is defined for every pair of nonempty canonical intervals `A = (a_lo, a_hi)`
and `B = (b_lo, b_hi)` and returns `None` iff either interval is empty. For
nonempty pairs it partitions the product of nonempty intervals into Allen's
thirteen mutually exclusive, jointly exhaustive relations (`Relation`):
`Before`, `After`, `Meets`, `MetBy`, `Overlaps`, `OverlappedBy`, `Starts`,
`StartedBy`, `During`, `Contains`, `Finishes`, `FinishedBy`, and `Equal`.
Canonical cut comparisons match extensional point-set membership across
discrete, covered, and dense domains — distinguishing dense `Meets` (adjacent
cuts sharing a boundary with disjoint point sets, such as `[0, 1)` and `[1, 2)`),
point `Overlaps` (`[0, 1]` and `[1, 2]`), and strict `Before` (`[0, 1)` and
`(1, 2)`). `Continuum` domains do not implement `ExtensionalDomain` and reject
`Interval::relate` at compile time (`E0277`).

[ALLEN-CONVERSE] `Relation::converse` is an involution (`r.converse().converse() == r`),
fixes `Equal`, swaps each of the six asymmetric pairs (`Before`/`After`,
`Meets`/`MetBy`, `Overlaps`/`OverlappedBy`, `Starts`/`StartedBy`,
`During`/`Contains`, `Finishes`/`FinishedBy`), and satisfies
`A.relate(B) == B.relate(A).map(Relation::converse)` for every pair `(A, B)`.

[ALLEN-COMPOSE] `Relation::compose` (`COMPOSE_TABLE`, `13 × 13`) computes the
exact relation-algebra composition over strict linear endpoints:
`t ∈ r.compose(s)` iff there exist nonempty intervals `A, B, C` with
`A.relate(B) == Some(r)`, `B.relate(C) == Some(s)`, and `A.relate(C) == Some(t)`.
Lifted to `RelationSet`, composition has identity `{Equal}`, distributes over
union, commutes with converse (`(R ; S)^-1 = S^-1 ; R^-1`), is associative over
all `13^3 = 2,197` triples, and satisfies Peircean equivalence.

The remaining convex-interval operations (`intersection`, `hull`, `gap`, `Pieces`)
are source-backed in `frost-domain`; the research catalog keeps `RANGE-CUT`,
`RANGE-BORROW`, and `IV-OPS` reserved until a chapter states them explicitly.

## 2. Interval sets

### 2.1 Carrier and denotation

The abstract value is a subset S ⊆ V that is a finite union of convex
intervals. The representation is a pair (s, b): a flag s (`starts_inside`) and
a strictly increasing list b₁ < … < bₙ of canonical cuts, none equal to
`Bottom` or `Top`. Let k(x) be the number of boundaries bᵢ with x ∉ L(bᵢ), that
is, the boundaries at or below x. Membership flips at each boundary:

    x ∈ ⟦(s, b)⟧  iff  s ⊕ (k(x) is odd).

The empty set is (false, []) and the full set is (true, []). Neither stores a
boundary. For example, the complement of `1..=3` over `u8` is
(true, [Below(1), Below(4)]): the runs are `0..=0` and `4..=255`, and the
stored words are `[1, 4]`.

Observations of an interval set are: `contains`, `is_empty`, `is_all`,
`boundary_count`, `interval_count`, the ascending run iterators (`intervals`,
`intervals_with_edges`, and `iter` and `closed_intervals` on bounded discrete
domains), `checked_count`, and `heap_bytes`. On an extensional domain the
observations also include `==`, `is_subset`, `is_superset` and `is_disjoint`.
`heap_bytes` is a resource observation, not part of the set denotation.

### 2.2 Laws

[ISET-MINIMAL] The runs of a set are nonempty, ascending, pairwise disjoint and
maximal: between two consecutive runs there is at least one admitted value that
is not a member. Each denotable set has exactly one representation (s, b). On
an extensional domain `a == b` iff ⟦a⟧ = ⟦b⟧, for the frozen form and for the
mutable form whatever the shape of its tree.

Canonical cuts make adjacency exact. On a `Discrete` domain `3..=5` and `6..=9`
share the boundary `Below(6)`, so the two toggles cancel and one run remains.
On a `Dense` domain `[0, 1)` and `[1, 2)` cancel at `Below(1)`, while `[0, 1)`
and `(1, 2)` keep the boundaries `Below(1)` and `Above(1)` because 1 is absent.

[ISET-BOOLEAN] For sets A and B over the same domain,

    x ∈ A ∪ B  iff  x∈A ∨ x∈B        x ∈ A ∩ B  iff  x∈A ∧ x∈B
    x ∈ A \ B  iff  x∈A ∧ x∉B        x ∈ A △ B  iff  x∈A ⊕ x∈B
    x ∈ ¬A     iff  x∈V ∧ x∉A

and every result is canonical ([ISET-MINIMAL]). The complement is taken in the
admitted carrier V, not in the raw Rust type: the complement of a `char` set
contains no surrogate code point, because surrogates are not admitted values.
These equations refine [SET-BOOLEAN](sets.md) with U=V. `is_subset`,
`is_superset` and `is_disjoint` agree with the pointwise definitions and need
`ExtensionalDomain`.

Cost contract: `contains` is one binary search over the boundaries and performs
no allocation. Each binary operation is one linear pass over both boundary
lists.

[ISET-COUNT] For a domain with a rank function (`Ranked`),
`checked_count()` returns `Some(|S|)` when |S| < 2¹²⁸ and `None` iff
|S| = 2¹²⁸. The only such set is the full set of a domain with 2¹²⁸ values,
for example `u128`. The method takes one step per run. `count() -> u128` exists
only for `BoundedCardinality` domains, whose cardinality always fits; `i128`
and `u128` have `checked_count` and no `count` (`E0599`). The source rustdoc
names the underlying rank law `DOM-RANK`; that identifier is reserved and not
yet a law of this catalog.

### 2.3 Storage

[ISET-STORE] A frozen set stores its boundaries in exact-length boxed slices
with no spare capacity. For n boundaries with word type W the heap use is:

| Density class | Storage | Bytes |
|---|---|---|
| `Discrete`, `Covered` | `Box<[W]>` | n · `size_of::<W>()` |
| `Dense`, `Continuum` | `Box<[W]>` and one packed side bit per boundary in `u64` words | n · `size_of::<W>()` + 8 · ⌈n/64⌉ |

On `Discrete` and `Covered` domains every stored boundary is `Below(w)` after
[IV-CANON], so the side bit is not stored. Construction does not retain
scratch: a set or map built from 100,000 inputs that collapse to one run
reports `heap_bytes()` at most 256 B above a directly built one-run reference.

Two labels in the design record are design names. `DenseCuts<W>` names the
words-and-side-bits layout; the source type is the crate-private
`RawBoundaries<W, D>`. `RETAIN <= 256 B` names the retained-bytes bound above;
the source evidence is the test `retain_collapses_one_hundred_thousand_inputs`.
The modules `kernel` and `tree` are private, and a path to them fails with
`E0603`.

### 2.4 Mutable interval set

`IntervalSet<V>` holds the same abstract value in a crate-private B+tree of
boundaries. `insert(v)` and `remove(&v)` toggle the two cuts of the singleton
{v} and return whether the set changed. `complement(self)` flips s in O(1).
`freeze(&self)` builds the frozen form in O(n), and `From<FrozenIntervalSet<V>>`
thaws. The mutable form is not a `SnapshotValue` (`E0277`).

[IV-PHASE] `freeze` and thaw preserve the denotation and the ascending run
order: ⟦freeze(m)⟧ = ⟦m⟧ and ⟦thaw(f)⟧ = ⟦f⟧. A frozen value does not change
when the mutable collection it came from is edited afterwards. This refines
[FROZEN-DENOTE](frozen.md) for `IntervalSet`/`FrozenIntervalSet` in both
directions and for `IntervalMap` to `FrozenIntervalMap` in the freeze
direction; the source has no conversion from a frozen interval map back to
the mutable form. The research catalog also assigns entry
identifiers and a partition policy to this law; those clauses concern interval
trees and stay proposed (section 9).

[IV-ATOMIC] A mutation of `IntervalSet` or `IntervalMap` has two phases.
Phase 1 plans the change: it runs every caller-supplied `Ord`, `Eq` and `Clone`
call, every callback, and every allocation. Phase 2 commits with moves only and
then drops the displaced boundaries and payloads. If phase 1 unwinds, the
collection denotes its value from before the call. If a displaced payload's
`Drop` unwinds, the collection denotes the committed result. In both cases the
collection stays a valid collection that later calls can use.

## 3. Interval maps

### 3.1 Carrier and denotation

The abstract value is a partial function m : V ⇀ T that is piecewise constant
on finitely many convex runs. The representation stores n boundaries as in
section 2 and n + 1 optional values, one for each segment between consecutive
boundaries. ⟦m⟧(x) is the value of the segment that contains x, or absent.

Observations are `get`, `contains`, `get_entry`, `is_empty`, `entry_count`,
`boundary_count`, the double-ended ascending `entries` iterator,
`entries_overlapping` (a logarithmic seek, then the original full runs),
`key_set`, `gaps`, `checked_count`, and `heap_bytes`. Stored representatives of
T are observable through `get` and `entries`.

### 3.2 Three types and their contracts

| Type | Coalescing | `PartialEq` | `SnapshotValue` | Mutation |
|---|---|---|---|---|
| `FrozenIntervalMap<V, T>` | canonical; needs `T: Eq` to build | yes, on extensional V | yes | none |
| `RawIntervalMap<V, T>` | caller equivalence or none | no | no (`E0277`) | none |
| `IntervalMap<V, T>` | canonical under `T: Eq` operations | no | no (`E0277`) | two-phase ([IV-ATOMIC]) |

### 3.3 Laws

[IMAP-POINT] Every operation agrees with a point table V → Option<T>:

- `from_entries` and `FromIterator` apply entries in input order, and a later
  entry wins on overlap (last writer wins).
- `overlay(a, b)(x)` is b(x) when present, otherwise a(x).
- `align_with(a, b, f)(x)` invokes `f` on `Aligned::{Left, Right, Both}` for
  every mapped point `x`, never receiving both-absent gaps (`ADR-0027`);
  crate-private `lift_with` retains `(None, None)` lifting for
  `ProductSet::complement`.
- `union_with`, `intersection_with`, `restrict`, `remove`, `overlapping` and
  `map_values` are the corresponding pointwise restrictions and images.
- `key_set` is the domain of definition and `gaps` is its complement in V.
- On `IntervalMap`, `insert`, `remove(range)`, `take_overlapping` and
  `update_range(range, f)` equal the pointwise update of the table on `range`.

[IMAP-COALESCE] In a canonical map no two adjacent runs hold equal values. When
adjacent runs with equal values merge, the run keeps the left representative,
including any metadata that `T::eq` ignores. This is [SET-REP](sets.md) applied
along the order of V. The rule needs a substitutive `T: Eq`. `map_values`
coalesces neighbours whose images become equal.

`RawIntervalMap<V, T>` isolates the cases that have no such equality.
`from_entries_by` and `try_from_disjoint_by` take a caller equivalence and keep
the left value among equivalent neighbours. The raw map has no `PartialEq`,
because equal denotations can have different segmentations, and it is not a
`SnapshotValue`. `normalize(self)` with `T: Eq` returns the canonical
`FrozenIntervalMap` and keeps each left representative.

[IMAP-RECOVER] `FrozenIntervalMap::try_from_disjoint(entries)` accepts entries
in any order when their intervals are pairwise disjoint. On an overlap it
returns `Rejected { input, error }`: `input` holds every original entry in the
original order, and `error` is `Overlap { interval }`, a witness interval that
two entries share. No payload is cloned or dropped, so the operation works for
a `T` that is not `Clone`. `IntervalMap::try_insert` gives the same guarantee
for one entry and returns `Ok(false)` for an empty interval.
`ProductSet::try_from_disjoint` (section 5.2) gives it for fibers.

[IMAP-OWN] Ownership is explicit:

- Disjoint construction and the consuming conversion
  `From<IntervalMap<V, T>> for FrozenIntervalMap<V, T>` move every payload and
  clone none.
- In a mutable update, only a run that is split and survives on both sides of
  the edit clones its payload. The clone runs in phase 1 ([IV-ATOMIC]).
- `from_entries` clones a payload only for a run that survives in more than
  one place; an entry that is fully overwritten is not cloned.

`align_with` and `try_align_with` require neither `Clone` nor `Eq` on input
payloads (`T`, `U`); only output coalescing requires `W: Eq`. `overlay`,
`union_with`, `restrict`, and `remove` remain in the `impl<T: Clone + Eq>`
block because they clone surviving input payloads.

## 4. The `Intervals` profile marker

`Intervals` is the profile marker of the family ([terminology](terminology.md)).
It selects the engines by key type through the Option A profile traits of
`frost-core`:

| Trait | Associated type | Engine |
|---|---|---|
| `SetProfile<K>` | `Frozen` | `FrozenIntervalSet<K>` |
| `MutableSetProfile<K>` | `Mutable` | `IntervalSet<K>` |
| `MapProfile<K>` | `Frozen<V2>` (generic associated type) | `FrozenIntervalMap<K, V2>` |
| `MutableMapProfile<K>` | `Mutable<V2>` | `IntervalMap<K, V2>` |

All four hold for `K: IntervalKey`. The reverse maps are
`FrozenSetEngine for FrozenIntervalSet<K>` and
`FrozenMapEngine for FrozenIntervalMap<K, T>`, each with `Profile = Intervals`.
Because `MapProfile::Frozen<V2>` is generic in the value type, code generic
over a profile `P` can join a `P::Frozen<A>` with a `P::Frozen<B>` into a
`P::Frozen<C>`; for `Intervals` such a join can be written with `align_with`.

`Intervals` implements no `BagProfile`, `MultimapProfile` or
`BimapSideProfile` (`E0277`). Under the `int-set` feature,
`FreezeWith<Intervals>` converts `&FrozenIntSet<K>` and `FrozenIntSet<K>` to
`FrozenIntervalSet<K>` through the bridge of section 6.

A profile binding is a naming contract, not an algebraic law. It adds no
equation to sections 2 and 3.

## 5. Region carriers

`Region` and `BooleanRegion` are the `frost-domain` traits for a carrier that
denotes a set of values and, for `BooleanRegion`, is closed under the Boolean
operations. `FrozenIntervalSet<V>` implements both on an extensional domain.

### 5.1 Cyclic sets

A `CyclicDomain` is a bounded domain read as a circle with a fixed
orientation. A cyclic arc from a to b contains the values met when moving
forward from a to b, and it may pass the seam from the greatest value to the
least value. `CyclicSet<V>` denotes a subset of the circle.

[REGION-CYCLIC] `CyclicSet::from_arcs` merges overlapping and adjacent arcs.
`arcs()` returns disjoint maximal arcs in ascending order; an arc that passes
the seam is one arc and comes last, and the full circle is the single arc
`CyclicInterval::full()`. Membership and the Boolean operations agree with the
modular point-set model. The intersection of two arcs has at most two runs
(`CyclicIntervalExt::intersection`). The representation is a canonical linear
`FrozenIntervalSet<V>`, so [ISET-MINIMAL] gives equality on extensional
domains. `CyclicSet` is a `SnapshotValue`.

### 5.2 Product sets

`ProductSet<V, R>` denotes a set of pairs: an interval map from V to fibers of
type R, with

    (v, r) ∈ ⟦p⟧  iff  fiber(v) is present ∧ r ∈ fiber(v).

[REGION-PRODUCT] A key run is present iff its fiber is nonempty. Construction
omits empty intervals and empty fibers, which is [MM-SUPPORT](multimaps.md)
for an interval-indexed fiber map. `try_from_disjoint` first validates
disjointness on an index-only map of the intervals, and only then moves the
fibers, so a rejection returns every entry in input order with no fiber cloned
or dropped ([IMAP-RECOVER]). Adjacent runs with equal fibers coalesce and keep
the left fiber ([IMAP-COALESCE]). The Boolean operations act pointwise on
fibers and remove results that become empty. `ProductSet<V, R>` is a
`SnapshotValue` exactly when R is one, so a product of products is admitted
recursively and a product over `RawIntervalMap` fibers is rejected. When the
fiber type has no values, a product set is both empty and full.

### 5.3 Universes and scopes

`Universe<V>` is a shared immutable `FrozenIntervalSet<V>` that names the set
of values a computation may use. Two universes are equal when they share
storage or have equal canonical cuts. `Scoped<C, S>` pairs a carrier C with a
scope identifier S, and `Universe<V>` is a scope identifier.

[REGION-SCOPE] `ScopedIntervalExt::try_in_universe(universe, values)` returns
the scoped set when values ⊆ universe. Otherwise it returns
`OutOfUniverse { outside }`, where `outside` is the first canonical run of
values \ universe in ascending order. Checked construction requires an
`ExtensionalDomain` so the witness contains a value, including on unranked
dense domains. On a `Continuum` carrier, a gap between cuts can contain no
values. Every binary operation on
`Scoped` values (`try_union`, `try_intersection`, `try_difference`,
`try_symmetric_difference`, `try_is_subset`, `try_is_superset`,
`try_is_disjoint`) compares the scopes before any shortcut and returns
`ScopeMismatch` when they differ. This is [CTX-KEY](execution-and-computed-sets.md)
for regions: the scope is part of the identity of the result.

## 6. Integer-interval bridge

The bridge exists under the `int-set` feature for
`K: IntKey + DiscreteDomain + BoundedDomain`. It relates the two encodings of a
finite set of machine-word keys: `FrozenIntSet<K>` ([sets](sets.md), encoded
set) and `FrozenIntervalSet<K>`. An opaque `IntKey` with no order, a dense
word-coded domain, and an unbounded discrete domain are rejected with `E0277`.

[BRIDGE-ROUND] `FrozenIntervalSet::from_int_set(s)` denotes exactly the members
of s. It streams the word runs of s and merges two consecutive runs when
`hi.succ() == Some(next_lo)` in the admitted carrier, not when the codes are
consecutive. For `char`, a run ending at `'\u{D7FF}'` and a run starting at
`'\u{E000}'` become one run with two members, because no admitted value lies
between them. `try_to_int_set` emits members by `succ` and therefore never
emits a surrogate. For every s within the policy limit,
`from_int_set(s).try_to_int_set(policy) = Ok(s)`. The run boundary at the top
of the code space is exact: the singleton {`u64::MAX`} round-trips, and a run
that ends at the greatest value closes with no stored upper boundary.

[BRIDGE-BOUND] `try_to_int_set(&self, policy)` has two phases. Phase 1 counts
members by `succ` steps with no allocation and stops at the smallest of
`policy.max_members`, the layout limit, and the `u64` limit. Phase 2 runs only
after phase 1 succeeds and streams the members into the integer-set builder.
A set above the limit returns `IntBridgeError::MemberLimitExceeded` before any
allocation; `FrozenIntervalSet::<u64>::all()` is rejected with zero
allocations. An integer-set construction failure returns
`IntBridgeError::IntSet`. The default limit is 65,536 members. The forward
direction uses O(1) scratch for the run stream; its output boundaries are
staged in one vector.

## 7. Source bindings

Facade paths below are under the `frost-collections` facade; the features are
`interval`, `domain` and `int-set`.

| Concept | Source | Facade path |
|---|---|---|
| Cut, convex interval | `crates/frost-domain/src/cut.rs`, `interval.rs` | `frost::domain::{Cut, Interval}` |
| Frozen interval set | `crates/frost-interval/src/set.rs` | `frost::interval::FrozenIntervalSet` |
| Mutable interval set | `crates/frost-interval/src/interval_set.rs` | `frost::interval::IntervalSet` |
| Frozen, raw interval map | `crates/frost-interval/src/map.rs` | `frost::interval::{FrozenIntervalMap, RawIntervalMap}` |
| Mutable interval map | `crates/frost-interval/src/interval_map.rs` | `frost::interval::IntervalMap` |
| Profile marker | `crates/frost-interval/src/profile.rs` | `frost::profile::Intervals` |
| Cyclic, product, universe | `crates/frost-interval/src/region.rs` | `frost::region::{CyclicSet, ProductSet, Universe, ScopedIntervalExt}` |
| Scope carrier and errors | `crates/frost-domain/src/scoped.rs` | `frost::region::{Scoped, OutOfUniverse}` |
| Integer bridge | `crates/frost-interval/src/bridge.rs` | `frost::interval::{IntBridgePolicy, IntBridgeError}` |

`frost-interval` is `#![no_std]` and `#![forbid(unsafe_code)]`.

## 8. Evidence

Case identifiers are in `crates/frost-interval/verification/metadata/catalog.json`,
`crates/frost-domain/verification/metadata/catalog.json`,
`crates/frost-collections/verification/metadata/catalog.json` and
`crates/frost-stored/verification/metadata/catalog.json`.

| Law | Evidence | Cases |
|---|---|---|
| [IV-CANON] | every constructed interval is canonical; string intervals are equal exactly when they hold the same strings | `T-DOMAINS-001`, `T-DOMAINS-006`, `T-DOMAINS-027` |
| [ALLEN-PARTITION], [ALLEN-CONVERSE] | independent carrier-membership oracle across discrete bounded/undeclared/unbounded, dense unbounded/bounded, and covered (`CoveredNat`, `String`) carriers; explicit dense `Meets`/`Overlaps`/`Before`, singletons, bidirectional extrema; `Continuum` compile-fail `E0277` doctest; Kani `u8` harness | `T-DOMAINS_AND_INTERVALS-007`, `T-DOMAINS_AND_INTERVALS-019`, `T-DOMAINS_AND_INTERVALS-020`, `T-DOMAINS_AND_INTERVALS-022`, `T-LIB-066`, `T-LIB-072` |
| [ALLEN-COMPOSE] | exhaustive 6-slot (`3,375` placements / `409` normalized weak orders) and 7-slot (`9,261` placements / `409` normalized weak orders) abstract oracles across all `169` cells; all `169 × 13 = 2,197` single-bit mutation controls; full relation-algebra axioms (`2,197` triples) | `T-DOMAINS_AND_INTERVALS-007`, `T-DOMAINS_AND_INTERVALS-021` |
| [ISET-MINIMAL], [ISET-BOOLEAN] | exhaustive subsets of a twelve-value domain; set laws across families; exhaustive insert and remove; zero-allocation queries | `T-DOMAINS-013`, `T-DOMAINS-015`, `T-GENERIC-017`, `T-TREE-006`, `T-INTERVAL_ZERO_ALLOC-001` |
| [ISET-COUNT] | counts use rank; full `u128` set returns `None`; full `u64` set returns 2⁶⁴ | `T-DOMAINS-009`, `T-DISJOINT-007` |
| [ISET-STORE] | one word per boundary on integer domains; 100,000 inputs to one run within 256 B of the reference | `T-GENERIC-012`, `T-DISJOINT-001` |
| [IV-PHASE] | batch reads before and after freeze through the profile | `T-INTERVAL_GAT_JOIN-002` |
| [IV-ATOMIC] | panic injection at every planning comparison and at every deferred drop | `T-DISJOINT-009`, `T-DISJOINT-010`, `T-TREE-012` |
| [IMAP-POINT] | point model of frozen maps; finite point model of range updates; last-writer construction; profile join | `T-GENERIC-014`, `T-GENERIC-015`, `T-DISJOINT-002`, `T-DISJOINT-008`, `T-INTERVAL_GAT_JOIN-001` |
| [IMAP-COALESCE] | left representative after recovery and `normalize` | `T-DISJOINT-004` |
| [IMAP-RECOVER] | all inputs returned in order, payload not `Clone` | `T-DISJOINT-004`, `T-REGION_OPS-009` |
| [IMAP-OWN] | clone counts for surviving runs | `T-DISJOINT-003` |
| [REGION-CYCLIC] | all modular subsets; every endpoint form; dense seam | `T-REGION_OPS-001`, `T-REGION_OPS-002`, `T-REGION_OPS-003`, `T-GENERIC-002` |
| [REGION-PRODUCT] | pointwise fibers; elision; empty factor; recursive snapshot admission | `T-REGION_OPS-007`, `T-REGION_OPS-008`, `T-REGION_OPS-010`, `T-REGION_OPS-011`, `T-GENERIC-019` |
| [REGION-SCOPE] | shared universes, extensional witnesses and uninhabited `Continuum` gaps | `T-REGION_OPS-006`, `T-REGION_OPS-012`, `T-REGION_OPS-013`, `T-REGION_OPS-014`, `T-REGION_OPS-016`, `T-STORED_E2_CONTRACTS-012` |
| [BRIDGE-ROUND], [BRIDGE-BOUND] | surrogate seam, {`u64::MAX`}, differential round trip, zero-allocation rejection | `T-INT_BRIDGE-001` |

Two resource observations have tests and no law: the logarithmic seek of the
double-ended entry cursor (`T-DISJOINT-005`) and the release of branch nodes
after a removal that spans leaves (`T-DISJOINT-006`).

`T-INT_BRIDGE-001` is one catalog case for a whole test target. The mapping of
a case to a law is this chapter's reading of the test, not a field of the test
catalogs. A test is evidence for the inputs it runs. It is not a proof of the
law for every domain, and it is not a Miri, Kani or performance result (beyond
the bounded `u8` Allen Kani harness `T-LIB-066` in `frost-domain`). No law in
this chapter has a Verus model.

## 9. Proposed and deferred

These items are not implemented. Do not treat them as source-backed.

- Overlapping interval trees (`FrozenIntervalTree`, `IntervalTree`, `EntryId`)
  and the `ITREE-*` laws landed in `frost-interval` and at facade
  `frost::interval` during Phase `E3` and are specified in
  [interval-trees.md](interval-trees.md).
- The `Clone`-free combinator clause of [IMAP-OWN].
- Longest-prefix-match tables that compile to interval maps
  (`LPM-INTERVAL-PARITY`) belong to Phase `E5`.
- Laws for convex-interval operations (`RANGE-CUT`, `RANGE-BORROW`, `IV-OPS`)
  remain reserved identifiers without a statement in this layer.
- Stored-map algebra beyond the interval family stays deferred by
  [ADR-0017](../adr/0017-pre-e2-proposal-scope-and-gat-map-join.md);
  [maps](maps.md) states the scope.
