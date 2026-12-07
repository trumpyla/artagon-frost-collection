---
id: FROST-DOC-ADR-0014
kind: adr
status: partial
owner_crate: workspace
superseded_by: docs/design/adr/0015-unified-option-a-profiles-layout-f1a-and-intervals.md
updated: 2026-12-01
---

# ADR-0014: Interval package and project direction

Decision date: 2026-11-16 (project direction and separate-repository application
boundary remain active; `Existing package names`, `New package`, and `Facade`
rows superseded 2026-12-01 by
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)). Indexed in
[decisions.md](../decisions.md#interval-package-and-project-direction-2026-11-16).

The maintainer decided on 2026-11-16 to add the value-domain and interval
design ([design record](../proposals/frozen-box.md), revision 8) as a workspace
package, and stated the direction of the project.

| Area | Decision | Reason and limit |
| --- | --- | --- |
| Project direction | Frost is a generic frozen-structures project, not only a collections library. Its goal is to serve an access-control engine and OIDC and OAuth servers. | Maintainer statement. It changes no existing contract or package name now. |
| Applications | The access-control engine and the OIDC and OAuth servers live in separate repositories that depend on Frost. | Maintainer decision. Frost stays a library. |
| Existing package names | The `frost-collections*` names stay for now. A rename is a later change of its own. *Superseded 2026-12-01: replaced by the uniform `Layout F1a` `frost-*` package names; see [the 2026-12-01 record](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).* | Maintainer decision: rename only the new package now. |
| New package | `frost-interval` in `crates/frost-interval`: value domains with order-preserving encodings, `FrozenIntervalSet`, `FrozenIntervalMap` and `IntervalSet`. It depends on no other Frost package. *Superseded 2026-12-01: value domains move to Tier 0 `frost-domain` and `frost-interval` becomes a Tier 2 engine over `frost-core` and `frost-domain` under `Layout F1a`; see [the 2026-12-01 record](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).* | Maintainer decision on the name and on joining the workspace now. It departs from the `frost-collections` prefix of plan D4 on purpose: the maintainer asked that the new package not be called a collection. |
| Facade | Optional feature `interval` re-exports the package as `frost::interval`; `chrono-0_4`, `jiff-0_2` and `time-0_3` forward to it and imply `interval`. `interval` is in the embedded build list. *Superseded 2026-12-01: `chrono-0_4` was dropped due to `RUSTSEC-2026-0543`, and the remaining temporal features (`jiff-0_2`, `time-0_3`) decouple from `interval` to activate `domain` and `frost-domain/<f>` only under simplified `CR-FEAT-4`; see [the 2026-12-01 record](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).* | CR-FEAT-1 and CR-FEAT-4. |
| Open items | The `IntKey` link, a shipped law kit, the benchmarks, and curation of the 62 scaffolded catalog cases. | Listed in section 13 of the design record. |
