//! Core and standard-library temporal domains:
//! - [`core::time::Duration`] (core-only, `Discrete`, 1 ns, `Word = u128`, `AffineDomain`)
//! - [`EpochNanos`] (core-only `i128` Unix nanoseconds, `Discrete`, `Word = u128`,
//!   `AffineDomain`, with `std` `TryFrom<SystemTime>` conversions)
//! - `std::time::SystemTime` and `std::time::Instant` (`std`, `Continuum`,
//!   `!Extensional`, `!LowerBounded`, `!UpperBounded`).

use crate::__private::{BoundedSpec, CoverSpec, False, True};
use crate::cut::Cut;
use crate::interval::Interval;
use crate::query::DomainQuery;
use crate::traits::{
    Above64, AffineDomain, BoundedCardinality, CoverPreserving, CoveredDomain, Discrete,
    DiscreteDomain, Domain, FullU128, Greatest, Least, LowerBounded, OrderedDomain, Ranked,
    UpperBounded, WordCodec,
};
use core::cmp::Ordering;
use core::time::Duration;

/// Nanoseconds per second (`1_000_000_000`).
pub(crate) const NANOS_PER_SEC: u128 = 1_000_000_000;

/// Nanoseconds per civil day (`86_400_000_000_000`).
#[cfg(any(feature = "jiff-0_2", feature = "time-0_3"))]
pub(crate) const NANOS_PER_DAY_U64: u64 = 86_400_000_000_000;

/// Exact maximum number of nanoseconds representable by [`core::time::Duration::MAX`]:
/// `u64::MAX * 1_000_000_000 + 999_999_999`.
pub const MAX_DURATION_NANOS: u128 = (u64::MAX as u128) * NANOS_PER_SEC + 999_999_999;

/// Converts an exact `u128` nanosecond count to [`core::time::Duration`],
/// returning `Some(Duration::MAX)` at [`MAX_DURATION_NANOS`] and `None` at
/// `MAX_DURATION_NANOS + 1` or above (never wrapping in debug or release).
#[inline]
#[allow(
    clippy::cast_possible_truncation,
    reason = "bounds check nanos <= MAX_DURATION_NANOS guarantees secs <= u64::MAX and subsec < 10^9"
)]
pub const fn duration_from_u128_nanos(nanos: u128) -> Option<Duration> {
    if nanos > MAX_DURATION_NANOS {
        return None;
    }
    let secs = (nanos / NANOS_PER_SEC) as u64;
    let subsec = (nanos % NANOS_PER_SEC) as u32;
    Some(Duration::new(secs, subsec))
}

/// Converts an exact `u128` day count (`1 day = 86_400 s`) to [`core::time::Duration`],
/// returning `None` if it exceeds [`core::time::Duration::MAX`].
#[cfg(any(feature = "jiff-0_2", feature = "time-0_3"))]
#[inline]
pub const fn duration_from_u128_days(days: u128) -> Option<Duration> {
    let Some(secs) = days.checked_mul(86_400) else {
        return None;
    };
    if secs > u64::MAX as u128 {
        return None;
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "checked secs <= u64::MAX above"
    )]
    Some(Duration::from_secs(secs as u64))
}

// -------------------------------------------------- core::time::Duration

impl Domain for Duration {}

impl WordCodec for Duration {
    type Word = u128;

    #[inline]
    fn encode(&self) -> u128 {
        self.as_nanos()
    }

    #[inline]
    fn decode(word: &u128) -> Option<Self> {
        duration_from_u128_nanos(*word)
    }
}

impl OrderedDomain for Duration {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for Duration {
    #[inline]
    fn succ(&self) -> Option<Self> {
        self.checked_add(Self::from_nanos(1))
    }
}

impl DiscreteDomain for Duration {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.checked_sub(Self::from_nanos(1))
    }
}

impl LowerBounded for Duration {
    #[inline]
    fn least() -> Self {
        Self::ZERO
    }
}

impl UpperBounded for Duration {
    #[inline]
    fn greatest() -> Self {
        Self::MAX
    }
}

impl CoverPreserving for Duration {}

impl Ranked for Duration {
    type CardClass = Above64;

    #[inline]
    fn rank(&self) -> u128 {
        self.as_nanos()
    }
}

impl BoundedCardinality for Duration {
    const CARDINALITY: u128 = MAX_DURATION_NANOS + 1;
}

impl CoverSpec for Duration {
    type Tag = True;
}

impl BoundedSpec for Duration {
    type FitsU128 = True;
    const CARDINALITY: u128 = MAX_DURATION_NANOS + 1;
}

impl DomainQuery<Self> for Duration {
    #[inline]
    fn cmp_word(word: &u128, query: &Self) -> Ordering {
        word.cmp(&query.as_nanos())
    }

