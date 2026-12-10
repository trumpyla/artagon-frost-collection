# verify-public-api-and-measurements

Wave W1 public API obligation curation (`frost-wou.6`), adaptive-engine placement closure (`frost-adp` / [ADR-0021](../../../docs/design/adr/0021-retain-adaptive-engines-in-frost-stored.md)), unified zero-dependency parameterized contract conformance harness (`frost-wou.12`), matched-scope high coverage (`frost-wou.9`), branch and isolated-profile coverage (`frost-wou.7`), deterministic mutation baseline and triage (`frost-wou.8`), and external backend qualification foundations (`frost-wou.13` / [ADR-0033](../../../docs/design/adr/0033-high-performance-external-crate-backends.md) and [ADR-0034](../../../docs/design/adr/0034-additive-features-and-adaptive-policy-builders.md)).

## Change Artifacts

- [proposal.md](proposal.md) — Motivation, scope, four `ADDED` capabilities, impact, non-goals, and ADR triggers.
- [design.md](design.md) — Technical architecture, validator hardening, zero-dependency contract harness rules, coverage/mutation schemas, and Wave W1 gate criteria.
- [tasks.md](tasks.md) — Phased Wave W1 checklist aligned 1:1 with Beads issues (`frost-adp`, `frost-wou.6`, `frost-wou.7`, `frost-wou.8`, `frost-wou.9`, `frost-wou.12`, `frost-wou.13`).
- `specs/*/spec.md` — Four strict OpenSpec capability specifications:
  - [api-obligation-curation](specs/api-obligation-curation/spec.md)
  - [parameterized-contract-harness](specs/parameterized-contract-harness/spec.md)
  - [coverage-and-mutation-baselines](specs/coverage-and-mutation-baselines/spec.md)
  - [external-backend-qualification](specs/external-backend-qualification/spec.md)
