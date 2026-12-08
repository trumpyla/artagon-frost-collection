---
id: FROST-ALG-FROZEN
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Frozen values as a lifecycle refinement

Frozen is not a new algebraic carrier. It constrains the structural access and
ownership of a representation of a set, map, sequence, bag, relation or BiMap.
Its denotation still comes from that underlying domain and invariant.

## 1. Typed transitions, not a universal unary operator

For a particular family and plan, specify

    freeze_p : Mutable_R ⇀ Frozen_S
    recover_q : Frozen_S ⇀ Mutable_R'   (when supported).

[FROZEN-DENOTE] On successful freezing of an already well-formed family,
α_S(freeze_p(x))=α_R(x), with representative/payload guarantees stated separately.
Raw input construction may first normalize duplicate/order constraints according
to a named policy. It is not the same operation as freezing a lawful family.

freeze(freeze(x))=freeze(x) can be ill-typed because freeze takes a mutable
family and returns a different type. Do not advertise generic idempotence on
Rust APIs. A normalization may be idempotent, or an exact retaining plan may
preserve denotation; neither implies a universal Frozen endofunction.

Where a thaw/recovery exists, semantic round trips do not establish a full
representation isomorphism. Capacity, adaptive thresholds, allocation identity,
encoding or cost may change. The current adaptive ordered map freezes to
FrozenOrderedMap, whose ordinary thaw returns MutableOrderedMap; returning to
an adaptive profile is explicitly different. Do not promise a universal inverse.

## 2. Exact wrappers, families, encoded types and queries