    #[inline]
    fn is_min_query(query: &Self) -> bool {
        *query == Self::ZERO
    }

    #[inline]
    fn is_max_query(query: &Self) -> bool {
        *query == Self::MAX
    }

    #[inline]
    fn is_cover_word(word: &u128, query: &Self) -> bool {
        *query < Self::MAX && query.as_nanos() + 1 == *word
    }

    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}

impl AffineDomain for Duration {
    type Delta = Self;

    #[inline]
    fn zero_delta() -> Self {
        Self::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<Self> {
        hi.checked_sub(*lo)
    }

    #[inline]
    fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<Self> {
        Interval::new(*lo, *hi)
            .checked_count()
            .and_then(duration_from_u128_nanos)
    }
}

// ------------------------------------------------------------ EpochNanos

/// Discrete UTC timestamp in signed nanoseconds since the Unix epoch
/// (`1970-01-01T00:00:00Z`).
///
/// Unlike `std::time::SystemTime` (which is a [`Continuum`](crate::Continuum)
/// with platform-dependent tick granularity), `EpochNanos` is a core-only
/// 1-nanosecond [`Discrete`] [`ExtensionalDomain`](crate::ExtensionalDomain)
/// supporting canonical interval equality, subset checks, Allen relations,
/// ranking (`2^128` states), and overflow-safe [`AffineDomain`] measurement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct EpochNanos(pub i128);

impl EpochNanos {
    /// Minimum representable timestamp (`i128::MIN`).
    pub const MIN: Self = Self(i128::MIN);
    /// Maximum representable timestamp (`i128::MAX`).
    pub const MAX: Self = Self(i128::MAX);
    /// Unix epoch `1970-01-01T00:00:00Z` (`0`).
    pub const UNIX_EPOCH: Self = Self(0);

    /// Constructs from signed nanoseconds since the Unix epoch.
    #[inline]
    pub const fn new(nanos: i128) -> Self {
        Self(nanos)
    }

    /// Returns signed nanoseconds since the Unix epoch.
    #[inline]
    pub const fn get(self) -> i128 {
        self.0
    }

    /// Checked addition of an unsigned [`Duration`].
    #[inline]
    pub const fn checked_add_duration(self, delta: Duration) -> Option<Self> {
        let nanos = delta.as_nanos();
        if nanos > i128::MAX as u128 {
            return None;
        }
        #[allow(
            clippy::cast_possible_wrap,
            reason = "checked nanos <= i128::MAX above"
        )]
        match self.0.checked_add(nanos as i128) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// Checked subtraction of an unsigned [`Duration`].
    #[inline]
    pub const fn checked_sub_duration(self, delta: Duration) -> Option<Self> {
        let nanos = delta.as_nanos();
        if nanos > i128::MAX as u128 {
            return None;
        }
        #[allow(
            clippy::cast_possible_wrap,
            reason = "checked nanos <= i128::MAX above"
        )]
        match self.0.checked_sub(nanos as i128) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }
}

impl Domain for EpochNanos {}

impl WordCodec for EpochNanos {
    type Word = u128;

    #[inline]
    #[allow(clippy::cast_sign_loss)]
    fn encode(&self) -> u128 {
        (self.0 as u128) ^ (1u128 << 127)
    }

    #[inline]
    #[allow(clippy::cast_possible_wrap)]
    fn decode(word: &u128) -> Option<Self> {
        Some(Self((*word ^ (1u128 << 127)) as i128))
    }
}

impl OrderedDomain for EpochNanos {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for EpochNanos {
    #[inline]
    fn succ(&self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}

impl DiscreteDomain for EpochNanos {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.0.checked_sub(1).map(Self)
    }
}

impl LowerBounded for EpochNanos {
    #[inline]
    fn least() -> Self {
        Self::MIN
    }
}

impl UpperBounded for EpochNanos {
    #[inline]
    fn greatest() -> Self {
        Self::MAX
    }
}

impl CoverPreserving for EpochNanos {}

impl Ranked for EpochNanos {
    type CardClass = FullU128;

    #[inline]
    fn rank(&self) -> u128 {
        self.encode()
    }
}

impl CoverSpec for EpochNanos {
    type Tag = True;
}

impl BoundedSpec for EpochNanos {
    type FitsU128 = False;
    const CARDINALITY: u128 = 0;
}

impl DomainQuery<Self> for EpochNanos {
    #[inline]
    fn cmp_word(word: &u128, query: &Self) -> Ordering {
        word.cmp(&query.encode())
    }

    #[inline]
    fn is_min_query(query: &Self) -> bool {
        *query == Self::MIN
    }

