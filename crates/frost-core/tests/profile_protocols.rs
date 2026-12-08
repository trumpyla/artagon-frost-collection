//! `BimapEngine` construction and lookup over a test side, and the batch read
//! contract: caller-order parity with scalar lookups, unsized `dyn` queries,
//! and the pre-write length check.
//!
//! The test side implements the workspace-convention seals directly, as Frost
//! engine crates do; the `frost` facade does not expose them.

use core::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_core::read::{
    BatchContains, BatchMultimapSliceRef, BatchValueRef, MultimapSliceRef, SetContains, ValueRef,
};

fn panics<F: FnOnce()>(f: F) -> bool {
    catch_unwind(AssertUnwindSafe(f)).is_err()
}

#[cfg(feature = "alloc")]
mod bimap {
    use core::borrow::Borrow;
    use frost_core::__private::sealed;
    use frost_core::bimap::{
        BimapEngine, BimapError, BimapSideBuild, BimapSideBuildUnion, BimapSideInspect,
        BorrowedBimapSide, DecodedValueBimapSide, RefValueBimapSide, SidePlanCause, SidePlanError,
        SortedBimapSide,
    };

    /// Linear-scan side. `Config` is an optional maximum number of keys.
    #[derive(Clone, Debug)]
    struct ScanSide<K>(Vec<K>);

    impl<K> sealed::BimapSideInspect for ScanSide<K> {}
    impl<K> BimapSideInspect for ScanSide<K> {
        type Key = K;
        type KeyView<'a>
            = &'a K
        where
            Self: 'a;
        fn key_view_at(&self, pair: usize) -> &K {
            &self.0[pair]
        }
        fn side_len(&self) -> usize {
            self.0.len()
        }
    }
    impl<K: PartialEq> sealed::BorrowedBimapSide<K> for ScanSide<K> {}
    impl<K: PartialEq> BorrowedBimapSide<K> for ScanSide<K> {
        fn pair_of(&self, query: &K) -> Option<usize> {
            self.0.iter().position(|k| k == query)
        }
    }
    impl<K> sealed::RefValueBimapSide for ScanSide<K> {}
    impl<K> RefValueBimapSide for ScanSide<K> {
        fn key_at(&self, pair: usize) -> &K {
            &self.0[pair]
        }
    }
    impl<K: Clone> sealed::DecodedValueBimapSide for ScanSide<K> {}
    impl<K: Clone> DecodedValueBimapSide for ScanSide<K> {
        fn decoded_key_at(&self, pair: usize) -> K {
            self.0[pair].clone()
        }
    }
    impl<K: PartialEq> sealed::BimapSideBuild<K> for ScanSide<K> {}
    impl<K: PartialEq> BimapSideBuild<K> for ScanSide<K> {
        type Config = Option<usize>;
        type Plan = ();
        fn plan_from_keys<I>(
            max: &Option<usize>,
            items: &[I],
            key: impl Fn(&I) -> &K,
        ) -> Result<(), SidePlanError> {
            if max.is_some_and(|m| items.len() > m) {
                return Err(SidePlanError::Capacity);
            }
            for (second, k) in items.iter().enumerate() {
                if let Some(first) = items[..second].iter().position(|x| key(x) == key(k)) {
                    return Err(SidePlanError::Duplicate { first, second });
                }
            }
            Ok(())
        }
        fn commit((): (), items: Vec<K>) -> Self {
            Self(items)
        }
    }
    impl<K: PartialEq> sealed::BimapSideBuildUnion<K> for ScanSide<K> {}
    impl<K: PartialEq> BimapSideBuildUnion<K> for ScanSide<K> {
        fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<(), SidePlanError> {
            Self::plan_from_keys(&None, items, Borrow::borrow)
        }
        fn into_keys(self) -> impl Iterator<Item = K> {
            self.0.into_iter()
        }
    }

    /// Stores byte codes for u16 keys. An optional limit models a retained side policy.
    #[derive(Debug)]
    struct ByteSide {
        codes: Vec<u8>,
        sorted: Vec<usize>,
        limit: Option<u16>,
    }

