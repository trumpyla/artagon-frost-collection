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
  `frost-concurrent`, `frost-interval`, `frost-trie`, `frost-mphf`, and
  dev-only `frost-test-support` are internal workspace packages, and every
  package sets `publish = false`. With the facade that is eleven library
  packages.
- Flag any other package directory under `crates/`. `frost-filter` is reserved
  for Phase `E6` task `T61` (`ADR-0020`) and has no directory or placeholder
  before that task.
