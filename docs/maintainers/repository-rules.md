---
id: FROST-RULES-REPOSITORY
kind: contract
status: active
owner_crate: workspace
superseded_by: null
reviewed_base: 5abfb72fc88b495da882c411c4b771e9c88ee7dd
updated: 2026-12-08
implementation: unchanged
---

# Repository rules: short checklist

This is a navigation checklist, not a replacement for [CRATES.md](../../CRATES.md)
or the preserved [implementation contracts](implementation-contracts.md).

1. **Scope and layout.** A Cargo workspace with its packages under `crates/`.
   `frost-collections`, Rust import `frost`, is the library and the only
   supported entry point. Active internal packages are Tier 0 `frost-domain`
   and `frost-buf`, Tier 1 `frost-core`, Tier 2 `frost-stored`,
   `frost-adapters`, `frost-integer`, `frost-concurrent`, `frost-interval`,
   `frost-trie`, `frost-mphf`, and `frost-filter`, with dev-only
   `frost-test-support` ([decisions](../design/decisions.md),
   [crate split plan](../design/crate-split-plan.md)). The facade brings the
   total to twelve library packages.
   [ADR-0020](../design/adr/0020-exotic-frozen-structures-activation.md)
   activates Tier 2 `frost-filter` in Phase `E6` task `T61`. It uses `#![no_std]`
   with `alloc` and `#![forbid(unsafe_code)]`. Its sole normal dependency is
   `frost-core`. Do not create unapproved packages or copy historical research
   layouts without a design record.
   Check public imports through `frost` and its feature-gated `prelude`.
   The bare facade has only `frost-core` as a normal dependency.
2. **Code.** Keep features additive and preserve the semantic contracts:
   representatives, borrowed queries, iterator contracts, recovery and panic/drop
   behavior. Public API shape (names, paths, signatures, bounds, type parameters,
   freeze partners) may change in a refactor when the change records its design
   decision, changelog entry, tests and catalog updates. Keep all `unsafe`
   confined to `crates/frost-buf/src/` and follow the ownership review rules.
3. **Navigation.** Read [TOOLS.md](../../TOOLS.md); confirm approximate search
   evidence in live source. A failed/missing tool or empty search is not proof.
4. **Tests.** Use independent semantic oracles and regression cases; preserve
   catalog IDs, required features and target coverage. No timing/sleep assertions.
   See [testing](testing.md) and [verification](../verification.md).
5. **Benchmarks.** Validate answers outside timing, retain native controls and
   raw/slower observations, record construction/allocation/drop and host/profile
   boundaries. Use `make bench-footprint` for deterministic byte bounds and
   `make catalog-inventory` for registered workloads. See [benchmarks](benchmarks.md).
6. **Dependencies and tools.** Keep verifier packages isolated as CRATES requires;
   use Make orchestration, the pinned toolchain, and feature/embedded checks.
   An optional research model is not a build dependency or proof of production.
7. **Documents.** Follow [documentation rules](documentation-rules.md), update
   related active indexes and names, and preserve historical evidence verbatim.
8. **Delivery.** Review the scoped diff, run applicable gates, record actual
   commands/results/limits, preserve unrelated changes, and distinguish local
   artifact, commit, remote push and accepted design.
