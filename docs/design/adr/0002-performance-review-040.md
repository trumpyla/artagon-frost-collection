---
id: FROST-DOC-ADR-0002
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-11-08
---

# ADR-0002: Performance review of the 0.4.0 design

Decision date: 2026-11-08. Indexed in
[decisions.md](../decisions.md#performance-review-of-the-040-design).

The subsequent optimization pass retains the architecture selected here. Its
measurements identify repeated comparison work, inappropriate scan strategies,
and unnecessary buffer staging as actionable costs. It preserves the ordinary
family types, exact wrappers, adaptive profiles, and additive features.

Ordered algebra now uses a merge or monotonic seeking kernel according to an
internal cardinality heuristic; that changes execution strategy without changing
storage semantics. Dense algebra separates full words from padding boundaries.
Adaptive entry access reuses its first search result. Existing contiguous buffers
move into owning Rayon traversal directly.

These choices have explicit limits: intersection/difference cursor state costs
an additional eight bytes on the measured x86-64 build, small-case dispatch is
not free, and some native or simpler probing algorithms remain faster for some
inputs. Hash compaction policy, direct small frozen-map construction, owned
ordered results, and alternative wide-value layouts remain proposals requiring
workload measurements. See `docs/reviews/performance-review.md` (archived in git history) for the
full findings, current evidence, and ranked follow-up decisions.
