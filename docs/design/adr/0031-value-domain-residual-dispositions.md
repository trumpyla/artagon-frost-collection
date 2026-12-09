---
id: FROST-DOC-ADR-0031
kind: adr
status: active
owner_crate: frost-domain
superseded_by: null
updated: 2026-12-09
---

# ADR-0031: Value-domain residual dispositions

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#value-domain-residual-dispositions-2026-12-09).

Records final dispositions for all four residual items carried forward from
[frozen-box.md](../proposals/frozen-box.md) (`frost-zh8.2`): closes signed
`NonZero` as already shipped, authorizes opt-in `rust_decimal-1` as a
`Continuum` `OrderedDomain` gated on scale-insensitive law tests, permanently
rejects `jiff::Zoned` and `time::OffsetDateTime` on congruence grounds, and
defers an externally shipped testing law kit while `publish = false`. Workspace
layout follows [CRATES.md](../../../CRATES.md) and
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).

## Context

- `[verified]` [frozen-box.md](../proposals/frozen-box.md) (superseded by
  [ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md)) left
  four residual domain items tracked in `frost-zh8.2`: signed `NonZero` types,
  `rust_decimal`, zoned/offset temporal types (`jiff::Zoned`,
  `time::OffsetDateTime`), and a shipped downstream domain law kit.
- `[verified]` `crates/frost-domain/src/builtins.rs` (lines 650–806) already
  implements gap-aware `Domain`, `WordCodec`, and `OrderedDomain` (withholding
  `CoverPreserving`) for `NonZero<i8>`, `NonZero<i16>`, `NonZero<i32>`,
  `NonZero<i64>`, `NonZero<isize>`, and `NonZero<i128>`.
- `[verified]` `crates/frost-domain/src/ext_jiff.rs` and `ext_time.rs` already
  document omitting `jiff::Zoned` (DST folds and gaps break monotonicity and
  embedding into instants) and `time::OffsetDateTime` (distinct offsets for one
  instant compare equal, breaking canonical bijective word encoding and
  `[DOM-CONGRUENCE]`).
- `[verified]` `rust_decimal 1.43.0` (`MIT`, MSRV `1.67.1 <= 1.99.1`,
  `#![forbid(unsafe_code)]`, `#![no_std]` with `alloc` when `default-features = false`)
  has no `NaN` and no infinities (96-bit mantissa, scale `0..=28`).
- `[verified]` Under `CR-LAYOUT-1`, test helpers stay out of `src/`; under
  `CR-BOUND-1`, `frost-test-support` depends on no Frost crate; and all
  workspace crates have `publish = false`.

## Decision

1. **Signed `NonZero` (`NonZero<i8..i128, isize>`) — CLOSED (already shipped):**
   - No code change is required; `crates/frost-domain/src/builtins.rs` already
     implements these domains with gap-aware ordering and without
     `CoverPreserving`. Remove stale residual text in Wave W3 docs/tracker.
2. **`rust_decimal-1` (`rust_decimal = "=1.43.0"`, `default-features = false`) — IMPLEMENT in Wave W3:**
   - Add opt-in off-by-default feature `rust_decimal-1 = ["alloc", "dep:rust_decimal"]`
     in `crates/frost-domain/Cargo.toml`, forwarded weakly to `frost-interval`
     (`frost-interval?/rust_decimal-1`) and exposed on `frost-collections` as
     `rust_decimal-1 = ["domain", "frost-domain/alloc", "frost-domain/rust_decimal-1", "frost-interval?/rust_decimal-1"]`.
     Excluded from `default`, `alloc`, `domain`, `advanced`, and `frameworks`.
   - Implement `Domain`, identity `WordCodec<Word = Decimal>`, and `OrderedDomain`
     with `Density = Continuum`, least `Decimal::MIN`, and greatest
     `Decimal::MAX` in `crates/frost-domain/src/ext_rust_decimal.rs`.
     Withhold `DiscreteDomain`, `Ranked`, `CoverPreserving`, and `IntKey`
     (compile-fail probes pin `!IntKey` and `!DiscreteDomain`).
   - **Mandatory verification gate before merge:** Pin tests verifying
     scale-insensitive `Eq`, `Ord`, and `Hash` (`1.0 == 1.00`, equal hashes),
     signed-zero congruence (`-0.0 == +0.0`, equal hashes and order),
     `[SET-REP]` left-representative scale retention (documented in rustdoc),
     and `make embedded` (`thumbv6m` + `thumbv7em`). If upstream `Hash` fails
     scale-insensitivity, wrap in a normalizing newtype or stop admission.
