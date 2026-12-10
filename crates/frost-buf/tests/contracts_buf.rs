//! Parameterized contract conformance suite for `frost-buf` (`InlineBuf` and
//! `InlineIntoIter`).
//!
//! Exercises read parity (`R`), double-ended exact-size fused owning iteration
//! plus partial-drop conservation (`I`), `Clone`/`Debug` value laws (`V`),
//! `Vec` transfer/reclaim cycles (`K`), move-only `!Clone` `try_push`
//! rejection recovery (`O`), single-arm `Clone`/`Drop` unwind safety (`P`),
//! and empty/exhausted `InlineIntoIter::first_mut()` boundary coverage.
#![forbid(unsafe_code)]

use frost_buf::InlineBuf;
use frost_test_support::contracts::{ContractScope, threshold_neighbors};
use frost_test_support::trackers::{
    DropTracked, DropTracker, Operation, PanicProbe, PanicSentinel,
};
use frost_test_support::{
    assert_frost_iter, assert_frost_read, assert_frost_reclaim, assert_frost_rejected,
    assert_frost_unwind, assert_frost_value,
};

#[derive(Debug)]
struct CloneTracked {
    id: usize,
    tracker: DropTracker,
    token: DropTracked<usize>,
}

impl CloneTracked {
    fn new(id: usize, tracker: &DropTracker) -> Self {
        Self {
            id,
            tracker: tracker.clone(),
            token: tracker.track(id),
        }
    }
}

impl Clone for CloneTracked {
    fn clone(&self) -> Self {
        Self::new(self.id, &self.tracker)
    }
}

fn check_read_cap<const N: usize>(scope_name: &str) {
    let scope = ContractScope::new(scope_name, "alloc");
    let mut sizes = threshold_neighbors(&[N]);
    sizes.retain(|&s| s <= N);
    let owned_fixtures: Vec<(String, Vec<u32>)> = sizes
        .iter()
        .map(|&len| {
            let data: Vec<u32> = (0..len)
                .map(|i| u32::try_from(i).expect("small size") * 13 + 1)
                .collect();
            (format!("cap{N}_len{len}"), data)
        })
        .collect();
    let fixtures: Vec<(&str, Vec<u32>)> = owned_fixtures
        .iter()
        .map(|(name, data)| (name.as_str(), data.clone()))
        .collect();

    assert_frost_read!(
        scope: scope,
        fixtures: &fixtures,
        build: |xs: &Vec<u32>| -> InlineBuf<u32, N> {
            let mut buf = InlineBuf::new();
            for &x in xs {
                assert_eq!(buf.try_push(x), Ok(()));
            }
            assert_eq!(buf.is_full(), xs.len() == N);
            buf
        },
        oracle: |xs: &Vec<u32>| xs.clone(),
        len: InlineBuf::len,
        trait_len: |b: &InlineBuf<u32, N>| b.as_slice().len(),
        is_empty: InlineBuf::is_empty,
        trait_is_empty: |b: &InlineBuf<u32, N>| b.as_slice().is_empty(),
        observe: |b: &InlineBuf<u32, N>| b.as_slice().to_vec(),
        normalize: |v| v,
    );
}

#[test]
fn inline_buf_read_contract() {
    check_read_cap::<0>("inline_buf_n0");
    check_read_cap::<1>("inline_buf_n1");
    check_read_cap::<2>("inline_buf_n2");
    check_read_cap::<3>("inline_buf_n3");
    check_read_cap::<17>("inline_buf_n17");
}

