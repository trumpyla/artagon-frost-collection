# Historical verification evidence archive

This directory preserves **589 verbatim historical verification files** (10 archived
evidence directories plus [`final-source-manifest.json`](final-source-manifest.json))
relocated intact (`R100` git renames) from the top-level `verification/` tree under the
amended `CR-LAYOUT-8` policy in [CRATES.md](../../CRATES.md) and
[ADR-0016](../../docs/design/adr/0016-verification-archive-and-doc-guardrails.md).

Active repository verification tooling and standards live directly under `verification/`
(`catalog/`, `coverage/`, `crate-standards-validation/`, `integer-optimizations/`,
`mutation/`, `metadata/`, and `shell/`). For current verification policy and proof
boundaries, see [docs/verification.md](../../docs/verification.md) and
[docs/README.md](../../docs/README.md).

## Verbatim preservation policy (`CR-LAYOUT-8`)

Every file inside the 10 subdirectories below and `final-source-manifest.json` is kept
**byte-for-byte identical** to its pre-archive snapshot:

- Internal relative links inside archived `README.md` files reflect their original
  pre-archive paths (`verification/<dir>/...`, one directory level shallower).
- Specifically, depth-shifted relative links remain intentionally untouched in five
  archived READMEs: `set-algebra/README.md`,
  `attachment-integration-2026-11-09/README.md`, `results/crate-split/README.md`,
  `build-cache/2026-11-29-facade/README.md`, and
  `build-cache/2026-11-29-catalog/README.md`.
- `make doc-links` checks this index file (`verification/archive/README.md`) while
  excluding verbatim archived subtrees under `verification/archive/*/`.

## Archived entries (path mapping)

| Archived path | Pre-archive path | Files | Contents |
| --- | --- | ---: | --- |
| [`attachment-integration-2026-11-09/`](attachment-integration-2026-11-09/README.md) | `verification/attachment-integration-2026-11-09/` | 12 | Supplied-attachment integration digests and logs (2026-11-09) |
| [`build-cache/`](build-cache/) | `verification/build-cache/` | 8 | Point-in-time `kache` facade and catalog build-cache timing runs (`2026-11-29`) |
| [`comparisons/`](comparisons/) | `verification/comparisons/` | 6 | Historical target-selection CSV and ordered-collection comparison logs |
| [`history/`](history/) | `verification/history/` | 41 | Pre-split Miri, Clippy, dependency-resolution, and reproducer logs |
| [`int-set/`](int-set/) | `verification/int-set/` | 61 | Historical `int-set` baseline and revision-2 benchmark/test logs |
| [`integer-output/`](integer-output/README.md) | `verification/integer-output/` | 126 | Reproducible integer-output review comparison harness and bundled archive |
| [`integer-views/`](integer-views/README.md) | `verification/integer-views/` | 4 | Finite executable model for borrowed integer-expression cardinality bounds |
| [`results/`](results/) | `verification/results/` | 106 | Historical benchmark outputs and `crate-split/` reorganization evidence |
| [`revision2-integration/`](revision2-integration/README.md) | `verification/revision2-integration/` | 220 | Selective merge evidence, logs, and reviewed baseline from revision 2 |
| [`set-algebra/`](set-algebra/README.md) | `verification/set-algebra/` | 4 | Finite semantics model and baseline log for the generic set-algebra design |
| [`final-source-manifest.json`](final-source-manifest.json) | `verification/final-source-manifest.json` | 1 | SHA-256 manifest snapshot recorded on `2026-11-09` |
