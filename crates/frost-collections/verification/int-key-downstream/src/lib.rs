//! A separately compiled caller implementing Frost's unified `WordCodec`
//! contract and exercising blanket `IntKey` admission and rejection firewalls.
//!
//! Distinct logical domains do not become interchangeable just because both use
//! a `u64` storage word (`E0308`):
//!
//! ```compile_fail,E0308
//! use frost::integer::FrozenIntSet;
//! use frost_int_downstream::{OrderId, UserId};
//! let users: FrozenIntSet<_> = [UserId(1)].into_iter().collect();
//! let orders: FrozenIntSet<_> = [OrderId(1)].into_iter().collect();
//! let _ = users.union(&orders);
//! ```
//!
//! Attempting a manual downstream `impl IntKey` fails with `E0119` because
//! `IntKey` is blanket-implemented for `WordCodec<Word: IntWord> + Copy`:
//!
//! ```compile_fail,E0119
//! use frost::domain::{Domain, WordCodec};
//! use frost::integer::IntKey;
//! #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
//! struct ManualKey(u64);
//! impl Domain for ManualKey {}
//! impl WordCodec for ManualKey {
//!     type Word = u64;
//!     fn encode(&self) -> u64 { self.0 }
//!     fn decode(word: &u64) -> Option<Self> { Some(Self(*word)) }
//! }
//! impl IntKey for ManualKey {}
//! ```
//!
//! Positive sibling: opaque `SnowflakeId` (declared via `newtype_codec!`) is
//! admitted to `FrozenIntSet` without implementing `OrderedDomain`:
//!
//! ```
//! use frost::integer::FrozenIntSet;
//! use frost_int_downstream::SnowflakeId;
//! let ids: FrozenIntSet<SnowflakeId> = [SnowflakeId(9), SnowflakeId(2)].into_iter().collect();
//! assert_eq!(ids.iter().collect::<Vec<_>>(), [SnowflakeId(2), SnowflakeId(9)]);
//! ```
//!
//! Negative control: opaque `SnowflakeId` fails `IntervalKey` (`E0277`):
//!
//! ```compile_fail,E0277
//! use frost::domain::IntervalKey;
//! use frost_int_downstream::SnowflakeId;
//! fn require_interval_key<K: IntervalKey>() {}
//! require_interval_key::<SnowflakeId>();
//! ```
//!
//! Positive sibling: order-only `BigRational` constructs `Interval<BigRational>`:
//!
//! ```
//! use frost::domain::Interval;
//! use frost_int_downstream::BigRational;
//! let iv = Interval::closed(BigRational::new(1, 2), BigRational::new(3, 2));
//! assert!(iv.contains(&BigRational::new(1, 1)));
//! ```
//!
//! Negative control: order-only `BigRational` fails `IntKey` (`E0277`):
//!
//! ```compile_fail,E0277
//! use frost::integer::FrozenIntSet;
//! use frost_int_downstream::BigRational;
//! let _ = FrozenIntSet::<BigRational>::new();
//! ```
//!
//! Negative control: order-only `BigRational` fails `IntervalKey` (`E0277`):
//!
//! ```compile_fail,E0277
//! use frost::domain::IntervalKey;
//! use frost_int_downstream::BigRational;
//! fn require_interval_key<K: IntervalKey>() {}
//! require_interval_key::<BigRational>();
//! ```
//!
//! Positive sibling: 128-bit `Tick(u128)` implements `WordCodec<Word = u128>`
//! and `Ranked` without `E0119`:
//!
//! ```
//! use frost::domain::{Interval, Ranked, WordCodec};
//! use frost_int_downstream::Tick;
//! assert_eq!(Tick(42).encode(), 42u128);
//! assert_eq!(Tick(42).rank(), 42u128);
//! assert_eq!(Interval::closed(Tick(10), Tick(19)).checked_count(), Some(10));
//! ```
//!
//! Negative control: 128-bit `Tick(u128)` fails `IntKey` (`E0277`, `u128: !IntWord`):
//!
//! ```compile_fail,E0277
//! use frost::integer::FrozenIntSet;
//! use frost_int_downstream::Tick;
//! let _ = FrozenIntSet::<Tick>::new();
//! ```
//!
//! Positive sibling: `int-set` alone builds the roaring-style layout through
//! `IntSetPolicy`, and names no type of the `roaring` crate:
//!
//! ```
//! use frost::integer::{FrozenIntSet, IntSetPolicy};
//! let set = FrozenIntSet::try_from_iter([1_u32, 70_000], IntSetPolicy::roaring()).unwrap();
//! assert!(set.contains(&70_000));
//! ```
//!
//! Negative control: `int-set` alone does not expose the public Roaring
//! backend path (`E0433`). The `roaring-0_12` feature of this crate adds it;
//! the hidden branch keeps the fixture failing with the same code there:
//!
//! ```compile_fail,E0433
//! # #[cfg(not(feature = "roaring-0_12"))]
//! let _ = frost::backend::roaring::RoaringBitmap::new();
//! # #[cfg(feature = "roaring-0_12")]
//! # let _ = frost::__private::frozen_new;
//! ```

