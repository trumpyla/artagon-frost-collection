//! Parameterized contract conformance and semantic coverage suite for
//! `frost-core`.
//!
//! Covers:
//! - Core `[T; N]` and `[T]` frozen read/iter/value/reclaim contracts,
//! - `Frozen<B>` capability and batch forwarding (`BatchContains`,
//!   `BatchValueRef`, `BatchMultimapSliceRef`, `Cardinality`, `ValueElements`,
//!   `LookupValue`, `IndexedEntries`, `IndexOf`, `DequeRead`, `TwoSlices`,
//!   `PriorityRead`, `Hash`, `Default`, `FromIterator`, `IntoIterator`),
//! - `alloc` native backends (`Vec`, `Box<[T]>`, `VecDeque`, `LinkedList`,
//!   `BinaryHeap`, `BTreeMap`, `BTreeSet`) and `ExactLen` rejection recovery,
//! - `std` native backends (`HashMap`, `HashSet`) with deterministic and
//!   constant-collision hashers,
//! - `write` capability traits (`Push`, `TryPush`, `PushRejected`, `MapInsert`,
//!   `MapRemove`, `SetInsert`, `SetRemove`),
//! - `bimap` protocol (`BimapEngine`, `Pairs`, `BimapSet`, `BimapError`,
//!   `SidePlanError`, `SidePlanCause`, rejection recovery, union, `Ord`/`Hash`),
//! - `iter::{Keys, Values}` adapters and `__private::set_ops` sorted-slice
//!   kernels (`assert_frost_set_laws!`, `assert_frost_rep!`, `assert_frost_iter!`),
//! - Feature-gated `Frozen<B>` framework adapters (`serde-1`, `borsh-1`,
//!   `schemars-1`, `arbitrary-1`, `rayon-1`) and `domain` bridge.
#![forbid(unsafe_code)]
#![allow(
    clippy::too_many_lines,
    clippy::items_after_statements,
    clippy::mutable_key_type,
    reason = "comprehensive contract conformance tests use DropTracked keys with interior drop counters"
)]

use core::cell::Cell;
use core::ops::RangeBounds;
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use frost_core::__private::{frozen_new, sealed, set_ops};
use frost_core::iter::{Keys, Values};
use frost_core::read::{
    BatchContains, BatchMultimapSliceRef, BatchValueRef, Cardinality, ContiguousSlice, DequeRead,
    ElementType, Elements, Entries, IndexOf, IndexedEntries, Len, LookupRef, LookupValue, MapTypes,
    MultimapSliceRef, OrderedElements, OrderedEntries, PriorityRead, RangeElements, RangeEntries,
    SetContains, SetGet, TwoSlices, ValueElements, ValueRef,
};
use frost_core::write::{MapRemove, PushRejected, TryPush};
use frost_core::{Eligible, FreezeWith, Frozen, Retain, SealExt};
use frost_test_support::contracts::{ContractScope, TaggedKey, assert_inherent_trait_parity};
use frost_test_support::trackers::{Counter, DropTracked, DropTracker};
use frost_test_support::{
    assert_frost_batch, assert_frost_iter, assert_frost_read, assert_frost_reclaim,
    assert_frost_rejected, assert_frost_rep, assert_frost_set_laws, assert_frost_value,
};

#[cfg(feature = "alloc")]
use frost_core::{ExactLen, LengthMismatch, TryFreezeWith};

// ============================================================================
// Core-only tests: `[T; N]`, `[T]`, `Frozen` forwarding, `iter`, `set_ops`,
// and `write::PushRejected`.
// ============================================================================

#[test]
fn core_array_and_slice_frozen_contract() {
    let scope = ContractScope::new("frozen_array", "core");
    let slice: &[u32] = &[10, 20, 30];
    assert_eq!(<[u32] as ContiguousSlice>::as_slice(slice), &[10, 20, 30]);
    assert_eq!(<[u32] as Len>::len(slice), 3);
    assert!(!<[u32] as Len>::is_empty(slice));
    assert_eq!(
        <[u32] as Elements>::elements(slice)
            .copied()
            .collect::<Vec<_>>(),
        vec![10, 20, 30]
    );
    let empty_slice: &[u32] = &[];
    assert!(<[u32] as Len>::is_empty(empty_slice));

    let fixtures: [(&str, [u32; 3]); 2] = [("sorted", [1, 2, 3]), ("reversed", [9, 5, 1])];
    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |arr: &[u32; 3]| (*arr).freeze_with(Retain),
        oracle: |arr: &[u32; 3]| arr.to_vec(),
        len: Frozen::len,
        trait_len: <Frozen<[u32; 3]> as Len>::len,
        is_empty: Frozen::is_empty,
        trait_is_empty: <Frozen<[u32; 3]> as Len>::is_empty,
        observe: |f: &Frozen<[u32; 3]>| {
            let deref_slice: &[u32] = f;
            let as_ref_slice: &[u32] = f.as_ref();
            assert_eq!(deref_slice, f.as_array().as_slice());
            assert_eq!(as_ref_slice, f.as_array().as_slice());
            assert_eq!(<[u32; 3] as ContiguousSlice>::as_slice(f.as_array()), deref_slice);
            assert_eq!(
                <Frozen<[u32; 3]> as Elements>::elements(f)
                    .copied()
                    .collect::<Vec<_>>(),
                deref_slice
            );
            deref_slice.to_vec()
        },
        normalize: |v| v,
    );

    let empty_arr: Frozen<[u32; 0]> = Frozen::default();
    assert!(empty_arr.is_empty());
    assert_eq!(empty_arr.as_array(), &[0_u32; 0]);

    let f17: Frozen<[u32; 17]> = core::array::from_fn(|i| u32::try_from(i * 3).unwrap()).seal();
    let model17: Vec<u32> = (0..17_u32).map(|i| i * 3).collect();
    assert_frost_iter!(
        scope: scope.clone(),
        step: "array17_borrowed",
        model: &model17,
        make_iter: || (&f17).into_iter().copied(),
        flags: [back, exact, fused],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        step: "array17_owned",
        model: &model17,
        make_iter: || f17.clone().into_iter(),
        flags: [back, exact, fused],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        sizes: &[3_usize],
        make_owned_iter: |n, tracker| {
            assert_eq!(n, 3);
            let arr: [DropTracked<usize>; 3] = core::array::from_fn(|i| tracker.track(i));
            arr.seal().into_iter()
        },
        flags: [owned_drop],
    );

    let a = [1_u32, 2, 3].seal();
    let a_eq = [1_u32, 2, 3].freeze_with(Retain);
    let b = [1_u32, 2, 4].seal();
    let asc = [[0_u32, 0, 0].seal(), a.clone(), b.clone()];
    assert_frost_value!(
        scope: scope.clone(),
        a: &a,
        equal: &a_eq,
        different: &b,
        ascending: &asc,
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &a,
        observe: |f: &Frozen<[u32; 3]>| f.as_array().to_vec(),
        mutate_clone: None::<fn(&mut Frozen<[u32; 3]>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&[0_u32; 3].seal()),
        nonempty: &a,
        check_debug: |_is_empty, compact, pretty| {
            assert!(compact.starts_with("Frozen("));
            assert!(pretty.starts_with("Frozen("));
        },
        flags: [debug],
    );

    assert_frost_reclaim!(
        scope: scope,
        fresh: |tracker: &DropTracker| -> [DropTracked<usize>; 3] {
            core::array::from_fn(|i| tracker.track(i + 10))
        },
        seal: |raw: [DropTracked<usize>; 3]| raw.freeze_with(Retain),
        reclaim: Frozen::into_inner,
        observe_raw: |raw: &[DropTracked<usize>; 3]| raw.iter().map(|t| *t.value()).collect::<Vec<_>>(),
        observe_sealed: |s: &Frozen<[DropTracked<usize>; 3]>| {
            s.iter().map(|t| *t.value()).collect::<Vec<_>>()
        },
        identity_raw: |_: &[DropTracked<usize>; 3]| None,
        identity_sealed: |_: &Frozen<[DropTracked<usize>; 3]>| None,
        expected_drops: 3,
    );
}

/// Core-only audited backend implementing every capability forwarded by `Frozen<B>`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FullBackend {
    keys: [u32; 3],
    values: [u32; 3],
    multi: [[u32; 2]; 3],
    queries: Cell<usize>,
}

impl core::hash::Hash for FullBackend {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.keys.hash(state);
        self.values.hash(state);
    }
}

impl FullBackend {
    fn new() -> Self {
        Self {
            keys: [10, 20, 30],
            values: [100, 200, 300],
            multi: [[1, 2], [3, 4], [5, 6]],
            queries: Cell::new(0),
        }
    }

    fn bump(&self) {
        self.queries.set(self.queries.get() + 1);
    }

    fn pos(&self, q: u32) -> Option<usize> {
        self.bump();
        self.keys.iter().position(|&k| k == q)
    }
}

impl Default for FullBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl sealed::Eligible for FullBackend {}
impl Eligible for FullBackend {}

impl Len for FullBackend {
    fn len(&self) -> usize {
        self.keys.len()
    }
}

impl Cardinality for FullBackend {
    fn cardinality(&self) -> u64 {
        3
    }
}

impl ElementType for FullBackend {
    type Item = u32;
}

impl Elements for FullBackend {
    type Iter<'a> = core::slice::Iter<'a, u32>;
    fn elements(&self) -> Self::Iter<'_> {
        self.keys.iter()
    }
}

impl ValueElements for FullBackend {
    type Values<'a> = core::iter::Copied<core::slice::Iter<'a, u32>>;
    fn values(&self) -> Self::Values<'_> {
        self.keys.iter().copied()
    }
}

impl ValueRef<u32> for FullBackend {
    type Value = u32;
    fn get_ref(&self, query: &u32) -> Option<&u32> {
        self.pos(*query).map(|i| &self.values[i])
    }
}

impl LookupValue<u32> for FullBackend {
    type Value = u32;
    fn get_value(&self, query: &u32) -> Option<u32> {
        self.pos(*query).map(|i| self.values[i])
    }
}

impl MapTypes for FullBackend {
    type Key = u32;
    type Value = u32;
}

impl LookupRef<u32> for FullBackend {
    fn get_key_value(&self, query: &u32) -> Option<(&u32, &u32)> {
        self.pos(*query).map(|i| (&self.keys[i], &self.values[i]))
    }
}

impl Entries for FullBackend {
    type Iter<'a> = core::iter::Zip<core::slice::Iter<'a, u32>, core::slice::Iter<'a, u32>>;
    fn entries(&self) -> Self::Iter<'_> {
        self.keys.iter().zip(self.values.iter())
    }
}

impl OrderedEntries for FullBackend {
    fn first_key_value(&self) -> Option<(&u32, &u32)> {
        Some((&self.keys[0], &self.values[0]))
    }
    fn last_key_value(&self) -> Option<(&u32, &u32)> {
        Some((&self.keys[2], &self.values[2]))
    }
}

impl RangeEntries<u32> for FullBackend {
    type Range<'a> = core::iter::Zip<core::slice::Iter<'a, u32>, core::slice::Iter<'a, u32>>;
    fn range_entries<R: RangeBounds<u32>>(&self, range: R) -> Self::Range<'_> {
        let start = self.keys.partition_point(|k| match range.start_bound() {
            core::ops::Bound::Unbounded => false,
            core::ops::Bound::Included(lo) => k < lo,
            core::ops::Bound::Excluded(lo) => k <= lo,
        });
        let end = self.keys.partition_point(|k| match range.end_bound() {
            core::ops::Bound::Unbounded => true,
            core::ops::Bound::Included(hi) => k <= hi,
            core::ops::Bound::Excluded(hi) => k < hi,
        });
        let hi = end.max(start);
        self.keys[start..hi]
            .iter()
            .zip(self.values[start..hi].iter())
    }
}

impl SetContains<u32> for FullBackend {
    fn contains(&self, query: &u32) -> bool {
        self.pos(*query).is_some()
    }
}

impl SetGet<u32> for FullBackend {
    fn get(&self, query: &u32) -> Option<&u32> {
        self.pos(*query).map(|i| &self.keys[i])
    }
}

impl OrderedElements for FullBackend {
    fn first_element(&self) -> Option<&u32> {
        Some(&self.keys[0])
    }
    fn last_element(&self) -> Option<&u32> {
        Some(&self.keys[2])
    }
}

impl RangeElements<u32> for FullBackend {
    type Range<'a> = core::slice::Iter<'a, u32>;
    fn range_elements<R: RangeBounds<u32>>(&self, range: R) -> Self::Range<'_> {
        let start = self.keys.partition_point(|k| match range.start_bound() {
            core::ops::Bound::Unbounded => false,
            core::ops::Bound::Included(lo) => k < lo,
            core::ops::Bound::Excluded(lo) => k <= lo,
        });
        let end = self.keys.partition_point(|k| match range.end_bound() {
            core::ops::Bound::Unbounded => true,
            core::ops::Bound::Included(hi) => k <= hi,
            core::ops::Bound::Excluded(hi) => k < hi,
        });
        let hi = end.max(start);
        self.keys[start..hi].iter()
    }
}

impl DequeRead for FullBackend {
    fn front(&self) -> Option<&u32> {
        Some(&self.keys[0])
    }
    fn back(&self) -> Option<&u32> {
        Some(&self.keys[2])
    }
}

impl TwoSlices for FullBackend {
    fn as_slices(&self) -> (&[u32], &[u32]) {
        (&self.keys[..2], &self.keys[2..])
    }
}

impl PriorityRead for FullBackend {
    fn peek(&self) -> Option<&u32> {
        Some(&self.keys[2])
    }
}

impl IndexedEntries for FullBackend {
    fn get_index(&self, index: usize) -> Option<(&u32, &u32)> {
        self.keys.get(index).zip(self.values.get(index))
    }
}

impl IndexOf<u32> for FullBackend {
    fn get_index_of(&self, query: &u32) -> Option<usize> {
        self.pos(*query)
    }
}

impl BatchContains<u32> for FullBackend {}
impl BatchValueRef<u32> for FullBackend {}

impl MultimapSliceRef<u32> for FullBackend {
    type Value = u32;
    fn get_values(&self, query: &u32) -> &[u32] {
        self.pos(*query).map_or(&[], |i| &self.multi[i])
    }
}

impl BatchMultimapSliceRef<u32> for FullBackend {}

struct SharedCounted {
    inner: FullBackend,
    counter: Counter,
}

impl sealed::Eligible for SharedCounted {}
impl Eligible for SharedCounted {}

impl SetContains<u32> for SharedCounted {
    fn contains(&self, query: &u32) -> bool {
        self.counter.add(1);
        self.inner.contains(query)
    }
}

impl BatchContains<u32> for SharedCounted {}

impl ValueRef<u32> for SharedCounted {
    type Value = u32;
    fn get_ref(&self, query: &u32) -> Option<&u32> {
        self.counter.add(1);
        self.inner.get_ref(query)
    }
}

impl BatchValueRef<u32> for SharedCounted {}

impl MultimapSliceRef<u32> for SharedCounted {
    type Value = u32;
    fn get_values(&self, query: &u32) -> &[u32] {
        self.counter.add(1);
        self.inner.get_values(query)
    }
}

impl BatchMultimapSliceRef<u32> for SharedCounted {}

#[test]
fn core_frozen_capability_and_batch_forwarding_contract() {
    let scope = ContractScope::new("frozen_forwarding", "core");
    let frozen: Frozen<FullBackend> = Frozen::default();

    // Forwarded scalar, ordered, range, indexed, deque, and priority capabilities.
    assert_eq!(<Frozen<FullBackend> as Len>::len(&frozen), 3);
    assert!(!<Frozen<FullBackend> as Len>::is_empty(&frozen));
    assert_eq!(frozen.cardinality(), 3);
    assert_eq!(
        frozen.elements().copied().collect::<Vec<_>>(),
        vec![10, 20, 30]
    );
    assert_eq!(frozen.values().collect::<Vec<_>>(), vec![10, 20, 30]);
    assert_eq!(frozen.get_ref(&20), Some(&200));
    assert_eq!(frozen.get_ref(&99), None);
    assert_eq!(frozen.get_value(&30), Some(300));
    assert_eq!(frozen.get_value(&99), None);
    assert_eq!(LookupRef::get_key_value(&frozen, &10), Some((&10, &100)));
    assert_eq!(LookupRef::get(&frozen, &10), Some(&100));
    assert!(LookupRef::contains_key(&frozen, &10));
    assert!(!LookupRef::contains_key(&frozen, &15));
    // Also exercise default LookupRef::get and LookupRef::contains_key directly on FullBackend.
    let raw = FullBackend::new();
    assert_eq!(LookupRef::get(&raw, &20), Some(&200));
    assert!(LookupRef::contains_key(&raw, &20));
    assert!(!LookupRef::contains_key(&raw, &25));

    assert_eq!(
        frozen.entries().map(|(&k, &v)| (k, v)).collect::<Vec<_>>(),
        vec![(10, 100), (20, 200), (30, 300)]
    );
    assert_eq!(frozen.first_key_value(), Some((&10, &100)));
    assert_eq!(frozen.last_key_value(), Some((&30, &300)));
    assert_eq!(
        frozen
            .range_entries(10..=20)
            .map(|(&k, &v)| (k, v))
            .collect::<Vec<_>>(),
        vec![(10, 100), (20, 200)]
    );
    assert!(SetContains::contains(&frozen, &20));
    assert!(!SetContains::contains(&frozen, &21));
    assert_eq!(SetGet::get(&frozen, &30), Some(&30));
    assert_eq!(SetGet::get(&frozen, &31), None);
    assert_eq!(frozen.first_element(), Some(&10));
    assert_eq!(frozen.last_element(), Some(&30));
    assert_eq!(
        frozen.range_elements(15..=30).copied().collect::<Vec<_>>(),
        vec![20, 30]
    );
    assert_eq!(frozen.front(), Some(&10));
    assert_eq!(frozen.back(), Some(&30));
    assert_eq!(frozen.as_slices(), (&[10, 20][..], &[30][..]));
    assert_eq!(frozen.peek(), Some(&30));
    assert_eq!(
        <Frozen<FullBackend> as PriorityRead>::peek(&frozen),
        Some(&30)
    );
    assert_eq!(frozen.get_index(1), Some((&20, &200)));
    assert_eq!(frozen.get_index(9), None);
    assert_eq!(frozen.get_index_of(&30), Some(2));
    assert_eq!(frozen.get_index_of(&99), None);
    assert_eq!(frozen.get_values(&20), &[3, 4]);
    assert_eq!(frozen.get_values(&99), &[0_u32; 0]);

    // Batch queries: count_present, count_ref_present, and all 6 batch methods through Frozen<B>.
    let queries = [20_u32, 99, 10, 20, 30, 0];
    let qrefs: [&u32; 6] = [&20, &99, &10, &20, &30, &0];
    assert_eq!(frozen.count_present(&queries), 4);
    assert_eq!(frozen.count_ref_present(&qrefs), 4);

    let oracle_has = |q: u32| matches!(q, 10 | 20 | 30);
    let oracle_val = |q: u32| match q {
        10 => Some(100_u32),
        20 => Some(200_u32),
        30 => Some(300_u32),
        _ => None,
    };
    let oracle_multi = |q: u32| match q {
        10 => vec![1_u32, 2],
        20 => vec![3_u32, 4],
        30 => vec![5_u32, 6],
        _ => vec![],
    };

    let query_counter = Counter::default();
    let wrapped = frozen_new(SharedCounted {
        inner: FullBackend::new(),
        counter: query_counter.clone(),
    });

    assert_frost_batch!(
        scope: scope.clone(),
        method: "contains_batch",
        receiver: &wrapped,
        queries: &queries,
        scalar: |c: &Frozen<SharedCounted>, q: &u32| c.contains(q),
        batch: |c: &Frozen<SharedCounted>, qs: &[u32], out: &mut [bool]| c.contains_batch(qs, out),
        trait_batch: <Frozen<SharedCounted> as BatchContains<u32>>::contains_batch,
        oracle: |_idx, q: &u32| oracle_has(*q),
        fresh_slots: |n, pass| vec![pass != 0; n],
        snapshot_slot: |s: &bool| *s,
        project_out: |s: &bool| *s,
        query_count: || query_counter.get(),
    );

    assert_frost_batch!(
        scope: scope.clone(),
        method: "contains_ref_batch",
        receiver: &wrapped,
        queries: &qrefs,
        scalar: |c: &Frozen<SharedCounted>, q: &&u32| c.contains(q),
        batch: |c: &Frozen<SharedCounted>, qs: &[&u32], out: &mut [bool]| {
            c.contains_ref_batch(qs, out);
        },
        trait_batch: <Frozen<SharedCounted> as BatchContains<u32>>::contains_ref_batch,
        oracle: |_idx, q: &&u32| oracle_has(**q),
        fresh_slots: |n, pass| vec![pass != 0; n],
        snapshot_slot: |s: &bool| *s,
        project_out: |s: &bool| *s,
        query_count: || query_counter.get(),
    );

    let sentinel_a: u32 = 0xDEAD;
    let sentinel_b: u32 = 0xBEEF;
    #[allow(
        clippy::ref_option,
        clippy::ref_option_ref,
        reason = "batch runner passes &Slot"
    )]
    let snap_opt = |s: &Option<&u32>| s.map(|r| (core::ptr::from_ref(r).addr(), *r));
    #[allow(
        clippy::ref_option,
        clippy::ref_option_ref,
        reason = "batch runner passes &Slot"
    )]
    let proj_opt = |s: &Option<&u32>| s.copied();

    assert_frost_batch!(
        scope: scope.clone(),
        method: "get_batch",
        receiver: &(),
        queries: &queries,
        scalar: |(): &(), q: &u32| wrapped.get_ref(q).copied(),
        batch: |(): &(), qs: &[u32], out: &mut [Option<&u32>]| {
            wrapped.get_batch(qs, out);
        },
        trait_batch: |(): &(), qs: &[u32], out: &mut [Option<&u32>]| {
            <Frozen<SharedCounted> as BatchValueRef<u32>>::get_batch(&wrapped, qs, out);
        },
        oracle: |_idx, q: &u32| oracle_val(*q),
        fresh_slots: |n, pass| {
            let s = if pass == 0 {
                Some(&sentinel_a)
            } else {
                Some(&sentinel_b)
            };
            vec![s; n]
        },
        snapshot_slot: snap_opt,
        project_out: proj_opt,
        query_count: || query_counter.get(),
    );

    assert_frost_batch!(
        scope: scope.clone(),
        method: "get_ref_batch",
        receiver: &(),
        queries: &qrefs,
        scalar: |(): &(), q: &&u32| wrapped.get_ref(q).copied(),
        batch: |(): &(), qs: &[&u32], out: &mut [Option<&u32>]| {
            wrapped.get_ref_batch(qs, out);
        },
        trait_batch: |(): &(), qs: &[&u32], out: &mut [Option<&u32>]| {
            <Frozen<SharedCounted> as BatchValueRef<u32>>::get_ref_batch(&wrapped, qs, out);
        },
        oracle: |_idx, q: &&u32| oracle_val(**q),
        fresh_slots: |n, pass| {
            let s = if pass == 0 {
                Some(&sentinel_a)
            } else {
                Some(&sentinel_b)
            };
            vec![s; n]
        },
        snapshot_slot: snap_opt,
        project_out: proj_opt,
        query_count: || query_counter.get(),
    );

    let slice_a: &[u32] = &[77, 88];
    let slice_b: &[u32] = &[99];
    assert_frost_batch!(
        scope: scope.clone(),
        method: "get_values_batch",
        receiver: &(),
        queries: &queries,
        scalar: |(): &(), q: &u32| wrapped.get_values(q).to_vec(),
        batch: |(): &(), qs: &[u32], out: &mut [&[u32]]| {
            wrapped.get_values_batch(qs, out);
        },
        trait_batch: |(): &(), qs: &[u32], out: &mut [&[u32]]| {
            <Frozen<SharedCounted> as BatchMultimapSliceRef<u32>>::get_values_batch(
                &wrapped, qs, out,
            );
        },
        oracle: |_idx, q: &u32| oracle_multi(*q),
        fresh_slots: |n, pass| vec![if pass == 0 { slice_a } else { slice_b }; n],
        snapshot_slot: |s: &&[u32]| (s.as_ptr().addr(), s.len()),
        project_out: |s: &&[u32]| s.to_vec(),
        query_count: || query_counter.get(),
    );

    assert_frost_batch!(
        scope: scope,
        method: "get_values_ref_batch",
        receiver: &(),
        queries: &qrefs,
        scalar: |(): &(), q: &&u32| wrapped.get_values(q).to_vec(),
        batch: |(): &(), qs: &[&u32], out: &mut [&[u32]]| {
            wrapped.get_values_ref_batch(qs, out);
        },
        trait_batch: |(): &(), qs: &[&u32], out: &mut [&[u32]]| {
            <Frozen<SharedCounted> as BatchMultimapSliceRef<u32>>::get_values_ref_batch(
                &wrapped, qs, out,
            );
        },
        oracle: |_idx, q: &&u32| oracle_multi(**q),
        fresh_slots: |n, pass| vec![if pass == 0 { slice_a } else { slice_b }; n],
        snapshot_slot: |s: &&[u32]| (s.as_ptr().addr(), s.len()),
        project_out: |s: &&[u32]| s.to_vec(),
        query_count: || query_counter.get(),
    );
}

