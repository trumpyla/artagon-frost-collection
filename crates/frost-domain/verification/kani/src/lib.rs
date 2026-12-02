//! Optional bounded Kani proofs for `frost-domain` codecs, cut
//! canonicalization, `NotNan` floats, interval/Allen laws, and temporal
//! `Duration::MAX` overflow safety.
//!
//! Normal host tests execute the straight-line property helpers on concrete
//! and exhaustive inputs; they are not a substitute for running `cargo kani`.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod checks {
    use core::num::NonZeroI8;
    use core::time::Duration;
    use frost_domain::{
        AffineDomain, CoveredDomain, Cut, Discrete, DiscreteDomain, Domain, EpochNanos, FiniteSet,
        Interval, Least, LowerBounded, MAX_DURATION_NANOS, NoGreatest, NotNanF32, OrderedDomain,
        Relation, Scoped, WordCodec, duration_from_u128_nanos,
    };

    /// `!UpperBounded` discrete carrier `0..=10` verifying `Cut::canonicalize`
    /// maps `Cut::Above(10)` to `Cut::Top` without losing the maximal element.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct SubRange(u8);

    impl Domain for SubRange {}
    impl OrderedDomain for SubRange {
        type Density = Discrete;
        type Lower = Least;
        type Upper = NoGreatest;
    }
    impl CoveredDomain for SubRange {
        fn succ(&self) -> Option<Self> {
            (self.0 < 10).then_some(Self(self.0 + 1))
        }
    }
    impl DiscreteDomain for SubRange {
        fn pred(&self) -> Option<Self> {
            self.0.checked_sub(1).map(Self)
        }
    }
    impl LowerBounded for SubRange {
        fn least() -> Self {
            Self(0)
        }
    }

    pub(super) fn signed_codec_laws(a: i32, b: i32) {
        let wa = a.encode();
        let wb = b.encode();
        assert_eq!(i32::decode(&wa), Some(a));
        assert_eq!(i32::decode(&wb), Some(b));
        assert_eq!(a.cmp(&b), wa.cmp(&wb));
        if let Some(s) = a.succ() {
            assert_eq!(s.encode(), wa + 1);
            assert_eq!(s.pred(), Some(a));
        } else {
            assert_eq!(a, i32::MAX);
        }
    }

    pub(super) fn nonzero_signed_codec_laws(a: i8, b: i8) {
        let Some(na) = NonZeroI8::new(a) else { return };
        let Some(nb) = NonZeroI8::new(b) else { return };
        let wa = na.encode();
        let wb = nb.encode();
        assert_eq!(NonZeroI8::decode(&wa), Some(na));
        assert_eq!(NonZeroI8::decode(&wb), Some(nb));
        assert_eq!(na.cmp(&nb), wa.cmp(&wb));
        // Zero word (0x80) must be rejected.
        assert_eq!(NonZeroI8::decode(&0x80), None);
        if na.get() == -1 {
            assert_eq!(na.succ(), NonZeroI8::new(1));
        }
        if na.get() == 1 {
            assert_eq!(na.pred(), NonZeroI8::new(-1));
        }
    }

    pub(super) fn cut_canonicalize_maximal_subrange(v: u8, probe: u8) {
        assert!(v <= 10 && probe <= 10);
        let sv = SubRange(v);
        let sp = SubRange(probe);
        for raw in [Cut::Below(sv), Cut::Above(sv)] {
            let canon = raw.canonicalize();
            assert!(!matches!(canon, Cut::Above(_)));
            assert_eq!(canon.canonicalize(), canon);
            assert_eq!(raw.le_below(&sp), canon.le_below(&sp));
            assert_eq!(raw.ge_above(&sp), canon.ge_above(&sp));
        }
        let closed = Interval::closed(SubRange(0), SubRange(10));
        assert!(closed.contains(&SubRange(10)));
        assert!(closed.contains(&sp));
    }

    pub(super) fn not_nan_f32_codec_laws(bits_a: u32, bits_b: u32) {
        let fa = f32::from_bits(bits_a);
        let fb = f32::from_bits(bits_b);
        match NotNanF32::new(fa) {
            None => assert!(fa.is_nan()),
            Some(na) => {
                assert!(!fa.is_nan());
                if fa == 0.0 {
                    assert_eq!(na.get().to_bits(), 0.0f32.to_bits());
                }
                let wa = na.encode();
                assert_eq!(NotNanF32::decode(&wa), Some(na));
                if let Some(nb) = NotNanF32::new(fb) {
                    let wb = nb.encode();
                    assert_eq!(na.cmp(&nb), wa.cmp(&wb));
                    assert_eq!(fa.partial_cmp(&fb), Some(na.cmp(&nb)));
                }
            }
        }
    }

    pub(super) fn interval_and_allen_laws(a1: u8, a2: u8, b1: u8, b2: u8, x: u8) {
        let a = Interval::closed(a1, a2);
        let b = Interval::closed(b1, b2);
        assert_eq!(a.contains(&x), a1 <= x && x <= a2);
        assert_eq!(b.contains(&x), b1 <= x && x <= b2);
        let inter = a.intersection(&b);
        assert_eq!(inter.contains(&x), a.contains(&x) && b.contains(&x));
        assert_eq!(a.is_disjoint(&b), inter.is_empty());
        assert_eq!(a.intersects(&b), !inter.is_empty());

        let rel = a.relate(&b);
        let rev = b.relate(&a);
        match (rel, rev) {
            (None, None) => assert!(a.is_empty() || b.is_empty()),
            (Some(r1), Some(r2)) => {
                assert!(!a.is_empty() && !b.is_empty());
                assert_eq!(r1.converse(), r2);
                assert_eq!(r1 == Relation::Equals, a == b);
                let disjoint_rel = matches!(
                    r1,
                    Relation::Before | Relation::Meets | Relation::MetBy | Relation::After
                );
                assert_eq!(disjoint_rel, a.is_disjoint(&b));
            }
            _ => panic!("relate symmetry violated"),
        }
    }

    pub(super) fn duration_max_boundary_no_wrap(offset: u8) {
        // Test values spanning strictly below, at, and strictly above MAX_DURATION_NANOS.
        let base = MAX_DURATION_NANOS - 4;
        let nanos = base + u128::from(offset);
        match duration_from_u128_nanos(nanos) {
            Some(d) => {
                assert!(nanos <= MAX_DURATION_NANOS);
                assert_eq!(d.as_nanos(), nanos);
                if nanos == MAX_DURATION_NANOS {
                    assert_eq!(d, Duration::MAX);
                }
            }
            None => assert!(nanos > MAX_DURATION_NANOS),
        }
        // Check EpochNanos AffineDomain cut_measure at exact limit and +1 ns.
        #[allow(clippy::cast_possible_wrap)]
        let limit_hi = EpochNanos(MAX_DURATION_NANOS as i128);
        let exact = Interval::closed_open(EpochNanos::UNIX_EPOCH, limit_hi);
        let over = Interval::closed(EpochNanos::UNIX_EPOCH, limit_hi);
        assert_eq!(exact.measure(), Some(Duration::MAX));
        assert_eq!(over.measure(), None);
        assert_eq!(
            EpochNanos::point_delta(&EpochNanos::UNIX_EPOCH, &limit_hi),
            Some(Duration::MAX)
        );
        assert_eq!(
            EpochNanos::point_delta(&EpochNanos::UNIX_EPOCH, &limit_hi.succ().unwrap()),
            None
        );
    }

    pub(super) fn scoped_mismatch_precedes_empty(left_scope: u8, right_scope: u8) {
        let a: Scoped<FiniteSet<bool>, u8> = Scoped::empty(left_scope);
        let b: Scoped<FiniteSet<bool>, u8> = Scoped::empty(right_scope);
        let res = a.try_union(&b);
        if left_scope == right_scope {
            assert_eq!(res, Ok(Scoped::empty(left_scope)));
        } else {
            assert!(res.is_err());
        }
    }
}

