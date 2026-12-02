//! `jiff` 0.2 exact discrete temporal domains (feature `jiff-0_2`).
//!
//! | Type | Resolution | Word | Cardinality Class | `AffineDomain::Delta` |
//! |---|---|---|---|---|
//! | `jiff::civil::Date` | 1 day | `u32` | `Below64` (`7_304_484`) | `core::time::Duration` |
//! | `jiff::civil::Time` | 1 ns | `u64` | `Below64` (`86_400_000_000_000`) | `core::time::Duration` |
//! | `jiff::Timestamp` | 1 ns | `u128` | `Above64` | `core::time::Duration` |
//! | `jiff::civil::DateTime` | 1 ns | `u128` | `Above64` | `core::time::Duration` |
//! | `jiff::SignedDuration` | 1 ns | `u128` | `Above64` | `core::time::Duration` |
//!
//! `jiff::Zoned` is omitted: wall-clock intervals in a time zone undergo DST
//! folds and gaps and do not form an order embedding into instants.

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
use core::time::Duration;
use jiff::civil::{Date, DateTime, Time};
use jiff::{SignedDuration, Timestamp};

/// Proleptic Gregorian civil date to days since 1970-01-01 (Hinnant).
const fn days_from_civil(y: i32, m: i32, d: i32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Days since 1970-01-01 to proleptic Gregorian `(year, month, day)`.
const fn civil_from_days(z: i32) -> (i32, i32, i32) {
    let z = z + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

const FIRST_DAY: i32 = days_from_civil(-9999, 1, 1);
const LAST_DAY: i32 = days_from_civil(9999, 12, 31);
#[allow(clippy::cast_sign_loss, reason = "LAST_DAY > FIRST_DAY")]
const DATE_CARDINALITY: u128 = (LAST_DAY - FIRST_DAY) as u128 + 1;
const TIME_CARDINALITY: u128 = NANOS_PER_DAY_U64 as u128;
const DATETIME_CARDINALITY: u128 = DATE_CARDINALITY * TIME_CARDINALITY;

// Exact jiff::Timestamp bounds (-9999-01-01 + 25:59:59 ..= 9999-12-31T23:59:59.999999999 - 25:59:59).
// Verified against `Timestamp::MIN.as_nanosecond()` and `Timestamp::MAX.as_nanosecond()` in tests.
const OFFSET_MAX_SECS: i64 = 25 * 3600 + 59 * 60 + 59;
const TIMESTAMP_MIN_NANOS: i128 = (-377_705_116_800_i128 + OFFSET_MAX_SECS as i128) * 1_000_000_000;
const TIMESTAMP_MAX_NANOS: i128 =
    (253_402_300_799_i128 - OFFSET_MAX_SECS as i128) * 1_000_000_000 + 999_999_999;
const TIMESTAMP_MAX_WORD: u128 = TIMESTAMP_MAX_NANOS.abs_diff(TIMESTAMP_MIN_NANOS);
const TIMESTAMP_CARDINALITY: u128 = TIMESTAMP_MAX_WORD + 1;

const SIGNED_DUR_MIN_NANOS: i128 = SignedDuration::MIN.as_nanos();
const SIGNED_DUR_MAX_NANOS: i128 = SignedDuration::MAX.as_nanos();
const SIGNED_DUR_MAX_WORD: u128 = SIGNED_DUR_MAX_NANOS.abs_diff(SIGNED_DUR_MIN_NANOS);
const SIGNED_DUR_CARDINALITY: u128 = SIGNED_DUR_MAX_WORD + 1;

// -------------------------------------------------------- jiff::civil::Date

impl Domain for Date {}

impl WordCodec for Date {
    type Word = u32;

    #[inline]
    #[allow(clippy::cast_sign_loss, reason = "all valid Dates are >= FIRST_DAY")]
    fn encode(&self) -> u32 {
        (days_from_civil(
            i32::from(self.year()),
            i32::from(self.month()),
            i32::from(self.day()),
        ) - FIRST_DAY) as u32
    }

    #[inline]
    fn decode(word: &u32) -> Option<Self> {
        let z = i32::try_from(*word).ok()?.checked_add(FIRST_DAY)?;
        if z > LAST_DAY {
            return None;
        }
        let (y, m, d) = civil_from_days(z);
        Self::new(
            i16::try_from(y).ok()?,
            i8::try_from(m).ok()?,
            i8::try_from(d).ok()?,
        )
        .ok()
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
        self.tomorrow().ok()
    }
}

impl DiscreteDomain for Date {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.yesterday().ok()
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
        u128::from(self.encode())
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
    type Delta = Duration;

    #[inline]
    fn zero_delta() -> Duration {
        Duration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<Duration> {
        if lo <= hi {
            duration_from_u128_days(hi.rank() - lo.rank())
        } else {
            None
        }
    }

    #[inline]
    fn cut_measure(lo: &Cut<Self>, hi: &Cut<Self>) -> Option<Duration> {
        Interval::new(*lo, *hi)
            .checked_count()
            .and_then(duration_from_u128_days)
    }
}

// -------------------------------------------------------- jiff::civil::Time

impl Domain for Time {}

impl WordCodec for Time {
    type Word = u64;

    #[inline]
    #[allow(
        clippy::cast_sign_loss,
        reason = "civil time components are non-negative"
    )]
    fn encode(&self) -> u64 {
        let secs = (self.hour() as u64 * 60 + self.minute() as u64) * 60 + self.second() as u64;
        secs * 1_000_000_000 + self.subsec_nanosecond() as u64
    }

    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "w < NANOS_PER_DAY_U64 bounds hour/min/sec/ns within i8/i32"
    )]
    fn decode(word: &u64) -> Option<Self> {
        let w = *word;
        if w >= NANOS_PER_DAY_U64 {
            return None;
        }
        let secs = w / 1_000_000_000;
        let ns = (w % 1_000_000_000) as i32;
        Self::new(
            (secs / 3600) as i8,
            (secs / 60 % 60) as i8,
            (secs % 60) as i8,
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
        Self::MIN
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
        *query == Self::MIN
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
    type Delta = Duration;

    #[inline]
    fn zero_delta() -> Duration {
        Duration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<Duration> {
        if lo <= hi {
            duration_from_u128_nanos(hi.rank() - lo.rank())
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

// --------------------------------------------------------- jiff::Timestamp

impl Domain for Timestamp {}

impl WordCodec for Timestamp {
    type Word = u128;

    #[inline]
    fn encode(&self) -> u128 {
        self.as_nanosecond().abs_diff(Self::MIN.as_nanosecond())
    }

    #[inline]
    fn decode(word: &u128) -> Option<Self> {
        let min_ns = Self::MIN.as_nanosecond();
        let max_word = Self::MAX.as_nanosecond().abs_diff(min_ns);
        if *word > max_word {
            return None;
        }
        Self::from_nanosecond(min_ns.wrapping_add_unsigned(*word)).ok()
    }
}

impl OrderedDomain for Timestamp {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for Timestamp {
    #[inline]
    fn succ(&self) -> Option<Self> {
        self.checked_add(SignedDuration::from_nanos(1)).ok()
    }
}

impl DiscreteDomain for Timestamp {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.checked_sub(SignedDuration::from_nanos(1)).ok()
    }
}

impl LowerBounded for Timestamp {
    #[inline]
    fn least() -> Self {
        Self::MIN
    }
}

impl UpperBounded for Timestamp {
    #[inline]
    fn greatest() -> Self {
        Self::MAX
    }
}

impl CoverPreserving for Timestamp {}

impl Ranked for Timestamp {
    type CardClass = Above64;

    #[inline]
    fn rank(&self) -> u128 {
        self.encode()
    }
}

impl BoundedCardinality for Timestamp {
    const CARDINALITY: u128 = TIMESTAMP_CARDINALITY;
}

impl CoverSpec for Timestamp {
    type Tag = True;
}

impl BoundedSpec for Timestamp {
    type FitsU128 = True;
    const CARDINALITY: u128 = TIMESTAMP_CARDINALITY;
}

impl DomainQuery<Self> for Timestamp {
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

impl AffineDomain for Timestamp {
    type Delta = Duration;

    #[inline]
    fn zero_delta() -> Duration {
        Duration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<Duration> {
        if lo <= hi {
            duration_from_u128_nanos(hi.rank() - lo.rank())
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

// --------------------------------------------------- jiff::civil::DateTime

impl Domain for DateTime {}

impl WordCodec for DateTime {
    type Word = u128;

    #[inline]
    fn encode(&self) -> u128 {
        u128::from(self.date().encode()) * TIME_CARDINALITY + u128::from(self.time().encode())
    }

    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "rem % TIME_CARDINALITY < NANOS_PER_DAY_U64 < u64::MAX"
    )]
    fn decode(word: &u128) -> Option<Self> {
        let day = u32::try_from(*word / TIME_CARDINALITY).ok()?;
        let tod = (*word % TIME_CARDINALITY) as u64;
        Some(Date::decode(&day)?.to_datetime(Time::decode(&tod)?))
    }
}

impl OrderedDomain for DateTime {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for DateTime {
    #[inline]
    fn succ(&self) -> Option<Self> {
        self.checked_add(SignedDuration::from_nanos(1)).ok()
    }
}

impl DiscreteDomain for DateTime {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.checked_sub(SignedDuration::from_nanos(1)).ok()
    }
}

impl LowerBounded for DateTime {
    #[inline]
    fn least() -> Self {
        Self::MIN
    }
}

impl UpperBounded for DateTime {
    #[inline]
    fn greatest() -> Self {
        Self::MAX
    }
}

impl CoverPreserving for DateTime {}

impl Ranked for DateTime {
    type CardClass = Above64;

    #[inline]
    fn rank(&self) -> u128 {
        self.encode()
    }
}

impl BoundedCardinality for DateTime {
    const CARDINALITY: u128 = DATETIME_CARDINALITY;
}

impl CoverSpec for DateTime {
    type Tag = True;
}

impl BoundedSpec for DateTime {
    type FitsU128 = True;
    const CARDINALITY: u128 = DATETIME_CARDINALITY;
}

impl DomainQuery<Self> for DateTime {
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

impl AffineDomain for DateTime {
    type Delta = Duration;

    #[inline]
    fn zero_delta() -> Duration {
        Duration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<Duration> {
        if lo <= hi {
            duration_from_u128_nanos(hi.rank() - lo.rank())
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

// --------------------------------------------------- jiff::SignedDuration

impl Domain for SignedDuration {}

impl WordCodec for SignedDuration {
    type Word = u128;

    #[inline]
    fn encode(&self) -> u128 {
        self.as_nanos().abs_diff(SIGNED_DUR_MIN_NANOS)
    }

    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "rem % NANOS_PER_SEC lies in -999_999_999..=999_999_999"
    )]
    fn decode(word: &u128) -> Option<Self> {
        if *word > SIGNED_DUR_MAX_WORD {
            return None;
        }
        let nanos = SIGNED_DUR_MIN_NANOS.wrapping_add_unsigned(*word);
        #[allow(clippy::cast_possible_wrap, reason = "NANOS_PER_SEC fits in i128")]
        let per_sec = NANOS_PER_SEC as i128;
        let secs = i64::try_from(nanos / per_sec).ok()?;
        let subsec = (nanos % per_sec) as i32;
        Some(Self::new(secs, subsec))
    }
}

impl OrderedDomain for SignedDuration {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}

impl CoveredDomain for SignedDuration {
    #[inline]
    fn succ(&self) -> Option<Self> {
        self.checked_add(Self::from_nanos(1))
    }
}

impl DiscreteDomain for SignedDuration {
    #[inline]
    fn pred(&self) -> Option<Self> {
        self.checked_sub(Self::from_nanos(1))
    }
}

impl LowerBounded for SignedDuration {
    #[inline]
    fn least() -> Self {
        Self::MIN
    }
}

impl UpperBounded for SignedDuration {
    #[inline]
    fn greatest() -> Self {
        Self::MAX
    }
}

impl CoverPreserving for SignedDuration {}

impl Ranked for SignedDuration {
    type CardClass = Above64;

    #[inline]
    fn rank(&self) -> u128 {
        self.encode()
    }
}

impl BoundedCardinality for SignedDuration {
    const CARDINALITY: u128 = SIGNED_DUR_CARDINALITY;
}

impl CoverSpec for SignedDuration {
    type Tag = True;
}

impl BoundedSpec for SignedDuration {
    type FitsU128 = True;
    const CARDINALITY: u128 = SIGNED_DUR_CARDINALITY;
}

impl DomainQuery<Self> for SignedDuration {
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

impl AffineDomain for SignedDuration {
    type Delta = Duration;

    #[inline]
    fn zero_delta() -> Duration {
        Duration::ZERO
    }

    #[inline]
    fn point_delta(lo: &Self, hi: &Self) -> Option<Duration> {
        if lo <= hi {
            duration_from_u128_nanos(hi.rank() - lo.rank())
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
