---
id: FROST-DOC-ADR-0013
kind: adr
status: partial
owner_crate: workspace
superseded_by: docs/design/adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md
updated: 2026-12-07
---

# ADR-0013: Crate split execution

Decision date: 2026-11-13 (approved 2026-11-14; `partial`: publication,
adaptive-profile boundary, Miri, CI host, and waiver rows remain active;
five-package layout superseded 2026-12-01 by `Layout F1a` in
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)). Indexed in
[decisions.md](../decisions.md#crate-split-execution-2026-11-13).

The maintainer asked on 2026-11-13 for the crate-split epic `frost-wlt` to be
reviewed adversarially, corrected, shown, and executed. The
[crate split plan](../crate-split-plan.md) is the corrected design; the historical
plan review (`docs/reviews/crate-split-plan-review.md`, archived in git history)
records the 27 findings it answers. This entry records what is decided and by whom.

| Area | Decision | Reason and limit |
| --- | --- | --- |
| Timing | The split runs now, before the API refactor. | Maintainer instruction. It supersedes the ordering under which `frost-wlt` waited for `frost-wou`; the standards tasks `frost-wou.6`–`.10` stay open. |
| Packages | Three code packages, a facade and a dev-only support package: `frost-collections-core`, `-integer`, `-concurrent`, `frost-collections`, `frost-collections-test-support`. *Superseded 2026-12-01: `Layout F1a` replaces this five-package split with the 12+1 uniform `frost-*` workspace; see [the 2026-12-01 record](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).* | Author's default (plan D4, D5). It replaces the `frost-api` facade name recorded on 2026-11-09. `frost-core` is taken on crates.io. |
| Adaptive profiles | They stay in the core package. | Extracting them would open the serde seal, which relaxes a contract. Only the maintainer can approve that; it is tracked as `frost-adp`. |
| Publication | Nothing is published; every package is `publish = false`; the facade is the only supported entry point. | Author's default (plan D3). |
| Contracts | No semantic or safety contract changes. Known defects are tracked as `frost-r0a` and `frost-k4n`, not fixed inside a move. | The API-compatibility decision relaxes no contract. |
| Unrun lanes | A verification lane that cannot run on the host blocks closing the epic unless waived here. On 2026-11-14 the maintainer waived three for this epic: Verus, the exact coverage ratchet, and the two Kani harnesses of `frost-k4n`. | Plan D16. Each stays tracked: `frost-k4n`, `frost-v3s` and `frost-c7b`. The waiver closes the epic; it is not evidence that those lanes pass. |
| Miri | The maintainer instructed on 2026-11-14 that Miri is not to be run in the execution session. Miri lanes are recorded as not run from that point; they are left to CI (`make miri`) or a later local run. | Maintainer instruction. Before it, two lanes over `buf.rs` passed after the scaffold and after the core extraction, and the 32-bit word-storage lane passed on the integer package. On 2026-11-14 the maintainer decided that the GitHub CI runs of `make miri` on the split tree are the Miri evidence for the epic, and that CI runs Miri in its nightly and release tiers, not on push or pull request. |
| CI hosts | From 2026-11-14 the push workflow runs its host job on Linux only. The macOS and Windows runners are disabled for now. | Maintainer decision, for cost. Until they are restored, CI does not exercise macOS or Windows; the last run on all three hosts was green on commit `7439aa1`. |
| Approval | The maintainer approved the plan as executed on 2026-11-14. Package names and boundaries may be revisited in the API refactor. | Maintainer decision. It approves the executed layout. It does not approve an adaptive package (`frost-adp`) or publishing. |

Decisions D2–D16 of the plan began as defaults taken so that execution was not
blocked. The maintainer approved them with the plan on 2026-11-14; the plan
states what undoing each one costs.