#[test]
fn core_iter_keys_and_values_adapters_contract() {
    let scope = ContractScope::new("core_iter_adapters", "core");
    for &n in &[0_usize, 1, 2, 3, 17] {
        let pairs: Vec<(u32, u32)> = (0..n)
            .map(|i| {
                let k = u32::try_from(i).unwrap();
                (k, k * 10 + 1)
            })
            .collect();
        let expected_keys: Vec<u32> = pairs.iter().map(|&(k, _)| k).collect();
        let expected_vals: Vec<u32> = pairs.iter().map(|&(_, v)| v).collect();

        let step_k = format!("keys_n{n}");
        assert_frost_iter!(
            scope: scope.clone(),
            step: &step_k,
            model: &expected_keys,
            make_iter: || Keys::new(pairs.iter().map(|(k, v)| (k, v))).copied(),
            flags: [back, exact, fused],
        );

        let step_v = format!("values_n{n}");
        assert_frost_iter!(
            scope: scope.clone(),
            step: &step_v,
            model: &expected_vals,
            make_iter: || Values::new(pairs.iter().map(|(k, v)| (k, v))).copied(),
            flags: [back, exact, fused],
        );

        let mut k_iter = Keys::new(pairs.iter().map(|(k, v)| (k, v)));
        let k_clone = k_iter.clone();
        assert_eq!(format!("{k_iter:?}"), "Keys { .. }");
        assert_eq!(k_clone.count(), n);
        assert_eq!(
            Keys::new(pairs.iter().map(|(k, v)| (k, v))).last().copied(),
            expected_keys.last().copied()
        );
        assert_eq!(k_iter.nth(2).copied(), expected_keys.get(2).copied());

        let mut v_iter = Values::new(pairs.iter().map(|(k, v)| (k, v)));
        let v_clone = v_iter.clone();
        assert_eq!(format!("{v_iter:?}"), "Values { .. }");
        assert_eq!(v_clone.count(), n);
        assert_eq!(
            Values::new(pairs.iter().map(|(k, v)| (k, v)))
                .last()
                .copied(),
            expected_vals.last().copied()
        );
        assert_eq!(v_iter.nth(2).copied(), expected_vals.get(2).copied());
    }
}

#[test]
fn core_set_ops_kernels_laws_iter_and_rep_contract() {
    let scope = ContractScope::new("core_set_ops", "core");
    let build_sorted = |xs: &[u64]| -> Vec<u64> {
        let s: BTreeSet<u64> = xs.iter().copied().collect();
        s.into_iter().collect()
    };

    assert_frost_set_laws!(
        scope: scope.clone(),
        universe: &[0, 1, 2, 3, 4],
        build: build_sorted,
        project: |s: &Vec<u64>| s.clone(),
        union: |a: &Vec<u64>, b: &Vec<u64>| set_ops::union(a, b).copied().collect(),
        intersection: |a: &Vec<u64>, b: &Vec<u64>| set_ops::intersection(a, b).copied().collect(),
        difference: |a: &Vec<u64>, b: &Vec<u64>| set_ops::difference(a, b).copied().collect(),
        symmetric_difference: |a: &Vec<u64>, b: &Vec<u64>| {
            set_ops::symmetric_difference(a, b).copied().collect()
        },
        union_count: |a: &Vec<u64>, b: &Vec<u64>| set_ops::union_len(a, b),
        intersection_count: |a: &Vec<u64>, b: &Vec<u64>| set_ops::intersection_len(a, b),
        difference_count: |a: &Vec<u64>, b: &Vec<u64>| set_ops::difference_len(a, b),
        symmetric_difference_count: |a: &Vec<u64>, b: &Vec<u64>| {
            set_ops::symmetric_difference_len(a, b)
        },
        is_subset: |a: &Vec<u64>, b: &Vec<u64>| set_ops::is_subset(a, b),
        is_superset: |a: &Vec<u64>, b: &Vec<u64>| set_ops::is_subset(b, a),
        is_disjoint: |a: &Vec<u64>, b: &Vec<u64>| set_ops::is_disjoint(a, b),
    );

    // Exercise Clone, Debug, count, fold, size_hint, FusedIterator on all 4 iterators
    // across balanced and highly skewed slices (triggering both merge and seek paths).
    let small: Vec<u64> = vec![1, 50, 99];
    let large: Vec<u64> = (0_u64..128).collect();
    for (label, left, right) in [
        ("empty", &[][..], &[][..]),
        ("skew_lr", small.as_slice(), large.as_slice()),
        ("skew_rl", large.as_slice(), small.as_slice()),
    ] {
        let u_model: Vec<u64> = set_ops::union(left, right).copied().collect();
        let i_model: Vec<u64> = set_ops::intersection(left, right).copied().collect();
        let d_model: Vec<u64> = set_ops::difference(left, right).copied().collect();
        let sd_model: Vec<u64> = set_ops::symmetric_difference(left, right)
            .copied()
            .collect();

        assert_frost_iter!(
            scope: scope.clone(),
            step: &format!("union_{label}"),
            model: &u_model,
            make_iter: || set_ops::union(left, right).copied(),
            flags: [fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: &format!("inter_{label}"),
            model: &i_model,
            make_iter: || set_ops::intersection(left, right).copied(),
            flags: [fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: &format!("diff_{label}"),
            model: &d_model,
            make_iter: || set_ops::difference(left, right).copied(),
            flags: [fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: &format!("sym_diff_{label}"),
            model: &sd_model,
            make_iter: || set_ops::symmetric_difference(left, right).copied(),
            flags: [fused],
        );

        let u_it = set_ops::union(left, right);
        assert!(format!("{u_it:?}").contains("SetUnion"));
        assert_eq!(u_it.clone().count(), u_model.len());

        let i_it = set_ops::intersection(left, right);
        assert!(format!("{i_it:?}").contains("SetIntersection"));
        assert_eq!(i_it.clone().count(), i_model.len());

        let d_it = set_ops::difference(left, right);
        assert!(format!("{d_it:?}").contains("SetDifference"));
        assert_eq!(d_it.clone().count(), d_model.len());

        let sd_it = set_ops::symmetric_difference(left, right);
        assert!(format!("{sd_it:?}").contains("SetSymmetricDifference"));
        assert_eq!(sd_it.clone().count(), sd_model.len());
    }

    // Representative retention (`[SET-REP]`): union and intersection keep LEFT representative
    // across both merge and skewed seek paths in both operand orders.
    let left_small: Vec<TaggedKey<u64, &'static str>> = vec![
        TaggedKey::new(2, "L"),
        TaggedKey::new(50, "L"),
        TaggedKey::new(100, "L"),
    ];
    let right_large: Vec<TaggedKey<u64, &'static str>> =
        (0_u64..120).map(|k| TaggedKey::new(k, "R")).collect();

    type TaggedSlice<'a> = &'a [TaggedKey<u64, &'static str>];
    type RepCase<'a> = (&'static str, (TaggedSlice<'a>, TaggedSlice<'a>, bool));

    let cases: [RepCase<'_>; 4] = [
        ("union_lr", (&left_small, &right_large, true)),
        ("union_rl", (&right_large, &left_small, true)),
        ("inter_lr", (&left_small, &right_large, false)),
        ("inter_rl", (&right_large, &left_small, false)),
    ];
    assert_frost_rep!(
        scope: scope,
        step: "set_ops_left_rep",
        cases: &cases,
        unique_classes: true,
        build: |(l, r, is_union): &(TaggedSlice<'_>, TaggedSlice<'_>, bool)| {
            if *is_union {
                set_ops::union(l, r).copied().collect::<Vec<_>>()
            } else {
                set_ops::intersection(l, r).copied().collect::<Vec<_>>()
            }
        },
        project_tags: |v: &Vec<TaggedKey<u64, &'static str>>| {
            v.iter().map(|t| (*t.key(), *t.tag())).collect()
        },
        expected_tags: |(l, r, is_union): &(TaggedSlice<'_>, TaggedSlice<'_>, bool)| {
            let mut map = std::collections::BTreeMap::<u64, &'static str>::new();
            if *is_union {
                for item in *l {
                    map.entry(*item.key()).or_insert(*item.tag());
                }
                for item in *r {
                    map.entry(*item.key()).or_insert(*item.tag());
                }
            } else {
                let r_keys: BTreeSet<u64> = r.iter().map(|t| *t.key()).collect();
                for item in *l {
                    if r_keys.contains(item.key()) {
                        map.entry(*item.key()).or_insert(*item.tag());
                    }
                }
            }
            map.into_iter().collect()
        },
        probe: |v: &Vec<TaggedKey<u64, &'static str>>, k: &u64| {
            v.iter().find(|t| t.key() == k).map(|t| *t.tag())
        },
    );
}

#[test]
fn core_write_push_rejected_and_map_remove_default_contract() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct CapErr;
    impl core::fmt::Display for CapErr {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.write_str("capacity reached")
        }
    }
    impl core::error::Error for CapErr {}

    // Opaque non-Debug payload proves PushRejected::Debug omits payload and prints error.
    struct Opaque(u32);
    let rej = PushRejected::new(Opaque(7), CapErr);
    assert_eq!(rej.value.0, 7);
    assert_eq!(format!("{rej:?}"), "PushRejected { error: CapErr, .. }");
    assert_eq!(format!("{rej}"), "push rejected: capacity reached");
    let src = core::error::Error::source(&rej).expect("source must borrow inner error");
    assert_eq!(src.to_string(), "capacity reached");

    let eq_a = PushRejected::new(1_u32, CapErr);
    let eq_b = eq_a.clone();
    assert_eq!(eq_a, eq_b);

    // Bounded TryPush container exercising move-only `!Clone` PushRejected recovery.
    #[derive(Debug)]
    struct OneSlot<T>(Option<T>);
    impl<T> TryPush for OneSlot<T> {
        type Item = T;
        type Error = CapErr;
        fn try_push(&mut self, value: T) -> Result<(), PushRejected<T, CapErr>> {
            if self.0.is_some() {
                Err(PushRejected::new(value, CapErr))
            } else {
                self.0 = Some(value);
                Ok(())
            }
        }
    }

    assert_frost_rejected!(
        scope: ContractScope::new("try_push_rejected", "core"),
        step: "one_slot_full",
        fresh: |tracker: &DropTracker| {
            let slot = OneSlot(Some(tracker.track(1_usize)));
            let extra = tracker.track(2_usize);
            ((slot, extra), vec![1_usize, 2])
        },
        try_build: |(mut slot, extra): (OneSlot<DropTracked<usize>>, DropTracked<usize>)| {
            match slot.try_push(extra) {
                Ok(()) => Ok(slot),
                Err(rej) => Err((rej.error, (slot, rej.value))),
            }
        },
        split_error: |pair| pair,
        expect_error: |err: &CapErr| assert_eq!(*err, CapErr),
        identities: |(slot, extra): &(OneSlot<DropTracked<usize>>, DropTracked<usize>)| {
            vec![*slot.0.as_ref().unwrap().value(), *extra.value()]
        },
        retry: |(mut slot, recovered): (OneSlot<DropTracked<usize>>, DropTracked<usize>),
                tracker: &DropTracker| {
            drop(slot.0.take());
            tracker.assert_counts(1, 1);
            slot.try_push(recovered).map(|()| slot)
        },
    );

    // Default MapRemove::remove delegates to remove_entry.
    struct SingleMap(Option<(u32, u32)>);
    impl MapTypes for SingleMap {
        type Key = u32;
        type Value = u32;
    }
    impl MapRemove<u32> for SingleMap {
        fn remove_entry(&mut self, query: &u32) -> Option<(u32, u32)> {
            if self.0.is_some_and(|(k, _)| k == *query) {
                self.0.take()
            } else {
                None
            }
        }
    }
    let mut sm = SingleMap(Some((5, 50)));
    assert_eq!(sm.remove(&9), None);
    assert_eq!(sm.remove(&5), Some(50));
    assert_eq!(sm.remove(&5), None);
}

