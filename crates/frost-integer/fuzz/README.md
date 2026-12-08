# Isolated fuzz harnesses (`frost-fuzz`)

`crates/frost-integer/fuzz` is an isolated Cargo workspace (`[workspace]`) excluded from
the `frost-integer` package (`exclude = ["verification/**", "fuzz/**"]` in
[`Cargo.toml`](../Cargo.toml)). It keeps `libfuzzer-sys` and fuzzing
binaries out of the library dependency graph while exercising the real public
APIs against independent reference oracles.

## Harnesses and oracles

| Target | Production APIs exercised | Independent oracle and invariants |
| --- | --- | --- |
| `ordered_set_algebra` | `MutableOrderedSet`, `FrozenOrderedSet`, `MutableOrderedMap`, `FrozenOrderedMap`, borrowed set algebra (`union`, `intersection`, `difference`, `symmetric_difference`), scalar counts (`*_len`), predicates (`is_subset`, `is_superset`, `is_disjoint`), and partial iterator consumption (`next`, `size_hint`, `count`, `fold`) | `std::collections::BTreeMap<i16, u8>` and `BTreeSet<i16>` tracking explicit representative tags (`RepKey { id, representative }`): first representative wins on construction, last map value wins without replacing the stored key, left representative wins in `union` and `intersection`, and `is_subset`/`is_superset`/`is_disjoint` match `BTreeSet`. |
| `integer_set_algebra` | `FrozenIntSet<i32>`, `TryFreezeWith<IntSetPolicy>`, all five policy modes (`Auto` plus four explicit representation candidates: `Sorted`, `Dense`, `Roaring`, `Chunked`), bounded `IntSetLimits`, materialized algebra (`*_with_policy`), scalar counts (`*_len`), predicates (`is_subset`, `is_superset`, `is_disjoint`), iterator `fold`, `Eq`, and `Hash` | `std::collections::BTreeSet<i32>` membership and predicate oracle plus an exact `Hasher` event-stream recorder verifying that `FrozenIntSet` equality and `Hash` event sequences remain identical across representations. |
| `encoded_ranked_families` | `FrozenIntMap<u64, _>`, `FrozenIntBag<u64>`, `FrozenIntMultimap<u64, _>`, `FrozenIntSetMultimap<u64, _>`, `EncodedBimapSide<u64>` (`BimapEngine` over `(Encoded, Encoded)` and `(Encoded, Ordered)`), `IntRankedKeys`, `IntRankedPolicy` (`Auto`, `Sorted`, `Dense`, `Chunked`), `with_dense_budget`, and `with_total_budget` | Four-policy (`Auto`, `Sorted`, `Dense`, `Chunked`) scalar, `rank_batch`/`get_batch`/`count_batch`/`get_values_batch` (crossing the 64-slot block boundary), `Eq`, `Ord`, `Hash` event-stream, and zero-copy `keys_set()`/`support()`/`left_set()` parity across `0..=u64::MAX`; biased `CountColumn` transitions (`AllOne` through `U64`) and `u128` bag algebra (`sum`, `max_union`, `intersection`, `difference`, `absolute_difference`); CSR fiber invariants and `compose` relational join against `Encoded` and `Stored` targets; bimap conflict/codec/budget zero-drop recovery, `inverse()`, and two-phase `try_union_owned`. |

## Execution modes

1. **Deterministic corpus and boundary replay (`make fuzz-check`, stable Rust 1.99.1)**:
   ```sh
   cargo test --manifest-path crates/frost-integer/fuzz/Cargo.toml --target-dir target/fuzz --lib --locked
   ```
   Verifies that the checked-in seed files under `crates/frost-integer/fuzz/corpus/`
   decode to non-empty overlapping sets (with duplicate keys for ordered sets),
   replays direct typed edge cases and all `5 x 5 x 5 = 125` integer policy-mode
   triples under `run_integer_case_strict` (asserting `productive_combinations == 125`
   and exact `IntSetRepr` for forced policies with zero `Sorted` construction
   fallback or output-policy skipping), tests ineligible `IntSetLimits`
   rejection (`integer_set_ineligible_policy_limits_are_rejected_and_preserve_input`),
   replays the seed `seed-empty-dense-operands` and all 375 policy-mode triples
   with one or both operands empty
   (`integer_set_empty_operands_keep_their_representation_under_auto_output`),
   replays the six `encoded_ranked_families` seed files and direct ranked-family
   parity, `CountColumn` width-transition, diamond-composition, bimap-conflict,
   and zero-drop budget/codec recovery matrices, and runs bounded synthetic
   sweeps without requiring a nightly compiler or sanitizer runtime.

2. **Coverage-guided libFuzzer smoke (`make fuzz-smoke`, diagnostic nightly)**:
   ```sh
   cargo +nightly-2026-11-08 fuzz run --fuzz-dir crates/frost-integer/fuzz \
     --target-dir target/fuzz ordered_set_algebra \
     target/fuzz-corpus/ordered_set_algebra \
     crates/frost-integer/fuzz/corpus/ordered_set_algebra -- -runs=64 -max_total_time=10
   ```
   Requires `cargo-fuzz` (`0.13.2`), `arbitrary` (`1.5.0` in
   [`Cargo.lock`](Cargo.lock)), and the diagnostic nightly toolchain
   (`nightly-2026-11-08`). Passing a bounded smoke run checks harness linkage
   and corpus replay; it is not an exhaustive proof.