fn check_iter_cap<const N: usize>(scope_name: &str) {
    let scope = ContractScope::new(scope_name, "alloc");
    let mut sizes = threshold_neighbors(&[N]);
    sizes.retain(|&s| s <= N);

    for &len in &sizes {
        let model: Vec<u32> = (0..len)
            .map(|i| u32::try_from(i).expect("small size") * 7 + 3)
            .collect();
        let step = format!("cap{N}_len{len}");
        assert_frost_iter!(
            scope: scope.clone(),
            step: &step,
            model: &model,
            make_iter: || {
                let mut buf: InlineBuf<u32, N> = model.iter().copied().collect();
                let iter = buf.take_iter();
                assert!(buf.is_empty());
                assert_eq!(iter.as_slice(), model.as_slice());
                iter
            },
            flags: [back, exact, fused],
        );
    }

    assert_frost_iter!(
        scope: scope,
        sizes: &sizes,
        make_owned_iter: |n, tracker| {
            let mut buf: InlineBuf<DropTracked<usize>, N> =
                (0..n).map(|id| tracker.track(id)).collect();
            let iter = buf.take_iter();
            assert!(buf.is_empty());
            iter
        },
        flags: [owned_drop],
    );
}

#[test]
fn inline_buf_iter_and_first_mut_contract() {
    check_iter_cap::<0>("inline_iter_n0");
    check_iter_cap::<1>("inline_iter_n1");
    check_iter_cap::<2>("inline_iter_n2");
    check_iter_cap::<3>("inline_iter_n3");
    check_iter_cap::<17>("inline_iter_n17");

    // Empty and post-exhaustion `first_mut()` must return `None` without touching uninit slots.
    let mut empty_zero: InlineBuf<u32, 0> = InlineBuf::new();
    let mut empty_zero_iter = empty_zero.take_iter();
    assert_eq!(empty_zero_iter.first_mut(), None);
    assert_eq!(empty_zero_iter.next_back(), None);
    assert_eq!(empty_zero_iter.as_slice(), &[]);

    let mut empty_nonzero: InlineBuf<u32, 4> = InlineBuf::new();
    let mut empty_iter = empty_nonzero.take_iter();
    assert_eq!(empty_iter.first_mut(), None);
    assert_eq!(empty_iter.next(), None);
    assert_eq!(empty_iter.next_back(), None);

    // Non-empty `first_mut()` mutates only the current front element; once drained, returns `None`.
    let mut buf: InlineBuf<u32, 4> = [10, 20, 30].into_iter().collect();
    let mut iter = buf.take_iter();
    *iter.first_mut().expect("front exists") = 11;
    assert_eq!(iter.as_slice(), &[11, 20, 30]);
    assert_eq!(iter.next(), Some(11));
    assert_eq!(iter.next_back(), Some(30));
    *iter.first_mut().expect("middle exists") = 22;
    assert_eq!(iter.next(), Some(22));
    assert_eq!(iter.first_mut(), None);
    assert_eq!(iter.next(), None);
    assert_eq!(iter.next_back(), None);
}

#[test]
fn inline_buf_value_clone_and_debug_contract() {
    let scope = ContractScope::new("inline_buf_value", "alloc");
    let empty: InlineBuf<u32, 4> = InlineBuf::default();
    let filled: InlineBuf<u32, 4> = [10, 20, 30].into_iter().collect();

    assert_frost_value!(
        scope: scope.clone(),
        original: &filled,
        observe: |b: &InlineBuf<u32, 4>| b.as_slice().to_vec(),
        mutate_clone: Some(|b: &mut InlineBuf<u32, 4>| {
            b.as_mut_slice()[0] = 99;
            assert_eq!(b.pop(), Some(30));
            b.truncate(1);
        }),
        flags: [clone],
    );

    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty),
        nonempty: &filled,
        check_debug: |is_empty: bool, compact: &str, pretty: &str| {
            if is_empty {
                assert_eq!(compact, "[]");
                assert_eq!(pretty, "[]");
            } else {
                assert_eq!(compact, "[10, 20, 30]");
                assert!(pretty.contains("10") && pretty.contains("20") && pretty.contains("30"));
            }
        },
        flags: [debug],
    );

    let mut empty_for_iter: InlineBuf<u32, 4> = InlineBuf::new();
    let mut filled_for_iter: InlineBuf<u32, 4> = [10, 20, 30].into_iter().collect();
    let empty_iter = empty_for_iter.take_iter();
    let filled_iter = filled_for_iter.take_iter();
    assert_frost_value!(
        scope: scope,
        empty: Some(&empty_iter),
        nonempty: &filled_iter,
        check_debug: |is_empty: bool, compact: &str, pretty: &str| {
            assert!(compact.starts_with("InlineIntoIter("));
            assert!(pretty.starts_with("InlineIntoIter("));
            if is_empty {
                assert_eq!(compact, "InlineIntoIter([])");
            } else {
                assert_eq!(compact, "InlineIntoIter([10, 20, 30])");
            }
        },
        flags: [debug],
    );
}