#[test]
fn core_profile_projection_and_reverse_engine_bounds_contract() {
    use core::any::TypeId;
    use core::marker::PhantomData;
    use frost_core::__private::sealed;
    use frost_core::bimap::BimapSideInspect;
    use frost_core::profile::{
        BagProfile, BimapSideProfile, FrozenMapEngine, FrozenSetEngine, MapProfile,
        MultimapProfile, MutableBagProfile, MutableMapProfile, MutableMultimapProfile,
        MutableSetProfile, SeqProfile, SetProfile,
    };

    struct ProbeProfile;
    struct ProbeSet<K>(PhantomData<K>);
    struct ProbeMutSet<K>(PhantomData<K>);
    struct ProbeMap<K, V>(PhantomData<(K, V)>);
    struct ProbeMutMap<K, V>(PhantomData<(K, V)>);
    struct ProbeBag<K>(PhantomData<K>);
    struct ProbeMutBag<K>(PhantomData<K>);
    struct ProbeMultimap<K, V>(PhantomData<(K, V)>);
    struct ProbeSetMultimap<K, V>(PhantomData<(K, V)>);
    struct ProbeMutMultimap<K, V>(PhantomData<(K, V)>);
    struct ProbeMutSetMultimap<K, V>(PhantomData<(K, V)>);
    struct ProbeBimapSide<K>(PhantomData<K>);
    struct ProbeSeq<T>(PhantomData<T>);
    struct ProbeMutSeq<T>(PhantomData<T>);

    impl<K> sealed::BimapSideInspect for ProbeBimapSide<K> {}
    impl<K: 'static> BimapSideInspect for ProbeBimapSide<K> {
        type Key = K;
        type KeyView<'a>
            = &'a K
        where
            Self: 'a;
        fn side_len(&self) -> usize {
            0
        }
        fn key_view_at(&self, _index: usize) -> Self::KeyView<'_> {
            unreachable!("empty probe side")
        }
    }

    impl<K> sealed::SetProfile<K> for ProbeProfile {}
    impl<K> SetProfile<K> for ProbeProfile {
        type Frozen = ProbeSet<K>;
    }
    impl<K> sealed::MutableSetProfile<K> for ProbeProfile {}
    impl<K> MutableSetProfile<K> for ProbeProfile {
        type Mutable = ProbeMutSet<K>;
    }
    impl<K> sealed::MapProfile<K> for ProbeProfile {}
    impl<K> MapProfile<K> for ProbeProfile {
        type Frozen<V> = ProbeMap<K, V>;
    }
    impl<K> sealed::MutableMapProfile<K> for ProbeProfile {}
    impl<K> MutableMapProfile<K> for ProbeProfile {
        type Mutable<V> = ProbeMutMap<K, V>;
    }
    impl<K> sealed::BagProfile<K> for ProbeProfile {}
    impl<K> BagProfile<K> for ProbeProfile {
        type Frozen = ProbeBag<K>;
    }
    impl<K> sealed::MutableBagProfile<K> for ProbeProfile {}
    impl<K> MutableBagProfile<K> for ProbeProfile {
        type Mutable = ProbeMutBag<K>;
    }
    impl<K> sealed::MultimapProfile<K> for ProbeProfile {}
    impl<K> MultimapProfile<K> for ProbeProfile {
        type Frozen<V> = ProbeMultimap<K, V>;
        type FrozenSet<V> = ProbeSetMultimap<K, V>;
    }
    impl<K> sealed::MutableMultimapProfile<K> for ProbeProfile {}
    impl<K> MutableMultimapProfile<K> for ProbeProfile {
        type Mutable<V> = ProbeMutMultimap<K, V>;
        type MutableSet<V> = ProbeMutSetMultimap<K, V>;
    }
    impl<K: 'static> sealed::BimapSideProfile<K> for ProbeProfile {}
    impl<K: 'static> BimapSideProfile<K> for ProbeProfile {
        type Side = ProbeBimapSide<K>;
    }
    impl<T> sealed::SeqProfile<T> for ProbeProfile {}
    impl<T> SeqProfile<T> for ProbeProfile {
        type Frozen = ProbeSeq<T>;
        type Mutable = ProbeMutSeq<T>;
    }

    impl<K> FrozenSetEngine for ProbeSet<K> {
        type Key = K;
        type Profile = ProbeProfile;
    }
    impl<K, V> FrozenMapEngine for ProbeMap<K, V> {
        type Key = K;
        type Value = V;
        type Profile = ProbeProfile;
    }

    trait SameType<T> {}
    impl<T> SameType<T> for T {}

    fn assert_same<A, B>()
    where
        A: SameType<B>,
    {
    }

    // Injective reverse set-engine projection: `E: FrozenSetEngine` recovers
    // `<E::Profile as SetProfile<E::Key>>::Frozen == E` without extra bounds.
    fn check_set_engine_injective<E: FrozenSetEngine + 'static>() -> TypeId
    where
        E::Profile: 'static,
    {
        assert_same::<<E::Profile as SetProfile<E::Key>>::Frozen, E>();
        TypeId::of::<E::Profile>()
    }

    // Injective reverse map-engine projection + GAT value re-projection:
    // `E: FrozenMapEngine` recovers `Profile::Frozen<E::Value> == E` and can
    // project `Profile::Frozen<V2>` for any value type `V2` without extra bounds.
    fn check_map_engine_injective_and_gat<E: FrozenMapEngine + 'static, V2: 'static>() -> TypeId
    where
        <E::Profile as MapProfile<E::Key>>::Frozen<V2>: 'static,
    {
        assert_same::<<E::Profile as MapProfile<E::Key>>::Frozen<E::Value>, E>();
        TypeId::of::<<E::Profile as MapProfile<E::Key>>::Frozen<V2>>()
    }

    // Supertrait and projection relationships for every sealed profile family.
    fn check_mutable_set_extends_set<K: 'static, P: MutableSetProfile<K>>() -> (TypeId, TypeId)
    where
        P::Frozen: 'static,
        P::Mutable: 'static,
    {
        fn require_set<K, S: SetProfile<K>>() {}
        require_set::<K, P>();
        (TypeId::of::<P::Frozen>(), TypeId::of::<P::Mutable>())
    }

    fn check_mutable_map_extends_map<
        K: 'static,
        V1: 'static,
        V2: 'static,
        P: MutableMapProfile<K>,
    >() -> (TypeId, TypeId, TypeId)
    where
        P::Frozen<V1>: 'static,
        P::Frozen<V2>: 'static,
        P::Mutable<V1>: 'static,
    {
        fn require_map<K, M: MapProfile<K>>() {}
        require_map::<K, P>();
        (
            TypeId::of::<P::Frozen<V1>>(),
            TypeId::of::<P::Frozen<V2>>(),
            TypeId::of::<P::Mutable<V1>>(),
        )
    }

    fn check_mutable_bag_extends_bag<K: 'static, P: MutableBagProfile<K>>() -> (TypeId, TypeId)
    where
        P::Frozen: 'static,
        P::Mutable: 'static,
    {
        fn require_bag<K, B: BagProfile<K>>() {}
        require_bag::<K, P>();
        (TypeId::of::<P::Frozen>(), TypeId::of::<P::Mutable>())
    }

    fn check_mutable_multimap_extends_multimap<
        K: 'static,
        V: 'static,
        P: MutableMultimapProfile<K>,
    >() -> (TypeId, TypeId, TypeId, TypeId)
    where
        P::Frozen<V>: 'static,
        P::FrozenSet<V>: 'static,
        P::Mutable<V>: 'static,
        P::MutableSet<V>: 'static,
    {
        fn require_mm<K, M: MultimapProfile<K>>() {}
        require_mm::<K, P>();
        (
            TypeId::of::<P::Frozen<V>>(),
            TypeId::of::<P::FrozenSet<V>>(),
            TypeId::of::<P::Mutable<V>>(),
            TypeId::of::<P::MutableSet<V>>(),
        )
    }

    fn check_bimap_side_key_bound<K: 'static, P: BimapSideProfile<K>>() -> TypeId
    where
        P::Side: 'static,
    {
        fn require_inspect<K, S: BimapSideInspect<Key = K>>() {}
        require_inspect::<K, P::Side>();
        TypeId::of::<P::Side>()
    }

    fn check_seq_profile_projections<T: 'static, P: SeqProfile<T>>() -> (TypeId, TypeId)
    where
        P::Frozen: 'static,
        P::Mutable: 'static,
    {
        (TypeId::of::<P::Frozen>(), TypeId::of::<P::Mutable>())
    }

    assert_eq!(
        check_set_engine_injective::<ProbeSet<u8>>(),
        TypeId::of::<ProbeProfile>()
    );
    assert_eq!(
        check_map_engine_injective_and_gat::<ProbeMap<u8, u16>, u64>(),
        TypeId::of::<ProbeMap<u8, u64>>()
    );
    assert_eq!(
        check_mutable_set_extends_set::<u8, ProbeProfile>(),
        (
            TypeId::of::<ProbeSet<u8>>(),
            TypeId::of::<ProbeMutSet<u8>>()
        )
    );
    assert_eq!(
        check_mutable_map_extends_map::<u8, u16, u32, ProbeProfile>(),
        (
            TypeId::of::<ProbeMap<u8, u16>>(),
            TypeId::of::<ProbeMap<u8, u32>>(),
            TypeId::of::<ProbeMutMap<u8, u16>>(),
        )
    );
    assert_eq!(
        check_mutable_bag_extends_bag::<u8, ProbeProfile>(),
        (
            TypeId::of::<ProbeBag<u8>>(),
            TypeId::of::<ProbeMutBag<u8>>()
        )
    );
    assert_eq!(
        check_mutable_multimap_extends_multimap::<u8, u16, ProbeProfile>(),
        (
            TypeId::of::<ProbeMultimap<u8, u16>>(),
            TypeId::of::<ProbeSetMultimap<u8, u16>>(),
            TypeId::of::<ProbeMutMultimap<u8, u16>>(),
            TypeId::of::<ProbeMutSetMultimap<u8, u16>>(),
        )
    );
    assert_eq!(
        check_bimap_side_key_bound::<u8, ProbeProfile>(),
        TypeId::of::<ProbeBimapSide<u8>>()
    );
    assert_eq!(
        check_seq_profile_projections::<u8, ProbeProfile>(),
        (
            TypeId::of::<ProbeSeq<u8>>(),
            TypeId::of::<ProbeMutSeq<u8>>()
        )
    );
}

// ============================================================================
// `alloc` tests: BTreeMap, BTreeSet, Vec, Box<[T]>, VecDeque, LinkedList,
// BinaryHeap, write alloc impls, and BimapEngine protocol.
// ============================================================================

#[cfg(feature = "alloc")]
mod alloc_contracts {
    use super::*;
    use core::borrow::Borrow;
    use frost_core::bimap::{
        BimapEngine, BimapError, BimapSet, BimapSideBuild, BimapSideBuildUnion, BimapSideInspect,
        BorrowedBimapSide, DecodedValueBimapSide, EncodedSetSide, RefValueBimapSide, SidePlanCause,
        SidePlanError, SortedBimapSide,
    };
    use frost_core::write::{MapInsert, Push, SetInsert, SetRemove};
    use frost_test_support::assert_bimap_pair_conformance;
    use std::collections::{BTreeMap, BinaryHeap, LinkedList, VecDeque};

