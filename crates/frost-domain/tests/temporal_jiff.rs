//! Isolated `jiff-0_2` temporal domain verification (`T14`).
//!
//! Run with:
//! `cargo test -p frost-domain --no-default-features --features jiff-0_2 --test temporal_jiff --locked`
#![cfg(feature = "jiff-0_2")]

use core::time::Duration as StdDuration;
use frost_domain::{
    AffineDomain, BoundedCardinality, CoverPreserving, CoveredDomain, DiscreteDomain, Interval,
    LowerBounded, MAX_DURATION_NANOS, Ranked, UpperBounded, WordCodec,
};
use jiff::civil::{Date, DateTime, Time, date, time};
use jiff::{SignedDuration, Timestamp};

#[test]
fn jiff_civil_date_and_time_exact_codecs_and_measures() {
    fn assert_cover<T: CoverPreserving>() {}
    assert_cover::<Date>();
    assert_cover::<Time>();
    assert_cover::<DateTime>();
    assert_cover::<Timestamp>();
    assert_cover::<SignedDuration>();

    assert_eq!(Date::least(), Date::MIN);
    assert_eq!(Date::greatest(), Date::MAX);
    assert_eq!(Date::CARDINALITY, 7_304_484);
    assert_eq!(Date::MIN.encode(), 0);
    assert_eq!(Date::MAX.encode(), 7_304_483);
    assert_eq!(Date::decode(&7_304_484), None);
    assert_eq!(Date::MIN.pred(), None);
    assert_eq!(Date::MAX.succ(), None);
    assert_eq!(Interval::<Date>::all().count(), 7_304_484);

    // Leap-year February 2024 has 29 days
    let feb = Interval::closed_open(date(2024, 2, 1), date(2024, 3, 1));
    assert_eq!(feb.count(), 29);
    assert_eq!(feb.measure(), Some(StdDuration::from_hours(29 * 24)));
    assert_eq!(
        Date::point_delta(&date(2024, 2, 1), &date(2024, 3, 1)),
        Some(StdDuration::from_hours(29 * 24))
    );

    // Sampled date walk around boundaries and leap days
    let date_anchors = [
        Date::MIN,
        date(-400, 2, 28),
        date(0, 2, 28),
        date(1900, 2, 28),
        date(1970, 1, 1),
        date(2000, 2, 28),
        date(2024, 2, 28),
        date(9999, 12, 25),
    ];
    for start in date_anchors {
        let mut cur = start;
        for _ in 0..16 {
            let w = cur.encode();
            assert_eq!(Date::decode(&w), Some(cur));
            if let Some(next) = cur.succ() {
                assert_eq!(next.pred(), Some(cur));
                assert_eq!(next.encode(), w + 1);
                assert_eq!(next.rank(), cur.rank() + 1);
                cur = next;
            } else {
                assert_eq!(cur, Date::MAX);
                break;
            }
        }
    }

    // civil::Time
    assert_eq!(Time::CARDINALITY, 86_400_000_000_000);
    assert_eq!(Time::decode(&86_400_000_000_000), None);
    assert_eq!(Time::MIN.pred(), None);
    assert_eq!(Time::MAX.succ(), None);
    let slot = Interval::closed_open(time(9, 0, 0, 0), time(9, 30, 0, 0));
    assert_eq!(slot.measure(), Some(StdDuration::from_mins(30)));
    let next_slot = Interval::closed_open(time(9, 30, 0, 0), time(10, 0, 0, 0));
    assert_eq!(
        slot.measure().unwrap() + next_slot.measure().unwrap(),
        Interval::closed_open(time(9, 0, 0, 0), time(10, 0, 0, 0))
            .measure()
            .unwrap()
    );
    assert_eq!(
        Interval::<Time>::all().measure(),
        Some(StdDuration::from_hours(24))
    );
}

