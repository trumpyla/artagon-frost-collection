# Mutation testing and survivor triage

Mutation testing evaluates whether Frost's test suite detects small semantic
faults injected into the active `Layout F1a` (`E0`–`E6`) library crate sources
enumerated in [`.config/mutants.toml`](../../.config/mutants.toml) (such as
replacing `<` with `<=`, inverting boolean conditions, or returning early
defaults). High line coverage without mutation testing can still leave weak
assertions.

Configuration lives in [`.config/mutants.toml`](../../.config/mutants.toml) and
is invoked through `make mutants`. Dev-only `crates/frost-test-support` is
excluded from mutation examination. The full workspace scope includes
`frost-trie`, `frost-mphf`, and `frost-filter`.

## Denominator and mutation score definition

For a mutated scope `S`, `cargo-mutants` classifies each generated mutant into:

- **Killed (`caught`)**: at least one test failed when the mutation was applied.
- **Survived (`missed`)**: all selected tests passed despite the mutation.
- **Timeout (`timeout`)**: a test exceeded `max(minimum_test_timeout, timeout_multiplier * baseline)` (treated as detected infinite-loop/progress failure, but inspected separately so slow tests are not confused with caught hangs).
- **Unviable (`unviable`)**: the mutant failed to compile (excluded from the denominator).

$$\text{Mutation Score}(S) = \frac{\text{Killed}}{\text{Killed} + \text{Survived} + \text{Timeout}}$$

## Priority tiers and target thresholds

| Tier | Modules (`Layout F1a` library crates) | Target score | Rationale |
| --- | --- | --- | --- |
| Tier 1: Critical invariants & unsafe ownership | `crates/frost-buf/src/buf.rs`, `crates/frost-concurrent/src/concurrent/publication.rs`, `crates/frost-core/src/set_ops.rs`, `crates/frost-integer/src/integer/{key,policy,set,storage,dense,chunked}.rs`, `crates/frost-integer/src/integer/storage/{rank,ranked_math,ranked_plan,word}.rs`, `crates/frost-adapters/src/bitmap.rs`, `crates/frost-domain/src/{allen,cut,float,interval,lex,query,region,scoped,temporal}.rs`, `crates/frost-interval/src/{kernel,bridge,region}.rs` | `>= 90%` (0 unexplained survivors in `buf.rs` and `publication.rs`) | Off-by-one, padding-mask, representative-choice, Allen relation, ranked-math, or pointer-identity mutations here directly violate safety or core algebraic laws. |
| Tier 2: Mutable/frozen families, profiles & adaptive policies | `crates/frost-stored/src/family/**`, `crates/frost-stored/src/adaptive/**`, `crates/frost-stored/src/{mutable,plan,profile}.rs`, `crates/frost-core/src/{bag,bimap,frozen,plan,profile}.rs`, `crates/frost-integer/src/integer/{map,bag,multimap,bimap,profile}.rs`, `crates/frost-concurrent/src/concurrent/snapshot.rs`, `crates/frost-interval/src/{tree,set,map,interval_set,interval_map,overlap_tree,overlap_tree/index,overlap_tree/mutable,domain,profile}.rs` | `>= 85%` | Entry APIs, duplicate policies, promotion thresholds, encoded/interval families, and freeze/thaw round-trips. |
| Tier 3: Native backend, facade & framework forwarding | `crates/frost-collections/src/lib.rs`, `crates/frost-core/src/backends/**`, `crates/frost-adapters/src/**` (excluding `bitmap.rs`), `crates/frost-core/src/adapters/**`, `crates/frost-stored/src/adapters/**`, `crates/frost-concurrent/src/concurrent/{dashmap,live,scc,skiplist}.rs`, `crates/frost-core/src/{backend,domain_impls,iter,read,write}.rs`, `crates/frost-stored/src/iter.rs`, `crates/frost-domain/src/{backend,builtins,ext_jiff,ext_time,macros,traits}.rs` | `>= 75%` | Thin delegation, facade re-export, and codec forwarding layers where capacity hints or `Debug`/`Display` formatting produce benign survivors. |