    #[test]
    fn core_btree_map_frozen_read_iter_value_reclaim_contract() {
        let scope = ContractScope::new("frozen_btree_map", "alloc");
        let fixtures: Vec<(&str, Vec<(String, u32)>)> = vec![
            ("empty", vec![]),
            ("single", vec![("a".into(), 1)]),
            ("pair", vec![("b".into(), 2), ("a".into(), 1)]),
            (
                "duplicates_last_wins",
                vec![("b".into(), 1), ("a".into(), 2), ("b".into(), 9)],
            ),
            (
                "n17",
                (0_u32..17)
                    .rev()
                    .map(|i| (format!("k{i:02}"), i * 10))
                    .collect(),
            ),
        ];

        assert_frost_read!(
            scope: scope.clone(),
            fixtures: &fixtures,
            build: |xs: &Vec<(String, u32)>| xs.iter().cloned().collect::<Frozen<BTreeMap<_, _>>>(),
            oracle: |xs: &Vec<(String, u32)>| {
                let m: BTreeMap<String, u32> = xs.iter().cloned().collect();
                m.into_iter().collect()
            },
            len: Frozen::len,
            trait_len: <Frozen<BTreeMap<String, u32>> as Len>::len,
            is_empty: Frozen::is_empty,
            trait_is_empty: <Frozen<BTreeMap<String, u32>> as Len>::is_empty,
            observe: |f: &Frozen<BTreeMap<String, u32>>| {
                let inh: Vec<(String, u32)> = f.iter().map(|(k, &v)| (k.clone(), v)).collect();
                let ufcs: Vec<(String, u32)> =
                    <Frozen<BTreeMap<String, u32>> as Entries>::entries(f)
                        .map(|(k, &v)| (k.clone(), v))
                        .collect();
                assert_inherent_trait_parity("btree_map", "entries", &inh, &ufcs);
                assert_eq!(
                    f.keys().cloned().collect::<Vec<_>>(),
                    inh.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
                );
                assert_eq!(
                    f.values().copied().collect::<Vec<_>>(),
                    inh.iter().map(|(_, v)| *v).collect::<Vec<_>>()
                );
                assert_inherent_trait_parity(
                    "btree_map",
                    "first_key_value",
                    &f.first_key_value(),
                    &<Frozen<BTreeMap<String, u32>> as OrderedEntries>::first_key_value(f),
                );
                assert_inherent_trait_parity(
                    "btree_map",
                    "last_key_value",
                    &f.last_key_value(),
                    &<Frozen<BTreeMap<String, u32>> as OrderedEntries>::last_key_value(f),
                );
                for (k, v) in &inh {
                    let q: &str = k.as_str();
                    assert_eq!(f.get(q), Some(v));
                    assert_eq!(<Frozen<BTreeMap<String, u32>> as LookupRef<str>>::get(f, q), Some(v));
                    assert_eq!(f.get_key_value(q), Some((k, v)));
                    assert_eq!(
                        <Frozen<BTreeMap<String, u32>> as LookupRef<str>>::get_key_value(f, q),
                        Some((k, v))
                    );
                    assert!(f.contains_key(q));
                    assert!(<Frozen<BTreeMap<String, u32>> as LookupRef<str>>::contains_key(f, q));
                    assert_eq!(&f[q], v);
                }
                assert_eq!(f.get("missing"), None);
                assert_eq!(f.get_key_value("missing"), None);
                assert!(!f.contains_key("missing"));
                inh
            },
            normalize: |v| v,
        );

        // Borrowed `range` and UFCS `range_entries`, plus missing-key `Index` panic.
        let mut raw = BTreeMap::new();
        for (k, v) in [("a", 1_u32), ("b", 2), ("c", 3), ("d", 4)] {
            raw.insert(k.to_owned(), v);
        }
        assert_eq!(
            <BTreeMap<String, u32> as OrderedEntries>::first_key_value(&raw),
            Some((&"a".to_owned(), &1))
        );
        assert_eq!(
            <BTreeMap<String, u32> as OrderedEntries>::last_key_value(&raw),
            Some((&"d".to_owned(), &4))
        );
        assert_eq!(
            <BTreeMap<String, u32> as RangeEntries<str>>::range_entries(
                &raw,
                (
                    core::ops::Bound::Included("b"),
                    core::ops::Bound::Excluded("d")
                )
            )
            .map(|(k, &v)| (k.as_str(), v))
            .collect::<Vec<_>>(),
            vec![("b", 2), ("c", 3)]
        );
        let frozen = raw.freeze_with(Retain);
        let range_model = vec![("b".to_owned(), 2_u32), ("c".to_owned(), 3)];
        assert_frost_iter!(
            scope: scope.clone(),
            step: "btree_map_range",
            model: &range_model,
            make_iter: || frozen
                .range::<str, _>((core::ops::Bound::Included("b"), core::ops::Bound::Excluded("d")))
                .map(|(k, &v)| (k.clone(), v)),
            flags: [back, fused],
        );
        assert_eq!(
            <Frozen<BTreeMap<String, u32>> as RangeEntries<str>>::range_entries(
                &frozen,
                (
                    core::ops::Bound::Included("b"),
                    core::ops::Bound::Excluded("d")
                )
            )
            .map(|(k, &v)| (k.clone(), v))
            .collect::<Vec<_>>(),
            range_model
        );
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _ = &frozen["absent"];
            }))
            .is_err()
        );

        let full_model: Vec<(String, u32)> = frozen.iter().map(|(k, &v)| (k.clone(), v)).collect();
        assert_frost_iter!(
            scope: scope.clone(),
            step: "btree_map_borrowed",
            model: &full_model,
            make_iter: || (&frozen).into_iter().map(|(k, &v)| (k.clone(), v)),
            flags: [back, exact, fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "btree_map_owned",
            model: &full_model,
            make_iter: || frozen.clone().into_iter(),
            flags: [back, exact, fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            sizes: &[0, 1, 2, 3, 17],
            make_owned_iter: |n, tracker| {
                let m: BTreeMap<usize, DropTracked<usize>> =
                    (0..n).map(|i| (i, tracker.track(i))).collect();
                m.seal().into_iter()
            },
            flags: [owned_drop],
        );

        let a: Frozen<BTreeMap<u32, u32>> = [(1, 10), (2, 20)].into_iter().collect();
        let a_eq: Frozen<BTreeMap<u32, u32>> = [(2, 20), (1, 10)].into_iter().collect();
        let diff: Frozen<BTreeMap<u32, u32>> = [(1, 10), (2, 21)].into_iter().collect();
        let empty: Frozen<BTreeMap<u32, u32>> = Frozen::default();
        let asc = [empty.clone(), a.clone(), diff.clone()];
        assert_frost_value!(
            scope: scope.clone(),
            a: &a,
            equal: &a_eq,
            different: &diff,
            ascending: &asc,
            flags: [eq, hash, ord],
        );
        assert_frost_value!(
            scope: scope.clone(),
            empty: Some(&empty),
            nonempty: &a,
            check_debug: |is_empty, compact, _| {
                if is_empty {
                    assert_eq!(compact, "Frozen({})");
                } else {
                    assert!(compact.starts_with("Frozen({"));
                }
            },
            flags: [debug],
        );
        assert_frost_reclaim!(
            scope: scope,
            fresh: |tracker: &DropTracker| -> BTreeMap<usize, DropTracked<usize>> {
                (0..5).map(|i| (i, tracker.track(i))).collect()
            },
            seal: |raw: BTreeMap<usize, DropTracked<usize>>| raw.freeze_with(Retain),
            reclaim: Frozen::into_inner,
            observe_raw: |raw: &BTreeMap<usize, DropTracked<usize>>| {
                raw.iter().map(|(&k, v)| (k, *v.value())).collect::<Vec<_>>()
            },
            observe_sealed: |s: &Frozen<BTreeMap<usize, DropTracked<usize>>>| {
                s.iter().map(|(&k, v)| (k, *v.value())).collect::<Vec<_>>()
            },
            identity_raw: |_: &BTreeMap<usize, DropTracked<usize>>| None,
            identity_sealed: |_: &Frozen<BTreeMap<usize, DropTracked<usize>>>| None,
            expected_drops: 5,
        );
    }

    #[test]
    fn core_btree_set_frozen_read_iter_value_reclaim_contract() {
        let scope = ContractScope::new("frozen_btree_set", "alloc");
        let fixtures: Vec<(&str, Vec<String>)> = vec![
            ("empty", vec![]),
            ("single", vec!["a".into()]),
            ("dups", vec!["b".into(), "a".into(), "b".into()]),
            (
                "n17",
                (0_u32..17).rev().map(|i| format!("s{i:02}")).collect(),
            ),
        ];

        assert_frost_read!(
            scope: scope.clone(),
            fixtures: &fixtures,
            build: |xs: &Vec<String>| xs.iter().cloned().collect::<Frozen<BTreeSet<String>>>(),
            oracle: |xs: &Vec<String>| {
                let s: BTreeSet<String> = xs.iter().cloned().collect();
                s.into_iter().collect()
            },
            len: Frozen::len,
            trait_len: <Frozen<BTreeSet<String>> as Len>::len,
            is_empty: Frozen::is_empty,
            trait_is_empty: <Frozen<BTreeSet<String>> as Len>::is_empty,
            observe: |f: &Frozen<BTreeSet<String>>| {
                let inh: Vec<String> = f.iter().cloned().collect();
                let ufcs: Vec<String> = <Frozen<BTreeSet<String>> as Elements>::elements(f)
                    .cloned()
                    .collect();
                assert_inherent_trait_parity("btree_set", "elements", &inh, &ufcs);
                assert_inherent_trait_parity(
                    "btree_set",
                    "first",
                    &f.first(),
                    &<Frozen<BTreeSet<String>> as OrderedElements>::first_element(f),
                );
                assert_inherent_trait_parity(
                    "btree_set",
                    "last",
                    &f.last(),
                    &<Frozen<BTreeSet<String>> as OrderedElements>::last_element(f),
                );
                for k in &inh {
                    let q: &str = k.as_str();
                    assert!(f.contains(q));
                    assert!(<Frozen<BTreeSet<String>> as SetContains<str>>::contains(f, q));
                    assert_eq!(f.get(q), Some(k));
                    assert_eq!(<Frozen<BTreeSet<String>> as SetGet<str>>::get(f, q), Some(k));
                }
                assert!(!f.contains("absent"));
                assert_eq!(f.get("absent"), None);
                inh
            },
            normalize: |v| v,
        );

        let raw: BTreeSet<String> = ["a", "b", "c", "d"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(<BTreeSet<String> as Len>::len(&raw), 4);
        assert_eq!(
            <BTreeSet<String> as SetGet<str>>::get(&raw, "b").map(String::as_str),
            Some("b")
        );
        assert_eq!(
            <BTreeSet<String> as OrderedElements>::first_element(&raw).map(String::as_str),
            Some("a")
        );
        assert_eq!(
            <BTreeSet<String> as OrderedElements>::last_element(&raw).map(String::as_str),
            Some("d")
        );
        assert_eq!(
            <BTreeSet<String> as RangeElements<str>>::range_elements(
                &raw,
                (
                    core::ops::Bound::Included("b"),
                    core::ops::Bound::Included("c")
                )
            )
            .map(String::as_str)
            .collect::<Vec<_>>(),
            vec!["b", "c"]
        );

        let frozen = raw.freeze_with(Retain);
        let range_model = vec!["b".to_owned(), "c".to_owned()];
        assert_frost_iter!(
            scope: scope.clone(),
            step: "btree_set_range",
            model: &range_model,
            make_iter: || frozen
                .range::<str, _>((core::ops::Bound::Included("b"), core::ops::Bound::Included("c")))
                .cloned(),
            flags: [back, fused],
        );
        assert_eq!(
            <Frozen<BTreeSet<String>> as RangeElements<str>>::range_elements(
                &frozen,
                (
                    core::ops::Bound::Included("b"),
                    core::ops::Bound::Included("c")
                )
            )
            .cloned()
            .collect::<Vec<_>>(),
            range_model
        );
        assert_frost_iter!(
            scope: scope.clone(),
            sizes: &[0, 1, 2, 3, 17],
            make_owned_iter: |n, tracker| {
                let s: BTreeSet<DropTracked<usize>> = (0..n).map(|i| tracker.track(i)).collect();
                s.seal().into_iter()
            },
            flags: [owned_drop],
        );

        let a: Frozen<BTreeSet<u32>> = [1, 2, 3].into_iter().collect();
        let a_eq: Frozen<BTreeSet<u32>> = [3, 1, 2].into_iter().collect();
        let diff: Frozen<BTreeSet<u32>> = [1, 2, 4].into_iter().collect();
        let empty: Frozen<BTreeSet<u32>> = Frozen::default();
        let asc = [empty.clone(), a.clone(), diff.clone()];
        assert_frost_value!(
            scope: scope.clone(),
            a: &a,
            equal: &a_eq,
            different: &diff,
            ascending: &asc,
            flags: [eq, hash, ord],
        );
        assert_frost_reclaim!(
            scope: scope,
            fresh: |tracker: &DropTracker| -> BTreeSet<DropTracked<usize>> {
                (0..5).map(|i| tracker.track(i)).collect()
            },
            seal: |raw: BTreeSet<DropTracked<usize>>| raw.freeze_with(Retain),
            reclaim: Frozen::into_inner,
            observe_raw: |raw: &BTreeSet<DropTracked<usize>>| {
                raw.iter().map(|t| *t.value()).collect::<Vec<_>>()
            },
            observe_sealed: |s: &Frozen<BTreeSet<DropTracked<usize>>>| {
                s.iter().map(|t| *t.value()).collect::<Vec<_>>()
            },
            identity_raw: |_: &BTreeSet<DropTracked<usize>>| None,
            identity_sealed: |_: &Frozen<BTreeSet<DropTracked<usize>>>| None,
            expected_drops: 5,
        );
    }

    #[test]
    fn core_seq_vec_box_deque_list_heap_frozen_contract() {
        let scope = ContractScope::new("frozen_alloc_seqs", "alloc");

        // 1. Frozen<Vec<T>> + capacity preservation + allocation pointer identity + ExactLen<N>.
        let mut v = Vec::with_capacity(32);
        v.extend([10_u32, 20, 30]);
        let ptr_before = v.as_ptr().addr();
        let fv = v.freeze_with(Retain);
        assert_eq!(fv.capacity(), 32);
        assert_eq!(fv.as_ptr().addr(), ptr_before);
        assert_eq!(&*fv, &[10, 20, 30]);
        assert_eq!(
            <Frozen<Vec<u32>> as Elements>::elements(&fv)
                .copied()
                .collect::<Vec<_>>(),
            vec![10, 20, 30]
        );

        assert_frost_reclaim!(
            scope: scope.clone(),
            fresh: |tracker: &DropTracker| -> Vec<DropTracked<usize>> {
                (0..6).map(|i| tracker.track(i)).collect()
            },
            seal: |raw: Vec<DropTracked<usize>>| raw.freeze_with(Retain),
            reclaim: Frozen::into_inner,
            observe_raw: |raw: &Vec<DropTracked<usize>>| raw.iter().map(|t| *t.value()).collect::<Vec<_>>(),
            observe_sealed: |s: &Frozen<Vec<DropTracked<usize>>>| s.iter().map(|t| *t.value()).collect::<Vec<_>>(),
            identity_raw: |raw: &Vec<DropTracked<usize>>| Some(raw.as_ptr().addr()),
            identity_sealed: |s: &Frozen<Vec<DropTracked<usize>>>| Some(s.as_ptr().addr()),
            expected_drops: 6,
        );

        let exact_ok: Frozen<[u32; 3]> = vec![1_u32, 2, 3].try_freeze_with(ExactLen::<3>).unwrap();
        assert_eq!(exact_ok.as_array(), &[1, 2, 3]);

        assert_frost_rejected!(
            scope: scope.clone(),
            step: "exact_len_mismatch",
            fresh: |tracker: &DropTracker| {
                let raw: Vec<DropTracked<usize>> = (0..4).map(|i| tracker.track(i)).collect();
                (raw, vec![0_usize, 1, 2, 3])
            },
            try_build: |raw: Vec<DropTracked<usize>>| raw.try_freeze_with(ExactLen::<3>),
            split_error: |rej: frost_core::Rejected<Vec<DropTracked<usize>>, LengthMismatch>| {
                let (input, err) = rej.into_parts();
                (err, input)
            },
            expect_error: |err: &LengthMismatch| {
                assert_eq!(err.expected, 3);
                assert_eq!(err.actual, 4);
            },
            identities: |raw: &Vec<DropTracked<usize>>| raw.iter().map(|t| *t.value()).collect(),
            retry: |mut recovered: Vec<DropTracked<usize>>, tracker: &DropTracker| {
                drop(recovered.pop());
                tracker.assert_counts(3, 1);
                let frozen_arr: Frozen<[DropTracked<usize>; 3]> =
                    recovered.try_freeze_with(ExactLen::<3>)?;
                assert_eq!(frozen_arr.len(), 3);
                Ok::<_, frost_core::Rejected<Vec<DropTracked<usize>>, LengthMismatch>>(frozen_arr)
            },
        );

        // 2. Frozen<Box<[T]>> with pointer identity.
        let b: Box<[u32]> = vec![7, 8, 9].into_boxed_slice();
        let b_ptr = b.as_ptr().addr();
        let fb = b.freeze_with(Retain);
        assert_eq!(fb.as_ptr().addr(), b_ptr);
        assert_eq!(&*fb, &[7, 8, 9]);
        assert_eq!(<Frozen<Box<[u32]>> as Len>::len(&fb), 3);
        assert_eq!(
            <Frozen<Box<[u32]>> as Elements>::elements(&fb)
                .copied()
                .collect::<Vec<_>>(),
            vec![7, 8, 9]
        );

        // 3. Frozen<VecDeque<T>> with wrapped ring (both head and tail slices non-empty).
        let mut dq = VecDeque::with_capacity(8);
        for x in 0_u32..6 {
            dq.push_back(x);
        }
        assert_eq!(dq.pop_front(), Some(0));
        assert_eq!(dq.pop_front(), Some(1));
        dq.push_back(6);
        dq.push_back(7);
        dq.push_back(8);
        let expected_dq: Vec<u32> = dq.iter().copied().collect();
        let fdq = dq.freeze_with(Retain);
        assert_eq!(fdq.len(), expected_dq.len());
        assert_eq!(fdq.front(), Some(&2));
        assert_eq!(fdq.back(), Some(&8));
        assert_eq!(<Frozen<VecDeque<u32>> as DequeRead>::front(&fdq), Some(&2));
        assert_eq!(<Frozen<VecDeque<u32>> as DequeRead>::back(&fdq), Some(&8));
        let (head, tail) = fdq.as_slices();
        assert_eq!(
            <Frozen<VecDeque<u32>> as TwoSlices>::as_slices(&fdq),
            (head, tail)
        );
        let mut combined = head.to_vec();
        combined.extend_from_slice(tail);
        assert_eq!(combined, expected_dq);
        assert_eq!(fdq.get(0), Some(&2));
        assert_eq!(fdq.get(99), None);
        assert_eq!(fdq[2], 4);
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _ = fdq[99];
            }))
            .is_err()
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "vecdeque_iter",
            model: &expected_dq,
            make_iter: || fdq.iter().copied(),
            flags: [back, exact, fused],
        );
        assert_eq!(
            <Frozen<VecDeque<u32>> as Elements>::elements(&fdq)
                .copied()
                .collect::<Vec<_>>(),
            expected_dq
        );

        // 4. Frozen<LinkedList<T>>.
        let ll: LinkedList<u32> = [10, 20, 30].into_iter().collect();
        let fll = ll.freeze_with(Retain);
        assert_eq!(fll.front(), Some(&10));
        assert_eq!(fll.back(), Some(&30));
        assert_eq!(
            <Frozen<LinkedList<u32>> as DequeRead>::front(&fll),
            Some(&10)
        );
        assert_eq!(
            <Frozen<LinkedList<u32>> as DequeRead>::back(&fll),
            Some(&30)
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "linked_list_iter",
            model: &[10_u32, 20, 30],
            make_iter: || fll.iter().copied(),
            flags: [back, exact, fused],
        );
        assert_eq!(
            <Frozen<LinkedList<u32>> as Elements>::elements(&fll)
                .copied()
                .collect::<Vec<_>>(),
            vec![10, 20, 30]
        );

        // 5. Frozen<BinaryHeap<T>>.
        let prio: BinaryHeap<u32> = [3, 1, 9, 4, 2].into_iter().collect();
        let fheap = prio.freeze_with(Retain);
        assert_eq!(fheap.peek(), Some(&9));
        assert_eq!(
            <Frozen<BinaryHeap<u32>> as PriorityRead>::peek(&fheap),
            Some(&9)
        );
        assert_eq!(fheap.as_slice().len(), 5);
        assert_eq!(
            <Frozen<BinaryHeap<u32>> as Elements>::elements(&fheap)
                .copied()
                .collect::<Vec<_>>(),
            fheap.as_slice()
        );
        assert_frost_iter!(
            scope: scope,
            step: "binary_heap_storage_iter",
            model: &[1_u32, 2, 3, 4, 9],
            make_iter: || fheap.iter().copied(),
            flags: [unordered, exact, fused],
        );
    }

    #[test]
    fn core_write_alloc_and_std_backends_contract() {
        let mut v = Vec::new();
        Push::push(&mut v, 1_u32);
        assert!(TryPush::try_push(&mut v, 2_u32).is_ok());
        assert_eq!(v, vec![1, 2]);

        let mut dq = VecDeque::new();
        Push::push(&mut dq, 1_u32);
        assert!(TryPush::try_push(&mut dq, 2_u32).is_ok());
        assert_eq!(dq.into_iter().collect::<Vec<_>>(), vec![1, 2]);

        let mut ll = LinkedList::new();
        Push::push(&mut ll, 7_u32);
        Push::push(&mut ll, 8_u32);
        assert_eq!(ll.into_iter().collect::<Vec<_>>(), vec![7, 8]);

        let mut bh = BinaryHeap::new();
        Push::push(&mut bh, 3_u32);
        Push::push(&mut bh, 9_u32);
        assert_eq!(bh.peek(), Some(&9));

        // BTreeMap MapInsert & MapRemove (including first-key / last-value representative check).
        let mut bm: BTreeMap<TaggedKey<u32, &'static str>, u32> = BTreeMap::new();
        assert_eq!(
            MapInsert::insert(&mut bm, TaggedKey::new(1, "first"), 10),
            None
        );
        assert_eq!(
            MapInsert::insert(&mut bm, TaggedKey::new(1, "second"), 20),
            Some(10)
        );
        let (stored_k, stored_v) =
            MapRemove::remove_entry(&mut bm, &TaggedKey::new(1, "query")).unwrap();
        assert_eq!(*stored_k.tag(), "first");
        assert_eq!(stored_v, 20);
        assert_eq!(
            MapInsert::insert(&mut bm, TaggedKey::new(2, "k2"), 30),
            None
        );
        assert_eq!(
            MapRemove::remove(&mut bm, &TaggedKey::new(2, "q")),
            Some(30)
        );

        // BTreeSet SetInsert & SetRemove.
        let mut bs: BTreeSet<TaggedKey<u32, &'static str>> = BTreeSet::new();
        assert!(SetInsert::insert(&mut bs, TaggedKey::new(5, "orig")));
        assert!(!SetInsert::insert(&mut bs, TaggedKey::new(5, "dup")));
        assert_eq!(*bs.get(&TaggedKey::new(5, "q")).unwrap().tag(), "orig");
        assert!(SetRemove::remove(&mut bs, &TaggedKey::new(5, "q")));
        assert!(!SetRemove::remove(&mut bs, &TaggedKey::new(5, "q")));

        #[cfg(feature = "std")]
        {
            use frost_test_support::contracts::DeterministicBuildHasher;
            use std::collections::{HashMap, HashSet};

            let mut hm: HashMap<TaggedKey<u32, &'static str>, u32, DeterministicBuildHasher> =
                HashMap::with_hasher(DeterministicBuildHasher::new(7));
            assert_eq!(
                MapInsert::insert(&mut hm, TaggedKey::new(1, "first"), 10),
                None
            );
            assert_eq!(
                MapInsert::insert(&mut hm, TaggedKey::new(1, "second"), 20),
                Some(10)
            );
            let (hk, hv) = MapRemove::remove_entry(&mut hm, &TaggedKey::new(1, "q")).unwrap();
            assert_eq!(*hk.tag(), "first");
            assert_eq!(hv, 20);

            let mut hs: HashSet<TaggedKey<u32, &'static str>, DeterministicBuildHasher> =
                HashSet::with_hasher(DeterministicBuildHasher::new(7));
            assert!(SetInsert::insert(&mut hs, TaggedKey::new(9, "orig")));
            assert!(!SetInsert::insert(&mut hs, TaggedKey::new(9, "dup")));
            assert_eq!(*hs.get(&TaggedKey::new(9, "q")).unwrap().tag(), "orig");
            assert!(SetRemove::remove(&mut hs, &TaggedKey::new(9, "q")));
            assert!(!SetRemove::remove(&mut hs, &TaggedKey::new(9, "q")));
        }
    }

    // Minimal sorted reference bimap side for testing BimapEngine + BimapSet + Pairs + errors.
    #[derive(Clone, Debug)]
    struct OrdSide<K> {
        keys: Vec<K>,
        order: Vec<usize>,
    }

    impl<K> sealed::BimapSideInspect for OrdSide<K> {}
    impl<K> BimapSideInspect for OrdSide<K> {
        type Key = K;
        type KeyView<'a>
            = &'a K
        where
            Self: 'a;
        fn key_view_at(&self, pair: usize) -> &K {
            &self.keys[pair]
        }
        fn side_len(&self) -> usize {
            self.keys.len()
        }
    }
    impl<K: Ord> sealed::BorrowedBimapSide<K> for OrdSide<K> {}
    impl<K: Ord> BorrowedBimapSide<K> for OrdSide<K> {
        fn pair_of(&self, query: &K) -> Option<usize> {
            self.keys.iter().position(|k| k == query)
        }
    }
    impl<K> sealed::RefValueBimapSide for OrdSide<K> {}
    impl<K> RefValueBimapSide for OrdSide<K> {
        fn key_at(&self, pair: usize) -> &K {
            &self.keys[pair]
        }
        fn pair_in_order(&self, index: usize) -> usize {
            self.order[index]
        }
    }
    impl<K> SortedBimapSide for OrdSide<K> {
        fn sorted_pair(&self, rank: usize) -> usize {
            self.order[rank]
        }
    }
    impl<K: Clone> sealed::DecodedValueBimapSide for OrdSide<K> {}
    impl<K: Clone> DecodedValueBimapSide for OrdSide<K> {
        fn decoded_key_at(&self, pair: usize) -> K {
            self.keys[pair].clone()
        }
    }
    impl<K> sealed::EncodedSetSide for OrdSide<K> {}
    impl<K> EncodedSetSide for OrdSide<K> {
        type Set<'a>
            = BimapSet<'a, Self>
        where
            Self: 'a;
        fn key_set(&self) -> Self::Set<'_> {
            frost_core::bimap::__private::key_set(self)
        }
    }
    impl<K: Ord> sealed::BimapSideBuild<K> for OrdSide<K> {}
    impl<K: Ord> BimapSideBuild<K> for OrdSide<K> {
        type Config = ();
        type Plan = Vec<usize>;
        fn plan_from_keys<I>(
            (): &(),
            items: &[I],
            key: impl Fn(&I) -> &K,
        ) -> Result<Vec<usize>, SidePlanError> {
            for (second, item) in items.iter().enumerate() {
                if let Some(first) = items[..second].iter().position(|x| key(x) == key(item)) {
                    return Err(SidePlanError::Duplicate { first, second });
                }
            }
            let mut order: Vec<usize> = (0..items.len()).collect();
            order.sort_by(|&a, &b| key(&items[a]).cmp(key(&items[b])));
            Ok(order)
        }
        fn commit(order: Vec<usize>, keys: Vec<K>) -> Self {
            Self { keys, order }
        }
    }
    impl<K: Ord> sealed::BimapSideBuildUnion<K> for OrdSide<K> {}
    impl<K: Ord> BimapSideBuildUnion<K> for OrdSide<K> {
        fn plan_union<V: Borrow<K>>(&self, items: &[V]) -> Result<Vec<usize>, SidePlanError> {
            Self::plan_from_keys(&(), items, Borrow::borrow)
        }
        fn into_keys(self) -> impl Iterator<Item = K> {
            self.keys.into_iter()
        }
    }

    type OrdBimap<L, R> = BimapEngine<OrdSide<L>, OrdSide<R>>;

    #[test]
    fn core_bimap_protocol_errors_iter_and_sets_contract() {
        let scope = ContractScope::new("core_bimap", "alloc");

        // 1. Display / Debug / Error formatting for EVERY SidePlanCause, SidePlanError, BimapError variant.
        let causes = [
            (SidePlanCause::Codec, "key encoding failed"),
            (SidePlanCause::Capacity, "capacity limit exceeded"),
            (SidePlanCause::Domain, "key outside the supported domain"),
        ];
        for (cause, want) in causes {
            assert_eq!(cause.to_string(), want);
        }
        assert_eq!(
            SidePlanError::Duplicate {
                first: 1,
                second: 4
            }
            .to_string(),
            "input positions 1 and 4 hold equivalent keys"
        );
        assert_eq!(
            SidePlanError::Invalid {
                index: 2,
                cause: SidePlanCause::Domain
            }
            .to_string(),
            "key at input position 2 was rejected (key outside the supported domain)"
        );
        assert_eq!(
            SidePlanError::Capacity.to_string(),
            "the bimap side cannot represent these keys"
        );

        let all_bimap_errs = [
            BimapError::LeftConflict {
                first: 0,
                second: 2,
            },
            BimapError::RightConflict {
                first: 1,
                second: 3,
            },
            BimapError::BothConflict {
                left: (0, 2),
                right: (1, 3),
            },
            BimapError::LeftInvalid {
                index: 4,
                cause: SidePlanCause::Codec,
            },
            BimapError::RightInvalid {
                index: 5,
                cause: SidePlanCause::Capacity,
            },
            BimapError::LeftCapacity,
            BimapError::RightCapacity,
            BimapError::Capacity,
        ];
        let msgs: BTreeSet<String> = all_bimap_errs.iter().map(ToString::to_string).collect();
        assert_eq!(
            msgs.len(),
            all_bimap_errs.len(),
            "every BimapError variant must have distinct Display"
        );
        assert_eq!(
            BimapError::from_witnesses(Some((0, 1)), None),
            Some(BimapError::LeftConflict {
                first: 0,
                second: 1
            })
        );
        assert_eq!(
            BimapError::from_witnesses(None, Some((2, 3))),
            Some(BimapError::RightConflict {
                first: 2,
                second: 3
            })
        );
        assert_eq!(
            BimapError::from_witnesses(Some((0, 1)), Some((2, 3))),
            Some(BimapError::BothConflict {
                left: (0, 1),
                right: (2, 3)
            })
        );
        assert_eq!(BimapError::from_witnesses(None, None), None);

        // 2. Bimap pair conformance (existing macro J).
        assert_bimap_pair_conformance!(
            [(10_u32, 'a'), (20, 'b'), (30, 'c')],
            |pairs: Vec<(u32, char)>| OrdBimap::try_from_pairs(pairs).unwrap(),
            |m: &OrdBimap<u32, char>, l: u32| m.get_by_left(&l).copied(),
            |m: &OrdBimap<u32, char>, r: char| m.get_by_right(&r).copied(),
        );

        // 3. Pairs iterator (Debug, Clone mid-consumption, DoubleEnded, ExactSize, Fused, IntoIterator)
        //    + Len trait + BimapSet (Copy, Clone, len, is_empty, contains, SetContains, Len, iter, Debug).
        let bm =
            OrdBimap::try_from_pairs(vec![(3_u32, 'c'), (1, 'a'), (4, 'd'), (2, 'b')]).unwrap();
        assert_eq!(<OrdBimap<u32, char> as Len>::len(&bm), 4);
        assert!(!<OrdBimap<u32, char> as Len>::is_empty(&bm));

        let expected_pairs = vec![(3_u32, 'c'), (1, 'a'), (4, 'd'), (2, 'b')];
        assert_frost_iter!(
            scope: scope.clone(),
            step: "bimap_pairs",
            model: &expected_pairs,
            make_iter: || bm.iter().map(|(&l, &r)| (l, r)),
            flags: [back, exact, fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            step: "bimap_ref_into_iter",
            model: &expected_pairs,
            make_iter: || (&bm).into_iter().map(|(&l, &r)| (l, r)),
            flags: [back, exact, fused],
        );
        let mut p_it = bm.pairs();
        assert_eq!(format!("{p_it:?}"), "Pairs { remaining: 4, .. }");
        assert_eq!(p_it.next(), Some((&3, &'c')));
        assert_eq!(p_it.next_back(), Some((&2, &'b')));
        let p_cloned = p_it.clone();
        assert_eq!(format!("{p_it:?}"), "Pairs { remaining: 2, .. }");
        assert_eq!(p_it.collect::<Vec<_>>(), vec![(&1, &'a'), (&4, &'d')]);
        assert_eq!(p_cloned.collect::<Vec<_>>(), vec![(&1, &'a'), (&4, &'d')]);

        let ls = bm.left_set();
        #[allow(
            clippy::clone_on_copy,
            reason = "explicitly exercises Clone impl for BimapSet"
        )]
        let ls_copy = ls.clone();
        assert_eq!(ls.len(), 4);
        assert_eq!(<BimapSet<'_, OrdSide<u32>> as Len>::len(&ls), 4);
        assert!(!ls.is_empty());
        assert!(ls.contains(&3) && !ls.contains(&9));
        assert!(<BimapSet<'_, OrdSide<u32>> as SetContains<u32>>::contains(
            &ls_copy, &1
        ));
        assert_eq!(format!("{ls:?}"), "{1, 2, 3, 4}");
        assert_frost_iter!(
            scope: scope.clone(),
            step: "bimap_left_set",
            model: &[1_u32, 2, 3, 4],
            make_iter: || ls.iter().copied(),
            flags: [back, exact, fused],
        );
        let rs = bm.right_set();
        assert_eq!(
            rs.iter().copied().collect::<Vec<_>>(),
            vec!['a', 'b', 'c', 'd']
        );

        let empty_bm = OrdBimap::<u32, char>::try_from_pairs(vec![]).unwrap();
        assert!(empty_bm.left_set().is_empty());
        assert_eq!(format!("{:?}", empty_bm.left_set()), "{}");

        // 4. Value traits (Eq, Hash, Ord, PartialOrd, Clone, Debug) across insertion permutations.
        let a = OrdBimap::try_from_pairs(vec![(2_u32, 'b'), (1, 'a')]).unwrap();
        let a_eq = OrdBimap::try_from_pairs(vec![(1_u32, 'a'), (2, 'b')]).unwrap();
        let diff = OrdBimap::try_from_pairs(vec![(1_u32, 'a'), (2, 'c')]).unwrap();
        let asc = [empty_bm.clone(), a.clone(), diff.clone()];
        assert_frost_value!(
            scope: scope.clone(),
            a: &a,
            equal: &a_eq,
            different: &diff,
            ascending: &asc,
            flags: [eq, hash, ord],
        );
        assert_frost_value!(
            scope: scope.clone(),
            original: &a,
            observe: |m: &OrdBimap<u32, char>| m.sorted_pair_views().map(|(&l, &r)| (l, r)).collect::<Vec<_>>(),
            mutate_clone: None::<fn(&mut OrdBimap<u32, char>)>,
            flags: [clone],
        );
        assert_frost_value!(
            scope: scope.clone(),
            empty: Some(&empty_bm),
            nonempty: &a,
            check_debug: |is_empty, compact, _| {
                if is_empty {
                    assert_eq!(compact, "{}");
                } else {
                    assert!(compact.contains("1: 'a'") && compact.contains("2: 'b'"));
                }
            },
            flags: [debug],
        );

        // 5. Move-only `!Clone` rejection recovery (`O`) on conflicting pairs and conflicting union.
        assert_frost_rejected!(
            scope: scope.clone(),
            step: "bimap_conflict_non_clone",
            fresh: |tracker: &DropTracker| {
                let pairs = vec![
                    (tracker.track(1_u32), tracker.track(10_u32)),
                    (tracker.track(2_u32), tracker.track(20_u32)),
                    (tracker.track(1_u32), tracker.track(30_u32)),
                ];
                (pairs, vec![(1, 10), (2, 20), (1, 30)])
            },
            try_build: |pairs: Vec<(DropTracked<u32>, DropTracked<u32>)>| {
                OrdBimap::try_from_pairs(pairs)
            },
            split_error: |rej| {
                let (input, err) = rej.into_parts();
                (err, input)
            },
            expect_error: |err: &BimapError| {
                assert_eq!(*err, BimapError::LeftConflict { first: 0, second: 2 });
            },
            identities: |pairs: &Vec<(DropTracked<u32>, DropTracked<u32>)>| {
                pairs.iter().map(|(l, r)| (*l.value(), *r.value())).collect()
            },
            retry: |mut recovered: Vec<(DropTracked<u32>, DropTracked<u32>)>,
                    tracker: &DropTracker| {
                drop(recovered.pop());
                tracker.assert_counts(4, 2);
                let built = OrdBimap::try_from_pairs(recovered)?;
                assert_eq!(built.len(), 2);
                Ok::<_, frost_core::Rejected<_, BimapError>>(built)
            },
        );

        // 6. `__private::from_sides` / `into_sides` round-trip and mismatched length panic.
        let (l_side, r_side) = frost_core::bimap::__private::into_sides(a.clone());
        let rebuilt = frost_core::bimap::__private::from_sides(l_side, r_side);
        assert_eq!(rebuilt, a);
        let (l_empty, _) = frost_core::bimap::__private::into_sides(empty_bm);
        let (_, r_nonempty) = frost_core::bimap::__private::into_sides(a);
        assert!(
            catch_unwind(AssertUnwindSafe(move || {
                let _ = frost_core::bimap::__private::from_sides(l_empty, r_nonempty);
            }))
            .is_err()
        );
    }
}