#[test]
fn inline_buf_reclaim_take_into_vec_contract() {
    for &extra_cap in &[0_usize, 1, 17, 32] {
        for &len in &[0_usize, 1, 2, 3, 17] {
            let scope = ContractScope::new(format!("inline_reclaim_cap{extra_cap}"), "alloc");
            assert_frost_reclaim!(
                scope: scope,
                fresh: |tracker: &DropTracker| -> Vec<DropTracked<usize>> {
                    (0..len).map(|i| tracker.track(i)).collect()
                },
                seal: |raw: Vec<DropTracked<usize>>| -> InlineBuf<DropTracked<usize>, 17> {
                    raw.into_iter().collect()
                },
                reclaim: |mut sealed: InlineBuf<DropTracked<usize>, 17>| -> Vec<DropTracked<usize>> {
                    let v = sealed.take_into_vec(extra_cap);
                    assert!(sealed.is_empty());
                    assert!(v.capacity() >= extra_cap.max(len));
                    v
                },
                observe_raw: |raw: &Vec<DropTracked<usize>>| -> Vec<usize> {
                    raw.iter().map(|t| *t.value()).collect()
                },
                observe_sealed: |sealed: &InlineBuf<DropTracked<usize>, 17>| -> Vec<usize> {
                    sealed.as_slice().iter().map(|t| *t.value()).collect()
                },
                identity_raw: |_: &Vec<DropTracked<usize>>| None,
                identity_sealed: |_: &InlineBuf<DropTracked<usize>, 17>| None,
                expected_drops: len,
            );
        }
    }
}

#[test]
fn inline_buf_rejected_try_push_non_clone_contract() {
    type TrackedBuf3 = InlineBuf<DropTracked<usize>, 3>;

    // N = 0: first element is rejected intact with 0 drops.
    assert_frost_rejected!(
        scope: ContractScope::new("inline_buf_n0", "alloc"),
        step: "try_push_full_n0",
        fresh: |tracker: &DropTracker| {
            let item = tracker.track(99_usize);
            (item, vec![99_usize])
        },
        try_build: |item: DropTracked<usize>| -> Result<InlineBuf<DropTracked<usize>, 0>, DropTracked<usize>> {
            let mut buf: InlineBuf<DropTracked<usize>, 0> = InlineBuf::new();
            buf.try_push(item).map(|()| buf)
        },
        split_error: |returned: DropTracked<usize>| (*returned.value(), returned),
        expect_error: |rejected_val: &usize| assert_eq!(*rejected_val, 99),
        identities: |item: &DropTracked<usize>| vec![*item.value()],
        retry: |recovered: DropTracked<usize>, tracker: &DropTracker| {
            let mut larger: InlineBuf<DropTracked<usize>, 1> = InlineBuf::new();
            larger.try_push(recovered)?;
            assert_eq!(larger.len(), 1);
            assert_eq!(*larger.as_slice()[0].value(), 99);
            tracker.assert_counts(1, 0);
            Ok::<_, DropTracked<usize>>(larger)
        },
    );

    // N = 3: buffer holds 3 tracked owners, 4th try_push returns Err(4th) intact with 0 drops,
    // and after popping one element, retrying try_push succeeds and drops all 4 owners once.
    assert_frost_rejected!(
        scope: ContractScope::new("inline_buf_n3", "alloc"),
        step: "try_push_full_n3",
        fresh: |tracker: &DropTracker| {
            let mut buf: TrackedBuf3 = InlineBuf::new();
            for id in 0..3 {
                assert!(buf.try_push(tracker.track(id)).is_ok());
            }
            let extra = tracker.track(42_usize);
            ((buf, extra), vec![0_usize, 1, 2, 42])
        },
        try_build: |(mut buf, extra): (TrackedBuf3, DropTracked<usize>)|
            -> Result<TrackedBuf3, (TrackedBuf3, DropTracked<usize>)>
        {
            match buf.try_push(extra) {
                Ok(()) => Ok(buf),
                Err(returned) => Err((buf, returned)),
            }
        },
        split_error: |(buf, returned): (TrackedBuf3, DropTracked<usize>)| {
            ((buf.len(), *returned.value()), (buf, returned))
        },
        expect_error: |&(buf_len, rejected_val): &(usize, usize)| {
            assert_eq!(buf_len, 3);
            assert_eq!(rejected_val, 42);
        },
        identities: |(buf, extra): &(TrackedBuf3, DropTracked<usize>)| {
            let mut ids: Vec<usize> = buf.as_slice().iter().map(|t| *t.value()).collect();
            ids.push(*extra.value());
            ids
        },
        retry: |(mut buf, recovered): (TrackedBuf3, DropTracked<usize>),
                tracker: &DropTracker| {
            let popped = buf.pop().expect("pop frees one slot");
            assert_eq!(*popped.value(), 2);
            drop(popped);
            tracker.assert_counts(3, 1);
            buf.try_push(recovered)?;
            assert_eq!(
                buf.as_slice().iter().map(|t| *t.value()).collect::<Vec<_>>(),
                vec![0, 1, 42]
            );
            Ok::<_, DropTracked<usize>>(buf)
        },
    );
}

