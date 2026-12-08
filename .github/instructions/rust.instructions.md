---
applyTo: "**/*.rs,**/Cargo.toml"
---

- Build and verify through the root `Makefile` (`make check`), not raw `cargo`
  commands. Do not run `make miri`, `make kani`, `make mutants` or
  `make fuzz-smoke` unless asked.
- All unsafe code is in
  `crates/frost-buf/src/` (specifically `crates/frost-buf/src/buf.rs`). Flag
  any new `unsafe` block, or any manual `Send` or `Sync` implementation,
  anywhere else.
- A Cargo feature is additive: enabling one must not change an existing type's
  representation, hasher, bounds or freeze/thaw partner (`succinct` never pulls
  `roaring`, and `lpm` does not require `interval`). Each package declares and
  forwards the features of the packages below it.
- A new test or benchmark needs its record in that package's
  `verification/metadata/` in the same change. Existing catalog IDs are kept.
- `frost-collections` is the only supported entry point. `frost-domain`,
  `frost-buf`, `frost-core`, `frost-stored`, `frost-adapters`, `frost-integer`,
  `frost-concurrent`, `frost-interval`, `frost-trie`, `frost-mphf`, `frost-filter`,
  and dev-only `frost-test-support` are internal workspace packages. The
  facade brings the total to twelve library packages. Every package sets
  `publish = false` or inherits it from the workspace.
- Phase `E6` task `T61` activates Tier 2 `frost-filter` under `ADR-0020`. It
  uses `#![no_std]` with `alloc` and `#![forbid(unsafe_code)]`. Its sole normal
  dependency is `frost-core`. Flag any other package directory under `crates/`.
