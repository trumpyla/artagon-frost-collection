---
paths:
  - "crates/frost-buf/src/**/*.rs"
  - "crates/frost-buf/tests/**/*.rs"
  - "crates/frost-collections-core/tests/inline_safety.rs"
---

All unsafe code in this repository is in
`crates/frost-buf/src/` (specifically `crates/frost-buf/src/buf.rs`). A new
`unsafe` block or a manual `Send` or `Sync` implementation needs a written
invariant and an ownership review
(`docs/maintainers/implementation-contracts.md`). Move `buf.rs` only as a unit.
A change here is checked by the Miri lanes, which run in CI's nightly and
release tiers; do not run `make miri` unless the maintainer asks.
