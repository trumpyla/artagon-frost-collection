//! `time` 0.3 exact discrete temporal domains (feature `time-0_3`).
//!
//! | Type | Resolution | Word | Cardinality Class | `AffineDomain::Delta` |
//! |---|---|---|---|---|
//! | `time::Date` | 1 day | `u32` (sign-flipped Julian day) | `Below64` | `core::time::Duration` |
//! | `time::Time` | 1 ns | `u64` (ns of day) | `Below64` | `core::time::Duration` |
//! | `time::PrimitiveDateTime` | 1 ns | `u128` | `Above64` | `core::time::Duration` |
//! | `time::UtcDateTime` | 1 ns | `u128` | `Above64` | `core::time::Duration` |
//! | `time::Duration` | 1 ns | `u128` | `Above64` | `core::time::Duration` |
//!
//! `time::OffsetDateTime` is omitted: distinct offsets representing one instant
//! compare equal, violating canonical bijective encoding.
//!
//! Word encodings stay invariant even if another crate enables `time/large-dates`
//! (`CR-DEP-1`), while `BoundedCardinality` and `rank` automatically reflect the
//! active `Date::MIN..=Date::MAX` universe.

use crate::__private::{BoundedSpec, CoverSpec, True};
use crate::cut::Cut;
use crate::interval::Interval;
use crate::query::DomainQuery;
use crate::temporal::{
    NANOS_PER_DAY_U64, NANOS_PER_SEC, duration_from_u128_days, duration_from_u128_nanos,
};
use crate::traits::{
    Above64, AffineDomain, Below64, BoundedCardinality, CoverPreserving, CoveredDomain, Discrete,
    DiscreteDomain, Domain, Greatest, Least, LowerBounded, OrderedDomain, Ranked, UpperBounded,
    WordCodec,
};
use core::cmp::Ordering;
use core::time::Duration as StdDuration;
use time::{Date, Duration, PrimitiveDateTime, Time, UtcDateTime};

const SIGN_32: u32 = 1 << 31;
const MIN_JULIAN: i32 = Date::MIN.to_julian_day();
const MAX_JULIAN: i32 = Date::MAX.to_julian_day();
#[allow(clippy::cast_sign_loss, reason = "Date::MAX > Date::MIN")]
const DATE_CARDINALITY: u128 = (MAX_JULIAN as i64 - MIN_JULIAN as i64) as u128 + 1;
const TIME_CARDINALITY: u128 = NANOS_PER_DAY_U64 as u128;
const DATETIME_CARDINALITY: u128 = DATE_CARDINALITY * TIME_CARDINALITY;

#[allow(
    clippy::cast_sign_loss,
    reason = "two's-complement order-preserving map"
)]
const fn julian_to_word(j: i32) -> u32 {
    (j as u32) ^ SIGN_32
}

#[allow(clippy::cast_possible_wrap, reason = "inverse of julian_to_word")]
const fn word_to_julian(w: u32) -> i32 {
    (w ^ SIGN_32) as i32
}

const MIN_DATE_WORD: u32 = julian_to_word(MIN_JULIAN);
const MIN_DATETIME_WORD: u128 = (MIN_DATE_WORD as u128) * TIME_CARDINALITY;

const TIME_DUR_MIN_NANOS: i128 = Duration::MIN.whole_nanoseconds();
const TIME_DUR_MAX_NANOS: i128 = Duration::MAX.whole_nanoseconds();
const TIME_DUR_MAX_WORD: u128 = TIME_DUR_MAX_NANOS.abs_diff(TIME_DUR_MIN_NANOS);
const TIME_DUR_CARDINALITY: u128 = TIME_DUR_MAX_WORD + 1;

// --------------------------------------------------------------- time::Date

impl Domain for Date {}

impl WordCodec for Date {
    type Word = u32;

    #[inline]
    fn encode(&self) -> u32 {
        julian_to_word(self.to_julian_day())
    }

    #[inline]
    fn decode(word: &u32) -> Option<Self> {
        Self::from_julian_day(word_to_julian(*word)).ok()
    }
}

impl OrderedDomain for Date {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for Date {
    #[inline]
    fn succ(&self) -> Option<Self> {
        self.next_day()
    }
}

impl DiscreteDomain for Date {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.previous_day()
    }
}

impl LowerBounded for Date {
    #[inline]
    fn least() -> Self {
        Self::MIN
    }
}

impl UpperBounded for Date {
    #[inline]
    fn greatest() -> Self {
        Self::MAX
    }
}

impl CoverPreserving for Date {}

impl Ranked for Date {
    type CardClass = Below64;

    #[inline]
    fn rank(&self) -> u128 {
        u128::from(self.encode() - MIN_DATE_WORD)
    }
}