| Kind | Current/proposed meaning |
| --- | --- |
| Frozen<B> | Implemented exact-backend wrapper with sealed Eligible admission and consuming into_inner |
| Named frozen family | Implemented ordinary mutable/frozen partner contracts |
| Adaptive frozen profile | Implemented explicit representation policy; partner behavior documented individually |
| Frozen bag, multimap, set multimap, bimap | Implemented in Phase `E2`; partners selected by profile (section 6) |
| Frozen interval set, interval map, cyclic set, product set | Implemented in Phase `E2`; [IV-PHASE] in [intervals](intervals.md#24-mutable-interval-set) refines [FROZEN-DENOTE] |
| FrozenIntSet | Implemented encoded eager set, full-value IntKey codec, sharing and checked result policies |
| IntSetExpr / generic SetView | Proposed computation; not an already materialized set |
| FrozenIntSetView | Separate proposed validated storage view; not a synonym for IntSetExpr |
| PersistentIntSet | Separate proposed persistent family; not all frozen values have its intended update costs |

Consult the [Frozen API guide](../../../crates/frost-core/docs/frozen-api.md) for actual method and recovery
contracts. No universal FrozenValue, FrozenCollection or FrozenValueDomain trait
is introduced here. New semantic interfaces belong only where an executable
consumer needs them.

## 3. What freezing does not prove

[FROZEN-STABLE] No structural mutation through the frozen API does not imply
stable payload state or stable identity fields reachable through interior
mutability. Hash/order-relevant fields must remain stable while indexed.
A foreign validator returning Ok once does not establish lifetime-long validity.

Frozen does not imply deep immutability, pinning, zero allocations, cheap clones,
portable serialization, thread safety, or current revocation data. Existing
Send/Sync auto traits follow contained types and the target's actual Arc/Rc
choice; do not add blanket unsafe implementations from algebraic arguments.

## 4. Materialization and persistence

Materialization constructs a result container. Its elements can be borrowed,
shared-owned, decoded, moved or cloned. FrozenVec<&T> is materialized but still
borrows T; an Arc<T> removes one container-lifetime dependency while possibly
sharing mutable interior state. Ownership independence and semantic stability
are different observations.

Persistent representation retains old logical versions through sharing. An Arc
around an entire collection alone is not a path-copy tree. Current changed
Chunked integer results share untouched payload containers while copying a flat
directory. That implementation must not be described as logarithmic tree-path
updating. Retained versions retain storage and eventual destruction costs.

## 5. Frozen algebra and result policy

A frozen result may be returned by a pure operation without modifying its
inputs. Output policy can reject a representation even when a mathematical
identity would return an operand. Every identity shortcut must satisfy that
policy before reusing storage. Logical equality does not include a storage
variant, but representation diagnostics remain observable where exposed.

Auto construction and Auto output planning differ: the latter may reuse an
eligible empty Chunked operand. Do not strengthen empty-set algebra into an
unsupported Sorted-normalization requirement. Forced policies must still be
honored. The formal model does not change production behavior to make every empty
result Sorted.

SnapshotStore has sealed payload admission through the marker `SnapshotValue`
(source-backed, `crates/frost-core/src/frozen.rs`). The marker is a firewall
between frozen and live values: a type that is not admitted fails to compile
as a snapshot payload (`E0277`). An arbitrary aggregate or query expression is
not eligible. The admitted set after Phase `E2` is:

- `Frozen<B>` for every `Eligible` backend B;
- the frozen stored families: vector, inline vector, ordered and hash set and
  map, adaptive hash map, ordered and hash bag, and the four frozen multimaps;
- `BimapEngine<LS, RS>` when both sides implement `SnapshotBimapSide`;
- `FrozenIntSet`, `FrozenIntervalSet`, `FrozenIntervalMap` and `CyclicSet`;
- recursively, `ProductSet<V, R>`, `Scoped<C, S>` and `ProductRegion<A, B>`
  when their components are admitted, and `Interval<V>`.

Not admitted: every mutable collection (including `IntervalSet` and
`IntervalMap`), every live concurrent collection, and `RawIntervalMap`,
because an uncoalesced map has no canonical form to publish. The seal is a
workspace convention for facade dependents; no `unsafe` code relies on it.
Admission says that the structure is frozen. It does not say that payloads are
deeply immutable ([FROZEN-STABLE]). A new payload admission needs its own
ownership and cross-version review. A retained in-memory snapshot does not
establish a transaction across separately published stores.

Evidence: `T-CONCURRENT-005`, `T-STORED_E2_CONTRACTS-006` and
`T-REGION_OPS-011`, plus compile-fail doctests for the rejected types.

## 6. Profiles and fixed partners

This section is source-backed (`crates/frost-core/src/profile.rs`,
`crates/frost-stored/src/profile.rs`, Phase `E2`). A profile marker names, for
each key type, the frozen engine and the mutable engine of a family. The
freeze partner of a collection is therefore a property of its type, as
section 1 requires, and not a runtime choice. The markers, the Option A
traits and the family aliases are listed in
[terminology](terminology.md#profile-markers-and-family-aliases).

[PROF-ADDITIVE] Profile selection is a function of the profile and the key
type only:

- An alias resolves to one concrete engine. `FrozenSet<K, Stored>` is
  `FrozenOrderedSet<K>`; `FrozenMap<K, V, Hashed<S>>` is
  `FrozenHashMap<K, V, S>`.
- The reverse engine maps (`FrozenSetEngine`, `FrozenMapEngine`) name the
  profile of an engine, and the profile's associated type is that engine
  again. The round trip is the identity.
- Enabling a Cargo feature adds markers and implementations. It never changes
  the engine, representation, hasher, bounds or freeze partner that an
  existing profile selects.
- A profile that has no mutable engine implements no `Mutable*Profile` trait,
  so a request for the missing partner fails to compile (`E0277`) and does
  not fall back to another engine.

Evidence: `T-PROFILE_GAT_JOIN-001` to `T-PROFILE_GAT_JOIN-009` and
`T-BIMAP_CONFORMANCE-009`, `-010`. These tests assert alias resolution and
partner types. The additive-feature clause is checked by building the feature
combinations, which is a build gate and not a law test.

## 7. Rejected-input recovery

This section is source-backed. A fallible operation that consumes its input
returns the input when it refuses.

[REJECT-OWNERSHIP] A consuming constructor, conversion or mutation that
returns an ordinary error returns `Rejected { input, error }`. `input` is the
value the caller passed, with the same elements in the same order; no element
is cloned or dropped. The receiver of a refused mutation denotes the same
value as before the call. The guarantee covers returned errors only. It does
not cover a panic in caller code, an allocation abort, or side effects of
callbacks.

Landed instances: bag construction and `try_add`
([bags](bags.md#landed-bag-family)); bimap `try_from_pairs` and
`try_union_owned` ([BiMaps](bimaps.md#5-landed-bimap-family)); interval-map
and product-set disjoint construction and `IntervalMap::try_insert`
([IMAP-RECOVER] in [intervals](intervals.md#33-laws)); and the consuming
integer-bridge plan, which returns the interval set with the error.

Evidence: `T-BAG_OPS-012`, `-014`, `-017`, `-018`, `-021`, `-022`,
`T-BIMAP_CONFORMANCE-007`, `T-DISJOINT-004` and `T-REGION_OPS-009`. The
identifiers `PROF-ADDITIVE` and `REJECT-OWNERSHIP` come from the Phase `E2`
design record; the statements here follow the landed rustdoc contracts.

## 8. Acceptance

Test semantic and representative preservation; fixed partners; exact-wrapper
native semantics; rejected-input recovery; non-Clone/non-Default payloads;
interior-mutability boundaries; partial iterators and destructor behavior;
old-version retention; explicit result policies; and target-specific auto traits.
Miri/Loom/Kani evidence remains separate from the finite mathematical model of
phase transitions. No such Rust verification is claimed by this document.