// ============================================================================
// `std` tests: `HashMap` / `HashSet` frozen backends.
// ============================================================================

#[cfg(feature = "std")]
mod std_contracts {
    use super::*;
    use frost_test_support::contracts::{ConstantBuildHasher, DeterministicBuildHasher};
    use std::collections::{BTreeMap, HashMap, HashSet};

    #[test]
    fn core_hash_map_frozen_read_iter_value_reclaim_contract() {
        let scope = ContractScope::new("frozen_hash_map", "std");
        let hasher = DeterministicBuildHasher::new(0x1234_5678);
        let fixtures: Vec<(&str, Vec<(String, u32)>)> = vec![
            ("empty", vec![]),
            ("single", vec![("a".into(), 1)]),
            (
                "dups",
                vec![("a".into(), 1), ("b".into(), 2), ("a".into(), 9)],
            ),
            (
                "n17",
                (0_u32..17).map(|i| (format!("k{i:02}"), i * 5)).collect(),
            ),
        ];

        assert_frost_read!(
            scope: scope.clone(),
            fixtures: &fixtures,
            build: |xs: &Vec<(String, u32)>| {
                let mut m = HashMap::with_capacity_and_hasher(xs.len() + 8, hasher);
                for (k, v) in xs {
                    m.insert(k.clone(), *v);
                }
                m.freeze_with(Retain)
            },
            oracle: |xs: &Vec<(String, u32)>| {
                let m: BTreeMap<String, u32> = xs.iter().cloned().collect();
                m.into_iter().collect()
            },
            len: Frozen::len,
            trait_len: <Frozen<HashMap<String, u32, DeterministicBuildHasher>> as Len>::len,
            is_empty: Frozen::is_empty,
            trait_is_empty: <Frozen<HashMap<String, u32, DeterministicBuildHasher>> as Len>::is_empty,
            observe: |f: &Frozen<HashMap<String, u32, DeterministicBuildHasher>>| {
                assert_eq!(*f.hasher(), hasher);
                assert!(f.capacity() >= f.len());
                let mut inh: Vec<(String, u32)> = f.iter().map(|(k, &v)| (k.clone(), v)).collect();
                inh.sort();
                let mut ufcs: Vec<(String, u32)> =
                    <Frozen<HashMap<String, u32, DeterministicBuildHasher>> as Entries>::entries(f)
                        .map(|(k, &v)| (k.clone(), v))
                        .collect();
                ufcs.sort();
                assert_inherent_trait_parity("hash_map", "entries", &inh, &ufcs);
                let mut ks: Vec<String> = f.keys().cloned().collect();
                ks.sort();
                assert_eq!(ks, inh.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>());
                let mut vs: Vec<u32> = f.values().copied().collect();
                vs.sort_unstable();
                let mut want_vs: Vec<u32> = inh.iter().map(|(_, v)| *v).collect();
                want_vs.sort_unstable();
                assert_eq!(vs, want_vs);
                for (k, v) in &inh {
                    let q: &str = k.as_str();
                    assert_eq!(f.get(q), Some(v));
                    assert_eq!(
                        <Frozen<HashMap<String, u32, DeterministicBuildHasher>> as LookupRef<str>>::get(f, q),
                        Some(v)
                    );
                    assert_eq!(f.get_key_value(q), Some((k, v)));
                    assert_eq!(
                        <Frozen<HashMap<String, u32, DeterministicBuildHasher>> as LookupRef<str>>::get_key_value(f, q),
                        Some((k, v))
                    );
                    assert!(f.contains_key(q));
                    assert!(
                        <Frozen<HashMap<String, u32, DeterministicBuildHasher>> as LookupRef<str>>::contains_key(f, q)
                    );
                    assert_eq!(&f[q], v);
                }
                assert_eq!(f.get("missing"), None);
                assert_eq!(f.get_key_value("missing"), None);
                assert!(!f.contains_key("missing"));
                inh
            },
            normalize: |mut v| {
                v.sort();
                v
            },
        );

        // Collision-heavy ConstantBuildHasher + missing-key Index panic + direct trait calls on HashMap.
        let mut raw = HashMap::with_hasher(ConstantBuildHasher::new(42));
        raw.insert("alpha".to_owned(), 1_u32);
        raw.insert("beta".to_owned(), 2);
        raw.insert("gamma".to_owned(), 3);
        assert_eq!(
            <HashMap<String, u32, ConstantBuildHasher> as LookupRef<str>>::get(&raw, "beta"),
            Some(&2)
        );
        assert!(<HashMap<String, u32, ConstantBuildHasher> as LookupRef<
            str,
        >>::contains_key(&raw, "gamma"));
        let frozen = raw.freeze_with(Retain);
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _ = &frozen["absent"];
            }))
            .is_err()
        );

        let expected = vec![
            ("alpha".to_owned(), 1_u32),
            ("beta".to_owned(), 2),
            ("gamma".to_owned(), 3),
        ];
        assert_frost_iter!(
            scope: scope.clone(),
            step: "hash_map_borrowed",
            model: &expected,
            make_iter: || (&frozen).into_iter().map(|(k, &v)| (k.clone(), v)),
            flags: [unordered, exact, fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            sizes: &[0, 1, 2, 3, 17],
            make_owned_iter: |n, tracker| {
                let mut m = HashMap::with_hasher(DeterministicBuildHasher::new(9));
                for i in 0..n {
                    m.insert(i, tracker.track(i));
                }
                m.seal().into_iter()
            },
            flags: [owned_drop],
        );

        let a: Frozen<HashMap<u32, u32>> = [(1, 10), (2, 20)].into_iter().collect();
        let a_eq: Frozen<HashMap<u32, u32>> = [(2, 20), (1, 10)].into_iter().collect();
        let diff: Frozen<HashMap<u32, u32>> = [(1, 10), (2, 21)].into_iter().collect();
        assert_frost_value!(
            scope: scope.clone(),
            a: &a,
            equal: &a_eq,
            different: &diff,
            flags: [eq],
        );

        assert_frost_reclaim!(
            scope: scope,
            fresh: |tracker: &DropTracker| -> HashMap<usize, DropTracked<usize>, DeterministicBuildHasher> {
                let mut m = HashMap::with_hasher(hasher);
                for i in 0..5 {
                    m.insert(i, tracker.track(i));
                }
                m
            },
            seal: |raw: HashMap<usize, DropTracked<usize>, DeterministicBuildHasher>| raw.freeze_with(Retain),
            reclaim: Frozen::into_inner,
            observe_raw: |raw: &HashMap<usize, DropTracked<usize>, DeterministicBuildHasher>| {
                let mut v: Vec<_> = raw.iter().map(|(&k, t)| (k, *t.value())).collect();
                v.sort_unstable();
                v
            },
            observe_sealed: |s: &Frozen<HashMap<usize, DropTracked<usize>, DeterministicBuildHasher>>| {
                let mut v: Vec<_> = s.iter().map(|(&k, t)| (k, *t.value())).collect();
                v.sort_unstable();
                v
            },
            identity_raw: |_: &HashMap<usize, DropTracked<usize>, DeterministicBuildHasher>| None,
            identity_sealed: |_: &Frozen<HashMap<usize, DropTracked<usize>, DeterministicBuildHasher>>| None,
            expected_drops: 5,
        );
    }

    #[test]
    fn core_hash_set_frozen_read_iter_value_reclaim_contract() {
        let scope = ContractScope::new("frozen_hash_set", "std");
        let hasher = DeterministicBuildHasher::new(0xABCD);
        let fixtures: Vec<(&str, Vec<String>)> = vec![
            ("empty", vec![]),
            ("single", vec!["x".into()]),
            ("dups", vec!["y".into(), "x".into(), "y".into()]),
            ("n17", (0_u32..17).map(|i| format!("h{i:02}")).collect()),
        ];

        assert_frost_read!(
            scope: scope.clone(),
            fixtures: &fixtures,
            build: |xs: &Vec<String>| {
                let mut s = HashSet::with_hasher(hasher);
                for x in xs {
                    s.insert(x.clone());
                }
                s.freeze_with(Retain)
            },
            oracle: |xs: &Vec<String>| {
                let s: BTreeSet<String> = xs.iter().cloned().collect();
                s.into_iter().collect()
            },
            len: Frozen::len,
            trait_len: <Frozen<HashSet<String, DeterministicBuildHasher>> as Len>::len,
            is_empty: Frozen::is_empty,
            trait_is_empty: <Frozen<HashSet<String, DeterministicBuildHasher>> as Len>::is_empty,
            observe: |f: &Frozen<HashSet<String, DeterministicBuildHasher>>| {
                let mut inh: Vec<String> = f.iter().cloned().collect();
                inh.sort();
                let mut ufcs: Vec<String> =
                    <Frozen<HashSet<String, DeterministicBuildHasher>> as Elements>::elements(f)
                        .cloned()
                        .collect();
                ufcs.sort();
                assert_inherent_trait_parity("hash_set", "elements", &inh, &ufcs);
                for k in &inh {
                    let q: &str = k.as_str();
                    assert!(f.contains(q));
                    assert!(<Frozen<HashSet<String, DeterministicBuildHasher>> as SetContains<str>>::contains(f, q));
                    assert_eq!(f.get(q), Some(k));
                    assert_eq!(<Frozen<HashSet<String, DeterministicBuildHasher>> as SetGet<str>>::get(f, q), Some(k));
                }
                assert!(!f.contains("absent"));
                assert_eq!(f.get("absent"), None);
                inh
            },
            normalize: |mut v| {
                v.sort();
                v
            },
        );

        // Direct trait calls on HashSet + TaggedKey representative check on Frozen<HashSet>.
        let mut raw = HashSet::with_hasher(ConstantBuildHasher::new(7));
        raw.insert(TaggedKey::new(1_u32, "first"));
        raw.insert(TaggedKey::new(1_u32, "second"));
        raw.insert(TaggedKey::new(2_u32, "two"));
        assert_eq!(<HashSet<_, _> as Len>::len(&raw), 2);
        assert!(<HashSet<_, _> as SetContains<_>>::contains(
            &raw,
            &TaggedKey::new(1, "q")
        ));
        assert_eq!(
            *<HashSet<_, _> as SetGet<_>>::get(&raw, &TaggedKey::new(1, "q"))
                .unwrap()
                .tag(),
            "first"
        );
        assert_eq!(<HashSet<_, _> as Elements>::elements(&raw).count(), 2);
        let frozen = raw.freeze_with(Retain);
        assert_eq!(*frozen.get(&TaggedKey::new(1, "q")).unwrap().tag(), "first");

        let f_u32: Frozen<HashSet<u32>> = [1, 2, 3].into_iter().collect();
        assert_frost_iter!(
            scope: scope.clone(),
            step: "hash_set_borrowed",
            model: &[1_u32, 2, 3],
            make_iter: || (&f_u32).into_iter().copied(),
            flags: [unordered, exact, fused],
        );
        assert_frost_iter!(
            scope: scope.clone(),
            sizes: &[0, 1, 2, 3, 17],
            make_owned_iter: |n, tracker| {
                let mut s = HashSet::with_hasher(hasher);
                for i in 0..n {
                    s.insert(tracker.track(i));
                }
                s.seal().into_iter()
            },
            flags: [owned_drop],
        );

        let a: Frozen<HashSet<u32>> = [1, 2].into_iter().collect();
        let a_eq: Frozen<HashSet<u32>> = [2, 1].into_iter().collect();
        let diff: Frozen<HashSet<u32>> = [1, 3].into_iter().collect();
        assert_frost_value!(
            scope: scope.clone(),
            a: &a,
            equal: &a_eq,
            different: &diff,
            flags: [eq],
        );
        assert_frost_reclaim!(
            scope: scope,
            fresh: |tracker: &DropTracker| -> HashSet<DropTracked<usize>, DeterministicBuildHasher> {
                let mut s = HashSet::with_hasher(hasher);
                for i in 0..5 {
                    s.insert(tracker.track(i));
                }
                s
            },
            seal: |raw: HashSet<DropTracked<usize>, DeterministicBuildHasher>| raw.freeze_with(Retain),
            reclaim: Frozen::into_inner,
            observe_raw: |raw: &HashSet<DropTracked<usize>, DeterministicBuildHasher>| {
                let mut v: Vec<_> = raw.iter().map(|t| *t.value()).collect();
                v.sort_unstable();
                v
            },
            observe_sealed: |s: &Frozen<HashSet<DropTracked<usize>, DeterministicBuildHasher>>| {
                let mut v: Vec<_> = s.iter().map(|t| *t.value()).collect();
                v.sort_unstable();
                v
            },
            identity_raw: |_: &HashSet<DropTracked<usize>, DeterministicBuildHasher>| None,
            identity_sealed: |_: &Frozen<HashSet<DropTracked<usize>, DeterministicBuildHasher>>| None,
            expected_drops: 5,
        );
    }
}

// ============================================================================
// Feature-gated framework adapters (`arbitrary-1`, `rayon-1`, `schemars-1`,
// `borsh-1`, `serde-1`) and `domain` bridge.
// ============================================================================

#[cfg(feature = "arbitrary-1")]
#[test]
fn core_adapter_arbitrary_contract() {
    use arbitrary::{Arbitrary, Unstructured};
    use frost_test_support::assert_frost_adapter;

    let scope = ContractScope::new("frozen_arbitrary", "arbitrary-1");
    assert_eq!(
        <Frozen<Vec<u8>> as Arbitrary>::size_hint(0),
        <Vec<u8> as Arbitrary>::size_hint(0)
    );
    assert_eq!(
        <Frozen<[u32; 4]> as Arbitrary>::size_hint(2),
        <[u32; 4] as Arbitrary>::size_hint(2)
    );

    #[derive(Debug, PartialEq, Eq)]
    struct NeedFourBytes([u8; 4]);
    impl<'a> Arbitrary<'a> for NeedFourBytes {
        fn arbitrary(u: &mut Unstructured<'a>) -> arbitrary::Result<Self> {
            let slice = u.bytes(4)?;
            Ok(Self(slice.try_into().unwrap()))
        }
    }

    let valid: [(&str, &[u8]); 3] = [
        ("empty", &[]),
        ("small", &[1, 2, 3, 4, 5, 6, 7, 8]),
        (
            "long",
            &[9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 11, 22, 33, 44, 55, 66],
        ),
    ];
    let malformed: [(&str, &[u8]); 2] = [("empty_short", &[]), ("two_bytes_short", &[1, 2])];

    assert_frost_adapter!(
        scope: scope,
        step: "arbitrary_vec",
        valid_fixtures: &valid,
        malformed_inputs: &malformed,
        adapt: |bytes: &&[u8]| {
            let mut u1 = Unstructured::new(bytes);
            let a = Frozen::<Vec<u8>>::arbitrary(&mut u1).unwrap();
            let b = Frozen::<Vec<u8>>::arbitrary_take_rest(Unstructured::new(bytes)).unwrap();
            (a, b)
        },
        operation: |(a, b): &(Frozen<Vec<u8>>, Frozen<Vec<u8>>)| (a.to_vec(), b.to_vec()),
        model: |bytes: &&[u8]| {
            let mut u1 = Unstructured::new(bytes);
            let a = Vec::<u8>::arbitrary(&mut u1).unwrap();
            let b = Vec::<u8>::arbitrary_take_rest(Unstructured::new(bytes)).unwrap();
            (a, b)
        },
        decode_malformed: |bytes: &&[u8]| {
            let mut u = Unstructured::new(bytes);
            Frozen::<[NeedFourBytes; 1]>::arbitrary(&mut u)
        },
    );
}