impl BoundedCardinality for Date {
    const CARDINALITY: u128 = DATE_CARDINALITY;
}

impl CoverSpec for Date {
    type Tag = True;
}

impl BoundedSpec for Date {
    type FitsU128 = True;
    const CARDINALITY: u128 = DATE_CARDINALITY;
}

impl DomainQuery<Self> for Date {
    #[inline]
    fn cmp_word(word: &u32, query: &Self) -> Ordering {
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
    fn is_cover_word(word: &u32, query: &Self) -> bool {
        *query < Self::MAX && query.encode().checked_add(1) == Some(*word)
    }

    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}

impl AffineDomain for Date {
    type Delta = StdDuration;

    #[inline]
    fn zero_delta() -> StdDuration {
        StdDuration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<StdDuration> {
        if lo <= hi {
            duration_from_u128_days(hi.rank() - lo.rank())
        } else {
            None
        }
    }

    #[inline]
    fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<StdDuration> {
        Interval::new(*lo, *hi)
            .checked_count()
            .and_then(duration_from_u128_days)
    }
}

// --------------------------------------------------------------- time::Time

impl Domain for Time {}

impl WordCodec for Time {
    type Word = u64;

    #[inline]
    fn encode(&self) -> u64 {
        let (h, m, s, ns) = self.as_hms_nano();
        ((u64::from(h) * 60 + u64::from(m)) * 60 + u64::from(s)) * 1_000_000_000 + u64::from(ns)
    }

    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "w < NANOS_PER_DAY_U64 bounds h/m/s in u8 and ns in u32"
    )]
    fn decode(word: &u64) -> Option<Self> {
        let w = *word;
        if w >= NANOS_PER_DAY_U64 {
            return None;
        }
        let secs = w / 1_000_000_000;
        let ns = (w % 1_000_000_000) as u32;
        Self::from_hms_nano(
            (secs / 3600) as u8,
            (secs / 60 % 60) as u8,
            (secs % 60) as u8,
            ns,
        )
        .ok()
    }
}

impl OrderedDomain for Time {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for Time {
    #[inline]
    fn succ(&self) -> Option<Self> {
        Self::decode(&(self.encode() + 1))
    }
}

impl DiscreteDomain for Time {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.encode().checked_sub(1).and_then(|w| Self::decode(&w))
    }
}

impl LowerBounded for Time {
    #[inline]
    fn least() -> Self {
        Self::MIDNIGHT
    }
}

impl UpperBounded for Time {
    #[inline]
    fn greatest() -> Self {
        Self::MAX
    }
}

impl CoverPreserving for Time {}

impl Ranked for Time {
    type CardClass = Below64;

    #[inline]
    fn rank(&self) -> u128 {
        u128::from(self.encode())
    }
}

impl BoundedCardinality for Time {
    const CARDINALITY: u128 = TIME_CARDINALITY;
}

impl CoverSpec for Time {
    type Tag = True;
}

impl BoundedSpec for Time {
    type FitsU128 = True;
    const CARDINALITY: u128 = TIME_CARDINALITY;
}

impl DomainQuery<Self> for Time {
    #[inline]
    fn cmp_word(word: &u64, query: &Self) -> Ordering {
        word.cmp(&query.encode())
    }

    #[inline]
    fn is_min_query(query: &Self) -> bool {
        *query == Self::MIDNIGHT
    }

    #[inline]
    fn is_max_query(query: &Self) -> bool {
        *query == Self::MAX
    }

    #[inline]
    fn is_cover_word(word: &u64, query: &Self) -> bool {
        *query < Self::MAX && query.encode() + 1 == *word
    }

    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}

impl AffineDomain for Time {
    type Delta = StdDuration;

    #[inline]
    fn zero_delta() -> StdDuration {
        StdDuration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<StdDuration> {
        if lo <= hi {
            duration_from_u128_nanos(hi.rank() - lo.rank())
        } else {
            None
        }
    }

    #[inline]
    fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<StdDuration> {
        Interval::new(*lo, *hi)
            .checked_count()
            .and_then(duration_from_u128_nanos)
    }
}

// ------------------------------------ PrimitiveDateTime & UtcDateTime

macro_rules! impl_time_datetime {
    ($t:ty) => {
        impl Domain for $t {}

        impl WordCodec for $t {
            type Word = u128;

            #[inline]
            fn encode(&self) -> u128 {
                u128::from(self.date().encode()) * TIME_CARDINALITY
                    + u128::from(self.time().encode())
            }

            #[inline]
            #[allow(
                clippy::cast_possible_truncation,
                reason = "rem % TIME_CARDINALITY < NANOS_PER_DAY_U64 < u64::MAX"
            )]
            fn decode(word: &u128) -> Option<Self> {
                let day_word = u32::try_from(*word / TIME_CARDINALITY).ok()?;
                let tod = (*word % TIME_CARDINALITY) as u64;
                Some(Self::new(Date::decode(&day_word)?, Time::decode(&tod)?))
            }
        }

