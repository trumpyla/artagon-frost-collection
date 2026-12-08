# frost-trie

`frost-trie` holds the frozen prefix tries of the `Prefix` profile: exact
sets and maps over byte-string and UTF-8 keys with prefix queries. It is an
internal Tier 2 package. Applications use the facade
[`frost-collections`](../frost-collections/README.md) and its `prefix`
feature.

[ADR-0020](../../docs/design/adr/0020-exotic-frozen-structures-activation.md)
activates the package in Phase `E5` (`T51`). The package is `#![no_std]`,
always uses `alloc`, and enforces `#![forbid(unsafe_code)]`. Its only normal
dependency is `frost-core` with `alloc`: there is no external dependency, no
`frost-domain` or `frost-buf` dependency, and no edge to another Tier 2
package.

## Contents

- **`Prefix` profile marker:** Frozen-only Option A profile (`SetProfile`, GAT
  `MapProfile`, `BimapSideProfile`). Instantiating any `Mutable*` family alias
  or bag/multimap alias with `Prefix` fails at compile time with `E0277`.
- **`FrozenPrefixSet<K>` & `FrozenPrefixMap<K, V>`:** Flat depth-first preorder
  compressed radix trie (`u32` node/edge indices, contiguous byte arena) over
  byte-string and UTF-8 keys (`PrefixKey`, `PrefixQuery`, `PrefixBytes`,
  `newtype_prefix_key!` for `String`, `Box<str>`, `Vec<u8>`, `Box<[u8]>`, and
  newtypes). Supports binary `0x00`/`0xFF` bytes and the empty key `""`/`b""`,
  guarantees UTF-8 character-boundary slices on `str` queries, collapses
  duplicates (`[SET-REP]`, last value wins on maps), and shares the trie in
  O(1) across `keys_set()` and `map_values()`.
- **Zero-allocation prefix queries:** Implements `PrefixCount`, `PrefixLookup`,
  `PrefixMapLookup`, `SetContains`, `BatchContains`, `ValueRef`,
  `BatchValueRef`, `Len`, and local `SnapshotValue` with `O(|q|)`
  allocation-free `longest_prefix`, `longest_prefix_entry`, `common_prefixes`,
  `common_prefix_entries`, `prefix_count`, `values_with_prefix -> &[V]`, and
  `for_each_key_with_prefix` (plus iterators `Keys`, `Iter`, `CommonPrefixes`,
  `CommonPrefixEntries`).
- **Ownership recovery and bimap composition:** `try_from_sorted_unique`
  validates strict byte order before commitment and returns non-`Clone` inputs
  intact with zero drops via `Rejected<I, PrefixBuildError>`. `PrefixBimapSide<K>`
  implements `BimapEngine` and `SnapshotBimapSide` across the `6 x 6 = 36`
  composable frozen bimap matrix.
- **Space bound:** `FrozenPrefixSet::retained_bytes()` fits at or below `0.55x`
  of `Box<[String]>` on `hierarchical_urn_8k`.

## Tests and benches

- `tests/prefix.rs` (`T-PREFIX-001`..`016`), `tests/bimap.rs`
  (`T-BIMAP-001`..`004`), and `tests/zero_alloc.rs` (`T-ZERO_ALLOC-001`, 16
  hot paths).
- `benches/exotic_prefix.rs` (`B-EXOTIC_PREFIX-001`, 66 inventory cases in
  `verification/metadata/bench-inventory.json`).

## Features

| Feature | Adds |
| --- | --- |
| `std` (default) | Forwards `std` to `frost-core` |
| `alloc` | Fixed-tier marker; the package always allocates |
| `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1` | Forwards the framework feature to `frost-core` |

## Design and verification

See [CRATES.md](../../CRATES.md) for the dependency tiers and feature
isolation rules, [exotic.md](../../docs/design/algebra/exotic.md) for the
`[PREFIX-COMMON]` formal specification, and
[04-exotic-structures.md](../../openspec/changes/unify-profiles-domains-intervals/design/04-exotic-structures.md)
for the exotic structure design. The verification catalog is
[verification/metadata/catalog.json](verification/metadata/catalog.json).