#[test]
fn inline_buf_unwind_clone_and_drop_contract() {
    let scope = ContractScope::new("inline_buf_unwind", "alloc");

    // Single-arm Clone unwind at call 1 and call 3 of a 4-element buffer.
    assert_frost_unwind!(
        scope: scope.clone(),
        step: "clone_panic",
        operation: Operation::Clone,
        trigger_calls: &[1, 3],
        fresh: |probe: &PanicProbe, tracker: &DropTracker| {
            let buf: InlineBuf<PanicSentinel<CloneTracked>, 4> = (0..4)
                .map(|id| probe.wrap(CloneTracked::new(id, tracker)))
                .collect();
            buf
        },
        act: |buf: &mut InlineBuf<PanicSentinel<CloneTracked>, 4>| {
            let cloned = buf.clone();
            assert_eq!(cloned.len(), 4);
            drop(cloned);
        },
        check_after: |buf: &InlineBuf<PanicSentinel<CloneTracked>, 4>, tracker: &DropTracker| {
            assert_eq!(buf.len(), 4);
            let ids: Vec<usize> = buf
                .as_slice()
                .iter()
                .map(|s| *s.value().token.value())
                .collect();
            assert_eq!(ids, vec![0, 1, 2, 3]);
            // Original 4 elements remain live; every partially cloned item already dropped.
            assert_eq!(tracker.live(), 4);
        },
    );

    // Single-arm Drop unwind during truncate(0): remaining prefix stays valid and drops cleanly.
    assert_frost_unwind!(
        scope: scope,
        step: "truncate_drop_panic",
        operation: Operation::Drop,
        trigger_calls: &[1, 2],
        fresh: |probe: &PanicProbe, tracker: &DropTracker| {
            let buf: InlineBuf<PanicSentinel<DropTracked<usize>>, 4> = (0..4)
                .map(|id| probe.wrap(tracker.track(id)))
                .collect();
            buf
        },
        act: |buf: &mut InlineBuf<PanicSentinel<DropTracked<usize>>, 4>| {
            buf.truncate(0);
        },
        check_after: |buf: &InlineBuf<PanicSentinel<DropTracked<usize>>, 4>,
                      tracker: &DropTracker| {
            // Every element popped before and including the panicking slot has been removed from
            // the prefix and dropped; surviving prefix elements match tracker.live().
            assert_eq!(buf.len(), tracker.live());
            let ids: Vec<usize> = buf
                .as_slice()
                .iter()
                .map(|s| *s.value().value())
                .collect();
            let expected: Vec<usize> = (0..buf.len()).collect();
            assert_eq!(ids, expected);
        },
    );
}