3. **`jiff::Zoned` and `time::OffsetDateTime` — REJECT permanently:**
   - **`jiff::Zoned`:** Rejected under every candidate key definition:
     - Instant key violates `[DOM-CONGRUENCE]` for civil predicates (such as
       hour-of-day) and loses zone identity under `WordCodec::decode`.
     - `(instant, zone)` key requires an arbitrary zone ordering whose intervals
       have no temporal meaning.
     - Civil key in a fixed zone suffers DST fall-back non-injectivity,
       spring-forward holes, non-monotonicity relative to instants
       (`[DOM-CODE]`), and tzdb-version instability (`[DOM-EQ]`).
     - Supported substitutes: `jiff::Timestamp`, `jiff::civil::DateTime`, or
       `Scoped<civil::DateTime>` keyed by zone scope.
   - **`time::OffsetDateTime`:** Rejected because distinct offsets at the same
     instant compare equal (`12:00+00:00 == 13:00+01:00`), breaking canonical
     bijective encoding, `[SET-REP]` representative preservation across encoded
     storage, and `[DOM-CONGRUENCE]` for offset/hour observations.
     - Supported substitutes: `time::UtcDateTime` (instants) and
       `time::PrimitiveDateTime` (offset-free civil values).
4. **Shipped external testing law kit — DEFER:**
   - Keep domain law verification in workspace integration tests
     (`crates/frost-domain/tests/`) and document the required laws in `Domain`
     rustdoc. Do not place test harnesses in `src/` (`CR-LAYOUT-1`) or add
     Frost dependencies to `frost-test-support` (`CR-BOUND-1`).
   - Revisit creating a dedicated `frost-domain-laws` crate only via a separate
     ADR if the workspace `publish = false` policy changes.

- **Scope:** `crates/frost-domain/src/ext_rust_decimal.rs`, `frost-interval`
  weak forwarding, `frost-collections` `rust_decimal-1` feature, and
  `verification/backend-features.json` in Wave W3.
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]`),
  additive features (`CR-DEP-1`), `[DOM-EQ]`, `[DOM-CODE]`, `[DOM-CONGRUENCE]`,
  `[SET-REP]`, and zero unsound temporal domains.
- **Supersession:** Closes all four residuals from
  [frozen-box.md](../proposals/frozen-box.md); supersedes no active ADR.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Admit `jiff::Zoned` or `time::OffsetDateTime` via instant-only encoding | Treat both types as instant aliases | Silently drops time zone or offset identity on decode and breaks `[DOM-CONGRUENCE]` and `[SET-REP]`; `Timestamp` and `UtcDateTime` already provide exact instant domains |
| Encode `Decimal` into a custom bit-packed integer word | Fit mantissa and scale into a fixed `MachineWord` | Exact fixed-point representation requires ~189 bits (`> u128`), and `(mantissa, scale)` is not order-preserving |
| Add a `frost-domain/testing` feature with law helpers in `src/` | Ship domain property tests inside library source | Violates `CR-LAYOUT-1` (no test scaffolding in `src/`) and has zero external consumers while `publish = false` |

## Consequences and verification

- **Consequences:** Adds exact `no_std + alloc` decimal ordering and interval
  support for financial/policy thresholds while permanently preventing unsound
  temporal domain admissions.
- **Co-updates required in Wave W3:** `openspec/changes/qualify-decimal-domain/`
  (planned), `Cargo.toml`, `verification/backend-features.json`, `Makefile`
  (`feature-forwarding`, `feature-isolation`, `embedded`, `make deny`),
  `CRATES.md`, `CHANGELOG.md`, `domain_keys.rs` benchmark, and
  `verification/metadata/` catalogs.
- **Verification gates:** Scale-insensitive `Decimal` law test (`1.0 == 1.00`,
  `-0.0 == +0.0`, `[SET-REP]`), compile-fail probes (`!IntKey`,
  `!DiscreteDomain`), `make deny`, `make check`, `make feature-forwarding`,
  `make feature-isolation`, `make embedded`, `make catalog`,
  `make catalog-inventory`, and per-file `>= 90.5/90.5/85.5` coverage.
