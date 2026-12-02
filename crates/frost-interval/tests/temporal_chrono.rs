//! Chrono temporal domains. Run with `--features chrono-0_4`.
#![cfg(feature = "chrono-0_4")]
#![allow(
    clippy::many_single_char_names,
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::needless_bitwise_bool,
    clippy::items_after_statements,
    unreachable_pub,
    unused_imports,
    reason = "test code"
)]
mod support;
use frost_interval::*;
use support::laws;

mod chrono_domains {
    use super::*;
    use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};

    #[test]
    fn naive_date_exhaustive_walk() {
        // Every NaiveDate from MIN to MAX: about 191 million days.
        laws::check_cover_preserving_exhaustive::<NaiveDate>(usize::MAX);
    }

    #[test]
    fn naive_date_sets() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        assert_eq!(
            std::mem::size_of::<FrozenIntervalSet<NaiveDate>>(),
            std::mem::size_of::<(bool, Vec<u32>)>()
        );
        let feb: FrozenIntervalSet<NaiveDate> = FrozenIntervalSet::of(d(2024, 2, 1)..d(2024, 3, 1));
        assert_eq!(feb.count(), 29);
        assert_eq!(feb.closed_intervals(), [(d(2024, 2, 1), d(2024, 2, 29))]);
        let q: FrozenIntervalSet<NaiveDate> = FrozenIntervalSet::from_intervals([
            d(2024, 1, 1)..=d(2024, 1, 31),
            d(2024, 2, 1)..=d(2024, 2, 29),
        ]);
        assert_eq!(q.interval_count(), 1); // adjacent days coalesce
        assert_eq!(
            NaiveDate::closed(NaiveDate::MIN, NaiveDate::MAX),
            NaiveDate::all()
        );
        // Oracle: chrono's own date arithmetic.
        let days = NaiveDate::MAX
            .signed_duration_since(NaiveDate::MIN)
            .num_days()
            + 1;
        assert_eq!(FrozenIntervalSet::<NaiveDate>::all().count(), days as u128);
        assert_eq!(days, 191_491_529);
    }

    #[test]
    fn time_of_day_types_are_dense_and_bounded() {
        let t = |h, m, s, n| NaiveTime::from_hms_nano_opt(h, m, s, n).unwrap();
        let leap = t(23, 59, 59, 1_500_000_000);
        let last = t(23, 59, 59, 1_999_999_999);
        let times = [
            NaiveTime::MIN,
            t(0, 0, 0, 1),
            t(12, 0, 0, 0),
            t(12, 0, 59, 1_000_000_000),
            t(12, 1, 0, 0),
            t(23, 59, 59, 999_999_999),
            leap,
            last,
        ];
        laws::check_ordered(&times);
        assert_eq!(NaiveTime::max_cut(), Cut::Above(last));
        assert_eq!(NaiveTime::closed(NaiveTime::MIN, last), NaiveTime::all());
        // The leap-second form lies above 23:59:59.999999999 and inside the domain.
        let evening: FrozenIntervalSet<NaiveTime> = FrozenIntervalSet::of(t(18, 0, 0, 0)..);
        assert!(evening.contains(&leap) && evening.contains(&last));
        // chrono accepts the leap-second form only in second 59.
        assert!(NaiveTime::from_hms_nano_opt(12, 0, 0, 1_000_000_000).is_none());

        let dt = |y, mo, d, h| {
            NaiveDate::from_ymd_opt(y, mo, d)
                .unwrap()
                .and_hms_opt(h, 0, 0)
                .unwrap()
        };
        let top = NaiveDate::MAX.and_time(last);
        laws::check_ordered(&[
            NaiveDateTime::MIN,
            dt(1970, 1, 1, 0),
            dt(2024, 6, 30, 23),
            NaiveDateTime::MAX,
            top,
        ]);
        laws::check_ordered(&[
            DateTime::<Utc>::MIN_UTC,
            dt(1970, 1, 1, 0).and_utc(),
            DateTime::<Utc>::MAX_UTC,
            top.and_utc(),
        ]);
        let s: FrozenIntervalSet<DateTime<Utc>> =
            FrozenIntervalSet::from_intervals([
                dt(2024, 1, 1, 0).and_utc()..dt(2024, 1, 2, 0).and_utc()
            ]);
        assert!(
            s.contains(&dt(2024, 1, 1, 23).and_utc()) && !s.contains(&dt(2024, 1, 2, 0).and_utc())
        );
        let m: FrozenIntervalMap<NaiveDateTime, &str> =
            [(dt(2024, 1, 1, 9)..dt(2024, 1, 1, 17), "open")]
                .into_iter()
                .collect();
        assert_eq!(m.get(&dt(2024, 1, 1, 12)), Some(&"open"));
        assert_eq!(m.get(&dt(2024, 1, 1, 17)), None);
    }
}