#[cfg(kani)]
mod proofs {
    use super::checks;

    #[kani::proof]
    #[kani::unwind(1)]
    fn signed_i32_word_codec() {
        checks::signed_codec_laws(kani::any(), kani::any());
    }

    #[kani::proof]
    #[kani::unwind(1)]
    fn nonzero_i8_word_codec() {
        checks::nonzero_signed_codec_laws(kani::any(), kani::any());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn cut_canonicalize_subrange() {
        let v: u8 = kani::any();
        let probe: u8 = kani::any();
        kani::assume(v <= 10 && probe <= 10);
        checks::cut_canonicalize_maximal_subrange(v, probe);
    }

    #[kani::proof]
    #[kani::unwind(1)]
    fn not_nan_f32_codec() {
        checks::not_nan_f32_codec_laws(kani::any(), kani::any());
    }

    #[kani::proof]
    #[kani::unwind(1)]
    fn interval_u8_allen_laws() {
        checks::interval_and_allen_laws(
            kani::any(),
            kani::any(),
            kani::any(),
            kani::any(),
            kani::any(),
        );
    }

    #[kani::proof]
    #[kani::unwind(1)]
    fn temporal_duration_max_boundary() {
        let offset: u8 = kani::any();
        kani::assume(offset <= 16);
        checks::duration_max_boundary_no_wrap(offset);
    }

    #[kani::proof]
    #[kani::unwind(1)]
    fn scoped_empty_mismatch() {
        checks::scoped_mismatch_precedes_empty(kani::any(), kani::any());
    }
}

#[cfg(test)]
mod tests {
    use super::checks;

    #[test]
    fn domain_kani_property_helpers_execute_against_production_code() {
        let i32_samples = [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX - 1, i32::MAX];
        for &a in &i32_samples {
            for &b in &i32_samples {
                checks::signed_codec_laws(a, b);
            }
        }
        for a in -4i8..=4 {
            for b in -4i8..=4 {
                checks::nonzero_signed_codec_laws(a, b);
            }
        }
        for v in 0..=10u8 {
            for p in 0..=10u8 {
                checks::cut_canonicalize_maximal_subrange(v, p);
            }
        }
        let float_samples = [
            f32::NEG_INFINITY.to_bits(),
            f32::MIN.to_bits(),
            (-1.0f32).to_bits(),
            (-f32::from_bits(1)).to_bits(),
            (-0.0f32).to_bits(),
            0.0f32.to_bits(),
            1u32,
            1.0f32.to_bits(),
            f32::MAX.to_bits(),
            f32::INFINITY.to_bits(),
            f32::NAN.to_bits(),
            0x7FC0_0001u32,
            0xFFC0_0001u32,
        ];
        for &a in &float_samples {
            for &b in &float_samples {
                checks::not_nan_f32_codec_laws(a, b);
            }
        }
        for a1 in [0u8, 2, 5, 255] {
            for a2 in [0u8, 2, 5, 255] {
                for b1 in [0u8, 1, 5, 255] {
                    for b2 in [0u8, 3, 5, 255] {
                        for x in [0u8, 1, 2, 3, 4, 5, 255] {
                            checks::interval_and_allen_laws(a1, a2, b1, b2, x);
                        }
                    }
                }
            }
        }
        for offset in 0..=16u8 {
            checks::duration_max_boundary_no_wrap(offset);
        }
        for s1 in 0..=3u8 {
            for s2 in 0..=3u8 {
                checks::scoped_mismatch_precedes_empty(s1, s2);
            }
        }
    }
}
