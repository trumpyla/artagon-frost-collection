---
id: FROST-ALG-SETS
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Set algebra

Let K be a compatible key domain. The finite set carrier is P_f(K).
A stored-value source is enriched with a representative section ρ:S→V_D such
that q_D(ρ(k))=k, plus an independently stated traversal order. An encoded source
may have only decoded values, not ρ as a borrowed reference.

## Operations

| Operation | Denotation | Default representative when returned |
| --- | --- | --- |
| union(A,B) | {k | k∈A or k∈B} | Left when present, otherwise right |
| intersection(A,B) | {k | k∈A and k∈B} | Left |
| difference(A,B) | {k | k∈A and k∉B} | Left |
| symmetric_difference(A,B) | (A\B) ∪ (B\A) | Sole surviving child |
| is_subset(A,B) | A⊆B | No representative |
| is_disjoint(A,B) | A∩B=∅ | No representative |
| complement_in(A,U) | U\A, with A⊆U for Boolean-complement laws | Universe representative if borrowed |

The last operation is a proposal, not an implemented universal complement API.
One family implements a complement: an interval set complements in the admitted
carrier of its ordered domain ([ISET-BOOLEAN] in [intervals](intervals.md)).
For infinite K, finite sets form a generalized Boolean algebra under difference,
not a Boolean algebra with a global finite top. P(U) for finite U has top U and
relative complement. A membership predicate over an infinite domain does not
thereby support finite enumeration or exact count.

## Laws and their observation level

[SET-BOOLEAN] At membership level, union and intersection are associative,
commutative, idempotent, and distributive. Empty is union's identity and
intersection's annihilator; intersection's identity is U only when a universe
is fixed. Difference is neither commutative nor associative. XOR is associative,
commutative, has empty identity, and A XOR A=empty at membership level.

[SET-REP] Left-representative union and intersection are associative at the
representative-value level under stable compatible keys: the first participating
source supplies the representative (union) or the original left source supplies
it (intersection). They are not commutative when equal keys have different
metadata. These arguments do not fix unspecified iteration order or callback
traces.

Absorption and distribution hold for representatives only in the orientations
that keep the left operand first: A∪(A∩B)=A, A∩(B∪C)=(A∩B)∪(A∩C) and
A∪(B∩C)=(A∪B)∩(A∪C). Their mirror images can select a different object. With
one key held by A (label a) and B (label b) and absent from C, (B∩A)∪A returns
b where A returns a, and (B∩C)∪A returns a where (B∪A)∩(C∪A) returns b.

XOR cannot be reassociated for representative-producing terminals. If A,B,C
all contain the same key with labels a,b,c, then (A XOR B) XOR C returns c,
while A XOR (B XOR C) returns a. Nor may (A XOR B) XOR A simplify to B at that
observation. Retain the original expression for representative recovery even
when membership evaluation uses a canonical Boolean expression.

Other libraries call the left rule a left-biased union. The prior-art survey
of 2026-11-12 found no published statement of these representative-level
counterexamples. That is an absence in one survey, not a claim of novelty;
the arguments above are derived in this chapter.

## Filtering and conversion

A pure key predicate p supports filter_p(A union B) = filter_p(A) union
filter_p(B), and analogous membership laws, when p is constant on key classes.
A predicate that reads a representative's label is not constant on those classes;
retain representative-sensitive semantics. Key projection through a noninjective
conversion preserves union but can invalidate intersection, difference and XOR
rewrites. See [domains](domains.md).

## Execution contracts

The unordered generic fallback enumerates left and probes right for intersection
and difference; union enumerates left then only right keys absent from left;
XOR enumerates the two exclusive parts. This yields one result per logical key
without a universal Eq+Hash+Ord+Clone requirement.

Scanning the smaller right operand for intersection still needs retrieving the
left representative. A count-only terminal does not. An unordered output may
use this optimization; an ascending output must preserve order. Stable insertion
order is not ascending key order. Native HashSet representative choices cannot
silently replace Frost's documented left rule.

SetContains<Q> is an implemented infallible membership capability. Durable I/O
or incomplete evidence requires a separate fallible/contextual protocol, not an
adapter that turns read failure into false. Elements and SetGet are optional
capabilities, not requirements for every computed/encoded set.

For finite a=|A|, b=|B|, i=|A∩B|:

    |A∪B| = a + (b-i)
    |A\B| = a-i
    |A XOR B| = (a-i)+(b-i).

Use a sufficiently wide checked domain and subtraction-before-addition where
appropriate; an overflowing intermediate a+b is not proof the result overflows.
Distinguish exact counts from valid bounds and unknown upper bounds.

## Batch reads

