# Mutation testing and survivor triage

Mutation testing evaluates whether Frost's test suite detects small semantic
faults injected into the active `Layout F1a` (`E0`–`E6`) library crate sources
enumerated in [`.config/mutants.toml`](../../.config/mutants.toml) (such as
replacing `<` with `<=`, inverting boolean conditions, or returning early
defaults). High line coverage without mutation testing can still leave weak
assertions.

Configuration lives in [`.config/mutants.toml`](../../.config/mutants.toml).
Full-scope local runs are invoked through `make mutants` only on explicit
maintainer request. Deterministic priority sharding, raw outcome normalization,
and triage validation for `frost-wou.8` are driven by
[`scripts/mutation-baseline.sh`](../../scripts/mutation-baseline.sh) against
[`priority-shards.json`](priority-shards.json). Dev-only
`crates/frost-test-support` is excluded from mutation examination.

## Denominator, score formula, and timeout-inconclusive promotion guard

For a mutated scope `S`, `cargo-mutants` classifies each generated mutant into:

- **Killed (`caught`)**: at least one test failed when the mutation was applied.
- **Survived (`missed`)**: all selected tests passed despite the mutation.
- **Timeout (`timeout`)**: a test exceeded `max(30 s, ceil(3 * baseline_test))`
  (reported separately with `phase`, `process_status`, and effective limit;
  never merged silently into either caught or missed; timeout classifications
  must match the current `source_revision`, `mutant_id`, `source_anchor`, and
  `phase`).
- **Unviable (`unviable`)**: the mutant failed to compile (excluded from the
  denominator and reported separately alongside a passing unmutated baseline).

Under `frost-mutation-observation/v1`:

$$\text{Mutation Score}(S) = \frac{\text{caught}}{\text{caught} + \text{missed}}$$

When `caught + missed == 0`, the score ratio and percentage are `null`.

- **Historical formula note**: The earlier README formula included timeouts in
  the denominator (`caught / (caught + missed + timeout)`). On the archived
  five-file run (`139 caught`, `77 missed`, `56 unviable`, `1 timeout`, exit
  `3`), the two formulas yield `139 / 216 = 64.35%` (`v1`) versus
  `139 / 217 = 64.06%` (historical). Both figures are preserved in
  [`survivor-triage.json`](survivor-triage.json).
- **Timeout-inconclusive promotion guard**: Keeping timeouts out of the score
  denominator prevents slow tests from inflating or distorting the score, while
  marking promotion **`inconclusive`** whenever **any** unclassified timeout or
  unresolved `timeout-progress-defect` remains. For example, a complete run with
  `99 caught`, `1 missed`, and `100 unclassified timeouts` reports a raw score
  of `99 / 100 = 99.0%` and `promotion.status = "inconclusive"`.
- **Sum across complete disjoint shards**: Aggregate counts sum raw
  `caught`, `missed`, `timeout`, and `unviable` across all five complete,
  disjoint shards before dividing. Never average shard percentages.

## Deterministic priority shards (`frost-wou.8`)

The first baseline runs five deterministic complete-file priority shards defined
in [`priority-shards.json`](priority-shards.json), using Cargo's native test
harness (`--test-tool cargo --test-workspace=true --no-shuffle --jobs 1
--jobserver-tasks 2`) with `RUST_TEST_THREADS=1`, `PROPTEST_RNG_SEED=279`, and
compiler wrappers cleared (`RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER=
KACHE_DISABLED=1`):

| Shard ID | File | Focus |
| --- | --- | --- |
| `buf` | `crates/frost-buf/src/buf.rs` | `push`, `try_push`, `pop`, `truncate`, `take_iter`, rejected value ownership |
| `publication` | `crates/frost-concurrent/src/concurrent/publication.rs` | `publish_if_current`, `update`, identity and stale observation retries |
| `set-ops` | `crates/frost-core/src/set_ops.rs` | seek/merge, iterators, cardinalities, subset and disjointness |
| `plan` | `crates/frost-core/src/plan.rs` | `TryFreezeWith`, `Rejected` ownership, structured duplicate/sortedness errors |
| `integer-policy` | `crates/frost-integer/src/integer/policy.rs` | `IntSetLimits::common`, budget setters, eligibility, pricing, selection diagnostics |

Each shard requires a passing unmutated baseline. Exits `0`, `2`, and `3` are
accepted as measurement outcomes only after verifying a passing baseline and
complete valid `outcomes.json`; exit `4` or any infrastructure/usage error
invalidates the shard while retaining raw logs for diagnosis. Score gating stays
disabled until the first complete baseline and survivor triage are reviewed.

## Priority tiers and target thresholds

