//! `IntervalSet<V>`: a mutable set of values of an [`crate::OrderedDomain`].
//!
//! It is the mutable counterpart of [`FrozenIntervalSet`]. It stores the same
//! canonical boundaries in a crate-private B+tree, so one insert or remove
//! costs `O(log n)` instead of a rebuild. Like the frozen set, it is a thin
//! typed wrapper over a domain-free kernel.
//!
//! Insert and remove of one value toggle the two cuts of `{v}` atomically:
//! Phase 1 plans both paths (all `Ord`/`Eq`/`Clone` calls and buffer
//! allocations) before Phase 2 commits both cuts and defers dropping displaced
//! boundaries until all tree invariants and flags are updated.

use crate::kernel::{BoundaryOf, cut_to_boundary, tree_segment_of};
use crate::set::FrozenIntervalSet;
use crate::tree::RawTreeSet;
use core::marker::PhantomData;
use frost_domain::{Cut, ExtensionalDomain, IntervalKey};

/// A mutable set of values of a totally ordered domain, stored as disjoint intervals.
///
/// It keeps the canonical boundaries of `FrozenIntervalSet` in a B+tree, so a
/// single-value insert or remove costs `O(log n)` in the number of boundaries.
///
/// Freeze before publishing a snapshot.
///
/// ```compile_fail,E0277
/// use frost_interval::IntervalSet;
/// fn snapshot<T: frost_core::SnapshotValue>() {}
/// snapshot::<IntervalSet<u8>>();
/// ```
pub struct IntervalSet<V: IntervalKey> {
    raw: RawTreeSet<BoundaryOf<V>>,
    _v: PhantomData<V>,
}

impl<V: IntervalKey> frost_core::read::SetContains<V> for IntervalSet<V> {
    fn contains(&self, query: &V) -> bool {
        self.contains(query)
    }
}

impl<V: IntervalKey> frost_core::read::BatchContains<V> for IntervalSet<V> {}

impl<V: IntervalKey> Clone for IntervalSet<V> {
    fn clone(&self) -> Self {
        Self {
            raw: self.raw.clone(),
            _v: PhantomData,
        }
    }
}

impl<V: IntervalKey> Default for IntervalSet<V> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<V: IntervalKey + ExtensionalDomain> PartialEq for IntervalSet<V> {
    fn eq(&self, o: &Self) -> bool {
        self.raw.starts_inside == o.raw.starts_inside
            && self.raw.tree.len() == o.raw.tree.len()
            && self.raw.tree.to_vec() == o.raw.tree.to_vec()
    }
}

impl<V: IntervalKey + ExtensionalDomain> Eq for IntervalSet<V> {}

impl<V: IntervalKey + core::fmt::Debug> core::fmt::Debug for IntervalSet<V> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.freeze().fmt(f)
    }
}

impl<V: IntervalKey> IntervalSet<V> {
    /// The empty set.
    pub fn empty() -> Self {
        Self {
            raw: RawTreeSet::empty(),
            _v: PhantomData,
        }
    }

    /// The whole declared domain.
    pub fn all() -> Self {
        Self {
            raw: RawTreeSet::all(),
            _v: PhantomData,
        }
    }

    /// One descent of the tree.
    #[inline]
    pub fn contains(&self, x: &V) -> bool {
        self.raw.inside(tree_segment_of::<V>(&self.raw.tree, x))
    }

    /// Adds `v`. Returns `false` if it was already a member.
    pub fn insert(&mut self, v: V) -> bool {
        if self.contains(&v) {
            return false;
        }
        self.toggle_value(v);
        true
    }

    /// Removes `v`. Returns `false` if it was not a member.
    pub fn remove(&mut self, v: &V) -> bool {
        if !self.contains(v) {
            return false;
        }
        self.toggle_value(v.clone());
        true
    }

    /// Symmetric difference with `{v}`: toggles the cuts below and above `v`
    /// atomically via a joint 2-phase deferred-`Drop` commit.
    fn toggle_value(&mut self, v: V) {
        let below = cut_to_boundary::<V>(Cut::Below(v.clone()));
        let above = cut_to_boundary::<V>(Cut::Above(v));
        self.raw.toggle_pair(below, above);
    }