#[cfg(feature = "rayon-1")]
#[test]
fn core_adapter_rayon_contract() {
    use frost_test_support::assert_frost_adapter;
    use rayon::iter::{FromParallelIterator, IntoParallelIterator, ParallelIterator};

    let scope = ContractScope::new("frozen_rayon", "rayon-1");
    let valid: Vec<(&str, Vec<u32>)> = vec![
        ("empty", vec![]),
        ("single", vec![42]),
        ("n17", (0_u32..17).collect()),
        ("n128", (0_u32..128).map(|i| i * 3 + 1).collect()),
    ];
    let malformed: [(&str, ()); 0] = [];

    assert_frost_adapter!(
        scope: scope,
        step: "rayon_vec",
        valid_fixtures: &valid,
        malformed_inputs: &malformed,
        adapt: |xs: &Vec<u32>| Frozen::<Vec<u32>>::from_par_iter(xs.clone().into_par_iter()),
        operation: |f: &Frozen<Vec<u32>>| {
            let borrowed: Vec<u32> = f.into_par_iter().copied().collect();
            let owned: Vec<u32> = f.clone().into_par_iter().collect();
            assert_eq!(borrowed, owned);
            owned
        },
        model: |xs: &Vec<u32>| xs.clone(),
        decode_malformed: |(): &()| -> Result<(), ()> { Err(()) },
    );
}

#[cfg(feature = "schemars-1")]
#[test]
fn core_adapter_schemars_contract() {
    use frost_test_support::assert_frost_adapter;
    use schemars::{JsonSchema, SchemaGenerator};
    use std::collections::BTreeMap;

    let scope = ContractScope::new("frozen_schemars", "schemars-1");
    let valid: [(&str, u8); 2] = [("vec_u32", 0), ("btree_map", 1)];
    let malformed: [(&str, ()); 0] = [];

    assert_frost_adapter!(
        scope: scope,
        step: "schemars_parity",
        valid_fixtures: &valid,
        malformed_inputs: &malformed,
        adapt: |kind: &u8| *kind,
        operation: |kind: &u8| {
            let mut generator = SchemaGenerator::default();
            if *kind == 0 {
                (
                    <Frozen<Vec<u32>> as JsonSchema>::inline_schema(),
                    <Frozen<Vec<u32>> as JsonSchema>::schema_name().into_owned(),
                    <Frozen<Vec<u32>> as JsonSchema>::schema_id().into_owned(),
                    <Frozen<Vec<u32>> as JsonSchema>::json_schema(&mut generator),
                )
            } else {
                (
                    <Frozen<BTreeMap<String, u32>> as JsonSchema>::inline_schema(),
                    <Frozen<BTreeMap<String, u32>> as JsonSchema>::schema_name().into_owned(),
                    <Frozen<BTreeMap<String, u32>> as JsonSchema>::schema_id().into_owned(),
                    <Frozen<BTreeMap<String, u32>> as JsonSchema>::json_schema(&mut generator),
                )
            }
        },
        model: |kind: &u8| {
            let mut generator = SchemaGenerator::default();
            if *kind == 0 {
                (
                    <Vec<u32> as JsonSchema>::inline_schema(),
                    <Vec<u32> as JsonSchema>::schema_name().into_owned(),
                    <Vec<u32> as JsonSchema>::schema_id().into_owned(),
                    <Vec<u32> as JsonSchema>::json_schema(&mut generator),
                )
            } else {
                (
                    <BTreeMap<String, u32> as JsonSchema>::inline_schema(),
                    <BTreeMap<String, u32> as JsonSchema>::schema_name().into_owned(),
                    <BTreeMap<String, u32> as JsonSchema>::schema_id().into_owned(),
                    <BTreeMap<String, u32> as JsonSchema>::json_schema(&mut generator),
                )
            }
        },
        decode_malformed: |(): &()| -> Result<(), ()> { Err(()) },
    );
}

#[cfg(feature = "borsh-1")]
#[test]
fn core_adapter_borsh_contract() {
    use frost_test_support::assert_frost_adapter;
    use std::collections::BTreeMap;

    let scope = ContractScope::new("frozen_borsh", "borsh-1");
    let valid: Vec<(&str, Vec<u32>)> = vec![
        ("empty", vec![]),
        ("single", vec![7]),
        ("n17", (0_u32..17).collect()),
    ];
    let malformed: [(&str, &[u8]); 2] =
        [("empty_eof", &[]), ("truncated_len", &[5, 0, 0, 0, 1, 2])];

    assert_frost_adapter!(
        scope: scope,
        step: "borsh_vec",
        valid_fixtures: &valid,
        malformed_inputs: &malformed,
        adapt: |xs: &Vec<u32>| xs.clone().seal(),
        operation: |f: &Frozen<Vec<u32>>| {
            let bytes = borsh::to_vec(f).unwrap();
            let decoded: Frozen<Vec<u32>> = borsh::from_slice(&bytes).unwrap();
            assert_eq!(&decoded, f);
            bytes
        },
        model: |xs: &Vec<u32>| borsh::to_vec(xs).unwrap(),
        decode_malformed: |bad: &&[u8]| borsh::from_slice::<Frozen<Vec<u32>>>(bad),
    );

    let map: BTreeMap<u16, String> = [(1, "a".into()), (2, "b".into())].into_iter().collect();
    let fmap = map.clone().seal();
    let wire = borsh::to_vec(&fmap).unwrap();
    assert_eq!(wire, borsh::to_vec(&map).unwrap());
    let decoded: Frozen<BTreeMap<u16, String>> = borsh::from_slice(&wire).unwrap();
    assert_eq!(decoded, fmap);
}

#[cfg(feature = "serde-1")]
#[test]
fn core_adapter_serde_contract() {
    use frost_core::__private::serde_helpers;
    use frost_core::DuplicateKey;
    use frost_core::adapters::serde::{StrictEntries, sorted_unique, unique};
    use frost_test_support::assert_frost_adapter;
    use serde::de::{
        self, Deserializer, IntoDeserializer, MapAccess, SeqAccess, Visitor,
        value::{Error as DeError, SeqDeserializer},
    };
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    // Minimal in-memory serde::Serializer capturing u32 sequences to test Frozen<Vec<u32>> Serialize.
    struct VecU32Serializer;
    struct VecU32Seq(Vec<u32>);
    impl serde::ser::SerializeSeq for VecU32Seq {
        type Ok = Vec<u32>;
        type Error = DeError;
        fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), DeError> {
            struct OnlyU32;
            impl serde::Serializer for OnlyU32 {
                type Ok = u32;
                type Error = DeError;
                type SerializeSeq = serde::ser::Impossible<u32, DeError>;
                type SerializeTuple = serde::ser::Impossible<u32, DeError>;
                type SerializeTupleStruct = serde::ser::Impossible<u32, DeError>;
                type SerializeTupleVariant = serde::ser::Impossible<u32, DeError>;
                type SerializeMap = serde::ser::Impossible<u32, DeError>;
                type SerializeStruct = serde::ser::Impossible<u32, DeError>;
                type SerializeStructVariant = serde::ser::Impossible<u32, DeError>;
                fn serialize_u32(self, v: u32) -> Result<u32, DeError> {
                    Ok(v)
                }
                fn serialize_bool(self, _: bool) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_i8(self, _: i8) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_i16(self, _: i16) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_i32(self, _: i32) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_i64(self, _: i64) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_u8(self, _: u8) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_u16(self, _: u16) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_u64(self, _: u64) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_f32(self, _: f32) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_f64(self, _: f64) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_char(self, _: char) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_str(self, _: &str) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_bytes(self, _: &[u8]) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_none(self) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_some<U: ?Sized + Serialize>(self, _: &U) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_unit(self) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_unit_struct(self, _: &'static str) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_unit_variant(
                    self,
                    _: &'static str,
                    _: u32,
                    _: &'static str,
                ) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_newtype_struct<U: ?Sized + Serialize>(
                    self,
                    _: &'static str,
                    _: &U,
                ) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_newtype_variant<U: ?Sized + Serialize>(
                    self,
                    _: &'static str,
                    _: u32,
                    _: &'static str,
                    _: &U,
                ) -> Result<u32, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_tuple_struct(
                    self,
                    _: &'static str,
                    _: usize,
                ) -> Result<Self::SerializeTupleStruct, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_tuple_variant(
                    self,
                    _: &'static str,
                    _: u32,
                    _: &'static str,
                    _: usize,
                ) -> Result<Self::SerializeTupleVariant, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_struct(
                    self,
                    _: &'static str,
                    _: usize,
                ) -> Result<Self::SerializeStruct, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
                fn serialize_struct_variant(
                    self,
                    _: &'static str,
                    _: u32,
                    _: &'static str,
                    _: usize,
                ) -> Result<Self::SerializeStructVariant, DeError> {
                    Err(serde::ser::Error::custom("u32"))
                }
            }
            self.0.push(value.serialize(OnlyU32)?);
            Ok(())
        }
        fn end(self) -> Result<Vec<u32>, DeError> {
            Ok(self.0)
        }
    }
    impl serde::Serializer for VecU32Serializer {
        type Ok = Vec<u32>;
        type Error = DeError;
        type SerializeSeq = VecU32Seq;
        type SerializeTuple = serde::ser::Impossible<Vec<u32>, DeError>;
        type SerializeTupleStruct = serde::ser::Impossible<Vec<u32>, DeError>;
        type SerializeTupleVariant = serde::ser::Impossible<Vec<u32>, DeError>;
        type SerializeMap = serde::ser::Impossible<Vec<u32>, DeError>;
        type SerializeStruct = serde::ser::Impossible<Vec<u32>, DeError>;
        type SerializeStructVariant = serde::ser::Impossible<Vec<u32>, DeError>;
        fn serialize_seq(self, len: Option<usize>) -> Result<VecU32Seq, DeError> {
            Ok(VecU32Seq(Vec::with_capacity(len.unwrap_or(0))))
        }
        fn serialize_bool(self, _: bool) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_i8(self, _: i8) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_i16(self, _: i16) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_i32(self, _: i32) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_i64(self, _: i64) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_u8(self, _: u8) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_u16(self, _: u16) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_u32(self, _: u32) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_u64(self, _: u64) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_f32(self, _: f32) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_f64(self, _: f64) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_char(self, _: char) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_str(self, _: &str) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_bytes(self, _: &[u8]) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_none(self) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_unit(self) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_unit_struct(self, _: &'static str) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_unit_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
        ) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: &T,
        ) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: &T,
        ) -> Result<Vec<u32>, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_tuple_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleStruct, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleVariant, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStruct, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStructVariant, DeError> {
            Err(serde::ser::Error::custom("seq"))
        }
    }

    // Deserializer with huge untrusted size_hint to exercise cautious() cap, plus map/wrong-type modes.
    struct PairsDe(Vec<(u32, u32)>);
    struct PairsAccess(std::vec::IntoIter<(u32, u32)>, Option<u32>);
    impl<'de> MapAccess<'de> for PairsAccess {
        type Error = DeError;
        fn next_key_seed<K: de::DeserializeSeed<'de>>(
            &mut self,
            seed: K,
        ) -> Result<Option<K::Value>, DeError> {
            match self.0.next() {
                Some((k, v)) => {
                    self.1 = Some(v);
                    seed.deserialize(k.into_deserializer()).map(Some)
                }
                None => Ok(None),
            }
        }
        fn next_value_seed<V: de::DeserializeSeed<'de>>(
            &mut self,
            seed: V,
        ) -> Result<V::Value, DeError> {
            let v = self.1.take().unwrap();
            seed.deserialize(v.into_deserializer())
        }
        fn size_hint(&self) -> Option<usize> {
            Some(usize::MAX)
        }
    }
    impl<'de> Deserializer<'de> for PairsDe {
        type Error = DeError;
        fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
            visitor.visit_map(PairsAccess(self.0.into_iter(), None))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes byte_buf
            option unit unit_struct newtype_struct seq tuple tuple_struct map struct
            enum identifier ignored_any
        }
    }

    // Sequence deserializer claiming huge untrusted size_hint.
    struct HugeHintSeq(std::vec::IntoIter<u32>);
    impl<'de> SeqAccess<'de> for HugeHintSeq {
        type Error = DeError;
        fn next_element_seed<T: de::DeserializeSeed<'de>>(
            &mut self,
            seed: T,
        ) -> Result<Option<T::Value>, DeError> {
            match self.0.next() {
                Some(x) => seed.deserialize(x.into_deserializer()).map(Some),
                None => Ok(None),
            }
        }
        fn size_hint(&self) -> Option<usize> {
            Some(usize::MAX)
        }
    }
    struct HugeSeqDe(Vec<u32>);
    impl<'de> Deserializer<'de> for HugeSeqDe {
        type Error = DeError;
        fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
            visitor.visit_seq(HugeHintSeq(self.0.into_iter()))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes byte_buf
            option unit unit_struct newtype_struct seq tuple tuple_struct map struct
            enum identifier ignored_any
        }
    }

    // StrictEntries & sorted_unique::Canonical test type.
    #[derive(Debug, PartialEq, Eq)]
    struct StrictMap(BTreeMap<u32, u32>);
    impl sealed::StrictEntries for StrictMap {}
    impl StrictEntries for StrictMap {
        type Key = u32;
        type Value = u32;
        fn try_from_unique_entries(
            entries: Vec<(u32, u32)>,
        ) -> Result<Self, DuplicateKey<u32, u32>> {
            let mut m = BTreeMap::new();
            for (k, v) in entries {
                if m.contains_key(&k) {
                    return Err(DuplicateKey::new(k, v));
                }
                m.insert(k, v);
            }
            Ok(Self(m))
        }
    }
    impl sealed::SortedUniqueCanonical for StrictMap {}
    impl<'de> sorted_unique::Canonical<'de> for StrictMap {
        fn decode<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            let entries = serde_helpers::entries::<D, u32, u32>(d)?;
            for w in entries.windows(2) {
                if w[0].0 >= w[1].0 {
                    return Err(de::Error::custom("not sorted unique"));
                }
            }
            Ok(Self(entries.into_iter().collect()))
        }
    }

    let scope = ContractScope::new("frozen_serde", "serde-1");
    let valid: Vec<(&str, Vec<u32>)> = vec![("empty", vec![]), ("n3", vec![1, 2, 3])];
    let malformed: [(&str, u32); 1] = [("wrong_type_scalar", 7)];
    assert_frost_adapter!(
        scope: scope,
        step: "serde_frozen_vec",
        valid_fixtures: &valid,
        malformed_inputs: &malformed,
        adapt: |xs: &Vec<u32>| {
            let de = SeqDeserializer::<_, DeError>::new(xs.clone().into_iter());
            Frozen::<Vec<u32>>::deserialize(de).unwrap()
        },
        operation: |f: &Frozen<Vec<u32>>| f.serialize(VecU32Serializer).unwrap(),
        model: |xs: &Vec<u32>| xs.clone(),
        decode_malformed: |bad: &u32| {
            let de: serde::de::value::U32Deserializer<DeError> = (*bad).into_deserializer();
            Frozen::<Vec<u32>>::deserialize(de)
        },
    );

    // Exercise serde_helpers::elements (valid + wrong-type error hitting ElementsVisitor::expecting).
    let elems = serde_helpers::elements::<_, u32>(HugeSeqDe(vec![10, 20])).unwrap();
    assert_eq!(elems, vec![10, 20]);
    let scalar_de: serde::de::value::U32Deserializer<DeError> = 42_u32.into_deserializer();
    let elem_err = serde_helpers::elements::<_, u32>(scalar_de).unwrap_err();
    assert!(elem_err.to_string().contains("a sequence"));

    // Exercise serde_helpers::entries + unique::deserialize + sorted_unique::deserialize
    // + wrong-type error hitting EntriesVisitor::expecting.
    let scalar_de2: serde::de::value::U32Deserializer<DeError> = 42_u32.into_deserializer();
    let map_err = serde_helpers::entries::<_, u32, u32>(scalar_de2).unwrap_err();
    assert!(map_err.to_string().contains("a map"));

    let ok_unique: StrictMap = unique::deserialize(PairsDe(vec![(2, 20), (1, 10)])).unwrap();
    assert_eq!(ok_unique.0.len(), 2);
    let dup_err = unique::deserialize::<_, StrictMap>(PairsDe(vec![(1, 10), (1, 99)])).unwrap_err();
    assert!(dup_err.to_string().contains("duplicate key"));

    let ok_sorted: StrictMap = sorted_unique::deserialize(PairsDe(vec![(1, 10), (2, 20)])).unwrap();
    assert_eq!(ok_sorted.0.len(), 2);
    let bad_sorted = sorted_unique::deserialize::<_, StrictMap>(PairsDe(vec![(2, 20), (1, 10)]));
    assert!(bad_sorted.is_err());
}

#[cfg(feature = "domain")]
#[test]
fn core_domain_bridge_batch_and_snapshot_contract() {
    use frost_core::SnapshotValue;
    use frost_domain::{Interval, ProductRegion, Scoped};

    fn assert_snapshot<T: SnapshotValue>() {}
    assert_snapshot::<Interval<u32>>();
    assert_snapshot::<Scoped<Interval<u32>, u64>>();
    assert_snapshot::<Scoped<Interval<u32>, ()>>();
    assert_snapshot::<ProductRegion<Interval<u32>, Interval<u32>>>();

    let scope = ContractScope::new("core_domain_bridge", "domain");
    let iv = Interval::closed(10_u32, 20);
    let queries = [5_u32, 10, 15, 20, 25];
    assert_frost_batch!(
        scope: scope.clone(),
        method: "contains_batch",
        receiver: &iv,
        queries: &queries,
        scalar: |r: &Interval<u32>, q: &u32| r.contains(q),
        batch: |r: &Interval<u32>, qs: &[u32], out: &mut [bool]| r.contains_batch(qs, out),
        trait_batch: <Interval<u32> as BatchContains<u32>>::contains_batch,
        oracle: |_idx, q: &u32| (10..=20).contains(q),
        fresh_slots: |n, pass| vec![pass != 0; n],
        snapshot_slot: |s: &bool| *s,
        project_out: |s: &bool| *s,
        query_count: || 0,
    );

    let scoped = Scoped::new(7_u32, iv);
    assert_eq!(scoped.count_present(&queries), 3);
    assert_eq!(scoped.count_ref_present(&[&5, &10, &20, &25]), 2);
    let mut out = [false; 5];
    scoped.contains_batch(&queries, &mut out);
    assert_eq!(out, [false, true, true, true, false]);
    let mut out_ref = [false; 2];
    scoped.contains_ref_batch(&[&10, &99], &mut out_ref);
    assert_eq!(out_ref, [true, false]);

    let prod = ProductRegion::new(Interval::closed(1_u32, 3), Interval::closed(10_u32, 20));
    assert!(<ProductRegion<_, _> as SetContains<(u32, u32)>>::contains(
        &prod,
        &(2, 15)
    ));
    assert!(!<ProductRegion<_, _> as SetContains<(u32, u32)>>::contains(
        &prod,
        &(4, 15)
    ));

    #[cfg(feature = "alloc")]
    {
        assert_snapshot::<Scoped<Interval<String>, String>>();
        let s_iv = Interval::closed("b".to_owned(), "d".to_owned());
        assert!(<Interval<String> as SetContains<str>>::contains(&s_iv, "c"));
        assert!(!<Interval<String> as SetContains<str>>::contains(
            &s_iv, "e"
        ));
        let b_iv = Interval::closed(b"b".to_vec(), b"d".to_vec());
        assert!(<Interval<Vec<u8>> as SetContains<[u8]>>::contains(
            &b_iv, b"c"
        ));
        assert!(!<Interval<Vec<u8>> as SetContains<[u8]>>::contains(
            &b_iv, b"a"
        ));
    }
}

// ============================================================================
// Core-only policy vocabulary, algebra traits/combinators, and internal hash
// primitives contracts.
// ============================================================================

