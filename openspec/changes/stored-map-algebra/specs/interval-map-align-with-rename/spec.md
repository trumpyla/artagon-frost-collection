## Purpose

Record Maintainer Decision `M2` (`ADR-0008`, `ADR-0027`): renaming public `FrozenIntervalMap::merge_with` to `align_with` over `Aligned<&T, &U>` while keeping crate-private `lift_with` for `ProductSet::complement`.

## ADDED Requirements

### Requirement: Public `FrozenIntervalMap::align_with` over `Aligned<&T, &U>` with zero `fn merge_with` declarations
`FrozenIntervalMap` SHALL expose `align_with` and `try_align_with` taking `Aligned<&T, &U>` without requiring `Clone` or `Eq` on input payloads and without ever invoking the callback on `(None, None)` gaps, while removing `merge_with` across all workspace crates (`rg -n 'fn merge_with' crates/` exits `1`).

#### Scenario: Interval alignment skips gaps, coalesces left representatives, and rejects `merge_with`
- GIVEN two `FrozenIntervalMap` operands with gaps below, between, and above mapped segments and non-`Clone` payloads
- WHEN `align_with` and `try_align_with` run across mapped segments
- THEN callbacks are invoked strictly once per mapped refinement segment (never on gaps), adjacent equal outputs coalesce retaining the left representative, and zero `fn merge_with` declarations exist under `crates/`

### Requirement: Crate-private `lift_with` preserves `ProductSet::complement` gap synthesis
`crates/frost-interval` SHALL retain crate-private `pub(crate) fn lift_with` (`RawMap::lift_with`) so `ProductSet::complement` continues evaluating `(None, None)` gaps to `Some(R::all())` without exposing a both-absent variant in public `align_with`.

#### Scenario: `ProductSet::complement` involution and De Morgan laws
- GIVEN empty and multi-segment `ProductSet<u8, FiniteSet<bool>>` values
- WHEN `complement()` and Boolean region laws are evaluated pointwise
- THEN unmapped x-domain gaps map to `R::all()`, `empty.complement().is_all()` holds, double complement is the identity, and De Morgan laws hold identically