use core::cmp::Ordering;
use frost::domain::{
    Continuum, CoveredDomain, Discrete, DiscreteDomain, Domain, FullU128, Greatest, Least,
    LowerBounded, NoGreatest, NoLeast, OrderedDomain, Ranked, UpperBounded, WordCodec,
    newtype_codec,
};
use frost::integer::{FrozenIntSet, IntKey, IntSetPolicy};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UserId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OrderId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SnowflakeId(pub u64);

newtype_codec!(UserId(u64), OrderId(u64), SnowflakeId(u64));

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(pub i64);

impl Domain for Timestamp {}

impl WordCodec for Timestamp {
    type Word = u64;
    fn encode(&self) -> u64 {
        self.0.encode()
    }
    fn decode(word: &u64) -> Option<Self> {
        i64::decode(word).map(Self)
    }
}

/// Order-only continuum carrier without a `WordCodec`.
///
/// Uses `Continuum` rather than `Dense` because a fixed-width `(i64, u64)`
/// ratio representation is finite and has adjacent elements (`0` and
/// `1 / u64::MAX`), so claiming density would violate the `DenseDomain` law.
#[derive(Clone, Copy, Debug)]
pub struct BigRational {
    num: i64,
    den: u64,
}

impl BigRational {
    pub const fn new(num: i64, den: u64) -> Self {
        assert!(den > 0, "denominator must be positive");
        Self { num, den }
    }
}

impl PartialEq for BigRational {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for BigRational {}

impl PartialOrd for BigRational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BigRational {
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = i128::from(self.num) * i128::from(other.den);
        let rhs = i128::from(other.num) * i128::from(self.den);
        lhs.cmp(&rhs)
    }
}

impl Domain for BigRational {}

impl OrderedDomain for BigRational {
    type Density = Continuum;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}

/// 128-bit discrete carrier with an explicit `Ranked` implementation (no `E0119`)
/// and `Word = u128` (rejected from `IntKey` with `E0277`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tick(pub u128);

impl Domain for Tick {}

impl WordCodec for Tick {
    type Word = u128;
    fn encode(&self) -> u128 {
        self.0
    }
    fn decode(word: &u128) -> Option<Self> {
        Some(Self(*word))
    }
}