#[test]
fn core_policy_vocabulary_and_receipt_contract() {
    use core::error::Error;
    use core::fmt;
    use frost_core::policy::{
        Availability, Candidate, Eligibility, InvalidTargetFpr, MemoryBudget, OptimizeFor,
        PolicyReason, SelectionReceipt, TargetFpr,
    };
    use frost_test_support::contracts::policy::{
        ObservedLayout, PolicyDecision, assert_invalid_fpr_targets_rejected,
    };
    use frost_test_support::{assert_policy_crossovers, assert_policy_plan_matches_build};

    let scope = ContractScope::new("core_policy", "core");

    // OptimizeFor: Default, Display, Debug, Clone/Copy, Eq, Hash.
    assert_eq!(OptimizeFor::default(), OptimizeFor::Balanced);
    assert_eq!(OptimizeFor::Balanced.to_string(), "balanced");
    assert_eq!(OptimizeFor::Footprint.to_string(), "footprint");
    assert_eq!(OptimizeFor::Latency.to_string(), "latency");
    assert_eq!(OptimizeFor::BuildTime.to_string(), "build-time");
    assert_frost_value!(
        scope: scope.clone(),
        a: &OptimizeFor::Balanced,
        equal: &OptimizeFor::default(),
        different: &OptimizeFor::Latency,
        flags: [eq, hash],
    );
    assert!(format!("{:?}", OptimizeFor::Footprint).contains("Footprint"));

    // MemoryBudget: UNLIMITED, Default, bytes, get, is_unlimited, admits, Ord, Display.
    assert_eq!(MemoryBudget::default(), MemoryBudget::UNLIMITED);
    assert!(MemoryBudget::UNLIMITED.is_unlimited());
    assert_eq!(MemoryBudget::UNLIMITED.get(), u64::MAX);
    assert_eq!(MemoryBudget::UNLIMITED.to_string(), "unlimited");
    assert!(MemoryBudget::UNLIMITED.admits(u128::from(u64::MAX)));
    assert!(!MemoryBudget::UNLIMITED.admits(u128::from(u64::MAX) + 1));

    let zero = MemoryBudget::bytes(0);
    let small = MemoryBudget::bytes(64);
    let large = MemoryBudget::bytes(1024);
    assert!(!zero.is_unlimited());
    assert!(!small.is_unlimited());
    assert_eq!(small.get(), 64);
    assert_eq!(small.to_string(), "64 B");
    assert!(zero.admits(0));
    assert!(!zero.admits(1));
    assert!(small.admits(64));
    assert!(!small.admits(65));
    assert_frost_value!(
        scope: scope.clone(),
        a: &small,
        equal: &MemoryBudget::bytes(64),
        different: &large,
        ascending: &[zero, small, large, MemoryBudget::UNLIMITED],
        flags: [eq, hash, ord],
    );

    // TargetFpr & InvalidTargetFpr: reject all invalid targets via shared harness.
    assert_invalid_fpr_targets_rejected(&scope, TargetFpr::new);
    assert_invalid_fpr_targets_rejected(&scope, TargetFpr::try_from);

    let err_zero: InvalidTargetFpr = TargetFpr::new(0.0).unwrap_err();
    let err_neg_zero: InvalidTargetFpr = TargetFpr::new(-0.0).unwrap_err();
    let err_nan: InvalidTargetFpr = TargetFpr::new(f64::NAN).unwrap_err();
    assert_eq!(err_zero.value().to_bits(), 0.0_f64.to_bits());
    assert_eq!(err_zero.to_bits(), 0.0_f64.to_bits());
    assert_ne!(err_zero, err_neg_zero);
    assert!(err_nan.value().is_nan());
    assert!(err_zero.source().is_none());
    assert!(err_zero.to_string().contains("(0.0, 1.0)"));
    assert!(format!("{err_zero:?}").contains("InvalidTargetFpr"));
    assert_frost_value!(
        scope: scope.clone(),
        a: &err_zero,
        equal: &TargetFpr::new(0.0).unwrap_err(),
        different: &err_neg_zero,
        flags: [eq, hash],
    );

    let subnormal = TargetFpr::new(f64::from_bits(1)).unwrap();
    let p_lo = TargetFpr::new(0.001).unwrap();
    let p_mid = TargetFpr::try_from(0.01).unwrap();
    let p_hi = TargetFpr::new(f64::from_bits(1.0_f64.to_bits() - 1)).unwrap();
    assert_eq!(p_mid.get(), 0.01);
    assert_eq!(p_mid.to_bits(), 0.01_f64.to_bits());
    assert_eq!(p_mid.to_string(), "0.01");
    assert_eq!(format!("{p_mid:?}"), "TargetFpr(0.01)");
    assert_frost_value!(
        scope: scope.clone(),
        a: &p_mid,
        equal: &TargetFpr::new(0.01).unwrap(),
        different: &p_lo,
        ascending: &[subnormal, p_lo, p_mid, p_hi],
        flags: [eq, hash, ord],
    );

    // Eligibility: all 5 variants, is_eligible, Display, Debug, Eq, Hash.
    let elig_cases = [
        (Eligibility::Eligible, true, "eligible"),
        (Eligibility::OverBudget, false, "over-budget"),
        (Eligibility::MissesTarget, false, "misses-target"),
        (Eligibility::UnsupportedInput, false, "unsupported-input"),
        (Eligibility::Unrepresentable, false, "unrepresentable"),
    ];
    for (elig, want_ok, want_str) in elig_cases {
        assert_eq!(elig.is_eligible(), want_ok);
        assert_eq!(elig.to_string(), want_str);
        assert_ne!(format!("{elig:?}"), "");
    }
    assert_frost_value!(
        scope: scope.clone(),
        a: &Eligibility::Eligible,
        equal: &Eligibility::Eligible,
        different: &Eligibility::OverBudget,
        flags: [eq, hash],
    );

    // PolicyReason: all 8 variants Display, Debug, Eq, Hash.
    let reasons = [
        (PolicyReason::Forced, "forced"),
        (PolicyReason::OnlyEligible, "only-eligible"),
        (
            PolicyReason::BestFor(OptimizeFor::Footprint),
            "best-for(footprint)",
        ),
        (PolicyReason::TieBreak, "tie-break"),
        (
            PolicyReason::OverBudget {
                required_bytes: 512,
                max_bytes: 256,
            },
            "over-budget(required=512 B, max=256 B)",
        ),
        (
            PolicyReason::Threshold { len: 33, limit: 32 },
            "threshold(len=33, limit=32)",
        ),
        (
            PolicyReason::Fallback {
                reason: "compact-ipv4",
            },
            "fallback(compact-ipv4)",
        ),
        (PolicyReason::Ineligible, "ineligible"),
    ];
    for (reason, want) in reasons {
        assert_eq!(reason.to_string(), want);
        assert_ne!(format!("{reason:?}"), "");
    }
    assert_frost_value!(
        scope: scope.clone(),
        a: &PolicyReason::Forced,
        equal: &PolicyReason::Forced,
        different: &PolicyReason::TieBreak,
        flags: [eq, hash],
    );

    // Availability: Compiled & FeatureOff.
    let compiled = Availability::Compiled;
    let feat_off = Availability::FeatureOff {
        feature: "xorf-0_13",
    };
    assert!(compiled.is_compiled());
    assert!(!feat_off.is_compiled());
    assert_eq!(compiled.to_string(), "compiled");
    assert_eq!(feat_off.to_string(), "feature-off(xorf-0_13)");
    assert_frost_value!(
        scope: scope.clone(),
        a: &compiled,
        equal: &Availability::Compiled,
        different: &feat_off,
        flags: [eq, hash],
    );

    // Candidate & SelectionReceipt + SelectionExplain (feasible, infeasible, empty N=0).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    enum ToyReq {
        Auto,
        Compact,
        Fast,
    }
    impl fmt::Display for ToyReq {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Auto => f.write_str("auto"),
                Self::Compact => f.write_str("compact"),
                Self::Fast => f.write_str("fast"),
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    enum ToyRepr {
        Compact,
        Fast,
    }
    impl fmt::Display for ToyRepr {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Compact => f.write_str("compact"),
                Self::Fast => f.write_str("fast"),
            }
        }
    }

    let c_compact = Candidate::new(
        ToyRepr::Compact,
        Some(64),
        Eligibility::Eligible,
        PolicyReason::Threshold { len: 8, limit: 16 },
    );
    let c_fast_unpriced = Candidate::new(
        ToyRepr::Fast,
        None,
        Eligibility::UnsupportedInput,
        PolicyReason::Ineligible,
    );
    assert!(c_compact.is_eligible());
    assert!(!c_fast_unpriced.is_eligible());
    assert_eq!(
        c_compact.to_string(),
        "compact: eligible (threshold(len=8, limit=16), price=64 B)"
    );
    assert_eq!(
        c_fast_unpriced.to_string(),
        "fast: unsupported-input (ineligible, price=n/a)"
    );

    let receipt = SelectionReceipt::new(
        1,
        ToyReq::Auto,
        OptimizeFor::Balanced,
        MemoryBudget::bytes(128),
        Some(ToyRepr::Compact),
        [c_compact, c_fast_unpriced],
    );
    assert_eq!(receipt.model(), 1);
    assert_eq!(receipt.requested(), &ToyReq::Auto);
    assert_eq!(receipt.objective(), OptimizeFor::Balanced);
    assert_eq!(receipt.budget(), MemoryBudget::bytes(128));
    assert_eq!(receipt.selected(), Some(ToyRepr::Compact));
    assert_eq!(receipt.selected_ref(), Some(&ToyRepr::Compact));
    assert!(receipt.is_feasible());
    assert_eq!(receipt.candidates().len(), 2);

    let explain = receipt.explain();
    let explain_copy = explain;
    #[allow(
        clippy::clone_on_copy,
        reason = "explicitly exercises SelectionExplain::clone implementation"
    )]
    let explain_clone = explain_copy.clone();
    assert_ne!(format!("{explain_clone:?}"), "");
    let rendered = explain_clone.to_string();
    assert!(
        rendered
            .contains("model=v1 requested=auto objective=balanced budget=128 B selected=compact")
    );
    assert!(rendered.contains("compact: eligible (threshold(len=8, limit=16), price=64 B)"));
    assert!(rendered.contains("fast: unsupported-input (ineligible, price=n/a)"));

    let infeasible = SelectionReceipt::new(
        1,
        ToyReq::Fast,
        OptimizeFor::Latency,
        MemoryBudget::bytes(16),
        None::<ToyRepr>,
        [Candidate::new(
            ToyRepr::Fast,
            Some(256),
            Eligibility::OverBudget,
            PolicyReason::OverBudget {
                required_bytes: 256,
                max_bytes: 16,
            },
        )],
    );
    assert!(!infeasible.is_feasible());
    assert_eq!(infeasible.selected(), None);
    assert_eq!(infeasible.selected_ref(), None);
    let inf_rendered = infeasible.explain().to_string();
    assert!(inf_rendered.contains("selected=none"));
    assert!(inf_rendered.contains("over-budget(required=256 B, max=16 B)"));

    let empty_receipt: SelectionReceipt<ToyReq, ToyRepr, 0> = SelectionReceipt::new(
        2,
        ToyReq::Auto,
        OptimizeFor::BuildTime,
        MemoryBudget::UNLIMITED,
        None,
        [],
    );
    assert_eq!(
        empty_receipt.explain().to_string(),
        "model=v2 requested=auto objective=build-time budget=unlimited selected=none"
    );

    assert_frost_value!(
        scope: scope.clone(),
        a: &receipt,
        equal: &SelectionReceipt::new(
            1,
            ToyReq::Auto,
            OptimizeFor::Balanced,
            MemoryBudget::bytes(128),
            Some(ToyRepr::Compact),
            [c_compact, c_fast_unpriced],
        ),
        different: &SelectionReceipt::new(
            1,
            ToyReq::Compact,
            OptimizeFor::Balanced,
            MemoryBudget::bytes(128),
            Some(ToyRepr::Compact),
            [c_compact, c_fast_unpriced],
        ),
        flags: [eq, hash],
    );

    // Wire SelectionReceipt through frost-test-support policy contract macros.
    const CUTOFF: usize = 8;
    let plan_toy = |len: usize, objective: OptimizeFor, budget: MemoryBudget| {
        let compact_bytes = u128::try_from(len * 8).unwrap();
        let fast_bytes = u128::try_from(len * 16 + 32).unwrap();
        let compact_ok = budget.admits(compact_bytes);
        let fast_ok = budget.admits(fast_bytes);
        let want_fast = match objective {
            OptimizeFor::Latency => true,
            OptimizeFor::Footprint | OptimizeFor::BuildTime => false,
            OptimizeFor::Balanced | _ => len > CUTOFF,
        };
        let selected = match (want_fast, compact_ok, fast_ok) {
            (true, _, true) | (false, false, true) => Some(ToyRepr::Fast),
            (false, true, _) | (true, true, false) => Some(ToyRepr::Compact),
            (_, false, false) => None,
        };
        let c0 = Candidate::new(
            ToyRepr::Compact,
            Some(compact_bytes),
            if compact_ok {
                Eligibility::Eligible
            } else {
                Eligibility::OverBudget
            },
            if compact_ok {
                PolicyReason::BestFor(objective)
            } else {
                PolicyReason::OverBudget {
                    required_bytes: compact_bytes,
                    max_bytes: budget.get(),
                }
            },
        );
        let c1 = Candidate::new(
            ToyRepr::Fast,
            Some(fast_bytes),
            if fast_ok {
                Eligibility::Eligible
            } else {
                Eligibility::OverBudget
            },
            if fast_ok {
                PolicyReason::BestFor(objective)
            } else {
                PolicyReason::OverBudget {
                    required_bytes: fast_bytes,
                    max_bytes: budget.get(),
                }
            },
        );
        SelectionReceipt::new(1, ToyReq::Auto, objective, budget, selected, [c0, c1])
    };

    let project_decision =
        |receipt: SelectionReceipt<ToyReq, ToyRepr, 2>| -> Result<PolicyDecision<ToyRepr, ToyRepr>, String> {
            let winner = receipt.selected().ok_or_else(|| "over-budget".to_owned())?;
            let mut eligible = Vec::new();
            let mut rejected = Vec::new();
            let mut est_bytes = 0_u64;
            for cand in receipt.candidates() {
                if cand.is_eligible() {
                    eligible.push(cand.repr);
                } else {
                    rejected.push((cand.repr, cand.eligibility.to_string()));
                }
                if cand.repr == winner {
                    est_bytes = u64::try_from(cand.price_bytes.unwrap()).unwrap();
                }
            }
            Ok(PolicyDecision {
                selected_backend: winner,
                selected_strategy: winner,
                eligible_candidates: eligible,
                rejected_candidates: rejected,
                estimated_retained_bytes: est_bytes,
                estimated_staging_bytes: est_bytes,
                fallback_reason: None,
            })
        };

    let cases: [(&str, (usize, OptimizeFor)); 2] = [
        ("small_balanced", (4, OptimizeFor::Balanced)),
        ("large_balanced", (12, OptimizeFor::Balanced)),
    ];
    assert_policy_plan_matches_build!(
        scope: scope.clone(),
        cases: &cases,
        fresh: |&(n, _): &(usize, OptimizeFor)| (0..n).collect::<Vec<usize>>(),
        permutations: |&(n, _): &(usize, OptimizeFor)| {
            vec![("reversed", (0..n).rev().collect::<Vec<usize>>())]
        },
        plan_ref: |&(_, obj): &(usize, OptimizeFor), input: &Vec<usize>| {
            project_decision(plan_toy(input.len(), obj, MemoryBudget::UNLIMITED)).unwrap()
        },
        explain_ref: |&(_, obj): &(usize, OptimizeFor), input: &Vec<usize>| {
            plan_toy(input.len(), obj, MemoryBudget::UNLIMITED)
                .explain()
                .to_string()
        },
        build_owned: |&(_, obj): &(usize, OptimizeFor), input: Vec<usize>| {
            let r = plan_toy(input.len(), obj, MemoryBudget::UNLIMITED);
            let sel = r.selected().unwrap();
            let bytes = u64::try_from(
                r.candidates()
                    .iter()
                    .find(|c| c.repr == sel)
                    .unwrap()
                    .price_bytes
                    .unwrap(),
            )
            .unwrap();
            (sel, bytes, input.len())
        },
        observe_layout: |&(repr, bytes, _): &(ToyRepr, u64, usize)| ObservedLayout {
            backend: repr,
            strategy: repr,
            observed_bytes: Some(bytes),
            fallback_reason: None,
        },
        observe_queries: |&(n, _): &(usize, OptimizeFor), &(_, _, len): &(ToyRepr, u64, usize)| {
            assert_eq!(len, n);
        },
        expected: |&(n, obj): &(usize, OptimizeFor)| {
            project_decision(plan_toy(n, obj, MemoryBudget::UNLIMITED)).unwrap()
        },
    );

    let axes = [
        (OptimizeFor::Balanced, MemoryBudget::UNLIMITED),
        (OptimizeFor::Footprint, MemoryBudget::UNLIMITED),
        (OptimizeFor::Latency, MemoryBudget::UNLIMITED),
        (OptimizeFor::Balanced, MemoryBudget::bytes(48)),
    ];
    assert_policy_crossovers!(
        scope: scope,
        thresholds: &[CUTOFF],
        axes: &axes,
        required_winners: &[ToyRepr::Compact, ToyRepr::Fast],
        auto_axis: |&(_, budget): &(OptimizeFor, MemoryBudget)| budget.is_unlimited(),
        make_case: |n: usize, &(obj, budget): &(OptimizeFor, MemoryBudget)| (n, obj, budget),
        estimate_model: |n: usize, &(obj, budget): &(OptimizeFor, MemoryBudget)| {
            plan_toy(n, obj, budget)
        },
        predict: |_n: usize, _axis: &(OptimizeFor, MemoryBudget), receipt: &SelectionReceipt<ToyReq, ToyRepr, 2>| {
            project_decision(*receipt)
        },
        plan_ref: |&(n, obj, budget): &(usize, OptimizeFor, MemoryBudget)| {
            project_decision(plan_toy(n, obj, budget))
        },
        build_owned: |(n, obj, budget): (usize, OptimizeFor, MemoryBudget)| {
            let r = plan_toy(n, obj, budget);
            let sel = r.selected().ok_or_else(|| "over-budget".to_owned())?;
            let bytes = u64::try_from(
                r.candidates()
                    .iter()
                    .find(|c| c.repr == sel)
                    .unwrap()
                    .price_bytes
                    .unwrap(),
            )
            .unwrap();
            Ok((sel, bytes))
        },
        observe_layout: |&(repr, bytes): &(ToyRepr, u64)| ObservedLayout {
            backend: repr,
            strategy: repr,
            observed_bytes: Some(bytes),
            fallback_reason: None,
        },
    );
}