This section is source-backed (`crates/frost-core/src/read.rs`, Phase `E2`).
A batch read answers many scalar queries in one call and writes the answers to
a caller buffer. The traits are `BatchContains<Q>: SetContains<Q>`,
`BatchValueRef<Q>: ValueRef<Q>` and
`BatchMultimapSliceRef<Q>: MultimapSliceRef<Q>`. Each has a method over owned
queries (`contains_batch`, `get_batch`, `get_values_batch`) and a method over
borrowed queries (`contains_ref_batch`, `get_ref_batch`,
`get_values_ref_batch`).

[BATCH-PARITY] For queries q₀…qₙ₋₁ and an output buffer of length n, a batch
method writes out[i] = scalar(qᵢ) for every i, in caller order, where scalar is
the method of the supertrait. It adds no observation: no reordering, no
deduplication, and no result that the scalar method would not return. The
precondition is `queries.len() == out.len()`. When it fails, the method panics
before it evaluates any query and before it writes any slot; the message names
the method and both lengths, and `#[track_caller]` reports the caller.

A batch method may use a faster plan than n scalar calls. That is a cost
difference, not a semantic one. Implementations exist for the stored set, map,
bag and multimap families, for interval sets and interval maps, and for the
domain regions `Interval`, `Scoped` and `ProductRegion`. For a bag,
`BatchContains` answers support membership, not multiplicity.

Evidence: `T-STORED_E2_CONTRACTS-001`, `-002`, `-003`, `-005`, `-007`, `-008`,
`-009` (facade) and `T-INTERVAL_GAT_JOIN-002`.

## Ordered ranges

This section is source-backed (`crates/frost-domain/src/query.rs`,
`crates/frost-stored/src/family/ordered/range.rs`, Phase `E2`). An ordered
range argument denotes a convex subset of the key order. `OrderedRange<K>`
describes the two bounds, and `OrderedBounds<K>` is the bound that the ordered
set and map families accept. It holds for `RangeFull`, the standard range
types, and the wrappers `ByBounds` and `ByEndpointBounds`.

[ORD-RANGE-PARITY] For an ordered collection c and a range argument r:

- `range(r)` returns exactly the entries whose key lies in r, in ascending key
  order. The result equals the result of the standard ordered collection for
  the same keys and bounds.
- On a nonempty collection, `range` panics for exactly the bound pairs that
  the standard collection rejects: a start after the end, and two excluded
  bounds on the same key.
- On an empty collection, every bound pair returns the empty range and none
  panics. This includes a mutable collection emptied by removal.
- `range_by_bounds` and `by_bounds` take bounds of a borrowed query type. The
  lifetime of the bounds does not shorten the lifetime of the returned keys,
  so `'static` keys stay `'static` under a short-lived bound.

The seek that starts a range has a stated comparison ceiling for the
binary-search engines and a separate, larger ceiling for the tree-backed
engines, which keep the standard tree
([ADR-0019](../adr/0019-mutable-ordered-btree-seek-ceiling.md)).

Evidence: `T-ORDERED_RANGE_PARITY-001` to `-021` and
`T-STORED_E2_CONTRACTS-010`, `-011`. The identifiers `BATCH-PARITY` and
`ORD-RANGE-PARITY` come from the Phase `E2` design record; the statements here
follow the landed rustdoc contracts.

## Current Frost and acceptance

Current family names remain MutableOrderedSet/FrozenOrderedSet and
MutableHashSet/FrozenHashSet. The profile aliases `FrozenSet<K, P>` and
`MutableSet<K, P>` select them through `Stored` and `Hashed<S>`
([terminology](terminology.md#profile-markers-and-family-aliases)).
FrozenIntSet is a separate encoded owned profile, selected by `Encoded`; its
algebra is eager. FrozenIntervalSet and IntervalSet are the interval profile,
selected by `Intervals`; [intervals](intervals.md) states their laws and the
bridge to FrozenIntSet. `SetView`, `SetSource`, `SortedSetSource`,
`PreparedSetExpr`, consuming set algebra (`into_union`, `into_intersection`,
`into_difference`, `into_symmetric_difference`), and `IntSetExpr` landed in
Wave W2 (`crates/frost-core/src/set_view.rs`, `crates/frost-stored/src/set_view.rs`,
and `crates/frost-integer/src/expr/`, re-exported under `frost::set` and
`frost::integer`, governed by `ADR-0022` and `ADR-0023`). Existing ordered/hash
binary methods keep their return types, ordering and representative rules.

Before optimization: check all finite membership pairs/triples, metadata keys,
non-Clone/borrowed keys, hash collisions, domain mismatch including empty inputs,
partial/fused traversal, count overflow, and equivalence of specialized kernels.
The independent finite models test laws, not Rust lifetimes or source algorithms.