    #[inline]
    fn is_max_query(query: &Self) -> bool {
        *query == Self::MAX
    }

    #[inline]
    fn is_cover_word(word: &u128, query: &Self) -> bool {
        query.encode().checked_add(1) == Some(*word)
    }

    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}

impl AffineDomain for EpochNanos {
    type Delta = Duration;

    #[inline]
    fn zero_delta() -> Duration {
        Duration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<Duration> {
        if lo.0 <= hi.0 {
            duration_from_u128_nanos(hi.0.abs_diff(lo.0))
        } else {
            None
        }
    }

    #[inline]
    fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<Duration> {
        Interval::new(*lo, *hi)
            .checked_count()
            .and_then(duration_from_u128_nanos)
    }
}

// ------------------------------------------------ std Continuum & SystemTime

#[cfg(feature = "std")]
mod std_temporal {
    use super::{EpochNanos, duration_from_u128_nanos};
    use crate::query::DomainQuery;
    use crate::traits::{Continuum, Domain, NoGreatest, NoLeast, OrderedDomain, WordCodec};
    use core::cmp::Ordering;
    use core::fmt;
    use std::time::{Instant, SystemTime};

    /// Error returned when converting between [`SystemTime`] and [`EpochNanos`]
    /// overflows the destination range.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct EpochNanosError;

    impl fmt::Display for EpochNanosError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("timestamp lies outside representable EpochNanos / SystemTime range")
        }
    }

    impl core::error::Error for EpochNanosError {}

    impl TryFrom<SystemTime> for EpochNanos {
        type Error = EpochNanosError;

        fn try_from(time: SystemTime) -> Result<Self, Self::Error> {
            match time.duration_since(SystemTime::UNIX_EPOCH) {
                Ok(dur) => i128::try_from(dur.as_nanos())
                    .map(Self)
                    .map_err(|_| EpochNanosError),
                Err(err) => {
                    let before = err.duration().as_nanos();
                    if before == (1u128 << 127) {
                        Ok(Self(i128::MIN))
                    } else {
                        i128::try_from(before)
                            .ok()
                            .and_then(i128::checked_neg)
                            .map(Self)
                            .ok_or(EpochNanosError)
                    }
                }
            }
        }
    }

    impl TryFrom<EpochNanos> for SystemTime {
        type Error = EpochNanosError;

        fn try_from(ts: EpochNanos) -> Result<Self, Self::Error> {
            if ts.0 >= 0 {
                #[allow(clippy::cast_sign_loss, reason = "checked ts.0 >= 0")]
                let dur = duration_from_u128_nanos(ts.0 as u128).ok_or(EpochNanosError)?;
                Self::UNIX_EPOCH.checked_add(dur).ok_or(EpochNanosError)
            } else {
                let dur = duration_from_u128_nanos(ts.0.unsigned_abs()).ok_or(EpochNanosError)?;
                Self::UNIX_EPOCH.checked_sub(dur).ok_or(EpochNanosError)
            }
        }
    }

    impl Domain for SystemTime {}
    impl WordCodec for SystemTime {
        crate::identity_encoding!();
    }
    impl OrderedDomain for SystemTime {
        type Density = Continuum;
        type Lower = NoLeast;
        type Upper = NoGreatest;
    }
    impl DomainQuery<Self> for SystemTime {
        #[inline]
        fn cmp_word(word: &Self, query: &Self) -> Ordering {
            word.cmp(query)
        }
        #[inline]
        fn is_min_query(_query: &Self) -> bool {
            false
        }
        #[inline]
        fn is_max_query(_query: &Self) -> bool {
            false
        }
        #[inline]
        fn is_cover_word(_word: &Self, _query: &Self) -> bool {
            false
        }
        #[inline]
        fn is_cover_query(_lo: &Self, _hi: &Self) -> bool {
            false
        }
    }

    impl Domain for Instant {}
    impl WordCodec for Instant {
        crate::identity_encoding!();
    }
    impl OrderedDomain for Instant {
        type Density = Continuum;
        type Lower = NoLeast;
        type Upper = NoGreatest;
    }
    impl DomainQuery<Self> for Instant {
        #[inline]
        fn cmp_word(word: &Self, query: &Self) -> Ordering {
            word.cmp(query)
        }
        #[inline]
        fn is_min_query(_query: &Self) -> bool {
            false
        }
        #[inline]
        fn is_max_query(_query: &Self) -> bool {
            false
        }
        #[inline]
        fn is_cover_word(_word: &Self, _query: &Self) -> bool {
            false
        }
        #[inline]
        fn is_cover_query(_lo: &Self, _hi: &Self) -> bool {
            false
        }
    }
}

#[cfg(feature = "std")]
pub use std_temporal::EpochNanosError;