impl OrderedDomain for Tick {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for Tick {
    fn succ(&self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}

impl DiscreteDomain for Tick {
    fn pred(&self) -> Option<Self> {
        self.0.checked_sub(1).map(Self)
    }
}

impl LowerBounded for Tick {
    fn least() -> Self {
        Self(0)
    }
}

impl UpperBounded for Tick {
    fn greatest() -> Self {
        Self(u128::MAX)
    }
}

impl Ranked for Tick {
    type CardClass = FullU128;
    fn rank(&self) -> u128 {
        self.0
    }
}

// Generic consumers do not need to name any private backend associated type.
pub fn build<K: IntKey>(input: impl IntoIterator<Item = K>) -> FrozenIntSet<K> {
    build_with(input, IntSetPolicy::auto())
}

pub fn build_with<K: IntKey>(
    input: impl IntoIterator<Item = K>,
    policy: IntSetPolicy,
) -> FrozenIntSet<K> {
    FrozenIntSet::try_from_iter(input, policy).unwrap()
}

pub fn generic_send_sync<K: IntKey + Send + Sync>() {
    fn require<T: Send + Sync>() {}
    require::<FrozenIntSet<K>>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use frost::TryFreezeWith;
    use frost::domain::Interval;
    use frost::read::ValueElements;

    #[test]
    fn downstream_keys_and_private_width_mapping_are_usable_generically() {
        let ids = build([UserId(u64::MAX), UserId(2), UserId(2)]);
        assert_eq!(
            ids.iter().collect::<Vec<_>>(),
            [UserId(2), UserId(u64::MAX)]
        );
        assert_eq!(ids.encoded_values().collect::<Vec<_>>(), [2_u64, u64::MAX]);
        let timestamps = build([Timestamp(i64::MAX), Timestamp(-1), Timestamp(i64::MIN)]);
        assert_eq!(
            timestamps.values().collect::<Vec<_>>(),
            [Timestamp(i64::MIN), Timestamp(-1), Timestamp(i64::MAX)]
        );
        let flakes = build([SnowflakeId(99), SnowflakeId(7), SnowflakeId(99)]);
        assert_eq!(
            flakes.iter().collect::<Vec<_>>(),
            [SnowflakeId(7), SnowflakeId(99)]
        );
        let flags = build([true, false, true]);
        assert_eq!(flags.iter().collect::<Vec<_>>(), [false, true]);
        assert_eq!(flags.encoded_values().collect::<Vec<_>>(), [0_u32, 1]);
        generic_send_sync::<UserId>();
        generic_send_sync::<Timestamp>();
        generic_send_sync::<SnowflakeId>();
        generic_send_sync::<bool>();
    }

    #[test]
    fn downstream_freeze_plan_and_forced_backends_agree() {
        let input = vec![UserId(65), UserId(1), UserId(64), UserId(1)];
        let sorted = input
            .clone()
            .try_freeze_with(IntSetPolicy::sorted())
            .unwrap();
        let dense = input
            .clone()
            .try_freeze_with(IntSetPolicy::dense())
            .unwrap();
        let roaring = input.try_freeze_with(IntSetPolicy::roaring()).unwrap();
        assert_eq!(sorted, dense);
        assert_eq!(dense, roaring);
        assert_eq!(sorted.union(&roaring), dense);

        // The siblings of the Roaring rejection probes: one for each side of
        // the `roaring-0_12` feature.
        int_set_alone_selects_the_roaring_layout_without_a_roaring_type();
        #[cfg(feature = "roaring-0_12")]
        roaring_feature_exposes_the_public_backend_and_adapter();
    }

    #[test]
    fn sibling_order_only_and_128bit_carriers_work_in_domain_layer() {
        let rational = Interval::closed(BigRational::new(1, 4), BigRational::new(3, 4));
        assert!(rational.contains(&BigRational::new(1, 2)));
        assert!(!rational.contains(&BigRational::new(1, 1)));
        assert_eq!(Tick(u128::MAX).rank(), u128::MAX);
        assert_eq!(Interval::<Tick>::all().checked_count(), None);
    }

    /// Same-feature sibling of the Roaring rejection probes: `int-set` alone
    /// selects the roaring-style layout and needs no `roaring` type.
    fn int_set_alone_selects_the_roaring_layout_without_a_roaring_type() {
        let set = build_with([UserId(1), UserId(70_000)], IntSetPolicy::roaring());
        assert!(set.contains(&UserId(70_000)));
        assert_eq!(set.iter().collect::<Vec<_>>(), [UserId(1), UserId(70_000)]);
    }

    /// Compiling sibling under `roaring-0_12`: the public backend path and the
    /// adapter that the `int-set`-only probes reject both exist.
    #[cfg(feature = "roaring-0_12")]
    fn roaring_feature_exposes_the_public_backend_and_adapter() {
        use frost::adapters::{Adapter, RoaringBitmapAdapter};
        use frost::backend::roaring::RoaringBitmap;

        let mut bitmap = RoaringBitmap::new();
        assert!(bitmap.insert(7));
        let adapter: RoaringBitmapAdapter = Adapter::from(bitmap);
        assert!(adapter.into_inner().contains(7));
    }
}

#[cfg(all(
    not(feature = "roaring-0_12"),
    frost_compile_fail_probe = "e0433_backend_roaring_without_feature"
))]
pub fn __probe_e0433_backend_roaring_without_feature() {
    let _ = frost::backend::roaring::RoaringBitmap::new(); //^ TARGET(e0433_backend_roaring_without_feature)
}

