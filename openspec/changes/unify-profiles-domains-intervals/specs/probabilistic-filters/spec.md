## Purpose

Define zero-false-negative approximate filters under `MayContain<Q: ?Sized>`, enforce strict compile-time exclusion from exact set and map traits, document the seed-independent FPR security model, and provide non-mutating verified exact composition via `Prefiltered<F, C>`.

## ADDED Requirements

### Requirement: Zero-false-negative filters under MayContain with strict non-set firewall
`FrozenBinaryFuse8/16`, `FrozenXor8/16`, and `FrozenBlockedBloom` SHALL implement `MayContain<Q: ?Sized>` (`exact_len` counting distinct keys pre-dedup) with 0 FN, bounded retry returning non-`Clone` inputs on exhaustion, invalid-FPR rejection, pre-write batch checks, `SnapshotValue`, and `E0277` against `SetContains`, `BatchContains`, `SetGet`, `ValueRef`, `FrozenSetEngine`, and `FrozenMapEngine`.

#### Scenario: Filter edge cases, per-family calibration envelopes, and non-set E0277 firewall
- GIVEN all 5 filter variants across behavioral edge cases (`N = 0`, `N_unique = 1`, duplicates), declared calibration corpora (`Xor8`/`Xor16` at `n = 4,000`; `BinaryFuse8`/`16` and `BlockedBloom` at `n = 100,000`), invalid `BlockedBloom` FPRs (`0.0`, `1.0`, `NaN`, `-0.1`, `1.5`), forced peeling retry exhaustion on non-`Clone` inputs, mismatched batch slices with sentinels, and per-cell compile-fail probes against all 6 forbidden traits
- WHEN constructed, queried on inserted and fixed-seed absent keys, and compiled
- THEN `N = 0` yields `false`/`FP == 0`, `N_unique = 1` has `FN == 0`, invalid FPRs fail, retry exhaustion returns inputs with 0 drops, batch mismatch panics pre-write, every declared calibration fixture meets `FN == 0` and its two-sided `design/05-verification-and-gates.md` §6.2 FPR envelope, and every forbidden trait probe fails `E0277`

### Requirement: Verified non-mutating Prefiltered exact recovery and recursive snapshots
`Prefiltered<F, C>` constructors and short-circuiting exact queries SHALL require structurally immutable `C: SnapshotValue` (forbidding `&mut C`, `DerefMut`, `write::*`, and shared-handle mutation), build `F` from `C` or verify `F::may_contain(k)` on every key of `C` (rejecting any negative-probing key), expose `into_inner(self) -> (F, C)`, delegate unverified queries to `C`, and enforce recursive `SnapshotValue`.

#### Scenario: Prefiltered enforces SnapshotValue stability, negative-probe rejection, and non-mutation
- GIVEN `Prefiltered<FrozenBinaryFuse8<String>, FrozenSet<String>>` (queried with owned `String` and borrowed `&str`), a filter failing `may_contain` on an exact key of `C`, a filter omitting a key that false-positives on `F`, a shared-handle interior-mutable `C`, `Prefiltered<FrozenBinaryFuse8<u64>, MutableOrderedSet<u64>>`, and mutation probes (`&mut C`/`DerefMut`/`write::*`)
- WHEN constructed, queried, destructured via `into_inner()`, and compiled
- THEN verified `Prefiltered` (including sound false-positive coverage) matches `C` on all owned and borrowed queries, negative-probing filters return `Err(Rejected)` with 0 drops, and shared-handle/mutable `C` construction, mutation, and `SnapshotStore::new` fail `E0277`

### Requirement: Model-based FPR scope, constant-Hash parity, and security notice
`MayContain::false_positive_bound` SHALL state its uniform independent-digest model assuming queries independent of `FilterPolicy.seed` (unequal colliding-`Hash` keys preserve `exact_len` and `0` FN while sharing filter outcomes). Untrusted-input denylists SHOULD use a secret per-deployment seed, and crate rustdoc MUST warn against using bare `MayContain` `true` alone for authorization.

#### Scenario: Constant-Hash collision control, seed-independent calibration, and rustdoc security notice
- GIVEN a constant-`Hash` `Eq` key type with distinct keys, a fixed-seed `random_u64` calibration run using independent build and query seeds, and crate rustdoc for `frost-filter` and `MayContain`
- WHEN constructed, queried, and audited via rustdoc text/doctest checks
- THEN constant-`Hash` inputs preserve `exact_len == distinct_keys` and `FN == 0`, seed-independent `random_u64` calibration meets `design/05-verification-and-gates.md` §6.2 bounds, and rustdoc explicitly warns against bare `MayContain` authorization
