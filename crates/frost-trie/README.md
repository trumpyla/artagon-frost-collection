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

- `Prefix`: the profile marker. This revision defines the marker only.

Wave `E5.2` (`T52`) adds the flat DFS-preorder compressed radix trie,
`FrozenPrefixSet<K>`, `FrozenPrefixMap<K, V>`, `PrefixBimapSide<K>`, the
profile projections for `Prefix`, and the zero-allocation prefix queries
(`longest_prefix`, `common_prefixes`, `keys_with_prefix`,
`values_with_prefix`, `prefix_count`). The requirements are in the
[prefix trie profile specification](../../openspec/changes/unify-profiles-domains-intervals/specs/prefix-trie-profile/spec.md).

## Features

| Feature | Adds |
| --- | --- |
| `std` (default) | Forwards `std` to `frost-core` |
| `alloc` | Nothing; the package always allocates |
| `serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1` | Forwards the framework feature to `frost-core` |

## Design and verification

See [CRATES.md](../../CRATES.md) for the dependency tiers and feature
isolation rules, and
[04-exotic-structures.md](../../openspec/changes/unify-profiles-domains-intervals/design/04-exotic-structures.md)
for the exotic structure design. The verification catalog is
[verification/metadata/catalog.json](verification/metadata/catalog.json).