        impl OrderedDomain for $t {
            type Density = Discrete;
            type Lower = Least;
            type Upper = Greatest;
        }

        impl CoveredDomain for $t {
            #[inline]
            fn succ(&self) -> Option<Self> {
                self.checked_add(Duration::NANOSECOND)
            }
        }

        impl DiscreteDomain for $t {
            #[inline]
            fn pred(&self) -> Option<Self> {
                self.checked_sub(Duration::NANOSECOND)
            }
        }

        impl LowerBounded for $t {
            #[inline]
            fn least() -> Self {
                Self::MIN
            }
        }

        impl UpperBounded for $t {
            #[inline]
            fn greatest() -> Self {
                Self::MAX
            }
        }

        impl CoverPreserving for $t {}

        impl Ranked for $t {
            type CardClass = Above64;

            #[inline]
            fn rank(&self) -> u128 {
                self.encode() - MIN_DATETIME_WORD
            }
        }

        impl BoundedCardinality for $t {
            const CARDINALITY: u128 = DATETIME_CARDINALITY;
        }

        impl CoverSpec for $t {
            type Tag = True;
        }

        impl BoundedSpec for $t {
            type FitsU128 = True;
            const CARDINALITY: u128 = DATETIME_CARDINALITY;
        }

        impl DomainQuery<Self> for $t {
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
                *query < Self::MAX && query.encode().checked_add(1) == Some(*word)
            }

            #[inline]
            fn is_cover_query(lo: &Self, hi: &Self) -> bool {
                lo.succ() == Some(*hi)
            }
        }

        impl AffineDomain for $t {
            type Delta = StdDuration;

            #[inline]
            fn zero_delta() -> StdDuration {
                StdDuration::ZERO
            }

            #[inline]
            fn point_delta(lo: &Self, hi: &Self) -> Option<StdDuration> {
                if lo <= hi {
                    duration_from_u128_nanos(hi.rank() - lo.rank())
                } else {
                    None
                }
            }

            #[inline]
            fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<StdDuration> {
                Interval::new(*lo, *hi)
                    .checked_count()
                    .and_then(duration_from_u128_nanos)
            }
        }
    };
}

impl_time_datetime!(PrimitiveDateTime);
impl_time_datetime!(UtcDateTime);

// ----------------------------------------------------------- time::Duration

impl Domain for Duration {}

impl WordCodec for Duration {
    type Word = u128;

    #[inline]
    fn encode(&self) -> u128 {
        self.whole_nanoseconds().abs_diff(TIME_DUR_MIN_NANOS)
    }

    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "rem % NANOS_PER_SEC lies in -999_999_999..=999_999_999"
    )]
    fn decode(word: &u128) -> Option<Self> {
        if *word > TIME_DUR_MAX_WORD {
            return None;
        }
        let nanos = TIME_DUR_MIN_NANOS.wrapping_add_unsigned(*word);
        #[allow(clippy::cast_possible_wrap, reason = "NANOS_PER_SEC fits in i128")]
        let per_sec = NANOS_PER_SEC as i128;
        let secs = i64::try_from(nanos / per_sec).ok()?;
        let subsec = (nanos % per_sec) as i32;
        Some(Self::new(secs, subsec))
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
        self.checked_add(Self::NANOSECOND)
    }
}

impl DiscreteDomain for Duration {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.checked_sub(Self::NANOSECOND)
    }
}

impl LowerBounded for Duration {
    #[inline]
    fn least() -> Self {
        Self::MIN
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
        self.encode()
    }
}

impl BoundedCardinality for Duration {
    const CARDINALITY: u128 = TIME_DUR_CARDINALITY;
}

impl CoverSpec for Duration {
    type Tag = True;
}

impl BoundedSpec for Duration {
    type FitsU128 = True;
    const CARDINALITY: u128 = TIME_DUR_CARDINALITY;
}

impl DomainQuery<Self> for Duration {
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
        *query < Self::MAX && query.encode().checked_add(1) == Some(*word)
    }

    #[inline]
    fn is_cover_query(lo: &Self, hi: &Self) -> bool {
        lo.succ() == Some(*hi)
    }
}

impl AffineDomain for Duration {
    type Delta = StdDuration;

    #[inline]
    fn zero_delta() -> StdDuration {
        StdDuration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<StdDuration> {
        if lo <= hi {
            duration_from_u128_nanos(hi.rank() - lo.rank())
        } else {
            None
        }
    }

    #[inline]
    fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<StdDuration> {
        Interval::new(*lo, *hi)
            .checked_count()
            .and_then(duration_from_u128_nanos)
    }
}
