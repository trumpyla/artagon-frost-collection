## Purpose

Specify pure `no_std` value domains, sibling codec and order traits, generic per-carrier topology and extensionality seals, exact temporal codecs, floating-point and algebraic regions, borrowed interval queries, hygienic macros, and runtime scope guards.

## ADDED Requirements

### Requirement: Sibling WordCodec and OrderedDomain with implied IntKey bounds
`WordCodec` and `OrderedDomain` SHALL be sibling traits under `Domain`; blanket `IntKey` SHALL imply `WordCodec<Word: IntWord> + Copy` without extra caller `where` clauses. Opaque codecs MUST be admitted to `Encoded` and rejected from `Intervals`, while order-only domains without codecs MUST be rejected from both `Encoded` and `Intervals`.

#### Scenario: Opaque identifier compiles for Encoded and fails for Intervals
- GIVEN a `SnowflakeId(u64)` implementing only `WordCodec` and a `BigRational` implementing only `OrderedDomain`
- WHEN used in `Encoded` vs `Intervals`
- THEN `SnowflakeId` passes `Encoded` and fails `Intervals` (`E0277`), while `BigRational` fails both (`E0277`)

### Requirement: Generic-sealed 4-way topology and Continuum extensionality firewall
Generic `LowerEnd<V>`, `UpperEnd<V>`, and `DensityFor<V>` seals and `ExtensionalDomain: OrderedDomain<Density: Extensional>` MUST reject downstream forgery per carrier `V` (`E0277`), including local `Continuum` opt-in. `Continuum` (`SystemTime`, `Instant`) MUST reject `is_subset` (`E0277`) and `==` on `Interval` and `FrozenIntervalSet` (`E0369`). `Cut::canonicalize` MUST map `Cut::Above(max)` to `Cut::Top` on zero-side-bit domains.

#### Scenario: Downstream topology forgery, Continuum queries vs equality, and Cut maximal canonicalization
- GIVEN a downstream `Evil` without `LowerBounded`, a local `Continuum` type attempting `impl ExtensionalDomain`, constructed `Interval<SystemTime>`/`Interval<Instant>` values and sets, and an `!UpperBounded` discrete domain `SubRange(0..=10)`
- WHEN running positive `contains`/`intersects` on continuum intervals, probing `LowerEnd`/`ExtensionalDomain`/`is_subset`/`==`, and querying `contains(&SubRange(10))`
- THEN continuum `contains`/`intersects` succeed, `LowerEnd`/`ExtensionalDomain` forgery and `is_subset` fail with `E0277`, `Interval`/`FrozenIntervalSet` `==` fails with `E0369`, and `SubRange(10)` remains contained after canonicalization

### Requirement: Separated Lex<(A, B)> order, codec, rank, and cardinality bounds
`Lex<(A, B)>` SHALL implement `OrderedDomain`, `DiscreteDomain`, and `BoundedDomain` iff both `A` and `B` are `DiscreteDomain + BoundedDomain`, implement `WordCodec<Word = (A::Word, B::Word)>` iff components also implement `WordCodec`, implement `Ranked` via stable `CardClass` when product ranks fit `u128::MAX` (incl. `Singleton` x `FullU128`), and implement `BoundedCardinality` iff cardinality fits `u128::MAX`.

#### Scenario: Lex handles order-only, singleton-full, dense rejection, and u64/NonZeroU128/u128 overflow
- GIVEN bounded discrete order-only `(A, B)`, `Lex<(u8, u8)>`, `Lex<(u8, DenseUnit)>`, `Lex<((), u128)>`, `Lex<(u128, ())>`, `Lex<(u64, u64)>`, `Lex<(NonZeroU128, NonZeroU128)>`, and `Lex<(u128, u128)>`
- WHEN compiled and queried for `OrderedDomain`, `WordCodec`, `Ranked`, `BoundedCardinality`, and `checked_count()`
- THEN order-only `Lex` passes `OrderedDomain` without `WordCodec`, `Lex<(u8, u8)>` passes all bounds, `Lex<(u8, DenseUnit)>` fails `E0277`, `Lex<((), u128)>`/`Lex<(u128, ())>`/`Lex<(u64, u64)>` pass `Ranked` with `all().checked_count() == None` while failing `BoundedCardinality`, and both `Lex<(NonZeroU128, NonZeroU128)>` and `Lex<(u128, u128)>` fail `Ranked` and `BoundedCardinality`