#[test]
fn jiff_timestamp_datetime_and_signed_duration_max_boundary() {
    // Verify Timestamp MIN/MAX constants match runtime jiff bounds exactly
    assert_eq!(Timestamp::MIN.encode(), 0);
    assert_eq!(Timestamp::decode(&0), Some(Timestamp::MIN));
    assert_eq!(
        Timestamp::MAX.rank() + 1,
        Timestamp::CARDINALITY,
        "Timestamp CARDINALITY must match MIN..=MAX exactly"
    );
    assert_eq!(Timestamp::decode(&(Timestamp::MAX.encode() + 1)), None);
    assert_eq!(Timestamp::MIN.pred(), None);
    assert_eq!(Timestamp::MAX.succ(), None);
    let ts_samples = [
        Timestamp::MIN,
        Timestamp::MIN.succ().unwrap(),
        Timestamp::UNIX_EPOCH,
        Timestamp::MAX.pred().unwrap(),
        Timestamp::MAX,
    ];
    for &t in &ts_samples {
        let w = t.encode();
        assert_eq!(Timestamp::decode(&w), Some(t));
        if let Some(s) = t.succ() {
            assert_eq!(s.encode(), w + 1);
            assert_eq!(s.pred(), Some(t));
        }
    }

    // civil::DateTime
    assert_eq!(DateTime::MIN.encode(), 0);
    assert_eq!(DateTime::MAX.rank() + 1, DateTime::CARDINALITY);
    assert_eq!(DateTime::decode(&(DateTime::MAX.encode() + 1)), None);
    let leap_end = date(2024, 2, 29).at(23, 59, 59, 999_999_999);
    let march_start = leap_end.succ().unwrap();
    assert_eq!(march_start, date(2024, 3, 1).at(0, 0, 0, 0));
    assert_eq!(march_start.pred(), Some(leap_end));
    assert_eq!(march_start.encode(), leap_end.encode() + 1);
    assert_eq!(DateTime::decode(&leap_end.encode()), Some(leap_end));

    // SignedDuration exact Duration::MAX boundary and +1 ns overflow (ZERO wrapping!)
    assert_eq!(SignedDuration::MIN.encode(), 0);
    assert_eq!(SignedDuration::decode(&0), Some(SignedDuration::MIN));
    assert_eq!(
        SignedDuration::decode(&SignedDuration::MAX.encode()),
        Some(SignedDuration::MAX)
    );
    assert_eq!(
        SignedDuration::decode(&(SignedDuration::MAX.encode() + 1)),
        None
    );
    assert_eq!(SignedDuration::MAX.rank() + 1, SignedDuration::CARDINALITY);

    let lo = SignedDuration::MIN;
    let hi_at_limit = SignedDuration::decode(&MAX_DURATION_NANOS).unwrap();
    let hi_plus_one = hi_at_limit.succ().unwrap();

    // [lo, hi_at_limit) has exact span MAX_DURATION_NANOS == Some(Duration::MAX)
    let exact_iv = Interval::closed_open(lo, hi_at_limit);
    assert_eq!(exact_iv.measure(), Some(StdDuration::MAX));
    assert_eq!(
        SignedDuration::point_delta(&lo, &hi_at_limit),
        Some(StdDuration::MAX)
    );

    // [lo, hi_at_limit] (1 ns above Duration::MAX) MUST return None (no wrap!)
    let over_by_one_iv = Interval::closed(lo, hi_at_limit);
    assert_eq!(over_by_one_iv.measure(), None);
    assert_eq!(SignedDuration::point_delta(&lo, &hi_plus_one), None);

    // Full universe (2^64 s + 999_999_999 ns) MUST return None
    assert_eq!(Interval::<SignedDuration>::all().measure(), None);
    assert_eq!(
        SignedDuration::point_delta(&SignedDuration::MIN, &SignedDuration::MAX),
        None
    );
}

#[test]
#[ignore = "exhaustive 7,304,484-date calendar walk; run with --release -- --ignored"]
fn jiff_civil_date_full_calendar_exhaustive_walk() {
    let mut cur = Date::MIN;
    let mut count = 1u128;
    assert_eq!(cur.pred(), None);
    while let Some(next) = cur.succ() {
        assert_eq!(next.pred(), Some(cur));
        assert_eq!(next.encode(), cur.encode() + 1);
        assert_eq!(Date::decode(&next.encode()), Some(next));
        cur = next;
        count += 1;
    }
    assert_eq!(cur, Date::MAX);
    assert_eq!(count, Date::CARDINALITY);
}