    impl sealed::BimapSideInspect for ByteSide {}
    impl BimapSideInspect for ByteSide {
        type Key = u16;
        type KeyView<'a> = u16;
        fn key_view_at(&self, p: usize) -> u16 {
            u16::from(self.codes[p])
        }
        fn side_len(&self) -> usize {
            self.codes.len()
        }
    }
    impl sealed::DecodedValueBimapSide for ByteSide {}
    impl DecodedValueBimapSide for ByteSide {
        fn decoded_key_at(&self, p: usize) -> u16 {
            self.key_view_at(p)
        }
    }
    impl sealed::BorrowedBimapSide<u16> for ByteSide {}
    impl BorrowedBimapSide<u16> for ByteSide {
        fn pair_of(&self, query: &u16) -> Option<usize> {
            self.codes.iter().position(|&c| u16::from(c) == *query)
        }
    }
    impl SortedBimapSide for ByteSide {
        fn sorted_pair(&self, rank: usize) -> usize {
            self.sorted[rank]
        }
    }
    impl sealed::BimapSideBuild<u16> for ByteSide {}
    impl BimapSideBuild<u16> for ByteSide {
        type Config = Option<u16>;
        type Plan = Self;
        fn plan_from_keys<I>(
            limit: &Self::Config,
            items: &[I],
            key: impl Fn(&I) -> &u16,
        ) -> Result<Self, SidePlanError> {
            let mut codes = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let k = *key(item);
                let code = u8::try_from(k).map_err(|_| SidePlanError::Invalid {
                    index,
                    cause: SidePlanCause::Codec,
                })?;
                if code == u8::MAX {
                    return Err(SidePlanError::Invalid {
                        index,
                        cause: SidePlanCause::Domain,
                    });
                }
                if limit.is_some_and(|max| k > max) {
                    return Err(SidePlanError::Invalid {
                        index,
                        cause: SidePlanCause::Capacity,
                    });
                }
                if let Some(first) = codes.iter().position(|c| *c == code) {
                    return Err(SidePlanError::Duplicate {
                        first,
                        second: index,
                    });
                }
                codes.push(code);
            }
            let mut sorted: Vec<_> = (0..codes.len()).collect();
            sorted.sort_unstable_by_key(|&p| codes[p]);
            Ok(Self {
                codes,
                sorted,
                limit: *limit,
            })
        }
        fn commit(plan: Self, _: Vec<u16>) -> Self {
            plan
        }
    }
    impl sealed::BimapSideBuildUnion<u16> for ByteSide {}
    impl BimapSideBuildUnion<u16> for ByteSide {
        fn plan_union<V: Borrow<u16>>(&self, items: &[V]) -> Result<Self, SidePlanError> {
            Self::plan_from_keys(&self.limit, items, Borrow::borrow)
        }
        fn into_keys(self) -> impl Iterator<Item = u16> {
            self.codes.into_iter().map(u16::from)
        }
    }

    type Scan<L, R> = BimapEngine<ScanSide<L>, ScanSide<R>>;

    #[test]
    fn builds_looks_up_and_inverts() {
        let b = Scan::try_from_pairs(vec![(1_u8, 'a'), (2, 'b'), (3, 'c')]).unwrap();
        assert_eq!(b.len(), 3);
        assert!(!b.is_empty());
        assert_eq!(b.get_by_left(&2), Some(&'b'));
        assert_eq!(b.get_by_right(&'c'), Some(&3));
        assert_eq!(b.decode_by_left(&1), Some('a'));
        assert_eq!(b.decode_by_right(&'a'), Some(1));
        assert!(b.contains_left(&3) && !b.contains_left(&4));
        assert!(b.contains_right(&'a') && !b.contains_right(&'z'));
        assert_eq!(b.pairs().len(), 3);
        assert_eq!(b.pairs().next_back(), Some((&3, &'c')));
        let inv = b.clone().inverse();
        assert_eq!(inv.get_by_left(&'b'), Some(&2));
        assert_eq!(inv.inverse(), b);
    }

    #[test]
    fn equality_ignores_pair_order() {
        let a = Scan::try_from_pairs(vec![(1_u8, 'a'), (2, 'b')]).unwrap();
        let b = Scan::try_from_pairs(vec![(2_u8, 'b'), (1, 'a')]).unwrap();
        let c = Scan::try_from_pairs(vec![(2_u8, 'a'), (1, 'b')]).unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(format!("{a:?}"), "{1: 'a', 2: 'b'}");
    }

    #[test]
    fn conflicts_return_every_pair_in_order() {
        let input = vec![(1_u8, 'a'), (2, 'b'), (1, 'c')];
        let err = Scan::try_from_pairs(input.clone()).unwrap_err();
        assert_eq!(
            err.error,
            BimapError::LeftConflict {
                first: 0,
                second: 2
            }
        );
        assert_eq!(err.input, input);

        let err = Scan::try_from_pairs(vec![(1_u8, 'a'), (2, 'a')]).unwrap_err();
        assert_eq!(
            err.error,
            BimapError::RightConflict {
                first: 0,
                second: 1
            }
        );

        let err = Scan::try_from_pairs(vec![(1_u8, 'a'), (1, 'a')]).unwrap_err();
        assert_eq!(
            err.error,
            BimapError::BothConflict {
                left: (0, 1),
                right: (0, 1)
            }
        );
        assert_eq!(
            err.error.to_string(),
            "pairs 0 and 1 share a left key, and pairs 0 and 1 share a right key"
        );
    }

    /// A key type without `Clone`: a rejected build returns every key.
    #[derive(Debug, PartialEq)]
    struct Owned(u8);

    #[test]
    fn rejected_build_returns_non_clone_keys() {
        let err =
            Scan::try_from_pairs(vec![(Owned(1), Owned(9)), (Owned(1), Owned(8))]).unwrap_err();
        assert_eq!(
            err.input,
            [(Owned(1), Owned(9)), (Owned(1), Owned(8))]
                .into_iter()
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn capacity_errors_name_the_side() {
        let pairs = vec![(1_u8, 'a'), (2, 'b')];
        let err = Scan::try_from_pairs_with(&Some(1), &None, pairs.clone()).unwrap_err();
        assert_eq!(err.error, BimapError::LeftCapacity);
        let err = Scan::try_from_pairs_with(&None, &Some(1), pairs.clone()).unwrap_err();
        assert_eq!(err.error, BimapError::RightCapacity);
        assert_eq!(err.input, pairs);
        assert_eq!(
            SidePlanError::Capacity.to_string(),
            "the bimap side cannot represent these keys"
        );
    }

    #[test]
    fn union_keeps_left_keys_and_returns_both_inputs_on_conflict() {
        let a = Scan::try_from_pairs(vec![(1_u8, 'a'), (2, 'b')]).unwrap();
        let b = Scan::try_from_pairs(vec![(2_u8, 'b'), (3, 'c')]).unwrap();
        let union = a.try_union(&b).unwrap();
        assert_eq!(
            union.pairs().collect::<Vec<_>>(),
            [(&1, &'a'), (&2, &'b'), (&3, &'c')]
        );
        assert_eq!(a.clone().try_union_owned(b).unwrap(), union);

        let crossed = Scan::try_from_pairs(vec![(1_u8, 'b')]).unwrap();
        let expected = BimapError::BothConflict {
            left: (0, 2),
            right: (1, 2),
        };
        assert_eq!(a.try_union(&crossed), Err(expected));
        let err = a.clone().try_union_owned(crossed.clone()).unwrap_err();
        assert_eq!(err.error, expected);
        assert_eq!(err.input, (a, crossed));
        assert_eq!(BimapError::from_witnesses(None, None), None);
        assert_eq!(
            BimapError::Capacity.to_string(),
            "the bimap cannot reserve storage for its pairs"
        );
    }

    #[test]
    fn decoded_sides_compare_iterate_and_union_with_borrowed_sides() {
        use core::hash::{Hash, Hasher};
        use std::hash::DefaultHasher;
        type Mixed = BimapEngine<ByteSide, ScanSide<String>>;
        type MoveOnly = BimapEngine<ScanSide<Owned>, ByteSide>;
        let build = |items: &[(u16, &str)]| {
            Mixed::try_from_pairs(items.iter().map(|&(k, v)| (k, v.to_owned())).collect()).unwrap()
        };
        let a = build(&[(3, "c"), (1, "a")]);
        let b = build(&[(1, "a"), (3, "c")]);
        let borrowed =
            Scan::try_from_pairs(vec![(1, "a".to_owned()), (3, "c".to_owned())]).unwrap();
        assert_eq!(a, borrowed);
        assert_eq!(borrowed, a);
        assert_eq!(a.cmp(&b), core::cmp::Ordering::Equal);
        let hash = |m: &Mixed| {
            let mut h = DefaultHasher::new();
            m.hash(&mut h);
            h.finish()
        };
        assert_eq!(hash(&a), hash(&b));
        assert_eq!(
            a.sorted_pair_views()
                .map(|(k, v)| (k, v.as_str()))
                .collect::<Vec<_>>(),
            [(1, "a"), (3, "c")]
        );
        let extra = build(&[(1, "a"), (2, "b")]);
        let expected = build(&[(3, "c"), (1, "a"), (2, "b")]);
        assert_eq!(a.try_union(&extra).unwrap(), expected);
        assert_eq!(a.try_union_owned(extra).unwrap(), expected);
        assert_eq!(expected.inverse().decode_by_left(&"c".to_owned()), Some(3));
        let left = MoveOnly::try_from_pairs(vec![(Owned(7), 1)]).unwrap();
        let right = MoveOnly::try_from_pairs(vec![(Owned(7), 1), (Owned(8), 2)]).unwrap();
        let union = left.try_union_owned(right).unwrap();
        assert_eq!(union.get_by_right(&2), Some(&Owned(8)));
        assert_eq!(union.len(), 2);
    }

    #[test]
    fn indexed_side_errors_preserve_original_inputs_and_union_positions() {
        type Mixed = BimapEngine<ScanSide<u16>, ByteSide>;
        let input = vec![(1, 7), (2, 256)];
        let original = input.as_ptr();
        let err = Mixed::try_from_pairs(input).unwrap_err();
        assert_eq!(
            err.error,
            BimapError::RightInvalid {
                index: 1,
                cause: SidePlanCause::Codec
            }
        );
        assert_eq!(err.input.as_ptr(), original);
        let err = Mixed::try_from_pairs(vec![(3, 255)]).unwrap_err();
        assert_eq!(
            err.error,
            BimapError::RightInvalid {
                index: 0,
                cause: SidePlanCause::Domain
            }
        );
        let left = Mixed::try_from_pairs_with(&None, &Some(6), vec![(1, 2)]).unwrap();
        let right = Mixed::try_from_pairs(vec![(1, 2), (3, 4), (5, 8)]).unwrap();
        let expected = BimapError::RightInvalid {
            index: 3,
            cause: SidePlanCause::Capacity,
        };
        assert_eq!(left.try_union(&right).unwrap_err(), expected);
        let err = left.try_union_owned(right).unwrap_err();
        assert_eq!(err.error, expected);
        assert_eq!(err.input.0.len(), 1);
        assert_eq!(err.input.1.decode_by_left(&5), Some(8));
        // Left duplicate and right codec failure at the same pair.
        let err = Mixed::try_from_pairs(vec![(1, 10), (1, 256)]).unwrap_err();
        assert_eq!(
            err.error,
            BimapError::LeftConflict {
                first: 0,
                second: 1
            }
        );

        // ByteSide validates the left key while the right side finds a duplicate.
        let err = BimapEngine::<ByteSide, ByteSide>::try_from_pairs(vec![(1, 10), (256, 10)])
            .unwrap_err();
        assert_eq!(
            err.error,
            BimapError::LeftInvalid {
                index: 1,
                cause: SidePlanCause::Codec
            }
        );

        // ScanSide's column limit is independent of the right duplicate.
        let err = Mixed::try_from_pairs_with(&Some(1), &None, vec![(1, 10), (2, 10)]).unwrap_err();
        assert_eq!(err.error, BimapError::LeftCapacity);

        let err = BimapEngine::<ByteSide, ByteSide>::try_from_pairs(vec![(256, 300)]).unwrap_err();
        assert_eq!(
            err.error,
            BimapError::LeftInvalid {
                index: 0,
                cause: SidePlanCause::Codec
            }
        );
    }

    #[test]
    fn empty_bimap() {
        let b = Scan::<u8, u8>::try_from_pairs(Vec::new()).unwrap();
        assert!(b.is_empty());
        assert_eq!(b.get_by_left(&0), None);
        assert_eq!(b.pairs().next(), None);
    }
}

/// Keys `0..n` map to themselves; counts every scalar evaluation.
struct Counted {
    n: u32,
    values: [u32; 4],
    calls: Cell<usize>,
}

impl Counted {
    const fn new(n: u32) -> Self {
        Self {
            n,
            values: [0, 1, 2, 3],
            calls: Cell::new(0),
        }
    }
    fn hit(&self, q: u32) -> bool {
        self.calls.set(self.calls.get() + 1);
        q < self.n
    }
}

impl SetContains<u32> for Counted {
    fn contains(&self, query: &u32) -> bool {
        self.hit(*query)
    }
}
impl BatchContains<u32> for Counted {}
impl ValueRef<u32> for Counted {
    type Value = u32;
    fn get_ref(&self, query: &u32) -> Option<&u32> {
        self.hit(*query).then(|| &self.values[*query as usize])
    }
}
impl BatchValueRef<u32> for Counted {}
impl MultimapSliceRef<u32> for Counted {
    type Value = u32;
    fn get_values(&self, query: &u32) -> &[u32] {
        if self.hit(*query) {
            &self.values[..=*query as usize]
        } else {
            &[]
        }
    }
}
impl BatchMultimapSliceRef<u32> for Counted {}

#[test]
fn batches_match_scalar_lookups_in_caller_order() {
    let c = Counted::new(3);
    let mut hits = [false; 4];
    c.contains_batch(&[2, 9, 0, 2], &mut hits);
    assert_eq!(hits, [true, false, true, true]);
    c.contains_ref_batch(&[&9, &1, &3, &0], &mut hits);
    assert_eq!(hits, [false, true, false, true]);
    assert_eq!(c.count_present(&[0, 0, 7]), 2);
    assert_eq!(c.count_ref_present(&[&7, &1]), 1);

    let mut vals = [None; 3];
    c.get_batch(&[1, 5, 1], &mut vals);
    assert_eq!(vals, [Some(&1), None, Some(&1)]);
    c.get_ref_batch(&[&5, &2, &0], &mut vals);
    assert_eq!(vals, [None, Some(&2), Some(&0)]);

    let mut slices: [&[u32]; 2] = [&[], &[]];
    c.get_values_batch(&[2, 4], &mut slices);
    assert_eq!(slices, [&[0, 1, 2][..], &[][..]]);
    c.get_values_ref_batch(&[&0, &1], &mut slices);
    assert_eq!(slices, [&[0][..], &[0, 1][..]]);
}

#[test]
fn dyn_batches_accept_unsized_queries() {
    struct Words;
    impl SetContains<str> for Words {
        fn contains(&self, query: &str) -> bool {
            query == "a"
        }
    }
    impl BatchContains<str> for Words {}
    impl ValueRef<str> for Words {
        type Value = str;
        fn get_ref(&self, query: &str) -> Option<&str> {
            (query == "a").then_some("A")
        }
    }
    impl BatchValueRef<str> for Words {}

    let set: &dyn BatchContains<str> = &Words;
    let mut out = [false; 2];
    set.contains_ref_batch(&["a", "b"], &mut out);
    assert_eq!(out, [true, false]);
    let map: &dyn BatchValueRef<str, Value = str> = &Words;
    let mut vals = [None; 2];
    map.get_ref_batch(&["b", "a"], &mut vals);
    assert_eq!(vals, [None, Some("A")]);
}

#[test]
fn length_mismatch_panics_before_any_query_or_write() {
    for n in [0, 3] {
        let c = Counted::new(n);
        for out_len in [1_usize, 3] {
            let mut hits = [true; 3];
            let hits = &mut hits[..out_len];
            assert!(panics(|| c.contains_batch(&[0, 1], hits)));
            assert!(panics(|| c.contains_ref_batch(&[&0, &1], hits)));
            assert!(hits.iter().all(|&h| h));

            let sentinel = Some(&99);
            let mut vals = [sentinel; 3];
            let vals = &mut vals[..out_len];
            assert!(panics(|| c.get_batch(&[0, 1], vals)));
            assert!(panics(|| c.get_ref_batch(&[&0, &1], vals)));
            assert!(vals.iter().all(|v| *v == sentinel));

            let marker: &[u32] = &[7, 7];
            let mut slices = [marker; 3];
            let slices = &mut slices[..out_len];
            assert!(panics(|| c.get_values_batch(&[0, 1], slices)));
            assert!(panics(|| c.get_values_ref_batch(&[&0, &1], slices)));
            assert!(slices.iter().all(|s| core::ptr::eq(*s, marker)));
        }
        assert_eq!(c.calls.get(), 0, "no scalar evaluation on mismatch");
    }
}

#[test]
fn mismatch_message_names_method_and_lengths() {
    let c = Counted::new(1);
    let err = catch_unwind(AssertUnwindSafe(|| {
        c.get_values_batch(&[0, 1], &mut [&[][..]]);
    }))
    .unwrap_err();
    let msg = err.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(msg.contains("get_values_batch"), "{msg}");
    assert!(msg.contains("queries.len() is 2"), "{msg}");
    assert!(msg.contains("out.len() is 1"), "{msg}");
}
