---
id: FROST-DOC-ADR-0028
kind: adr
status: active
owner_crate: frost-integer
superseded_by: null
updated: 2026-12-09
---

# ADR-0028: Dedicated integer roadmap flat, fence, and dictionary families

Decision date: 2026-12-09. Indexed in
[decisions.md](../decisions.md#dedicated-integer-roadmap-flat-fence-and-dictionary-families-2026-12-09).

Ratifies Maintainer Decision `M3` for the uncovered
[integer-roadmap.md](../proposals/integer-roadmap.md) candidates (`frost-zh8.1`):
authorizes dedicated Wave W3 families `#1`/`#7` (`FrozenFlatIntSet` and
zero-copy `FrozenIntSetView<'a, K>`), `#4a` (`FrozenFencedIntSet`), and `#8`
(pure-Rust `Dictionary<T>` and `FrozenDictSet<T>`) inside `crates/frost-integer`
behind three independent additive Cargo features (`flat = []`, `fence = []`,
`dict = []`), all resolving zero `roaring` dependencies while preserving
`FrozenIntSet`'s fixed four-variant `Repr<W>` (inside `Storage<W>`) and default
policies. Workspace
layout follows [CRATES.md](../../../CRATES.md) and
[ADR-0015](0015-unified-option-a-profiles-layout-f1a-and-intervals.md).

## Context

- `[verified]` Phases `E2`–`E5` delivered `FrozenIntMap`, `FrozenIntervalSet`,
  `Mphf`, and `EliasFano`, leaving four [integer-roadmap.md](../proposals/integer-roadmap.md)
  candidates (`#1` flat immutable Roaring blob, `#4a` fence index over sorted
  keys, `#7` borrowed `FrozenIntSetView<'a, K>`, and `#8` dictionary-compressed
  sets) tracked in `frost-zh8.1`.
- `[verified]` `crates/frost-integer` fixes `Repr<W>` (inside `Storage<W>`) at
  four variants (`Sorted`, `Dense`, `Roaring`, `Chunked`) and gates `roaring`
  only behind `int-set` (`["dep:roaring"]`, plus Wave W2 `persistent-int-set`
  under [ADR-0024](0024-persistent-int-set-admission.md) and
  [ADR-0034](0034-additive-features-and-adaptive-policy-builders.md)). Adding a
  fifth `Repr<W>` variant or coupling new families (`flat`/`fence`/`dict`) to
  `roaring` would violate `CR-DEP-1` and bloat zero-`roaring` profiles.
- `[verified]` A flat byte-slice set over `u64` keys can declare cardinalities
  exceeding `usize::MAX` on 32-bit targets (such as `thumbv6m-none-eabi`),
  making an infallible `Len::len(&self) -> usize` unsound on 32-bit builds.
- `[verified]` Dictionary-compressed sets require sound identity and
  representative rules: a truncated digest is never proof of dictionary
  equality, and `dict = []` can represent `u32` ordinal sets purely in Rust
  (sorted/bitmap arrays) without requiring `roaring` or `fastlanes` in v1.

## Decision

1. **Three independent zero-`roaring` additive features (`crates/frost-integer/src/{flat,fence,dict}/`):**
   - `crates/frost-integer/Cargo.toml` defines `flat = []`, `fence = []`, and
     `dict = []` (extending `extern crate alloc` in `lib.rs` to cover them).
     None of the three activates `int-set` or resolves `roaring`.
   - `frost-collections` forwards each under its exact name (`CR-FEAT-4`),
     exposing explicit non-glob modules `frost::flat`, `frost::fence`, and
     `frost::dict` with matching feature-gated `frost::prelude` entries. None
     enters `default`, `alloc`, or `advanced`.
   - Interop bridges with `FrozenIntSet` compile strictly under
     `all(feature = "flat", feature = "int-set")` and
     `all(feature = "dict", feature = "int-set")`.
   - `Repr<W>` stays at four variants and `IntSetPolicy::auto()` does not
     change.
2. **`#1` / `#7` — Flat immutable Roaring blob (`FrozenFlatIntSet<K>`) and zero-copy view (`FrozenIntSetView<'a, K>`):**
   - **Normative portable little-endian v1 wire format (`0` `unsafe`, `0` transmute, no input alignment requirement):**
     - **32-byte header:** `magic = b"FROSTFI\0"` (`0..8`), `version: u16 = 1`
       (`8..10`), `word_bits: u8 = 32 | 64` (`10..11`, matching `K::Word`),
       `flags: u8 = 0` (`11..12`, bit `0` reserved for future trailing checksum
       and rejected in v1), `chunk_count: u32` (`12..16`), `cardinality: u64`
       (`16..24`), `total_len: u64` (`24..32`, equal to slice length).
     - **Directory (`chunk_count * 16` bytes at offset `32`):** per entry:
       `high: u48` (`+0..6`, strictly ascending; upper bytes zero for `u32`),
       `tag: u8` (`+6`: `1 = Array`, `2 = Bitmap`, `3 = Full`; tag `4` reserved
       for future run containers and rejected along with `0` and `5..=255`),
       `reserved: u8 = 0` (`+7`), `card_minus_one: u32` (`+8..12`, `0..=65_535`),
       `payload_offset: u32` (`+12..16`, in 8-byte units relative to
       `payload_base = align8(32 + 16 * chunk_count)`).
     - **Payload:** `Array` (`1 <= card <= 4096`, strictly ascending `u16` LE,
       zero-padded to 8 bytes), `Bitmap` (`4097 <= card <= 65_535`, `1024` `u64`
       LE words, exact popcount), `Full` (`card == 65_536`, `0` bytes).
   - **Strict validation (`V1`–`V11`, `O(len)`, zero-alloc, checked `u64` arithmetic):**
     Enforce magic/version/flags/width, exact gap-free non-overlapping tiling,
     canonical container thresholds, ascending arrays with zero padding, exact
     popcount and cardinality sums, and full interior-word `WordCodec::decode`
     plus canonical re-encode validation on untrusted bytes in
     `FrozenIntSetView::try_new` (no `from_bytes_unchecked`).
   - **32-bit safety (`Len` dropped):** Omit `Len` (`usize`) on both
     `FrozenFlatIntSet` and `FrozenIntSetView`; expose `u64` `Cardinality` and
     fallible `try_len(&self) -> Option<usize>`.
   - **Traits and `IntSetExpr` seam:** Implement `SetContains<K>`,
     `ValueElements`, `Cardinality`, `RankSelect<K>`, `Eq`, `Ord`, `Hash`, and
     `SnapshotValue` (on owned `FrozenFlatIntSet`; never on borrowed
     `FrozenIntSetView`). Under `all(feature = "flat", feature = "int-set")`,
     `src/flat/expr_leaf.rs` provides
     `From<&'v FrozenIntSetView<'b, K>> for IntSetExpr<'v, K> where 'b: 'v`
     ([ADR-0023](0023-integer-expression-arena-and-private-leaf-protocol.md)).
3. **`#4a` — Fence index (`FrozenFencedIntSet<K>`):**
   - Stores sorted `keys: Shared<[K::Word]>` and private fence array
     `fences: Shared<[K::Word]>` sampled every `B` keys (`B = 16` for `u32`,
     `B = 8` for `u64`, one 64-byte cache line per block), omitting fences when
     `keys.len() <= 4 * B * B`.
   - Zero-allocation `SetContains<K>`, `RankSelect<K>` (`rank`, `select`,
     `next_geq`, `prev_leq`, `range`), checked slice bounds, and
     `SnapshotValue`; no public block-size knob in v1.
4. **`#8` — Pure-Rust dictionary sets (`Dictionary<T>` and `FrozenDictSet<T>`):**
   - `Dictionary<T>` wraps `Shared<DictInner<T>>` with sorted deduplicated
     `values: Box<[T]>` (keeping first occurrence, `len <= u32::MAX`) and
     diagnostic metadata `DictionaryId { len: u32, version: u64 }`.
   - Identity rule: `Shared::ptr_eq` proves identity in `O(1)`; `DictionaryId`
     is diagnostic only and never proves value equality.
   - `FrozenDictSet<T>` stores a cloned `Dictionary<T>` handle and a pure-Rust
     sorted/bitmap `u32` ordinal set (zero `roaring` and zero `fastlanes` in
     v1). Under `all(feature = "dict", feature = "int-set")`, explicit bridges
     convert to and from `FrozenIntSet<u32>`.
   - Algebra (`union`, `intersection`, `difference`, `symmetric_difference`)
     succeeds directly on pointer-equal dictionaries and returns
     `Err(DictMismatch)` otherwise; `try_rebase(&self, target)` performs
     explicit translation.
   - `Eq`, `Ord`, and `Hash` are defined on the decoded ascending value
     sequence (independent of ordinal codes). `[SET-REP]` holds via
     dictionary-first representative retention (documented in rustdoc;
     `try_rebase` changes representatives explicitly). Implements
     `SnapshotValue` where `T: SnapshotValue`.

- **Scope:** `crates/frost-integer/src/{flat,fence,dict}/` and explicit
  `frost-collections` re-exports in Wave W3 (after Wave W2 merges and `T65`
  closes).
- **Safety and semantics:** Confirms `CR-BOUND-3` (`#![forbid(unsafe_code)]`),
  additive features (`CR-DEP-1`), `22`-trait seal inventory unchanged, and
  `thumbv6m-none-eabi` safety via hoisted `crate::shared::Shared`.
- **Supersession:** Adopts `#1`, `#4a`, `#7`, and `#8` from
  [integer-roadmap.md](../proposals/integer-roadmap.md) into Wave W3 without
  modifying `FrozenIntSet` or `EliasFano`.

## Alternatives considered

| Option | Summary | Reason not selected |
| --- | --- | --- |
| Couple `dict = ["int-set"]` to `roaring` | Require `roaring` for dictionary ordinal sets | Forces `roaring` into dictionary-only consumers; pure-Rust sorted/bitmap ordinals keep `dict = []` zero-external-dep with an opt-in `all(dict, int-set)` bridge |
| Implement `Len` (`usize`) on flat blob types | Expose infallible `len() -> usize` on `FrozenFlatIntSet` and `FrozenIntSetView` | Overflows or truncates on 32-bit targets for valid `u64` blobs with `>= 2^32` members |
| Defer `#8` dictionary sets out of Wave W3 | Ship only `#1`/`#7` and `#4a` | Maintainer Decision `M3` ratified all Wave W3 roadmap families together under decoupled pure-Rust `dict = []` |

## Consequences and verification

- **Consequences:** Delivers zero-copy validated integer blobs, cache-line
  fenced sorted sets, and dictionary-encoded sets with zero `unsafe`, zero
  `roaring` bleed, and clean `IntSetExpr` composability.
- **Co-updates required in Wave W3:** `openspec/changes/add-integer-flat-fence-dict/`
  (planned), `Makefile` (`feature-forwarding`, `feature-isolation` verifying
  zero `roaring` on `flat`/`fence`/`dict`, `embedded`), `CRATES.md`,
  `CHANGELOG.md`, rustdoc, fuzz target (`flat_blob`), Kani harness (`flat.rs`),
  normal benches (`flat_blob.rs`, `fence_index.rs`, `dict_sets.rs`), and
  `verification/metadata/` catalogs.
- **Verification gates:** `make check`, `make feature-forwarding`,
  `make feature-isolation`, `make embedded` (`thumbv6m` + `thumbv7em`),
  `make zero-alloc`, `make catalog`, `make catalog-inventory`, and per-file
  `>= 90.5/90.5/85.5` coverage.
