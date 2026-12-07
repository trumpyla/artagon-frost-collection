---
id: FROST-DOC-ADR-0012
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-11-13
---

# ADR-0012: Formal validation tools

Decision date: 2026-11-13. Indexed in
[decisions.md](../decisions.md#formal-validation-tools-2026-11-13).

The maintainer approved the three recommendations of the
[formal validation tools report](../../research/reports/formal-validation-tools.md)
on 2026-11-13.

| Area | Decision | Reason and limit |
| --- | --- | --- |
| Finite models and real-type tests | `exhaust` and `itertools` generate the finite domains, `proptest` the sampled ones, and `proptest-state-machine` drives real types against a reference model. They are dev-dependencies; [CRATES.md](../../../CRATES.md) CR-DEP-2 counts them as test libraries. | No generator, enumerator, runner or shrinker is hand-written. bolero was rejected because its current release does not resolve with Frost's `indexmap`; quickcheck and arbtest duplicate proptest. |
| Bounded refinement | Kani harnesses check real operations against the reference definitions of the laws, starting with `SET-REP` and `SET-BOOLEAN` on `FrozenOrderedSet` (`verification/kani/src/set_laws.rs`). | Covers only the stated bounds. A law on a type Frost does not implement has no refinement harness. |
| Unbounded proofs | Verus, pinned by `VERUS_VERSION` in the root `Makefile`, proves laws for their reference definitions in `verification/verus`, which is not a Cargo package and does not link to Frost. Verifying production code with Verus stays deferred until after `frost-wlt`. | The pinned release uses Rust 1.99.1. A Verus proof says nothing about Frost code (CR-TOOL-5). Lean with Mathlib, Aeneas and Creusot were not adopted. |