| Tier | Modules (`Layout F1a` library crates) | Target score | Rationale |
| --- | --- | --- | --- |
| Tier 1: Critical invariants & unsafe ownership | `crates/frost-buf/src/buf.rs`, `crates/frost-concurrent/src/concurrent/publication.rs`, `crates/frost-core/src/set_ops.rs`, `crates/frost-integer/src/integer/{key,policy,set,storage,dense,chunked}.rs`, `crates/frost-integer/src/integer/storage/{rank,ranked_math,ranked_plan,word}.rs`, `crates/frost-adapters/src/bitmap.rs`, `crates/frost-domain/src/{allen,cut,float,interval,lex,query,region,scoped,temporal}.rs`, `crates/frost-interval/src/{kernel,bridge,region}.rs` | `>= 90%` (0 unexplained survivors in `buf.rs` and `publication.rs`) | Off-by-one, padding-mask, representative-choice, Allen relation, ranked-math, or pointer-identity mutations here directly violate safety or core algebraic laws. |
| Tier 2: Mutable/frozen families, profiles & adaptive policies | `crates/frost-stored/src/family/**`, `crates/frost-stored/src/adaptive/**`, `crates/frost-stored/src/{mutable,plan,profile}.rs`, `crates/frost-core/src/{bag,bimap,frozen,plan,profile}.rs`, `crates/frost-integer/src/integer/{map,bag,multimap,bimap,profile}.rs`, `crates/frost-concurrent/src/concurrent/snapshot.rs`, `crates/frost-interval/src/{tree,set,map,interval_set,interval_map,overlap_tree,overlap_tree/index,overlap_tree/mutable,domain,profile}.rs` | `>= 85%` | Entry APIs, duplicate policies, promotion thresholds, encoded/interval families, and freeze/thaw round-trips. |
| Tier 3: Native backend, facade & framework forwarding | `crates/frost-collections/src/lib.rs`, `crates/frost-core/src/backends/**`, `crates/frost-adapters/src/**` (excluding `bitmap.rs`), `crates/frost-core/src/adapters/**`, `crates/frost-stored/src/adapters/**`, `crates/frost-concurrent/src/concurrent/{dashmap,live,scc,skiplist}.rs`, `crates/frost-core/src/{backend,domain_impls,iter,read,write}.rs`, `crates/frost-stored/src/iter.rs`, `crates/frost-domain/src/{backend,builtins,ext_jiff,ext_time,macros,traits}.rs` | `>= 75%` | Thin delegation, facade re-export, and codec forwarding layers where capacity hints or `Debug`/`Display` formatting produce benign survivors. |

## Survivor and timeout triage taxonomy (`frost-mutation-triage/v2`)

Every surviving or timed-out mutant in a reviewed run is recorded in
[`survivor-triage.json`](survivor-triage.json) with `source_revision`,
`mutant_id`, `raw_artifact`, `package`, `file`, `symbol`, `line`, `column`,
`replacement`, `source_anchor`, `raw_outcome`, `disposition`, `obligation_ids`,
`scope`, `rationale`, `evidence`, `owner`, `tracker`, `review_date`,
`expiry_date`, `recheck_trigger`, and `status`.

Dispositions:

1. `test-gap`: The mutant changes observable behavior promised by the contract.
   Add a deterministic regression against the observed contract, record the
   stable catalog case ID and kill re-run evidence, and never waive a contract
   violation.
2. `equivalent-mutant`: Semantically identical on all reachable inputs.
3. `performance-fast-path`: Disables an optimization shortcut while preserving
   identical observable results. Add a deterministic operation-count,
   allocation, or sharing assertion when observable; waive purely internal
   shortcuts with equivalence evidence.
4. `defensive-overflow-guard`: Unreachable on 64-bit hosts without impossible
   allocations; cover via 32-bit Miri or Kani where applicable.
5. `diagnostic-only`: `Debug` / `Display` formatting outside wire contracts.
6. `timeout-progress-defect`: Infinite loop or non-progress bug exposed by the
   mutant; requires a deterministic regression.
7. `timeout-slow-test`: Valid test execution exceeded the timeout ceiling;
   recorded with phase, limit, and reproduction evidence.
8. `timeout-infrastructure`: Runner, dependency, or configuration failure;
   invalidates the observation rather than counting as a passing shard.

Every waiver (`equivalent-mutant`, `performance-fast-path`,
`defensive-overflow-guard`, `diagnostic-only`, `timeout-slow-test`) **must**
provide non-empty `scope`, `rationale`, `owner`, `tracker`, ISO `review_date`,
ISO `expiry_date` (`review_date <= expiry_date`), and `recheck_trigger`.
`scripts/mutation-baseline.sh check-triage` rejects incomplete waivers and
reports expired waivers separately. Waivers never alter raw counts.

## Current host and `frost-m8d` status

On the local validation host (`aarch64-apple-darwin`, Rust `1.99.1`),
`cargo-mutants` (`25.3.1` in CI) is **UNAVAILABLE** (not installed). Running
`make mutants` or `scripts/mutation-baseline.sh run-shard` checks
`"$(CARGO)" mutants --version` first and exits non-zero rather than fabricating
a result. Full and sharded mutation scores therefore remain **UNMEASURED**
locally; baseline execution runs via the manual/nightly CI workflow in
[`.github/workflows/verification.yml`](../../.github/workflows/verification.yml).

For **`frost-m8d`**, all `8/8` standalone mutant-kill controls landed in commit
`44732d65` across [`crates/frost-core/tests/plan_mutants.rs`](../../crates/frost-core/tests/plan_mutants.rs)
(`4/4` tests, curated under `C-FREEZE-PLAN-DIAGNOSTICS`) and
[`crates/frost-integer/tests/policy_mutants.rs`](../../crates/frost-integer/tests/policy_mutants.rs)
(`3/3` tests, curated under `C-INT-SET-POLICY-LIMITS`).

The archived **Tiered verification and coverage** workflow run `48221240238`,
job `148021702761`, used `cargo-mutants 25.3.1`, caught all `8/8` `frost-m8d`
mutants, and examined 273 mutants overall (`139 caught`, `77 missed`,
`56 unviable`, `1 timeout`, exit `3`).
[Nightly mutation job](https://github.com/trumpyla/artagon-frost-collection/actions/runs/48221240238/job/148021702761)
[Mutation results artifact](https://github.com/trumpyla/artagon-frost-collection/actions/runs/48221240238/artifacts/16247416031)
