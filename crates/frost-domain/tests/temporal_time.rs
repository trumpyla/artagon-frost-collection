//! Isolated `time-0_3` temporal domain verification (`T14`).
//!
//! Run with:
//! `cargo test -p frost-domain --no-default-features --features time-0_3 --test temporal_time --locked`
#![cfg(feature = "time-0_3")]

use core::time::Duration as StdDuration;
use frost_domain::{
    AffineDomain, BoundedCardinality, CoverPreserving, CoveredDomain, DiscreteDomain, Interval,
    LowerBounded, MAX_DURATION_NANOS, Ranked, UpperBounded, WordCodec,
};
use time::{Date, Duration, Month, PrimitiveDateTime, Time, UtcDateTime};

#[test]
fn time_date_and_time_exact_codecs_and_measures() {
    fn assert_cover<T: CoverPreserving>() {}
    assert_cover::<Date>();
    assert_cover::<Time>();
    assert_cover::<PrimitiveDateTime>();
    assert_cover::<UtcDateTime>();
    assert_cover::<Duration>();

    assert_eq!(Date::least(), Date::MIN);
    assert_eq!(Date::greatest(), Date::MAX);
    assert_eq!(Date::MIN.rank(), 0);
    assert_eq!(Date::MAX.rank() + 1, Date::CARDINALITY);
    assert_eq!(Date::MIN.pred(), None);
    assert_eq!(Date::MAX.succ(), None);
    assert_eq!(Date::decode(&(Date::MAX.encode() + 1)), None);
    assert_eq!(Date::decode(&(Date::MIN.encode() - 1)), None);

    // Guard against time/large-dates shifting encoded words (CR-DEP-1 invariance):
    // 2024-02-29 has Julian day 2_460_370 regardless of `large-dates`.
    let leap = Date::from_calendar_date(2024, Month::February, 29).unwrap();
    #[allow(clippy::cast_sign_loss)]
    let leap_julian_bits = 2_460_370i32 as u32;
    let expected_leap_word = leap_julian_bits ^ (1u32 << 31);
    assert_eq!(leap.encode(), expected_leap_word);
    assert_eq!(Date::decode(&expected_leap_word), Some(leap));

    let feb = Interval::closed_open(
        Date::from_calendar_date(2024, Month::February, 1).unwrap(),
        Date::from_calendar_date(2024, Month::March, 1).unwrap(),
    );
    assert_eq!(feb.count(), 29);
    assert_eq!(feb.measure(), Some(StdDuration::from_hours(29 * 24)));

    // Sampled walk around extrema and leap seams
    let date_anchors = [
        Date::MIN,
        Date::from_calendar_date(0, Month::February, 28).unwrap(),
        Date::from_calendar_date(1970, Month::January, 1).unwrap(),
        Date::from_calendar_date(2024, Month::February, 28).unwrap(),
        Date::MAX.pred().unwrap().pred().unwrap(),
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

    // time::Time
    assert_eq!(Time::CARDINALITY, 86_400_000_000_000);
    assert_eq!(Time::decode(&86_400_000_000_000), None);
    assert_eq!(Time::MIDNIGHT.pred(), None);
    assert_eq!(Time::MAX.succ(), None);
    let t = |h, m, s, n| Time::from_hms_nano(h, m, s, n).unwrap();
    let slot = Interval::closed_open(t(9, 0, 0, 0), t(9, 30, 0, 0));
    assert_eq!(slot.measure(), Some(StdDuration::from_mins(30)));
    assert_eq!(
        Interval::<Time>::all().measure(),
        Some(StdDuration::from_hours(24))
    );
}

#[test]
fn time_datetimes_and_duration_max_boundary() {
    let leap = Date::from_calendar_date(2024, Month::February, 29).unwrap();

    // PrimitiveDateTime
    assert_eq!(PrimitiveDateTime::MIN.rank(), 0);
    assert_eq!(
        PrimitiveDateTime::MAX.rank() + 1,
        PrimitiveDateTime::CARDINALITY
    );
    assert_eq!(PrimitiveDateTime::MIN.pred(), None);
    assert_eq!(PrimitiveDateTime::MAX.succ(), None);
    assert_eq!(
        PrimitiveDateTime::decode(&(PrimitiveDateTime::MAX.encode() + 1)),
        None
    );
    let pdt_end = PrimitiveDateTime::new(leap, Time::MAX);
    let pdt_next = pdt_end.succ().unwrap();
    assert_eq!(
        pdt_next,
        PrimitiveDateTime::new(
            Date::from_calendar_date(2024, Month::March, 1).unwrap(),
            Time::MIDNIGHT
        )
    );
    assert_eq!(pdt_next.pred(), Some(pdt_end));
    assert_eq!(pdt_next.encode(), pdt_end.encode() + 1);
    assert_eq!(PrimitiveDateTime::decode(&pdt_end.encode()), Some(pdt_end));

    // UtcDateTime
    assert_eq!(UtcDateTime::MIN.rank(), 0);
    assert_eq!(UtcDateTime::MAX.rank() + 1, UtcDateTime::CARDINALITY);
    assert_eq!(UtcDateTime::MIN.pred(), None);
    assert_eq!(UtcDateTime::MAX.succ(), None);
    assert_eq!(UtcDateTime::decode(&(UtcDateTime::MAX.encode() + 1)), None);
    let udt_end = UtcDateTime::new(leap, Time::MAX);
    let udt_next = udt_end.succ().unwrap();
    assert_eq!(udt_next.pred(), Some(udt_end));
    assert_eq!(udt_next.encode(), udt_end.encode() + 1);
    assert_eq!(UtcDateTime::decode(&udt_end.encode()), Some(udt_end));

    // time::Duration exact Duration::MAX boundary and +1 ns overflow (ZERO wrapping!)
    assert_eq!(Duration::MIN.encode(), 0);
    assert_eq!(Duration::decode(&0), Some(Duration::MIN));
    assert_eq!(
        Duration::decode(&Duration::MAX.encode()),
        Some(Duration::MAX)
    );
    assert_eq!(Duration::decode(&(Duration::MAX.encode() + 1)), None);
    assert_eq!(Duration::MAX.rank() + 1, Duration::CARDINALITY);

    let lo = Duration::MIN;
    let hi_at_limit = Duration::decode(&MAX_DURATION_NANOS).unwrap();
    let hi_plus_one = hi_at_limit.succ().unwrap();

    // Exact inclusive Duration::MAX limit -> Some(StdDuration::MAX)
    let exact_iv = Interval::closed_open(lo, hi_at_limit);
    assert_eq!(exact_iv.measure(), Some(StdDuration::MAX));
    assert_eq!(
        Duration::point_delta(&lo, &hi_at_limit),
        Some(StdDuration::MAX)
    );

    // 1 ns above Duration::MAX -> None (ZERO wrapping!)
    let over_by_one_iv = Interval::closed(lo, hi_at_limit);
    assert_eq!(over_by_one_iv.measure(), None);
    assert_eq!(Duration::point_delta(&lo, &hi_plus_one), None);

    // Full universe -> None
    assert_eq!(Interval::<Duration>::all().measure(), None);
    assert_eq!(Duration::point_delta(&Duration::MIN, &Duration::MAX), None);
}

#[test]
#[ignore = "exhaustive Date::MIN..=Date::MAX calendar walk; run with --release -- --ignored"]
fn time_date_full_calendar_exhaustive_walk() {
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
