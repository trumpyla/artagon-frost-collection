# Changelog: frost-buf

Changes to this package. Repository-wide entries live in the
[repository changelog](../../CHANGELOG.md).

## Unreleased

- Curated the existing inline buffer ownership and cleanup cases in the E4
  verification catalog.
- Extracted Tier 0 leaf crate `frost-buf` (`#![no_std]` + `alloc`, zero
  workspace or external dependencies, `exclude = ["verification/**"]`) under
  `Layout F1a` as the sole workspace crate permitted to contain `unsafe` code
  (`CRATES.md` `CR-BOUND-3`).
- Relocated `crates/frost-collections-core/src/adaptive/seq/buf.rs` into
  `crates/frost-buf/src/buf.rs` with all existing ownership invariants and
  `SAFETY` comments intact, adding `#![forbid(unsafe_code)]` integration tests
  (`tests/inline_buf.rs`) and `#![forbid(unsafe_code)]` `InlineBuf` Kani proofs
  (`verification/kani/`).