#[cfg(all(
    not(feature = "roaring-0_12"),
    frost_compile_fail_probe = "e0432_roaring_adapter_without_feature"
))]
pub fn __probe_e0432_roaring_adapter_without_feature() {
    use frost::adapters::RoaringBitmapAdapter; //^ TARGET(e0432_roaring_adapter_without_feature)
    let _ = core::any::type_name::<RoaringBitmapAdapter>();
}

#[cfg(frost_compile_fail_probe = "e0308_distinct_domains")]
pub fn __probe_e0308_distinct_domains() {
    let u: FrozenIntSet<_> = [UserId(1)].into_iter().collect();
    let o: FrozenIntSet<_> = [OrderId(1)].into_iter().collect();
    let _ = u.union(&o); //^ TARGET(e0308_distinct_domains)
}

#[cfg(frost_compile_fail_probe = "e0119_manual_int_key")]
mod __probe_e0119_int {
    use super::{Domain, IntKey, WordCodec};
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    struct ProbeManual(u64);
    impl Domain for ProbeManual {}
    impl WordCodec for ProbeManual {
        type Word = u64;
        fn encode(&self) -> u64 {
            self.0
        }
        fn decode(w: &u64) -> Option<Self> {
            Some(Self(*w))
        }
    }
    #[rustfmt::skip]
    impl IntKey for ProbeManual {} //^ TARGET(e0119_manual_int_key)
}

#[cfg(frost_compile_fail_probe = "e0277_snowflake_interval_key")]
pub fn __probe_e0277_snowflake_interval_key() {
    fn need_iv<K: frost::domain::IntervalKey>() {}
    need_iv::<SnowflakeId>(); //^ TARGET(e0277_snowflake_interval_key)
}

#[cfg(frost_compile_fail_probe = "e0277_big_rational_int_key")]
pub fn __probe_e0277_big_rational_int_key() {
    let _ = FrozenIntSet::<BigRational>::new(); //^ TARGET(e0277_big_rational_int_key)
}

#[cfg(frost_compile_fail_probe = "e0277_big_rational_interval_key")]
pub fn __probe_e0277_big_rational_interval_key() {
    fn need_iv<K: frost::domain::IntervalKey>() {}
    need_iv::<BigRational>(); //^ TARGET(e0277_big_rational_interval_key)
}

#[cfg(frost_compile_fail_probe = "e0277_tick_u128_int_key")]
pub fn __probe_e0277_tick_u128_int_key() {
    let _ = FrozenIntSet::<Tick>::new(); //^ TARGET(e0277_tick_u128_int_key)
}
