---
id: FROST-ALG-BIMAPS
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# BiMap algebra: finite partial bijections

BiMap(K,L) consists of finite relations R⊆K×L satisfying:

    (k,l1),(k,l2)∈R ⇒ l1=l2
    (k1,l),(k2,l)∈R ⇒ k1=k2.

Both sides are key domains. Values valid individually do not establish these
collection-level constraints. Phase `E2` implemented the family under the
2026-12-01 ADR names: the frozen `FrozenBimap` (an alias of `BimapEngine`) and
the mutable `MutableOrderedBimap` and `MutableHashBimap`. Section 5 gives the
landed contract. The research spellings MutableBiMap and FrozenBiMap are
historical. Of the operations below, `inverse` and checked union are
implemented; the others are proposed.

## 1. Closed operations

| Operation | Output / precondition |
| --- | --- |
| inverse(R) | BiMap(L,K), endpoint pairs swapped |
| intersection_pairs(R,S) | BiMap(K,L), equal logical pairs only |
| difference_pairs(R,S) | BiMap(K,L), remove equal logical pairs only |
| restrict_left(R,A) | Retain pairs whose left endpoint is in A |
| restrict_right(R,B) | Retain pairs whose right endpoint is in B |
| compose(R,S) | S∘R in BiMap(K,M), compatible middle key domains |

[BIMAP-CLOSED] Pair subsets preserve both uniqueness implications. Composition
preserves them too: uniqueness of a right endpoint for k follows successively
from functionality of R and S; reverse uniqueness follows from their converse
functionality. Inverse is involutive.

[BIMAP-IDENTITY] R⁻¹∘R is identity on dom(R), and R∘R⁻¹ is identity on ran(R).
These are *partial* identities, not identities over every possible key. A finite
universe U supports a global identity relation; unrestricted finite partial
bijections on an infinite key domain do not contain the infinite identity.
Composition is associative; inverse(S∘R)=inverse(R)∘inverse(S).

“Difference by left key” is not pair difference. With R={(a,1)} and S={(a,2)},
pair difference keeps (a,1), while deleting all S left keys removes it. Keep
these names distinct even if their storage algorithms share primitives.

## 2. Checked union and conflicts

Define compatible(R,S) iff the pair union is functional both ways. Then

    try_union(R,S) = R∪S when compatible, otherwise Conflict.

Reject left conflict, right conflict, or simultaneous two-sided conflicts.
Compatible union retains the left pair representative on an equal logical pair.
A result with arbitrary pairs is a relation, not a secretly relaxed BiMap.

[BIMAP-PARTIAL] Checked union is associative as a *partial operation's domain
and successful logical result*: either grouping succeeds iff R∪S∪T is a partial
bijection. Proof: adding pairs cannot repair an existing uniqueness conflict;
every intermediate union is a subset of the final union. Its chosen first
conflict diagnostic or callback order need not be associative.

Checked XOR is different. Let R={(a,1)}, S=T={(a,2)}. (R XOR S) is invalid, so
left-associated checked evaluation fails; S XOR T is empty, so right-associated
evaluation succeeds with R. Therefore a final relation-level XOR cancellation
does not preserve the definedness of binary checked BiMap evaluation.

Replacement/upsert that evicts conflicting pairs is not union: it removes data
and can retain different endpoint objects. The external bimap crate's native
insertion policy must not silently define Frost's proposed algebra policy.
Existing libraries expose three different behaviours under similar names:
rejection that leaves the map unchanged, eviction that can remove up to two
pairs and shrink the map, and bulk insertion that keeps earlier entries when a
later one is rejected (`SRC-PRIOR-GUAVA-BIMAP`, `SRC-BIMAP-063`). Only the
first is a step of try_union.

### Compatibility

[BIMAP-COMPAT] compatible(R,S) holds iff both mixed products are partial
identities:

    S ∘ R⁻¹ ⊆ 1_L    and    S⁻¹ ∘ R ⊆ 1_K.

Proof: S∘R⁻¹ relates l to l' exactly when some k has (k,l)∈R and (k,l')∈S.
It lies inside the identity iff no left endpoint has two right endpoints in
R∪S. The second product does the same for right endpoints.

This is the compatibility relation of inverse-semigroup theory, in which the
idempotents of the partial bijections on a set are the partial identities, and
try_union is the compatible join (`SRC-PRIOR-LAWSON-PRIMER`, sections 2.1 and
2.3). The local identities of [BIMAP-IDENTITY] are those idempotents:
R⁻¹∘R = 1_dom(R). The established names are aliases; try_union stays the
proposed spelling.