    /// The complement in the declared domain, in O(1).
    #[must_use]
    pub fn complement(mut self) -> Self {
        self.raw.starts_inside = !self.raw.starts_inside;
        self
    }

    /// `true` if the set has no members.
    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    /// `true` if every value of the domain is a member.
    pub fn is_all(&self) -> bool {
        self.raw.is_all()
    }

    /// The number of stored boundaries.
    pub fn boundary_count(&self) -> usize {
        self.raw.tree.len()
    }

    /// The number of maximal disjoint intervals.
    pub fn interval_count(&self) -> usize {
        self.raw.interval_count()
    }

    /// The heap memory that the tree uses, in bytes.
    pub fn heap_bytes(&self) -> usize {
        self.raw.tree.heap_bytes()
    }

    /// Exact number of members, or `None` for the full 128-bit universe.
    ///
    /// # Panics
    /// Panics if the domain codec cannot decode its own stored word.
    pub fn checked_count(&self) -> Option<u128>
    where
        V: frost_domain::Ranked,
    {
        let mut start = self.raw.starts_inside.then_some(0u128);
        let mut count = 0u128;
        self.raw.tree.for_each(|b| {
            let rank = V::decode(&b.word)
                .expect("stored word encodes a domain member")
                .rank();
            if let Some(lo) = start.take() {
                // A run ending before Top, together with all preceding runs,
                // fits in u128 because their union excludes the last member.
                count += rank - lo;
            } else {
                start = Some(rank);
            }
        });
        if let Some(lo) = start {
            count.checked_add(V::greatest().rank() - lo)?.checked_add(1)
        } else {
            Some(count)
        }
    }

    /// The same set as a [`FrozenIntervalSet`], in O(n).
    pub fn freeze(&self) -> FrozenIntervalSet<V> {
        FrozenIntervalSet::from_raw(self.raw.to_raw_set())
    }

    #[cfg(test)]
    pub(crate) fn check_invariants(&self) {
        self.raw.tree.check();
    }
}

impl<V: IntervalKey> From<&FrozenIntervalSet<V>> for IntervalSet<V> {
    /// O(n): the boundaries are already sorted.
    fn from(s: &FrozenIntervalSet<V>) -> Self {
        Self {
            raw: RawTreeSet::from_raw_set(&s.raw),
            _v: PhantomData,
        }
    }
}

impl<V: IntervalKey> From<FrozenIntervalSet<V>> for IntervalSet<V> {
    fn from(s: FrozenIntervalSet<V>) -> Self {
        Self::from(&s)
    }
}

impl<V: IntervalKey> Extend<V> for IntervalSet<V> {
    fn extend<I: IntoIterator<Item = V>>(&mut self, it: I) {
        for v in it {
            self.insert(v);
        }
    }
}

