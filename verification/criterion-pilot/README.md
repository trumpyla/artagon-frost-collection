# Criterion 0.5.1 Isolated Pilot (`frost-d1s`)

This standalone non-workspace package isolates `criterion = "=0.5.1"`
(`default-features = false`) from the production Frost workspace (`Cargo.toml`
and `Cargo.lock`) under ADR-0018 and `CR-DEP-3`.

## Scope

- Paired case: `ordered.balanced_65536.frost_count`
- Exact `BTreeSet` intersection oracle: `21,846`
- Shared fixture and timed kernel: `crates/frost-stored/benches/support/ordered_set_pilot.rs`
- Criterion sampling config: `sample_size(20)`, `1 s` warmup, `2 s` requested measurement time via `Criterion::bench_function` so Criterion's terse list (`ordered.balanced_65536.frost_count: benchmark`) matches the Frost listing constant verbatim (Criterion 0.5.1 only exposes `SamplingMode::Flat` on `BenchmarkGroup`, which forces a `<group>/<id>` suffix; actual `sampling_mode`, `iters`, and `times` are preserved verbatim from `new/sample.json`).

## Commands

Run the paired comparison through the root driver:

```sh
make bench-criterion
```

Direct verification of the isolated package:

```sh
cargo test --manifest-path verification/criterion-pilot/Cargo.toml --locked
cargo clippy --manifest-path verification/criterion-pilot/Cargo.toml --all-targets --locked -- -D warnings
FROST_BENCH_LIST=1 cargo bench --manifest-path verification/criterion-pilot/Cargo.toml --bench ordered_set --locked
```

## Evidence boundary

The native harness remains Frost's default benchmark runner under ADR-0018.
Paired runtime, compile overhead, and raw sample exports are emitted under
`target/bench-criterion/<run>/` by `scripts/bench-criterion.sh`.