## Survivor triage taxonomy

Every surviving mutant in a reviewed run must be recorded in
[`survivor-triage.json`](survivor-triage.json) under one of five dispositions:

1. `test-gap`: The mutant changes observable behavior promised by the contract.
   **Action**: Add a deterministic differential, boundary, or representative test
   that kills the mutant; never mark a real contract violation as acceptable.
2. `equivalent-mutant`: The mutated code is semantically identical to the
   original on all reachable inputs (for example, changing `<` to `<=` at a
   threshold boundary where both branches compute the same value).
3. `performance-fast-path`: The mutant disables an optimization shortcut (such
   as an `Arc::ptr_eq` self-operation fast path or a capacity pre-reservation
   hint) while the fallback path computes the exact same logical result.
   **Action**: Where observable (such as allocation identity sharing in
   `FrozenIntSet` or comparison counts in `crates/frost-stored/tests/ordered_performance.rs`), add
   an identity or operation-count assertion; if purely internal (`Vec::with_capacity`
   hint), record the justification.
4. `defensive-overflow-guard`: Checked arithmetic or invariant fallback that is
   unreachable on 64-bit hosts without a multi-exabyte allocation, covered
   instead by 32-bit Miri (`--target i686-unknown-linux-gnu`) or Kani harnesses.
5. `diagnostic-only`: `fmt::Debug` or `fmt::Display` formatting strings not
   part of a serialized wire contract.

## Current host and `frost-m8d` status

On the local validation host (`aarch64-apple-darwin`, Rust `1.99.1`),
`cargo-mutants` (`25.3.1` in CI) is **UNAVAILABLE** (not installed). Running
`make mutants` checks `"$(CARGO)" mutants --version` first and exits non-zero
immediately rather than reporting a skipped or fabricated pass. Full
`cargo-mutants` mutation score therefore remains **UNMEASURED** locally
(baseline triage ledger [`survivor-triage.json`](survivor-triage.json) is
anchored at `6ab0918dbbf655894d8d3176b81091bd28899c5f`; the scheduled
`nightly-mutation` job in
[`.github/workflows/verification.yml`](../../.github/workflows/verification.yml)
covers the five priority and `frost-m8d` files `crates/frost-buf/src/buf.rs`,
`crates/frost-concurrent/src/concurrent/publication.rs`,
`crates/frost-core/src/set_ops.rs`, `crates/frost-core/src/plan.rs`, and
`crates/frost-integer/src/integer/policy.rs`, and does not replace full
workspace `make mutants` over the complete `.config/mutants.toml` scope).

For **`frost-m8d`**, all `8/8` standalone mutant-kill controls landed in commit
`44732d65` across [`crates/frost-core/tests/plan_mutants.rs`](../../crates/frost-core/tests/plan_mutants.rs)
(`4/4` tests, curated under `C-FREEZE-PLAN-DIAGNOSTICS`) and
[`crates/frost-integer/tests/policy_mutants.rs`](../../crates/frost-integer/tests/policy_mutants.rs)
(`3/3` tests, curated under `C-INT-SET-POLICY-LIMITS`) and were verified killed
via standalone `rustc` mutation controls during Phase `E3`.

The overnight **Tiered verification and coverage** workflow run
`48221240238`, job `148021702761`, used `cargo-mutants 25.3.1`.
The archived `mutants.out/caught.txt` lists all `8/8` historical
`frost-m8d` mutants as caught. The job examined 273 mutants overall
and reported 139 caught, 77 missed, 56 unviable, and 1 timeout (exit 3).
[Nightly mutation job](https://github.com/trumpyla/artagon-frost-collection/actions/runs/48221240238/job/148021702761)
[Mutation results artifact](https://github.com/trumpyla/artagon-frost-collection/actions/runs/48221240238/artifacts/16247416031)
