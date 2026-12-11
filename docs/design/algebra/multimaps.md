---
id: FROST-ALG-MULTIMAPS
kind: spec
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-11
---

# Multimap fibers and relation algebra

This chapter uses three logical names for the fiber kinds: **SetMultiMap**,
**BagMultiMap**, and **SeqMultiMap**. They are the research names of
2026-11-09 and stay in the formal text as carrier names. The Rust names follow
the 2026-12-01 ADR: `FrozenMultimap`/`MutableMultimap` for sequence fibers and
`FrozenSetMultimap`/`MutableSetMultimap` for set fibers. Phase `E2`
implemented those two families; section 7 gives the landed contract. Wave W2
(`ADR-0025`) landed the bag-fiber family (`FrozenOrderedBagMultimap`,
`MutableOrderedBagMultimap`, and under `std` `FrozenHashBagMultimap`,
`MutableHashBagMultimap` in `crates/frost-stored/src/family/bag_multimap.rs`),
its checked weighted composition (`[BAGREL-COMP]`), and admitted closure forms
(`[CLOSURE-STABLE]`). The older MutableSeqMultiMap/ListMultiMap
spellings stay historical.

The logical carrier is MultiMap(K,F): finite-support maps into a fiber F with
empty element 0_F. The choice of F is part of the type's meaning.

## 1. Empty-fiber convention and counts

[MM-SUPPORT] For the canonical semantic family, absent iff empty:
lookup(k)=absent exactly when the fiber is 0_F. Removing its last member removes
the group. The landed families obey this rule (section 7). It is a
normalization rule of those families, not a claim about every native
multimap or Map<K,Vec<V>>. A native source that distinguishes absent from an
explicit empty fiber retains that distinction until an explicit conversion.

The same convention is an established library contract: a key is present only
with at least one value, and removing the last value removes the key
(`SRC-PRIOR-GUAVA-MULTIMAP`). That library also treats any two empty multimaps
as equal across fiber kinds. Frost does not adopt that rule: the fiber is part
of the type's meaning, and the selected families are distinct types.

Count independently: number of nonempty groups; number of distinct pairs;
number of occurrences (bag/sequence); and size of each fiber. A method named
len cannot silently switch between them. Per-fiber counts fitting a machine
word does not prove a global total fits.

## 2. Set-valued fibers

SetMultiMap(K,L) with normalized empty fibers is isomorphic, at membership level,
to Rel(K,L)=P_f(K×L): (k,l)∈R iff l∈M(k). Pointwise fiber union, intersection,
difference and XOR are the corresponding pair-set operations. Removing whole
keys is different from subtracting matching pairs; name the operation.

[REL-COMP] For R⊆K×L and S⊆L×M,

    S ∘ R = {(k,m) | exists l: (k,l)∈R and (l,m)∈S}.

Composition is associative and distributes over pair union. Multiple middle
witnesses collapse to one Boolean output pair. This does not preserve the set,
count, order or identity of derivation witnesses unless they are an explicit
additional payload. Reverse relation swaps endpoints; it is not generally a
BiMap. Projection to keys/values deduplicates in the set profile.

## 3. Bag-valued fibers

BagMultiMap(K,L) is a finite-support multiplicity function R:K×L→N. Pointwise
sum/max/min/monus have the bag definitions. Weighted composition is

    (S ∘ R)(k,m) = Σ_l R(k,l) × S(l,m).

[BAGREL-COMP] Associativity follows by rearranging the finite double sum and
using distributivity/associativity of natural arithmetic. Addition represents
alternative derivations and multiplication combines witnesses along a path.
Boolean support forgets derivation multiplicity; it must not be used when
explanations, accounting or duplicate-sensitive queries observe counts.

A BagMultiMap is a relation with natural-number weights, and Z^(K×L) is its
signed counterpart for changes (see [bags](bags.md)). Iterating weighted
composition to a fixed point is a separate operation with its own admission
rule, [CLOSURE-STABLE] in [computed sets](execution-and-computed-sets.md).

A bounded implementation checks every product, sum and aggregate. Error traces
and resource use do not inherit the natural-number equalities automatically.
Negative differential weights require a different carrier and maintenance
contract; they are not valid stored bag counts.

## 4. Sequence-valued fibers

SeqMultiMap(K,V) uses Seq(V) fibers. Pointwise concatenation is associative and
not commutative. Grouped sequences preserve per-key order, not the original
global interleaving of entries for different keys. Flattening therefore needs
a declared group order; grouping then flattening is not an inverse to an arbitrary
input sequence.

A sequence-valued composition must define witness order explicitly. For a
nested-loop variant, enumerate each left fiber occurrence in order, then the
matching right fiber in its order. Preserve duplicates. Do not reorder this
into hash-join encounter order or infer Boolean relation laws for its traces.
Restrictions and projections state whether they retain duplicates and order.

## 5. Group and pair representatives

For a binary grouped operation, choose the left group-key representative if the
left contains that group and the output group survives; otherwise choose the
right group key. Values inside the group follow the selected fiber's policy.

