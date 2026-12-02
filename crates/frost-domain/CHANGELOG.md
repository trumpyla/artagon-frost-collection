# Changelog: frost-domain

Changes to this package. Repository-wide entries live in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Scaffolded Tier 0 leaf crate `frost-domain` under `Layout F1a` (`#![no_std]`,
  zero-`alloc` default, `#![forbid(unsafe_code)]`, `exclude = ["verification/**"]`).
- Wired optional `alloc`, `std`, `jiff-0_2`, `time-0_3`, `serde-1`, `borsh-1`,
  `schemars-1`, and `arbitrary-1` (`std`-gated) features, ensuring `alloc`
  never enables `jiff?/alloc` and excluding `chrono-0_4` (`RUSTSEC-2026-0543`)
  and `rayon-1`.
