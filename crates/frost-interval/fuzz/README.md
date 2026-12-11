# Isolated interval fuzz harnesses (`frost-interval-fuzz`)

`crates/frost-interval/fuzz` is an isolated Cargo workspace (`[workspace]`)
excluded from the `frost-interval` package
(`exclude = ["verification/**", "fuzz/**"]` in [`Cargo.toml`](../Cargo.toml)).
It keeps `libfuzzer-sys` and fuzzing binaries out of the library dependency
graph while exercising the public `frost::interval` and `frost::integer` APIs
against independent point-set and representative-tracking reference oracles.

## Harnesses and oracles

| Target | Production APIs exercised | Independent oracle and invariants |
| --- | --- | --- |
| `disjoint_interval_algebra` | `Interval::from_bounds` (all nine `Bound` pairs), `FrozenIntervalSet<i8>` (`from_intervals`, `complement`, `union`, `intersection`, `difference`, `symmetric_difference`, `is_subset`, `is_superset`, `is_disjoint`, `closed_intervals`, `count`), `IntervalSet<i8>` (`insert`, `remove`, `complement`, `freeze`), `FrozenIntervalMap<i8, RepVal>` (`from_entries`, `try_from_disjoint`, `align_with`, `key_set`, `gaps`), `RawIntervalMap<i8, RepVal>::normalize`, and `IntervalMap<i8, RepVal>` (`insert`, `remove`, `freeze`) | Exhaustive 256-point `BTreeSet<i8>` and `BTreeMap<i8, RepVal>` models over `-128..=127`: canonical minimal maximal non-adjacent intervals, adjacent-inequality canonicality on `FrozenIntervalMap`, left-representative tag preservation on coalescing (`from_entries`, `try_from_disjoint`, `RawIntervalMap::normalize`), and intact move-only payload recovery on `try_from_disjoint` overlap. |
| `integer_interval_bridge` | `FrozenIntervalSet::{from_int_set, try_to_int_set}`, `From<&FrozenIntSet<K>>`, `From<FrozenIntSet<K>>`, `TryFreezeWith<IntBridgePolicy>` across `Auto`, `Sorted`, `Dense`, `Roaring`, and `Chunked` `IntSetPolicy` modes on `i16`, `char` (`'\u{D7F0}'..='\u{E010}'` surrogate seam), and `u64` (`u64::MAX - 255..=u64::MAX`) | Exact lossless round-trip between `FrozenIntSet<K>` and `FrozenIntervalSet<K>`, `IntBridgeError::MemberLimitExceeded` rejection with owned source recovery when `max_members < cardinality`, zero UTF-16 surrogates across `'\u{D7FF}'..='\u{E000}'`, and overflow-free `{u64::MAX}` singleton and trailing bitmap runs across all storage backends. |

## Execution modes

1. **Deterministic corpus and boundary replay (`make fuzz-check`, stable Rust 1.99.1)**:
   ```sh
   cargo test --manifest-path crates/frost-interval/fuzz/Cargo.toml --target-dir target/fuzz --lib --locked
   ```
   Replays the checked-in seed files under `crates/frost-interval/fuzz/corpus/`,
   direct nine-bound and representative-coalescing edge cases, all five
   `IntSetPolicy` storage modes across `i16`, `char` surrogate boundaries, and
   `{u64::MAX}` trailing bitmap runs without requiring a nightly compiler or
   sanitizer runtime (`Cargo.lock` committed at [`Cargo.lock`](Cargo.lock)).