impl<V: IntervalKey> FromIterator<V> for IntervalSet<V> {
    fn from_iter<I: IntoIterator<Item = V>>(it: I) -> Self {
        let mut s = Self::empty();
        s.extend(it);
        s
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::vec::Vec;
    use core::cmp::Ordering;
    use frost_domain::{
        CoveredDomain, Dense, DenseDomain, Discrete, DiscreteDomain, Domain, Greatest, Least,
        LowerBounded, NoGreatest, NoLeast, OrderedDomain, UpperBounded, WordCodec,
    };
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Hook {
        Ord,
        Eq,
        Clone,
        Drop,
    }

    #[derive(Debug, Default)]
    struct State {
        armed: Option<(Hook, usize)>,
        counts: [usize; 4],
        fired: [usize; 4],
        next_id: u64,
        drops: BTreeMap<u64, usize>,
        live: usize,
        double_drops: usize,
    }

    #[derive(Clone, Debug, Default)]
    struct Tracker(Rc<RefCell<State>>);

    impl Tracker {
        fn new_word(&self, v: u16) -> TrackedWord {
            let mut st = self.0.borrow_mut();
            let id = st.next_id;
            st.next_id += 1;
            st.drops.insert(id, 0);
            st.live += 1;
            TrackedWord {
                v,
                id,
                tracker: self.clone(),
            }
        }
        fn reset_counts(&self) {
            let mut st = self.0.borrow_mut();
            st.armed = None;
            st.counts = [0; 4];
        }
        fn arm(&self, hook: Hook, step: usize) {
            let mut st = self.0.borrow_mut();
            st.counts = [0; 4];
            st.armed = Some((hook, step));
        }
        fn disarm(&self) {
            self.0.borrow_mut().armed = None;
        }
        fn hit(&self, hook: Hook) -> bool {
            let mut st = self.0.borrow_mut();
            st.counts[hook as usize] += 1;
            let c = st.counts[hook as usize];
            if st.armed == Some((hook, c)) {
                st.armed = None;
                st.fired[hook as usize] += 1;
                true
            } else {
                false
            }
        }
    }

    #[derive(Debug)]
    struct TrackedWord {
        v: u16,
        id: u64,
        tracker: Tracker,
    }

    impl Clone for TrackedWord {
        fn clone(&self) -> Self {
            assert!(!self.tracker.hit(Hook::Clone), "word Clone panic");
            self.tracker.new_word(self.v)
        }
    }
    impl PartialEq for TrackedWord {
        fn eq(&self, other: &Self) -> bool {
            assert!(!self.tracker.hit(Hook::Eq), "word Eq panic");
            self.v == other.v
        }
    }
    impl Eq for TrackedWord {}
    impl PartialOrd for TrackedWord {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }
    impl Ord for TrackedWord {
        fn cmp(&self, other: &Self) -> Ordering {
            assert!(!self.tracker.hit(Hook::Ord), "word Ord panic");
            self.v.cmp(&other.v)
        }
    }
    impl Drop for TrackedWord {
        fn drop(&mut self) {
            let panic_now = {
                let mut st = self.tracker.0.borrow_mut();
                let e = st.drops.entry(self.id).or_insert(0);
                *e += 1;
                if *e > 1 {
                    st.double_drops += 1;
                }
                st.live -= 1;
                st.counts[Hook::Drop as usize] += 1;
                let c = st.counts[Hook::Drop as usize];
                if st.armed == Some((Hook::Drop, c)) && !std::thread::panicking() {
                    st.armed = None;
                    st.fired[Hook::Drop as usize] += 1;
                    true
                } else {
                    false
                }
            };
            assert!(!panic_now, "word Drop panic");
        }
    }

    std::thread_local! {
        static ACTIVE_TRACKER: RefCell<Option<Tracker>> = const { RefCell::new(None) };
    }

    fn current_tracker() -> Tracker {
        ACTIVE_TRACKER.with(|cell| cell.borrow().clone().expect("active tracker"))
    }

    /// Bounded discrete domain `[0..=511]` whose `Word` is `TrackedWord`, so
    /// every `Ord`/`Eq`/`Clone`/`Drop` inside `IntervalSet` is observed.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct TrackedDisc(u16);

    impl Domain for TrackedDisc {}
    impl WordCodec for TrackedDisc {
        type Word = TrackedWord;
        fn encode(&self) -> TrackedWord {
            current_tracker().new_word(self.0)
        }
        fn decode(word: &TrackedWord) -> Option<Self> {
            (word.v <= 511).then_some(TrackedDisc(word.v))
        }
    }
    impl OrderedDomain for TrackedDisc {
        type Density = Discrete;
        type Lower = Least;
        type Upper = Greatest;
    }
    impl CoveredDomain for TrackedDisc {
        fn succ(&self) -> Option<Self> {
            (self.0 < 511).then_some(TrackedDisc(self.0 + 1))
        }
    }
    impl DiscreteDomain for TrackedDisc {
        fn pred(&self) -> Option<Self> {
            self.0.checked_sub(1).map(TrackedDisc)
        }
    }
    impl LowerBounded for TrackedDisc {
        fn least() -> Self {
            TrackedDisc(0)
        }
    }
    impl UpperBounded for TrackedDisc {
        fn greatest() -> Self {
            TrackedDisc(511)
        }
    }

    /// Unbounded dense domain whose `Word = Self = TrackedWord` (`identity_encoding!`).
    impl Domain for TrackedWord {}
    impl WordCodec for TrackedWord {
        type Word = Self;
        fn encode(&self) -> Self {
            self.clone()
        }
        fn decode(word: &Self) -> Option<Self> {
            Some(word.clone())
        }
        fn into_word(self) -> Self {
            self
        }
        fn with_word<R>(&self, f: impl FnOnce(&Self) -> R) -> R {
            f(self)
        }
    }
    impl OrderedDomain for TrackedWord {
        type Density = Dense;
        type Lower = NoLeast;
        type Upper = NoGreatest;
    }
    impl DenseDomain for TrackedWord {}

    fn disc_members(set: &IntervalSet<TrackedDisc>) -> Vec<u16> {
        (0..=511u16)
            .filter(|&v| set.contains(&TrackedDisc(v)))
            .collect()
    }

    fn sweep_discrete_interval_set(tracker: &Tracker) {
        // 33 isolated even points {2, 4, ..., 66} -> 66 boundaries (2 leaves across the 64 seam).
        let init_vals: Vec<u16> = (1..=33u16).map(|k| k * 2).collect();
        let ops: [(bool, u16, bool); 6] = [
            (true, 0, false),   // MIN: flips starts_inside + adds boundary 1 atomically
            (true, 511, false), // MAX: single boundary 511
            (true, 100, false), // interior insert crossing 66 -> 68 boundaries
            (false, 2, true),   // interior delete crossing 66 -> 64 leaf merge/rebalance + Drops
            (true, 3, true), // fills gap between 2 and 4, removing boundaries 3 & 4 (deferred Drop!)
            (false, 66, true), // deletes last isolated point, removing boundaries 66 & 67
        ];

        for &(is_insert, val, expect_post_drop) in &ops {
            let build = || {
                tracker.disarm();
                let mut s = IntervalSet::<TrackedDisc>::empty();
                for &v in &init_vals {
                    s.insert(TrackedDisc(v));
                }
                s
            };
            let mut base = build();
            let pre = disc_members(&base);
            tracker.reset_counts();
            if is_insert {
                base.insert(TrackedDisc(val));
            } else {
                base.remove(&TrackedDisc(val));
            }
            let counts = tracker.0.borrow().counts;
            let post_live = tracker.0.borrow().live;
            base.check_invariants();
            let post = disc_members(&base);
            drop(base);
            assert_eq!(tracker.0.borrow().live, 0);
            assert_eq!(tracker.0.borrow().double_drops, 0);

            for hook in [Hook::Ord, Hook::Eq, Hook::Clone] {
                for step in 1..=counts[hook as usize] {
                    let mut s = build();
                    let pre_live = tracker.0.borrow().live;
                    tracker.arm(hook, step);
                    let res = catch_unwind(AssertUnwindSafe(|| {
                        if is_insert {
                            s.insert(TrackedDisc(val));
                        } else {
                            s.remove(&TrackedDisc(val));
                        }
                    }));
                    tracker.disarm();
                    assert!(res.is_err());
                    s.check_invariants();
                    assert_eq!(disc_members(&s), pre);
                    assert_eq!(tracker.0.borrow().live, pre_live);
                    assert_eq!(tracker.0.borrow().double_drops, 0);
                    drop(s);
                    assert_eq!(tracker.0.borrow().live, 0);
                }
            }

            let mut saw_post_commit_drop = false;
            for step in 1..=counts[Hook::Drop as usize] {
                let mut s = build();
                let pre_live = tracker.0.borrow().live;
                tracker.arm(Hook::Drop, step);
                let res = catch_unwind(AssertUnwindSafe(|| {
                    if is_insert {
                        s.insert(TrackedDisc(val));
                    } else {
                        s.remove(&TrackedDisc(val));
                    }
                }));
                tracker.disarm();
                assert!(res.is_err());
                s.check_invariants();
                let actual = disc_members(&s);
                if actual == post {
                    saw_post_commit_drop = true;
                    assert_eq!(tracker.0.borrow().live, post_live);
                } else {
                    assert_eq!(actual, pre, "Drop step {step} left half-mutated set!");
                    assert_eq!(tracker.0.borrow().live, pre_live);
                }
                assert_eq!(tracker.0.borrow().double_drops, 0);
                drop(s);
                assert_eq!(tracker.0.borrow().live, 0);
            }
            if expect_post_drop {
                assert!(
                    saw_post_commit_drop,
                    "expected deferred post-commit Drop panic on op=({is_insert}, {val})"
                );
            }
        }
    }

    fn sweep_dense_interval_set(tracker: &Tracker) {
        let build_dense = || {
            tracker.disarm();
            let mut s = IntervalSet::<TrackedWord>::empty();
            for k in 0..33u16 {
                s.insert(tracker.new_word(k * 2));
            }
            s
        };
        let dense_members = |s: &IntervalSet<TrackedWord>| -> Vec<u16> {
            tracker.disarm();
            (0..=70u16)
                .filter(|&v| s.contains(&tracker.new_word(v)))
                .collect()
        };
        for &(is_insert, val) in &[(true, 33u16), (false, 0u16), (false, 64u16)] {
            let mut base = build_dense();
            let pre = dense_members(&base);
            let probe = tracker.new_word(val);
            tracker.reset_counts();
            if is_insert {
                base.insert(probe);
            } else {
                base.remove(&probe);
                drop(probe);
            }
            let counts = tracker.0.borrow().counts;
            let post_live = tracker.0.borrow().live;
            base.check_invariants();
            let post = dense_members(&base);
            drop(base);
            assert_eq!(tracker.0.borrow().live, 0);

            for hook in [Hook::Ord, Hook::Eq, Hook::Clone] {
                for step in 1..=counts[hook as usize] {
                    let mut s = build_dense();
                    let pre_live = tracker.0.borrow().live;
                    let arg = tracker.new_word(val);
                    tracker.arm(hook, step);
                    let res = catch_unwind(AssertUnwindSafe(|| {
                        if is_insert {
                            s.insert(arg);
                        } else {
                            s.remove(&arg);
                        }
                    }));
                    tracker.disarm();
                    assert!(res.is_err());
                    s.check_invariants();
                    assert_eq!(dense_members(&s), pre);
                    assert_eq!(tracker.0.borrow().live, pre_live);
                    assert_eq!(tracker.0.borrow().double_drops, 0);
                    drop(s);
                    assert_eq!(tracker.0.borrow().live, 0);
                }
            }
            for step in 1..=counts[Hook::Drop as usize] {
                let mut s = build_dense();
                let arg = tracker.new_word(val);
                tracker.arm(Hook::Drop, step);
                let res = catch_unwind(AssertUnwindSafe(|| {
                    if is_insert {
                        s.insert(arg);
                    } else {
                        s.remove(&arg);
                        drop(arg);
                    }
                }));
                tracker.disarm();
                assert!(res.is_err());
                s.check_invariants();
                assert_eq!(dense_members(&s), post);
                assert_eq!(tracker.0.borrow().live, post_live);
                assert_eq!(tracker.0.borrow().double_drops, 0);
                drop(s);
                assert_eq!(tracker.0.borrow().live, 0);
            }
        }
    }

    /// End-to-end phase-split unwind sweep on `IntervalSet` covering both
    /// `Discrete` (with `MIN` atomic `starts_inside` flip, `MAX`, and 64-key
    /// leaf split/merge/rebalance) and `Dense` (`identity_encoding!`) domains.
    #[test]
    fn interval_set_phase_split_unwind_sweep() {
        let tracker = Tracker::default();
        ACTIVE_TRACKER.with(|c| *c.borrow_mut() = Some(tracker.clone()));

        sweep_discrete_interval_set(&tracker);
        sweep_dense_interval_set(&tracker);

        let fired = tracker.0.borrow().fired;
        assert!(fired[Hook::Ord as usize] > 0);
        assert!(fired[Hook::Eq as usize] > 0);
        assert!(fired[Hook::Clone as usize] > 0);
        assert!(fired[Hook::Drop as usize] > 0);
        ACTIVE_TRACKER.with(|c| *c.borrow_mut() = None);
    }
}
