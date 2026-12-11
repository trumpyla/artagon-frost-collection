---
id: FROST-ALG-MAPS
kind: spec
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-11
---

# Map algebra

Status: **active algebra contract** (authorized in Wave W2 under
[ADR-0022](../adr/0022-borrowed-views-and-frost-6am-workspace-placement.md) and
[ADR-0027](../adr/0027-stored-map-algebra-and-interval-align-with-rename.md),
amending the `algebra/maps.md` deferral row of
[ADR-0017](../adr/0017-pre-e2-proposal-scope-and-gat-map-join.md)). Core-only
borrowed views (`MapView`, `MapSource`, `Aligned`) live in
`crates/frost-core/src/map_view.rs`; concrete stored-map combinators
(`merge_left`, `merge_right`, `union_with`, `union_with_partial`,
`try_union_with`, `try_union_with_partial`, `align_with`, `try_align_with`,
`inner_join`, `left_join`, `full_join`, `intersection_by_key`,
`difference_by_key`, and consuming zero-`Clone` `into_*` variants with
zero-drop recovery on fallible methods) live in
`crates/frost-stored/src/map_algebra.rs`; and `FrozenIntervalMap::align_with`
(renamed from `merge_with` under `ADR-0008` / `ADR-0027`, keeping crate-private
`lift_with` for `ProductSet::complement`) lives in
`crates/frost-interval/src/map.rs`. The interval-map laws ([IMAP-POINT],
[IMAP-COALESCE], [IMAP-RECOVER], [IMAP-OWN]) are stated in
[intervals](intervals.md#3-interval-maps), not here.

Map(K,V) is a finite partial function, with absence written ⊥. A stored map adds
a key representative ρ(k), payload access, and traversal guarantees. Payloads
are values in V, not automatically key classes and not required to implement Eq.
If V itself contains Option, ⊥ and Some(None) are different states.

## 1. Merge, alignment and joins are different operations

| Name | Domain and equation |
| --- | --- |
| merge_left(A,B) | Same V; A(k) if present, otherwise B(k) |
| merge_right(A,B) | Same V; B(k) if present, otherwise A(k) (left key representative on overlap) |
| union_with(A,B,r) | Same V; call r only at collisions, carry unique-side values unchanged |
| align_with(A,B,g) | g on tagged `Aligned::{Left(v), Right(w), Both(v,w)}`, once per union key; output W may differ |
| inner_join(A,B) | k↦(A(k),B(k)) for common keys; Map(K,V×W) |
| left_join(A,B) | k↦(A(k), optional-presence(B(k))) for keys of A |
| full_join(A,B) | Map(K, `Aligned<V, W>`) |
| intersection_by_key(A,B) | Restrict A to dom(A)∩dom(B), ignoring B's payload |
| difference_by_key(A,B) | Restrict A to dom(A)\dom(B), ignoring B's payload |

The last two spellings are recommendations of this formal refinement, not new
implemented APIs; historical difference_keys maps to difference_by_key.
A collision-only resolver cannot define heterogeneous unique-side conversions;
use align_with or specify those converters explicitly. An align callback never
receives BothAbsent. Its optional removal result is separate from a stored
Option payload.

Established names, recorded as aliases only: the three-way tag is called
These, Ior or EitherOrBoth in other libraries, and per-side behaviours are
called merge tactics (`SRC-PRIOR-CONTAINERS-MERGE`, `SRC-PRIOR-SEMIALIGN`).
Both rows are survey-read and were not reread at integration, so no law here
depends on them.

## 2. Closure and partial resolver algebra

If r:V×V→V is total and closed, extend it to V⊥ with ⊥ as identity:

    r̂(⊥,⊥)=⊥; r̂(⊥,v)=v; r̂(v,⊥)=v; r̂(v,w)=r(v,w), for v,w in V.

[MAP-LIFT] Pointwise map merge is associative iff the relevant lifted operation
is associative; a total associative r without deletion has an associative lift.
The forward implication uses maps containing a single key. The reverse follows
by checking each key independently. Empty map is the identity.

For r:V×V⇀V⊥ that can delete or fail, analyze r̂ on the full lifted domain,
including definedness, not just r on successful collisions. Deletion can make a
previously absent side reappear in another grouping. For r(v,w)=⊥ when v=w,
otherwise v, values a,a,b (a≠b) produce b under left association and ⊥ under
right association. This disproves unrestricted merge reassociation.

Left/right override are associative and idempotent on values, but generally
not commutative. A subtraction resolver fails associativity even without
removal: (10-3)-2=5, while 10-(3-2)=9. Effectful resolvers need their own trace
contract even when their value-level arithmetic is associative.

If there is a dependent payload rule V(k), the resolver must be closed in
V(k) for each key. If a stronger invariant relates the *stored representative's
metadata* to its value, retaining a left key with a right payload can violate it.
Such a constrained map requires a compatible resolver/representative policy or
a checked error; logical key equality alone is insufficient.

## 3. Representatives and join isomorphisms

Default overlap selects the left stored key. A right-biased value winner does
not imply a right key representative. Right-only bindings retain the right key.
An inner join returns the left key and both payloads, conceptually
(&K, &VL, &VR) with independent borrowing lifetimes.

Join commutativity needs a payload swap and may change the stored key. Join
associativity requires an explicit isomorphism ((a,b),c)↔(a,(b,c)); these are
not identical Rust types. A count-only key match may ignore representatives
but still cannot ignore domain mismatch, errors or resolver effects.

Restricting by a pure key predicate is idempotent. Map key projection forgets
payloads. Value projection can have duplicates: it is naturally a sequence or
bag under a declared traversal, not automatically a set.

## 4. Lazy execution and materialization

A pure borrowed join may stream matching references without cloning payloads.
Sorted sources use merge/seek; hash sources use probe plans. Scanning the right
source does not authorize returning its key when the contract selects the left.
User hashing/comparison and payload interior mutation are not automatically pure.

A lazy resolver expression may invoke callbacks again on repeated traversal;
“once per key” means once per traversal of the consumed logical position, not
once for the lifetime of the expression. Prepared/cached results are separate
objects. State callback order (ascending for a sorted profile; otherwise a named
or unspecified traversal), error precedence, cancellation and prefix behavior.

For fallible all-or-nothing materialization, stage results before publishing a
new owner. Returned-error rollback does not promise rollback of side effects,
panics, allocation aborts or user-owned interior state. Ordinary borrowed inputs
remain structurally unchanged; consuming variants state recoverable ownership.

## 5. Existing capabilities and acceptance

Use MapTypes, LookupRef<Q>, ValueRef<Q>, Entries and OrderedEntries. Do not
replace them with the reports' MapGet/Get/SortedMapEntries names. Ordinary and
adaptive storage families keep current freeze partners. Proposed MapView owns
expression composition, not the existing inherent collection methods.

Source-backed after Phase `E2`:

- **Profiles.** `FrozenMap<K, V, P>` and `MutableMap<K, V, P>` select the map
  engines through a profile marker. `MapProfile<K>::Frozen<V2>` is a generic
  associated type, so code generic over a profile can name the frozen map of
  another value type. This is what the heterogeneous `join` scenario uses:
  it combines a `P::Frozen<A>` and a `P::Frozen<B>` into a `P::Frozen<C>`.
  The scenario is asserted for `Stored`, `Hashed<S>` and `Intervals`
  (`T-PROFILE_GAT_JOIN-004`, `T-PROFILE_GAT_JOIN-007`,
  `T-INTERVAL_GAT_JOIN-001`). It is a test of the type-level contract, not a
  public stored-map `join` method. See
  [terminology](terminology.md#profile-markers-and-family-aliases).
- **Batch value reads.** `BatchValueRef<Q>` obeys [BATCH-PARITY] in
  [sets](sets.md#batch-reads).
- **Ordered ranges.** Ordered maps accept `OrderedBounds` and obey
  [ORD-RANGE-PARITY] in [sets](sets.md#ordered-ranges).
- **Interval maps.** `FrozenIntervalMap` implements `align_with`, `try_align_with`,
  `overlay`, `union_with`, `intersection_with`, `restrict`, `remove` and
  `map_values` over an ordered domain. Public `align_with` receives
  `Aligned<&T, &U>` and never sees both-absent gaps (`ADR-0027`); crate-private
  `lift_with` retains gap synthesis for `ProductSet::complement`.
- **Stored map algebra and `MapView`.** `crates/frost-core/src/map_view.rs`
  provides `#![no_std]` `Aligned`, `MapSource`, `MapView`, and lazy joins;
  `crates/frost-stored/src/map_algebra.rs` provides `merge_left`,
  `merge_right`, `union_with`, `union_with_partial`, `try_union_with`,
  `try_union_with_partial`, `align_with`, `try_align_with`, `inner_join`,
  `left_join`, `full_join`, `intersection_by_key`, `difference_by_key`, and
  consuming zero-`Clone` `into_*` methods on `FrozenOrderedMap` (`alloc`) and
  `FrozenHashMap` (`std`).

Tests: presence versus present-None; first-key/last-construction-value versus
merge resolution; resolver call counts and effect order; key-dependent payload
validity; non-Clone values; joins up to explicit tuple maps; domain-conversion
collisions; returned-error versus panic; and differential sorted/hash plans.
