# unify-profiles-domains-intervals

Unify `Layout F1a` 12-crate architecture, concrete-first Option A profiles, `frost-domain`, ranked encoded and interval collections, additive exotic frozen indexes/filters (`E5`–`E6`), and unified verification/benchmarking.

## Change Artifacts

- [proposal.md](proposal.md) — Motivation, architectural scope, 13 `ADDED` capabilities, impact, non-goals, and ADR triggers.
- [design.md](design.md) — Self-contained architectural specification (`Layout F1a` 4-tier DAG, 12+1 crate/feature/tier matrix, `cargo tree` isolation, safe `frost-adapters` with `FreezeWith<Shrink>`, extension traits, and `ContiguousSlice`, zero-engine-dep `frost-concurrent` under `arc-swap-1`, `A3-Hybrid` profile algebra with `frost-stored` marker/`Compact`/`Sorted`/`CompactExt` ownership and 22 `frost-core` + 5 `frost-domain` seals, `frost-domain` with stable `CardClass` `Lex`, 4-variant `Storage<W>` + `RankIndex`, disjoint and overlapping intervals, exotic `E5`–`E6` engines and semantic firewalls, 10 exotic formal laws, 55-crate ecosystem decisions, 4-layer testing + 3-layer benchmarking + normative `FootprintReport`/FPR table + Profile Crossover Matrix, ADRs, normative `G0`–`G9` gate table, and rollback order).
- [tasks.md](tasks.md) — Phased implementation, verification, benchmarking, catalog, and target-architecture documentation checklist (`E0`–`E6`, `T01`–`T65`, `E0-DOCS`–`E6-DOCS`).
- `specs/*/spec.md` — Thirteen strict OpenSpec capability specifications (`51` requirements, `60` scenarios):
  - [profile-type-system](specs/profile-type-system/spec.md)
  - [value-domains](specs/value-domains/spec.md)
  - [encoded-collections](specs/encoded-collections/spec.md)
  - [multimap-bimap-collections](specs/multimap-bimap-collections/spec.md)
  - [interval-collections](specs/interval-collections/spec.md)
  - [workspace-architecture](specs/workspace-architecture/spec.md)
  - [concurrent-snapshots](specs/concurrent-snapshots/spec.md)
  - [prefix-trie-profile](specs/prefix-trie-profile/spec.md)
  - [mphf-and-static-functions](specs/mphf-and-static-functions/spec.md)
  - [succinct-elias-fano](specs/succinct-elias-fano/spec.md)
  - [cidr-lpm-collections](specs/cidr-lpm-collections/spec.md)
  - [probabilistic-filters](specs/probabilistic-filters/spec.md)
  - [verification-and-benchmarking](specs/verification-and-benchmarking/spec.md)
- [evidence/README.md](evidence/README.md) — Traceable manifest of `11` promoted research syntheses, primary-source crate audits, sanitized prototype Rust `1.99.1` probe receipts, and benchmark summaries.
