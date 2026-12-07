# Catalog compiler-cache measurements, 2026-11-29

The measured command was `FROST_BUILD_WORKLOAD=catalog make bench-build-cache`.
Each sample ran `cargo build --locked --manifest-path verification/catalog/Cargo.toml --offline`.
The workload builds the isolated catalog tool and its dependencies. Each Cargo
target and build directory started empty. Each cold build had a fresh compiler
store. The following warm build reused that store. The plain build used rustc
directly. The sequence was plain, cold, warm, cold, warm, plain.

| Round | Plain (s) | Cold (s) | Warm (s) | Cold events | Warm events |
| --- | ---: | ---: | ---: | --- | --- |
| 1 | 3.768 | 6.302 | 1.876 | 9 misses, 6 passthroughs | 9 local hits, 3 passthroughs |
| 2 | 3.653 | 5.624 | 1.405 | 9 misses, 6 passthroughs | 9 local hits, 3 passthroughs |

[Hyperfine data](timings.json) preserves all six original JSON reports.
[Compiler event counts](cache-events.json) preserves all four outcome histograms.
Wall time includes wrapper, compilation or restore work and linking. File cache
state and CPU affinity were uncontrolled. Two samples show the observed range
on this host. A [separate facade experiment](../2026-11-29-facade/README.md)
measures the library build.

- Start time: 2026-11-29 18:20:45 UTC.
- Host: Darwin 27.2.0 arm64; CPU model unavailable in the execution environment.
- Rust: rustc 1.99.1 (`58cf8f9c3`), LLVM 23.1.1, aarch64-apple-darwin.
- Cargo: 1.99.1 (`5f94df478`). Kache: 2.3.1. Hyperfine: 2.0.0.
- Profile: dev, incremental disabled. RUSTFLAGS, CARGO_ENCODED_RUSTFLAGS,
  CARGO_BUILD_TARGET and CARGO_BUILD_JOBS were unset.
- Source: `3313025926d9bc78e429e130e53ab28e4f94aeb6`, with local tooling,
  test and documentation changes. Catalog Rust sources and its manifest and lockfile
  were unchanged. Catalog lockfile Git blob: `bb8586f73e351c4eabe86a975ba3fce685a7641e`.
- Build driver Git blob: `4a7165e8723d56115ff763431c205beb6aff125c`.
  The local-only kache policy used blob `c7b1ab7a3b2594004b3b37ea72659d92b3ade341`.
  The subsequent policy adds the private daemon's 60-second idle timeout.

See [the build guide](../../../docs/maintainers/build-cache.md) for reproduction
and output retention.