#[test]
fn core_algebra_semigroup_monoid_band_and_fibred_contract() {
    use core::error::Error;
    use frost_core::algebra::{
        Band, BitAnd, BitOr, BitXor, CheckedSum, FibredBand, FibredSemigroup, First, Last,
        LinearSketch, Max, Min, Monoid, ParamMismatch, Semigroup, Sum,
    };

    fn check_semigroup<S: Semigroup + PartialEq + core::fmt::Debug>(samples: &[S]) {
        for a in samples {
            for b in samples {
                for c in samples {
                    assert_eq!(a.combine(b).combine(c), a.combine(&b.combine(c)));
                }
            }
        }
    }

    fn check_monoid<M: Monoid + PartialEq + core::fmt::Debug>(samples: &[M]) {
        check_semigroup(samples);
        let id = M::identity();
        for a in samples {
            assert_eq!(id.combine(a), *a);
            assert_eq!(a.combine(&id), *a);
        }
    }

    fn check_band<B: Band + PartialEq + core::fmt::Debug>(samples: &[B]) {
        check_semigroup(samples);
        for a in samples {
            assert_eq!(a.combine(a), *a);
        }
    }

    // Sum<T> across all 12 integer widths (wrapping associativity + identity 0).
    macro_rules! check_sum_widths {
        ($($t:ty),* $(,)?) => {
            $(
                let vals = [
                    Sum::<$t>::new(0),
                    Sum::<$t>::new(1),
                    Sum::<$t>::new(7),
                    Sum::<$t>::new(<$t>::MAX),
                    Sum::<$t>::new(<$t>::MIN),
                ];
                check_monoid(&vals);
                assert_eq!(Sum::<$t>::new(5).into_inner(), 5);
                assert_eq!(Sum::<$t>::default(), Sum::<$t>::identity());
                // Non-idempotent witness: 1 + 1 != 1.
                assert_ne!(Sum::<$t>::new(1).combine(&Sum::<$t>::new(1)), Sum::<$t>::new(1));
            )*
        };
    }
    check_sum_widths!(
        u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize
    );

    // CheckedSum<T> across all 6 unsigned widths (overflow absorption + associativity).
    macro_rules! check_checked_sum_widths {
        ($($t:ty),* $(,)?) => {
            $(
                let vals = [
                    CheckedSum::<$t>::new(0),
                    CheckedSum::<$t>::new(1),
                    CheckedSum::<$t>::new(<$t>::MAX - 1),
                    CheckedSum::<$t>::new(<$t>::MAX),
                    CheckedSum::<$t>::overflow(),
                ];
                check_monoid(&vals);
                assert_eq!(CheckedSum::<$t>::default(), CheckedSum::<$t>::identity());
                assert_eq!(CheckedSum::<$t>::from(3 as $t), CheckedSum::new(3));
                assert_eq!(CheckedSum::<$t>::from(Some(4 as $t)), CheckedSum::new(4));
                assert_eq!(CheckedSum::<$t>::from(None), CheckedSum::overflow());
                assert_eq!(CheckedSum::<$t>::new(9).get(), Some(&9));
                assert_eq!(CheckedSum::<$t>::new(9).into_option(), Some(9));
                assert!(!CheckedSum::<$t>::new(9).is_overflow());
                assert_eq!(CheckedSum::<$t>::overflow().get(), None);
                assert_eq!(CheckedSum::<$t>::overflow().into_option(), None);
                assert!(CheckedSum::<$t>::overflow().is_overflow());

                let overflowed = CheckedSum::<$t>::new(<$t>::MAX).combine(&CheckedSum::new(1));
                assert!(overflowed.is_overflow());
                assert_eq!(overflowed.combine(&CheckedSum::new(0)), CheckedSum::overflow());
                assert_eq!(CheckedSum::new(0).combine(&overflowed), CheckedSum::overflow());
            )*
        };
    }
    check_checked_sum_widths!(u8, u16, u32, u64, u128, usize);

    // BitOr, BitAnd, BitXor across all 12 integer widths + bool.
    macro_rules! check_bitwise_widths {
        ($($t:ty => ($a:expr, $b:expr, $c:expr)),* $(,)?) => {
            $(
                let or_vals = [BitOr::<$t>::new($a), BitOr::new($b), BitOr::new($c)];
                check_monoid(&or_vals);
                check_band(&or_vals);
                assert_eq!(BitOr::<$t>::new($b).into_inner(), $b);

                let and_vals = [BitAnd::<$t>::new($a), BitAnd::new($b), BitAnd::new($c)];
                check_monoid(&and_vals);
                check_band(&and_vals);
                assert_eq!(BitAnd::<$t>::new($b).into_inner(), $b);

                let xor_vals = [BitXor::<$t>::new($a), BitXor::new($b), BitXor::new($c)];
                check_monoid(&xor_vals);
                assert_eq!(BitXor::<$t>::new($b).into_inner(), $b);
                assert_eq!(BitXor::<$t>::new($b).combine(&BitXor::new($b)), BitXor::identity());
            )*
        };
    }
    check_bitwise_widths!(
        u8 => (0, 0x5a, 0xa5),
        u16 => (0, 0x1234, 0xf00d),
        u32 => (0, 0x1234_5678, 0xdead_beef),
        u64 => (0, 0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210),
        u128 => (0, 0x5555_aaaa, 0x1111_2222_3333_4444),
        usize => (0, 0x55, 0xaa),
        i8 => (0, 42, -19),
        i16 => (0, 1234, -5678),
        i32 => (0, 100_000, -999_999),
        i64 => (0, 1_000_000_000, -7_777_777_777),
        i128 => (0, 999_999, -888_888),
        isize => (0, 77, -33),
        bool => (false, true, false),
    );

    // Min, Max, First, Last, Option<S> lift, and left-representative retention.
    let mins = [Min::new(1_u32), Min::new(5), Min::new(9)];
    check_band(&mins);
    assert_eq!(Min::new(5_u32).into_inner(), 5);
    assert_eq!(Min::new(5_u32).combine(&Min::new(1)), Min::new(1));
    assert_eq!(Min::new(1_u32).combine(&Min::new(5)), Min::new(1));

    let maxs = [Max::new(1_u32), Max::new(5), Max::new(9)];
    check_band(&maxs);
    assert_eq!(Max::new(5_u32).into_inner(), 5);
    assert_eq!(Max::new(1_u32).combine(&Max::new(5)), Max::new(5));
    assert_eq!(Max::new(5_u32).combine(&Max::new(1)), Max::new(5));

    let min_tie = Min::new(TaggedKey::new(10_u32, "left"))
        .combine(&Min::new(TaggedKey::new(10_u32, "right")));
    assert_eq!(min_tie.into_inner().tag(), &"left");
    let max_tie = Max::new(TaggedKey::new(10_u32, "left"))
        .combine(&Max::new(TaggedKey::new(10_u32, "right")));
    assert_eq!(max_tie.into_inner().tag(), &"left");

    let firsts = [First::new(1_u32), First::new(2), First::new(3)];
    check_band(&firsts);
    assert_eq!(First::new(1_u32).combine(&First::new(2)).into_inner(), 1);

    let lasts = [Last::new(1_u32), Last::new(2), Last::new(3)];
    check_band(&lasts);
    assert_eq!(Last::new(1_u32).combine(&Last::new(2)).into_inner(), 2);

    let opt_mins = [
        None,
        Some(Min::new(1_u32)),
        Some(Min::new(4)),
        Some(Min::new(9)),
    ];
    check_monoid(&opt_mins);
    check_band(&opt_mins);
    assert_eq!(Some(Min::new(2_u32)).combine(&None), Some(Min::new(2_u32)));
    assert_eq!(None.combine(&Some(Min::new(2_u32))), Some(Min::new(2_u32)));
    assert_eq!(None::<Min<u32>>.combine(&None), None);

    // ParamMismatch error contract.
    let mismatch = ParamMismatch::new();
    assert_eq!(mismatch, ParamMismatch::default());
    assert!(mismatch.source().is_none());
    assert!(mismatch.to_string().contains("parameter fibres"));
    assert_eq!(format!("{mismatch:?}"), "ParamMismatch");

    // FibredSemigroup + LinearSketch and FibredBand contracts.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct ToyLinearSketch {
        seed: u64,
        counts: [u64; 2],
    }

    impl FibredSemigroup for ToyLinearSketch {
        type Params = u64;

        fn params(&self) -> &Self::Params {
            &self.seed
        }

        fn try_combine(&self, other: &Self) -> Result<Self, ParamMismatch> {
            if self.seed != other.seed {
                return Err(ParamMismatch::new());
            }
            Ok(Self {
                seed: self.seed,
                counts: [
                    self.counts[0].saturating_add(other.counts[0]),
                    self.counts[1].saturating_add(other.counts[1]),
                ],
            })
        }

        fn fibre_identity(&self) -> Self {
            Self {
                seed: self.seed,
                counts: [0, 0],
            }
        }
    }

    impl LinearSketch for ToyLinearSketch {}

    fn require_linear<S: LinearSketch>(a: &S, b: &S) -> Result<S, ParamMismatch> {
        a.try_combine(b)
    }

    let s1 = ToyLinearSketch {
        seed: 7,
        counts: [2, 5],
    };
    let s2 = ToyLinearSketch {
        seed: 7,
        counts: [3, 1],
    };
    let s3 = ToyLinearSketch {
        seed: 7,
        counts: [4, 9],
    };
    let s_other = ToyLinearSketch {
        seed: 8,
        counts: [1, 1],
    };
    assert_eq!(s1.params(), &7);
    assert_eq!(
        require_linear(&s1, &s2).unwrap().try_combine(&s3).unwrap(),
        s1.try_combine(&s2.try_combine(&s3).unwrap()).unwrap()
    );
    assert_eq!(s1.try_combine(&s1.fibre_identity()), Ok(s1.clone()));
    assert_eq!(s1.fibre_identity().try_combine(&s1), Ok(s1.clone()));
    assert_eq!(s1.try_combine(&s_other), Err(ParamMismatch::new()));
    assert_ne!(s1.try_combine(&s1).unwrap(), s1);

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct ToyJoinSketch {
        precision: u8,
        regs: [u8; 2],
    }

    impl FibredSemigroup for ToyJoinSketch {
        type Params = u8;

        fn params(&self) -> &Self::Params {
            &self.precision
        }

        fn try_combine(&self, other: &Self) -> Result<Self, ParamMismatch> {
            if self.precision != other.precision {
                return Err(ParamMismatch::new());
            }
            Ok(Self {
                precision: self.precision,
                regs: [
                    self.regs[0].max(other.regs[0]),
                    self.regs[1].max(other.regs[1]),
                ],
            })
        }

        fn fibre_identity(&self) -> Self {
            Self {
                precision: self.precision,
                regs: [0, 0],
            }
        }
    }

    impl FibredBand for ToyJoinSketch {}

    fn require_fibred_band<S: FibredBand>(a: &S) -> Result<S, ParamMismatch> {
        a.try_combine(a)
    }

    let j1 = ToyJoinSketch {
        precision: 12,
        regs: [3, 8],
    };
    let j2 = ToyJoinSketch {
        precision: 12,
        regs: [5, 2],
    };
    let j_bad = ToyJoinSketch {
        precision: 14,
        regs: [1, 1],
    };
    assert_eq!(j1.params(), &12);
    assert_eq!(require_fibred_band(&j1), Ok(j1.clone()));
    assert_eq!(j1.try_combine(&j1.fibre_identity()), Ok(j1.clone()));
    assert_eq!(
        j1.try_combine(&j2).unwrap(),
        ToyJoinSketch {
            precision: 12,
            regs: [5, 8],
        }
    );
    assert_eq!(j1.try_combine(&j_bad), Err(ParamMismatch::new()));
}

#[test]
fn core_hash_primitives_siphash_and_splitmix_contract() {
    use core::hash::Hasher;
    use frost_core::__private::hash::{
        SipHasher13, SipKey, attempt_seed, fast_range32, hash_key_64, hash_key_64_with_key,
        hash_key_128, hash_key_128_with_key, mix64, reduce, splitmix64,
    };

    const FILTER_DEFAULT_SEED: u64 = 0x4652_4f53_5446_4c54;

    fn ref_stream_bytes_64(seed: u64, bytes: &[u8]) -> u64 {
        let mut h = SipHasher13::new(seed);
        for b in bytes {
            h.write(core::slice::from_ref(b));
        }
        h.finish_64()
    }

    fn ref_stream_bytes_128(seed: u64, bytes: &[u8]) -> (u64, u64) {
        let mut h = SipHasher13::from_key(SipKey::new_128(seed));
        for b in bytes {
            h.write(core::slice::from_ref(b));
        }
        h.finish_128()
    }

    // SplitMix64 & mix64 parity and state advancement.
    let mut state = 0_u64;
    let first = splitmix64(&mut state);
    assert_eq!(first, mix64(0));
    assert_eq!(state, 0x9e37_79b9_7f4a_7c15);
    let second = splitmix64(&mut state);
    assert_eq!(second, mix64(0x9e37_79b9_7f4a_7c15));
    assert_ne!(first, second);

    // attempt_seed contract.
    let base = 0xfeed_face_cafe_beef;
    assert_eq!(attempt_seed(base, 0), base);
    assert_eq!(attempt_seed(base, 1), base ^ mix64(0));
    assert_eq!(attempt_seed(base, 2), base ^ mix64(1));
    assert_ne!(attempt_seed(base, 0), attempt_seed(base, 1));
    assert_ne!(attempt_seed(base, 1), attempt_seed(base, 2));

    // reduce & fast_range32 contract.
    assert_eq!(reduce(u64::MAX, 0), 0);
    assert_eq!(reduce(u64::MAX, 1), 0);
    assert_eq!(reduce(u64::MAX, 100), 99);
    assert_eq!(reduce(0, 100), 0);
    assert_eq!(fast_range32(u64::MAX, 0), 0);
    assert_eq!(fast_range32(u64::MAX, 1), 0);
    assert_eq!(fast_range32(u64::MAX, 97), 96);
    assert_eq!(fast_range32(1_u64 << 63, 10), 5);

    // Redacted Debug and key equality.
    let key64 = SipKey::new(FILTER_DEFAULT_SEED);
    let key64_same = SipKey::new(FILTER_DEFAULT_SEED);
    let key128 = SipKey::new_128(FILTER_DEFAULT_SEED);
    assert_eq!(key64, key64_same);
    assert_ne!(key64, key128);
    assert_eq!(format!("{key64:?}"), "SipKey { .. }");
    let mut dbg_hasher = SipHasher13::from_keys(0x0706_0504_0302_0100, 0x0f0e_0d0c_0b0a_0908);
    dbg_hasher.write(&[1, 2, 3]);
    let dbg_text = format!("{dbg_hasher:?}");
    assert!(dbg_text.contains("SipHasher13"));
    assert!(dbg_text.contains("buf_len: 3"));
    assert!(dbg_text.contains("total_len: 3"));
    assert!(!dbg_text.contains("0706"));

    // Independent SipHash-1-3 reference test vectors (k = 00..0f, msg = 00..len-1).
    let k0 = u64::from_le_bytes([0, 1, 2, 3, 4, 5, 6, 7]);
    let k1 = u64::from_le_bytes([8, 9, 10, 11, 12, 13, 14, 15]);
    let official_sip13_64: [(usize, u64); 6] = [
        (0, 0xabac_0158_050f_c4dc),
        (1, 0xc9f4_9bf3_7d57_ca93),
        (7, 0xd392_7d98_9bb1_1140),
        (8, 0x3690_9511_8d29_9a8e),
        (15, 0xd320_d86d_2a51_9956),
        (63, 0x9d19_9062_b7bb_b3a8),
    ];
    let official_sip13_128: [(usize, (u64, u64)); 6] = [
        (0, (0xbea5_8827_b2bc_7ee7, 0x0130_30dd_6adb_62fd)),
        (1, (0xa8ed_d360_0437_6ffc, 0x63f0_2f2b_cc73_055e)),
        (7, (0xc3e0_aaf2_23b9_8410, 0x77ab_4808_c82e_2fa6)),
        (8, (0xb4da_e3d5_e1fe_12aa, 0x99c7_f935_ab16_4f72)),
        (15, (0x6c52_bdb2_0555_7ec1, 0x0901_7e1e_eccd_2129)),
        (63, (0x6f42_fe4e_e300_584c, 0xad60_52a7_0a6b_9f07)),
    ];
    let key128_raw = SipKey::from_keys_128(k0, k1);
    for ((len, exp64), (len128, exp128)) in official_sip13_64.into_iter().zip(official_sip13_128) {
        assert_eq!(len, len128);
        let msg: Vec<u8> = (0..u8::try_from(len).unwrap()).collect();
        let mut h = SipHasher13::from_keys(k0, k1);
        h.write(&msg);
        assert_eq!(h.finish(), exp64, "SipHash-1-3-64 mismatch at len={len}");
        assert_eq!(
            h.finish_64(),
            exp64,
            "SipHash-1-3-64 finish_64 mismatch at len={len}"
        );

        let mut h128_a = SipHasher13::from_key(key128_raw);
        h128_a.write(&msg);
        assert_eq!(
            h128_a.finish_128(),
            exp128,
            "SipHash-1-3-128 mismatch at len={len}"
        );
        let mut h128_b = SipHasher13::from_key(key128_raw);
        for &b in &msg {
            h128_b.write(&[b]);
        }
        assert_eq!(h128_b.finish_128(), exp128);
    }

    // Exact golden 64-bit SipHash-1-3 vectors matching frost-filter across all widths.
    let seed = FILTER_DEFAULT_SEED;
    assert_eq!(hash_key_64(seed, &0x7a_u8), 0xb796_01c2_93b9_71c7);
    assert_eq!(hash_key_64(seed, &-19_i8), 0xea84_d429_87d0_805d);
    assert_eq!(hash_key_64(seed, &0x4321_u16), 0x1a61_31a1_5b61_b4ce);
    assert_eq!(hash_key_64(seed, &-30_001_i16), 0xa313_e813_d3e6_1d74);
    assert_eq!(hash_key_64(seed, &0xdead_beef_u32), 0x7778_a90d_d857_5aa5);
    assert_eq!(hash_key_64(seed, &i32::MIN), 0x55cf_6c99_7b14_61e7);
    assert_eq!(
        hash_key_64(seed, &0x0123_4567_89ab_cdef_u64),
        0xc1da_78de_2e5d_bc92
    );
    assert_eq!(
        hash_key_64(seed, &-0x0123_4567_89ab_cdef_i64),
        0x32cb_3728_db86_fa4f
    );
    assert_eq!(
        hash_key_64(seed, &0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_u128),
        0xe7bc_6f75_fb25_c09a
    );
    assert_eq!(
        hash_key_64(seed, &-0x0011_2233_4455_6677_8899_aabb_ccdd_eeff_i128),
        0x8bac_e4b4_571f_a7b6
    );
    assert_eq!(hash_key_64(seed, &0x1234_5678_usize), 0x897b_a129_7627_71c8);
    assert_eq!(hash_key_64(seed, &-42_isize), 0xf781_4acb_3b09_5f32);
    assert_eq!(
        hash_key_64_with_key(&key64, &0x0123_4567_89ab_cdef_u64),
        0xc1da_78de_2e5d_bc92
    );

    // Owned vs borrowed equivalence for both 64-bit and 128-bit digests.
    let owned_str = String::from("frost:filter:key");
    assert_eq!(hash_key_64(seed, owned_str.as_str()), 0xa559_38b9_dcce_27e7);
    assert_eq!(hash_key_64(seed, &owned_str), 0xa559_38b9_dcce_27e7);
    assert_eq!(
        hash_key_128(seed, owned_str.as_str()),
        hash_key_128(seed, &owned_str)
    );
    assert_eq!(
        hash_key_128_with_key(&key128, owned_str.as_str()),
        hash_key_128(seed, &owned_str)
    );

    let owned_bytes = vec![1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
    assert_eq!(
        hash_key_64(seed, owned_bytes.as_slice()),
        0xcb32_9687_b560_f0fe
    );
    assert_eq!(hash_key_64(seed, &owned_bytes), 0xcb32_9687_b560_f0fe);
    assert_eq!(
        hash_key_128(seed, owned_bytes.as_slice()),
        hash_key_128(seed, &owned_bytes)
    );

    // Byte-stream parity across all primitive widths (aligned and unaligned).
    let unaligned = (
        0x3c_u8,
        0xfedc_ba98_7654_3210_u64,
        -77_i16,
        -987_654_321_098_i64,
        0x1357_2468_u32,
        0xfeed_face_cafe_babe_0102_0304_0506_0708_u128,
        0x91_u8,
        -999_888_777_666_555_444_333_i128,
    );
    let mut raw = Vec::new();
    raw.push(unaligned.0);
    raw.extend_from_slice(&unaligned.1.to_le_bytes());
    raw.extend_from_slice(&unaligned.2.to_le_bytes());
    raw.extend_from_slice(&unaligned.3.to_le_bytes());
    raw.extend_from_slice(&unaligned.4.to_le_bytes());
    raw.extend_from_slice(&unaligned.5.to_le_bytes());
    raw.push(unaligned.6);
    raw.extend_from_slice(&unaligned.7.to_le_bytes());
    assert_eq!(
        hash_key_64(seed, &unaligned),
        ref_stream_bytes_64(seed, &raw)
    );
    assert_eq!(
        hash_key_128(seed, &unaligned),
        ref_stream_bytes_128(seed, &raw)
    );

    // Streaming chunk-boundary invariance (chunk sizes 1..=13).
    let data = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let expected_64 = ref_stream_bytes_64(0x1234_5678_9abc_def0, data);
    let expected_128 = ref_stream_bytes_128(0x1234_5678_9abc_def0, data);
    for chunk_len in 1..=13 {
        let mut h64 = SipHasher13::new(0x1234_5678_9abc_def0);
        let mut h128 = SipHasher13::from_key(SipKey::new_128(0x1234_5678_9abc_def0));
        for chunk in data.chunks(chunk_len) {
            h64.write(chunk);
            h128.write(chunk);
        }
        assert_eq!(h64.finish_64(), expected_64);
        assert_eq!(h128.finish_128(), expected_128);
    }
}
