# Downstream integer-key compilation fixture

This isolated Cargo package compiles against Frost as a path dependency with
only the `int-set` profile enabled. It implements application `UserId`, `OrderId`,
and signed `Timestamp` keys outside Frost, then exercises generic construction,
associated storage-word inference, Send/Sync inference, value capabilities,
freeze plans, and mixed representation algebra. Its compile-fail doctest checks
that two domains sharing u64 storage cannot be combined.

```sh
cargo +1.99.1 test --manifest-path crates/frost-collections/verification/int-key-downstream/Cargo.toml
```

After initial dependency resolution, retain the isolated Cargo.lock and rerun
with `--locked`. This fixture does not add a normal library dependency or a new
public backend type.

## Roaring isolation

`int-set` uses the `roaring` crate privately. The default build of this fixture
has `int-set` alone, and two graded probes show that it exposes no Roaring
type:

| Probe | Code | Rejected path |
| --- | --- | --- |
| `e0433_backend_roaring_without_feature` | `E0433` | `frost::backend::roaring` |
| `e0432_roaring_adapter_without_feature` | `E0432` | `frost::adapters::RoaringBitmapAdapter` |

The `roaring-0_12` feature of this fixture forwards `frost/roaring-0_12`. With
it, the sibling test `roaring_feature_exposes_the_public_backend_and_adapter`
compiles and uses both paths:

```sh
cargo +1.99.1 test --locked --features roaring-0_12 \
  --manifest-path crates/frost-collections/verification/int-key-downstream/Cargo.toml
```

`make compile-fail-check` runs both builds. It also checks the dependency
graph: the default build must not resolve `frost-adapters`, `frost-stored`,
`frost-buf` or `frost-concurrent`, and the `roaring-0_12` build must resolve
`frost-adapters`.
