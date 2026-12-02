//! Time-crate temporal domains. Run with `--features time-0_3`.
#![cfg(feature = "time-0_3")]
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

mod time_domains {
    use super::*;
    use frost_interval::backend::time::{
        Date, Duration, Month, PrimitiveDateTime, Time, UtcDateTime,
    };

    #[test]
    fn date_exhaustive_walk() {
        laws::check_cover_preserving_exhaustive::<Date>(8_000_000);
    }

    #[test]
    fn time_and_date_times() {
        let t = |h, m, s, n| Time::from_hms_nano(h, m, s, n).unwrap();
        let samples = [
            Time::MIDNIGHT,
            t(0, 0, 0, 1),
            t(0, 0, 59, 999_999_999),
            t(0, 59, 59, 999_999_999),
            t(12, 0, 0, 0),
            Time::MAX,
        ];
        laws::check_cover_preserving_sampled(&samples, 50);
        assert_eq!(FrozenIntervalSet::<Time>::all().count(), 86_400_000_000_000);

        let ns = Duration::NANOSECOND;
        let d = Date::from_calendar_date(2024, Month::February, 29).unwrap();
        let p = [
            PrimitiveDateTime::MIN,
            PrimitiveDateTime::MIN + ns,
            PrimitiveDateTime::new(d, Time::MAX),
            PrimitiveDateTime::MAX - ns,
            PrimitiveDateTime::MAX,
        ];
        laws::check_ordered(&p);
        laws::check_discrete(&p);
        let u = [
            UtcDateTime::MIN,
            UtcDateTime::MIN + ns,
            UtcDateTime::new(d, Time::MAX),
            UtcDateTime::MAX - ns,
            UtcDateTime::MAX,
        ];
        laws::check_ordered(&u);
        laws::check_discrete(&u);
        let ds = [
            Duration::MIN,
            Duration::MIN + ns,
            Duration::ZERO,
            ns,
            Duration::MAX - ns,
            Duration::MAX,
        ];
        laws::check_ordered(&ds);
        laws::check_discrete(&ds);
        let feb: FrozenIntervalSet<Date> = FrozenIntervalSet::of(
            Date::from_calendar_date(2024, Month::February, 1).unwrap()
                ..Date::from_calendar_date(2024, Month::March, 1).unwrap(),
        );
        assert_eq!(feb.count(), 29);
    }
}
