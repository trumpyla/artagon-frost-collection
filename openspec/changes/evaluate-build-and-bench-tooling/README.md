# evaluate-build-and-bench-tooling

Wave W1 build, profiling, and benchmark tooling program: first-class normal collection-family benchmarks and live measured report (`frost-wou.11`), isolated single-target Criterion pilot beside its native control (`frost-d1s`), and Linux `x86_64` CI `kache` transfer A/B experiment plus live `samply` profiling evidence (`frost-q5l`) under [ADR-0018](../../../docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md).

## Change Artifacts

- [proposal.md](proposal.md) — Motivation, scope, three `ADDED` capabilities, impact, non-goals, and ADR alignment.
- [design.md](design.md) — Safe Makefile front door, `bench.rs` bug fixes, normal/exotic suite closure, isolated Criterion pilot design, and Linux `kache` / `samply` measurement contracts.
- [tasks.md](tasks.md) — Phased Wave W1 checklist aligned 1:1 with Beads issues (`frost-wou.11`, `frost-d1s`, `frost-q5l`).
- `specs/*/spec.md` — Three strict OpenSpec capability specifications:
  - [normal-collection-benchmarks](specs/normal-collection-benchmarks/spec.md)
  - [criterion-benchmark-pilot](specs/criterion-benchmark-pilot/spec.md)
  - [linux-kache-and-samply-evidence](specs/linux-kache-and-samply-evidence/spec.md)
