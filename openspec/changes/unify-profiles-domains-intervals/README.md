# unify-profiles-domains-intervals

Unify `Layout F1a` 12-crate architecture, concrete-first Option A profiles, `frost-domain`, ranked encoded and interval collections, additive exotic frozen indexes/filters (`E5`–`E6`), and unified verification/benchmarking.

## Change Artifacts

- [proposal.md](proposal.md) — Motivation, architectural scope, 13 `ADDED` capabilities, impact, non-goals, and ADR triggers.
- [design.md](design.md) — Executive architectural overview, cross-cutting invariants, and navigation index into five modular topic chapters under `design/`:
  - [design/01-workspace-and-topology.md](design/01-workspace-and-topology.md) (`§1`) — `Layout F1a` 4-tier DAG, `12+1` crate/feature/tier matrix, `cargo tree` isolation, safe `frost-adapters` (`FreezeWith<Shrink>`, extension traits, `ContiguousSlice`), and zero-engine-dep `frost-concurrent` (`arc-swap-1`).
  - [design/02-profiles-and-bimap-algebra.md](design/02-profiles-and-bimap-algebra.md) (`§2`) — `A3-Hybrid` Option A profile algebra, `frost-stored` marker/`Compact`/`Sorted`/`CompactExt` ownership, `22` `frost-core` seals, `BimapEngine<LS, RS>`, `FrozenSetMultimap::compose`, and `?Sized` `Batch*` traits.
  - [design/03-domains-encoded-and-intervals.md](design/03-domains-encoded-and-intervals.md) (`§3`–`§4`) — Tier 0 `frost-domain` (`8` seals, stable `CardClass` `Lex`), shared 4-variant `Storage<W>` + `RankIndex`, and disjoint/overlapping interval engines, Allen algebra, regions, and bridge.
  - [design/04-exotic-structures.md](design/04-exotic-structures.md) (`§5`) — Additive `E5`–`E6` exotic engines, compile-time semantic firewalls, 10 exotic formal laws, and 55-crate ecosystem decisions.
  - [design/05-verification-and-gates.md](design/05-verification-and-gates.md) (`§6`–`§7`) — 4-layer testing, 3-layer benchmarking, binding `FootprintReport`/FPR table, Profile Crossover Matrix, governance/ADRs, normative `G0`–`G9` gate table, and rollback order.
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