Three consequences:

- **Orthogonal operands.** If R and S share no left endpoint and no right
  endpoint, both mixed products are empty, so they are compatible and R∪S is a
  disjoint union. A plan that can establish disjoint endpoint sets, for
  example from disjoint key ranges, needs no pair comparison.
- **No transitivity.** {(a,1)} and {(a,2)} are each compatible with the empty
  BiMap and not with each other (`CX-BIMAP-COMPAT-TRANSITIVE`). An n-ary
  try_union succeeds iff every pair of operands is compatible, because a
  uniqueness conflict involves two pairs and each lies in one operand.
  Checking each operand against the union built so far is sufficient.
  Checking every operand against one common operand is not.
- **Composition distributes.** For compatible R and S and any BiMap T on a
  matching middle domain, T∘(R∪S) = (T∘R)∪(T∘S) and (R∪S)∘T = (R∘T)∪(S∘T), and
  each right side is a union of compatible BiMaps. This follows from
  [REL-COMP] and [BIMAP-CLOSED]. It is a statement about logical pairs;
  conflict diagnostics and the representative of an equal pair follow the
  union's own rule.

## 3. Representatives, ownership and construction

Inverse swaps the actual selected endpoint observations. A simple composition
selects the outer left representative from R and outer right representative
from S at the unique compatible middle class; it need not preserve a middle
object or allocate an output pair in advance. Borrowed pair fields can have
different source lifetimes.

A borrowed checked union can validate and build a new owner while leaving input
structures untouched on an ordinary error. A streaming union is not a globally
validated BiMap before all constraints are checked: a later right-endpoint
conflict can invalidate what looked valid in a prefix. Either stage/validate
first or expose a provisional relation stream with explicit completion status.
Do not publish a frozen BiMap from an unvalidated prefix.

Consuming insertion/construction has separately specified error recovery. If
staging permits input recovery, state that; otherwise state which accepted and
rejected values were moved or dropped. A returned conflict guarantee does not
cover callback side effects, panics or allocation aborts.

## 4. Conversion and tests

Changing either endpoint through a many-to-one conversion can introduce a
conflict. Key-only injectivity on occupied endpoint classes suffices for logical
uniqueness, but the conversion must also preserve the requested representatives
and runtime domain compatibility.

Tests: enumerate finite partial bijections; validate both projections against
a relation oracle; check inverse, local identities and composition; distinguish
pair/key restrictions; verify partial union definedness; reproduce checked-XOR
failure; cover both conflicting endpoints and duplicate equivalent pairs;
exercise non-Clone fields, returned errors, partial consumption and drops in
the Rust implementation.

## 5. Landed bimap family

This section is source-backed (`crates/frost-core/src/bimap.rs`,
`crates/frost-stored/src/family/bimap/`, `crates/frost-integer/src/integer/bimap.rs`,
Phase `E2` and Phase `E3`).

**Carrier.** `BimapEngine<LS, RS>` joins a left side and a right side. A bimap
of n pairs numbers its pairs 0..n; each side stores its key of each pair and an
index from keys to pair numbers. A lookup on one side finds the pair number,
and the other side returns its key. Pair numbers are not observable: equality
and hashing compare the logical set of pairs.

**Sides and profiles.** A side is chosen for each endpoint independently
through `BimapSideProfile<K>`: `Stored` gives `OrderedBimapSide<K>`,
`Hashed<S>` gives `HashedBimapSide<K, S>`, and `Encoded` gives
`EncodedBimapSide<K>` (`crates/frost-integer/src/integer/bimap.rs`, re-exported
at `frost::integer::EncodedBimapSide`). The alias is
`FrozenBimap<L, R, PL, PR> = BimapEngine<PL::Side, PR::Side>`, so all nine
ordered `(PL, PR)` combinations across `{Stored, Hashed<S>, Encoded}` are
instances of one engine. The side protocol traits are sealed, so no caller can
supply a side that breaks the two uniqueness implications.

**Observations and Tier 1 side protocols.** `len`, `is_empty`, `contains_left`,
`contains_right`, `get_by_left`, `get_by_right`, the key sets `left_set` and
`right_set`, the reference pair iterator `pairs`, and the view pair iterator
`pair_views`. In Phase `E3` Wave `E3.1`, `frost-core` extended the sealed side
protocols so reference sides and decoding sides share one equality, union, and
ordered-hash contract without weakening borrowed reference traversal:

