//! Jiff temporal domains. Run with `--features jiff-0_2`.
#![cfg(feature = "jiff-0_2")]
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

mod jiff_domains {
    use super::*;
    use frost_interval::backend::jiff::civil::{Date, DateTime, Time, date, time};
    use frost_interval::backend::jiff::{SignedDuration, Timestamp};

    #[test]
    fn civil_date_exhaustive_walk() {
        // Every date from -9999-01-01 to 9999-12-31.
        laws::check_cover_preserving_exhaustive::<Date>(8_000_000);
        assert_eq!(FrozenIntervalSet::<Date>::all().count(), 7_304_484);
    }

    #[test]
    fn civil_time_and_instants() {
        let samples = [
            Time::MIN,
            time(0, 0, 0, 1),
            time(0, 0, 59, 999_999_999),
            time(0, 59, 59, 999_999_999),
            time(12, 0, 0, 0),
            time(23, 59, 59, 999_999_998),
            Time::MAX,
        ];
        laws::check_cover_preserving_sampled(&samples, 50);
        assert_eq!(FrozenIntervalSet::<Time>::all().count(), 86_400_000_000_000);
        assert_eq!(
            std::mem::size_of::<FrozenIntervalSet<Time>>(),
            std::mem::size_of::<(bool, Box<[u64]>)>()
        );
        let work: FrozenIntervalSet<Time> = FrozenIntervalSet::from_intervals([
            time(9, 0, 0, 0)..time(12, 0, 0, 0),
            time(12, 0, 0, 0)..time(17, 0, 0, 0),
        ]);
        assert_eq!(work.interval_count(), 1);
        assert_eq!(work.count(), 8 * 3_600_000_000_000);

        let ns = SignedDuration::from_nanos(1);
        let ts = [
            Timestamp::MIN,
            Timestamp::MIN.checked_add(ns).unwrap(),
            Timestamp::UNIX_EPOCH,
            Timestamp::MAX.checked_sub(ns).unwrap(),
            Timestamp::MAX,
        ];
        laws::check_ordered(&ts);
        laws::check_discrete(&ts);
        let dts = [
            DateTime::MIN,
            DateTime::MIN.checked_add(ns).unwrap(),
            date(2024, 2, 29).at(23, 59, 59, 999_999_999),
            DateTime::MAX.checked_sub(ns).unwrap(),
            DateTime::MAX,
        ];
        laws::check_ordered(&dts);
        laws::check_discrete(&dts);
        let ds = [
            SignedDuration::MIN,
            SignedDuration::MIN + ns,
            SignedDuration::ZERO,
            ns,
            SignedDuration::MAX - ns,
            SignedDuration::MAX,
        ];
        laws::check_ordered(&ds);
        laws::check_discrete(&ds);
        // Discrete at 1 ns: [a, b] and (b, c] coalesce.
        let (a, b, c) = (
            Timestamp::UNIX_EPOCH,
            Timestamp::from_second(10).unwrap(),
            Timestamp::from_second(20).unwrap(),
        );
        let s: FrozenIntervalSet<Timestamp> =
            [Timestamp::closed(a, b), Timestamp::open_closed(b, c)]
                .into_iter()
                .collect();
        assert_eq!(s.closed_intervals(), [(a, c)]);
        let feb: FrozenIntervalSet<Date> =
            FrozenIntervalSet::of(date(2024, 2, 1)..date(2024, 3, 1));
        assert_eq!(feb.count(), 29);
    }
}