This may pair the left group's key object with a right-only value object. It is
a logically valid pair but not necessarily an original stored tuple object.
Return independently borrowed fields or an owned pair, never promise a reference
to a tuple that was not stored. A flat pair-source contract can instead retain
left/right original pair representatives, but that is a different observation
profile and conversion must disclose the change.

For relational composition with multiple witnesses, a representative-producing
terminal needs a declared witness-selection policy. A membership-only plan may
discard witnesses. It cannot later reconstruct an audit explanation merely from
the membership bit. Input/domain order alone need not order witness objects.

## 6. Constraints and validation

Joint invariants involving a group key's metadata and its payload need closure
checks beyond per-value validity. Multimap key and member domains are independent;
a “principal → roles” map cannot be composed with “resources → permissions” just
because both middle encodings are u32.

Tests: normalized empty fibers versus native present-empty; pair-versus-key
subtraction; duplicate witnesses; bag products/sums and overflow; per-key/global
order; group/value representatives from different operands; composition of
compatible and incompatible middle domains; and witness-preserving versus
membership-only terminals.

## 7. Landed multimap family

This section is source-backed (`crates/frost-stored/src/family/multimap/`,
Phase `E2`). There are eight types: frozen and mutable, sequence fiber and set
fiber, each over the ordered engine and, with `std`, the hash engine. The
aliases `FrozenMultimap<K, V, P>`, `MutableMultimap<K, V, P>`,
`FrozenSetMultimap<K, V, P>` and `MutableSetMultimap<K, V, P>` select them
through `MultimapProfile<K>` and `MutableMultimapProfile<K>` for the `Stored`
and `Hashed<S>` profiles.

Contract of the landed family:

- **Support.** A key is present iff its fiber is nonempty, and removing the
  last value of a key removes the key ([MM-SUPPORT]). `get_values` returns a
  borrowed slice and returns the empty slice for an absent key; it does not
  allocate. The two answers are the same observation in this family.
- **Sequence fiber.** The fiber keeps insertion order and duplicates
  (section 4).
- **Set fiber.** The fiber is strictly ascending by `V: Ord` and keeps the
  first inserted representative of equal values (section 2).
- **Key representative.** The first inserted key of an equivalence class is
  kept (section 5).
- **Counts.** `distinct_keys_len` counts nonempty groups and
  `total_values_len` counts stored values. No method is named `len`
  (section 1).
- **Storage.** A frozen multimap stores all fibers in one compressed sparse
  row (CSR) buffer: one boxed slice of values and one boxed slice of fiber
  offsets. The offsets slice is empty when there is no fiber.
- **Reads.** All eight types implement `MultimapSliceRef<Q>` and
  `BatchMultimapSliceRef<Q>` ([BATCH-PARITY] in
  [sets](sets.md#batch-reads)). The frozen types are `SnapshotValue` payloads.

`compose` on a frozen set multimap implements [REL-COMP]. The receiver is
R ⊆ K×L, and the argument is any S that implements `MultimapSliceRef` over the
middle type, so a sequence-fiber multimap is read as the relation of its
values. The result is the set multimap S∘R:

- a key whose image is empty is omitted ([MM-SUPPORT]);
- each image is ascending and has no duplicates, so several middle witnesses
  give one output pair;
- the result keeps the left key representative, and among equivalent output
  values it clones the first one reached in (middle, value) traversal order.
  This is the declared witness-selection policy that section 5 requires.

`compose` returns membership only. It does not return witnesses, counts or
derivation order. [BAGREL-COMP] stays a formal law with finite-model evidence
and no Rust implementation.

Evidence: `T-MULTIMAP_OPS-001` to `T-MULTIMAP_OPS-019` in
`crates/frost-stored/verification/metadata/catalog.json`, and
`T-STORED_E2_CONTRACTS-004` at the facade. Composition is compared with an
independent join on every pair of small relations (`T-MULTIMAP_OPS-005`) and
checked for associativity and identities (`T-MULTIMAP_OPS-002`).

Encoded CSR multimaps (`FrozenIntMultimap<K, V>`, `FrozenIntSetMultimap<K, V>`,
and `IntFibers`) landed in Phase `E3` (`crates/frost-integer/src/integer/multimap.rs`,
re-exported at `frost::integer` and selected by `MultimapProfile<K> for Encoded`,
verified by `T-RANKED_MULTIMAP-001`..`017`). They share `IntRankedKeys` and
`RankIndex`, implement `MultimapSliceRef<K>`, `BatchMultimapSliceRef<K>`,
`SnapshotValue`, and `FrozenIntSetMultimap::compose` over any
`MultimapSliceRef` right operand, and return non-`Clone` inputs intact on
codec or budget rejection.

Not implemented on `FrozenSetMultimap`/`FrozenMultimap`: pointwise fiber
union, intersection, difference, and XOR as multimap methods, and the reverse
relation. Bag-fiber multimaps (`FrozenOrderedBagMultimap`,
`MutableOrderedBagMultimap`, `FrozenHashBagMultimap`, `MutableHashBagMultimap`),
checked weighted composition (`[BAGREL-COMP]`), and admitted closure forms
(`[CLOSURE-STABLE]`) landed in Wave W2 (`crates/frost-stored/src/family/bag_multimap.rs`,
verified by `crates/frost-stored/tests/contracts_seq_bag_multimap.rs`).