- `BimapSideInspect::KeyView<'a>: Borrow<Self::Key>` and
  `key_view_at(&self, pair: usize) -> Self::KeyView<'_>` yield `&'a K` for
  stored/hashed sides and a decoded `K` for encoded sides, backing
  `BimapEngine::pair_views`.
- `SortedBimapSide` widened its supertrait to `BimapSideInspect` and added
  required `sorted_pair(&self, rank: usize) -> usize` (no default), driving
  order-independent `Hash` over ascending logical left keys.
- `SidePlanCause { Codec, Capacity, Domain }` and
  `SidePlanError::Invalid { index, cause }` supply neutral core failure data
  mapped to `BimapError::LeftInvalid { index, cause }` and
  `BimapError::RightInvalid { index, cause }` (re-exported at `frost::bimap`),
  so invalid codecs or domain budgets never masquerade as duplicate conflicts.

**Laws as implemented.**

- [BIMAP-CLOSED], inverse clause: `inverse(self)` swaps the two sides in O(1)
  with no allocation. It is involutive, and `get_by_left` on the inverse is
  `get_by_right` on the original.
- [BIMAP-PARTIAL] and [BIMAP-COMPAT]: `try_union(&self, &other)` and
  `try_union_owned(self, other)` succeed exactly when the two operands are
  compatible. A pair of `other` equal to a pair of `self` keeps the keys of
  `self` (left representative). The union keeps the side settings of `self`,
  for example its hashers. Validation and planning finish before any key is
  cloned or moved.
- Construction: `try_from_pairs(pairs)` succeeds exactly when the input list
  is a partial bijection. An exact duplicate pair is a conflict, not a
  deduplication.

**Conflicts and invalid inputs.** `BimapError` reports the first conflict on
each side by input position: `LeftConflict { first, second }`,
`RightConflict { first, second }`, or `BothConflict { left, right }`. For a
union the positions index the pairs of `self` followed by the pairs of `other`.
`LeftInvalid { index, cause }` and `RightInvalid { index, cause }` report
per-side codec, capacity, or domain rejection (`SidePlanCause`), and
`LeftCapacity`, `RightCapacity` and `Capacity` report storage that cannot be
reserved. The enum is non-exhaustive. As [BIMAP-PARTIAL] states, the chosen
diagnostic is not part of the associative law.

**Ownership.** Both sides plan from borrowed keys before either side takes
ownership. A rejected `try_from_pairs` returns every input pair in input order
in the input allocation, and a rejected `try_union_owned` returns both
operands; no key is dropped ([REJECT-OWNERSHIP] in
[frozen values](frozen.md#7-rejected-input-recovery)).

**Lifecycle.** `MutableOrderedBimap::try_insert` and
`MutableHashBimap::try_insert` reject a conflicting pair before writing and
leave both indexes unchanged; they never evict. `freeze` and `BimapThaw::thaw`
move keys between the mutable and frozen forms without comparing, hashing or
cloning them. `BimapThaw` exists for ordered–ordered and hashed–hashed
bimaps. A mixed-side frozen bimap has no mutable partner. There is no
`MutableBimap` alias. `BimapEngine<LS, RS>` is a `SnapshotValue` when both
sides implement `SnapshotBimapSide`.

Evidence: `T-BIMAP_CONFORMANCE-001` to `T-BIMAP_CONFORMANCE-010` in
`crates/frost-stored/verification/metadata/catalog.json`, `T-LIB-098` to
`T-LIB-102` in `crates/frost-integer/verification/metadata/catalog.json`, and
`T-ENCODED_BIMAP_CONFORMANCE-001` to `T-ENCODED_BIMAP_CONFORMANCE-002` in
`crates/frost-collections/verification/metadata/catalog.json`: conformance for
all nine `{Stored, Hashed<S>, Encoded}` side combinations, the logarithmic
comparison bound of ordered lookup, independence of projection and hash from
pair numbers, move-only rejection recovery, and rejection before writing in the
mutable form.

Not implemented: `compose`, `intersection_pairs`, `difference_pairs`,
`restrict_left`, and `restrict_right`. [BIMAP-IDENTITY] and the composition
clause of [BIMAP-CLOSED] keep their finite-model evidence only.