### Requirement: Exact temporal codecs, NotNan floats, and monotone affine overflow safety
`chrono::{NaiveTime, NaiveDateTime, DateTime<Utc>}` SHALL be exact `Discrete` domains round-tripping leap-second slots `1e9..2e9` via `count()` while withholding `AffineDomain`. `jiff`, `time`, and `EpochNanos` SHALL satisfy additive monotone `AffineDomain::cut_measure`, returning `Some(Duration::MAX)` at the limit and `None` above it. `NotNanF32`/`NotNanF64` SHALL reject `NaN`, canonicalize `-0.0` to `0.0`, and step cleanly at extrema.

#### Scenario: Chrono leap-second codecs, NotNan canonical zero, and temporal Duration::MAX boundary
- GIVEN `chrono::{NaiveTime, NaiveDateTime, DateTime<Utc>}` leap-second slots `1e9..2e9`, `NotNanF32`/`NotNanF64` (`NaN`, `-0.0`, `0.0`, `MIN`, `MAX`), and `jiff`/`time`/`EpochNanos` spans at `Duration::MAX` and `Duration::MAX + 1ns`
- WHEN encoded, decoded, stepped, tested for `chrono: AffineDomain`, and measured via `cut_measure`
- THEN `chrono` round-trips losslessly and fails `AffineDomain` (`E0277`), `NotNan` rejects `NaN` and canonicalizes `-0.0 == 0.0` with exact extrema `succ`/`pred`, and `cut_measure` returns `Some(Duration::MAX)` at the limit and `None` at `1ns` above

### Requirement: Borrowed interval queries, Cyclic, Lattice, and Finite domains
`DomainQuery<Q>` SHALL require all five methods (`E0046` on omission); `Interval` and `QueryRange<V>` queries MUST match owned bounds with zero heap allocation on `String` and `Vec<u8>`. `CyclicInterval` (`closed(a, a) == {a}`, `full()` = whole circle, `closed(b, a)` with `b > a` = wraparound), `LatticeInterval`, and `FiniteSet` SHALL match their exact algebraic denotations with OOB `from_index` rejection.

#### Scenario: Zero-alloc String and Vec<u8> queries, DomainQuery completeness, and algebraic carriers
- GIVEN `Interval<String>` and `Interval<Vec<u8>>` queried with `&str`/`&[u8]`/`QueryRange`, an incomplete 4-method `DomainQuery` impl, a small cyclic carrier `Mod8` testing `CyclicInterval::closed(a, a)`, `full()`, and `closed(6, 2)`, a 5-element non-distributive `LatticeInterval`, and `FiniteSet` (`Never` and finite carrier)
- WHEN executed and compiled
- THEN `String` and `Vec<u8>` probes allocate zero bytes, incomplete `DomainQuery` fails `E0046`, `closed(a, a)` contains only `a`, `full()` contains all points, `closed(6, 2)` contains `{6, 7, 0, 1, 2}`, and lattice/finite ops match exact oracles with OOB `from_index` rejected

### Requirement: Hygienic no_std domain macros and pre-shortcut runtime scopes
`newtype_codec!`, `newtype_domain!`, and `bounded_domain!` SHALL compile under `#![no_std]` `#![no_implicit_prelude]` with a renamed facade, support negative signed bounds, preserve zero-alloc `with_word`, and gate `CoverPreserving`/`BoundedCardinality` accurately (`E0271` on overflow/gaps). `Scoped<C, S>` MUST check `left.scope == right.scope` before any empty or identity shortcut.

#### Scenario: Renamed no_std macros enforce negative bounds, E0271 gates, and pre-shortcut scopes
- GIVEN an isolated `#![no_std]` `#![no_implicit_prelude]` consumer aliasing `frost` as `my_frost` declaring `newtype_codec!`, `newtype_domain!(OrderId(u64), MyChar(char))`, `bounded_domain!(Celsius(i16) in -40..=125, FullU128(u128) in 0..=u128::MAX)`, plus two empty `Scoped` sets with distinct `ScopeId`s
- WHEN compiled and executed
- THEN `Interval::<OrderId>::all().count()` compiles, out-of-range `Celsius` decode returns `None`, `Interval::<FullU128>::all().count()` and `MyChar: CoverPreserving` fail `E0271`, and `try_union` returns `Err(ScopeMismatch)` before empty shortcuts
