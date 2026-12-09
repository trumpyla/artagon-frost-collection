//! Read capabilities shared by mutable backends, exact frozen wrappers and
//! family types.
//!
//! Each trait names one capability. Algorithms bound on the capability they
//! use, never on "a frozen collection" or on a universal collection trait:
//!
//! ```
//! # extern crate frost_core as frost;
//! # #[cfg(feature = "std")]
//! # {
//! use frost::prelude::*;
//! use std::collections::{BTreeMap, HashMap};
//!
//! fn total<M>(m: &M, keys: &[&str]) -> u32
//! where
//!     M: LookupRef<str, Value = u32>,
//! {
//!     keys.iter().filter_map(|k| m.get(k)).sum()
//! }
//!
//! let h: HashMap<String, u32> = [("a".into(), 1), ("b".into(), 2)].into();
//! let b: BTreeMap<String, u32> = [("a".into(), 1), ("b".into(), 2)].into();
//! assert_eq!(total(&h, &["a", "b", "z"]), 3);       // mutable backend
//! assert_eq!(total(&b.seal(), &["a", "b", "z"]), 3); // frozen backend
//! # }
//! ```
//!
//! Batch capabilities ([`BatchContains`], [`BatchValueRef`],
//! [`BatchMultimapSliceRef`]) answer many queries in caller order. They are
//! dyn-compatible for unsized queries, allocate nothing, and panic before any
//! query or write when the output slice and the query slice differ in length:
//!
//! ```
//! # extern crate frost_core as frost;
//! use frost::prelude::*;
//!
//! struct Words(&'static [&'static str]);
//! impl SetContains<str> for Words {
//!     fn contains(&self, query: &str) -> bool {
//!         self.0.contains(&query)
//!     }
//! }
//! impl BatchContains<str> for Words {}
//!
//! let erased: &dyn BatchContains<str> = &Words(&["a", "b"]);
//! let mut out = [false; 3];
//! erased.contains_ref_batch(&["a", "z", "a"], &mut out);
//! assert_eq!(out, [true, false, true]);
//! assert_eq!(erased.count_ref_present(&["a", "z", "b"]), 2);
//! ```
//!
//! ```should_panic
//! # extern crate frost_core as frost;
//! # use frost::prelude::*;
//! # struct Empty;
//! # impl SetContains<str> for Empty {
//! #     fn contains(&self, _: &str) -> bool { unreachable!("no query runs") }
//! # }
//! # impl BatchContains<str> for Empty {}
//! let mut out = [true; 1];
//! Empty.contains_ref_batch(&["a", "b"], &mut out); // panics before any query
//! ```
//!
//! Contiguous sequences implement [`ContiguousSlice`], which automatically
//! provides `Deref<Target = [T]>` and `AsRef<[T]>` on `Frozen<B>`.
//!
//! # Dispatch
//! Traversal traits carry generic associated iterator types so callers can
//! name and bound them (`for<'a> C::Iter<'a>: ExactSizeIterator` is *not*
//! required; add it at the use site). GAT-bearing traits are not
//! dyn-compatible. Lookup traits ([`LookupRef`], [`SetContains`], [`SetGet`],
//! [`PriorityRead`], [`IndexedEntries`], [`IndexOf`]) have no GATs and no
//! generic methods, so they *are* dyn-compatible:
//!
//! ```
//! # extern crate frost_core as frost;
//! # #[cfg(feature = "std")]
//! # {
//! use frost::prelude::*;
//! use std::collections::HashMap;
//! let m: Frozen<HashMap<String, u32>> = HashMap::from([("a".to_owned(), 1)]).seal();
//! let erased: &dyn LookupRef<str, Key = String, Value = u32> = &m;
//! assert_eq!(erased.get("a"), Some(&1));
//! # }
//! ```

use core::ops::RangeBounds;

/// Contiguous sequence storage exposing its elements as a single borrowed slice.
///
/// Implementing this trait on an [`Eligible`](crate::Eligible) backend
/// automatically provides `Deref<Target = [Self::Item]>` and
/// `AsRef<[Self::Item]>` for [`Frozen<B>`](crate::Frozen) without foreign-trait
/// coherence conflicts.
pub trait ContiguousSlice {
    /// Stored element type.
    type Item;
    /// Borrow all stored elements as a single contiguous slice.
    fn as_slice(&self) -> &[Self::Item];
}

/// Number of stored elements or entries, counted as `usize`.
///
/// Representations whose natural cardinality is not a `usize` (for example a
/// compressed `u64` integer set) deliberately do not implement this trait; they
/// expose their own cardinality capability instead.
pub trait Len {
    /// Number of elements or entries.
    fn len(&self) -> usize;
    /// `true` when [`len`](Self::len) is zero.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Cardinality for collections whose element count is naturally a `u64`.
///
/// This counts members, never the size of a bitset's addressable universe.
/// A compressed set may contain more members than fit in a target's `usize`;
/// implementations must not truncate its cardinality to implement [`Len`].
pub trait Cardinality {
    /// Number of members. Consult the backend for the cost of counting.
    fn cardinality(&self) -> u64;
}

/// Traversal that yields values, as used by compressed integer sets.
///
/// Unlike [`Elements`], this makes no claim that an element is stored at an
/// address that can be borrowed. Iterator capabilities and order remain those
/// of the backend.
pub trait ValueElements: ElementType {
    /// Iterator of reconstructed or copied values.
    type Values<'a>: Iterator<Item = Self::Item>
    where
        Self: 'a;
    /// Iterate the member values.
    fn values(&self) -> Self::Values<'_>;
}

/// Borrow a value when a backend cannot also lend a stored key representative.
///
/// Generational maps synthesize their keys from slots and generations. They
/// can implement this trait without pretending to satisfy [`LookupRef`].
pub trait ValueRef<Q: ?Sized> {
    /// Value stored under a key.
    type Value: ?Sized;
    /// Borrow the value associated with `query`.
    fn get_ref(&self, query: &Q) -> Option<&Self::Value>;
}

/// Lookup that returns a value, for example one decoded from compressed bytes.
///
/// This is deliberately independent of [`LookupRef`]: an FST's integer result
/// need not exist as an addressable integer in its serialized representation.
pub trait LookupValue<Q: ?Sized> {
    /// Returned value.
    type Value;
    /// Retrieve the decoded value associated with `query`.
    fn get_value(&self, query: &Q) -> Option<Self::Value>;
}

/// Borrowed traversal of stored elements in the collection's documented order.
///
/// No `DoubleEndedIterator`, `ExactSizeIterator` or `FusedIterator` promise is
/// made here; concrete iterator types may provide them.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not provide borrowed traversal of stored elements",
    note = "maps implement `Entries`; bit and integer sets yield values, not references"
)]
pub trait Elements: ElementType {
    /// Borrowing iterator.
    type Iter<'a>: Iterator<Item = &'a Self::Item>
    where
        Self: 'a;
    /// Iterate stored elements.
    fn elements(&self) -> Self::Iter<'_>;
}

/// Element type of a sequence, set or heap.
///
/// Kept separate from [`Elements`] so that element-typed capabilities without
/// GATs ([`SetGet`], [`DequeRead`], [`PriorityRead`], …) stay dyn-compatible.
pub trait ElementType {
    /// Stored element type.
    type Item;
}

/// Key and value types of a map-like collection.
pub trait MapTypes {
    /// Stored key type.
    type Key;
    /// Stored value type.
    type Value;
}

/// Lookup by a borrowed query `Q`, returning references to stored data.
///
/// The relation between `Q` and [`MapTypes::Key`] (`Borrow` + `Hash`/`Eq`,
/// `Borrow` + `Ord`, `Equivalent`, …) is a bound on each *implementation*, never
/// on the trait. Implementations must agree with the backend's own lookup.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be queried by `&{Q}`",
    note = "check the backend's key relation: `K: Borrow<{Q}>` with `Hash + Eq` (hash maps), `Ord` (ordered maps), or the backend's `Equivalent` trait"
)]
pub trait LookupRef<Q: ?Sized>: MapTypes {
    /// Stored key and value for `query`. The returned key is the *stored
    /// representative*, which may differ observably from `query`.
    fn get_key_value(&self, query: &Q) -> Option<(&Self::Key, &Self::Value)>;

    /// Stored value for `query`.
    fn get(&self, query: &Q) -> Option<&Self::Value> {
        self.get_key_value(query).map(|(_, v)| v)
    }

    /// `true` if an entry equivalent to `query` is stored.
    fn contains_key(&self, query: &Q) -> bool {
        self.get_key_value(query).is_some()
    }
}

/// Borrowed traversal of `(key, value)` entries in the documented order.
pub trait Entries: MapTypes {
    /// Borrowing entry iterator.
    type Iter<'a>: Iterator<Item = (&'a Self::Key, &'a Self::Value)>
    where
        Self: 'a;
    /// Iterate stored entries.
    fn entries(&self) -> Self::Iter<'_>;
}

/// Entries in ascending key order with access to both ends.
///
/// Implementors that also implement [`Entries`] promise ascending key order.
/// Not a subtrait of [`Entries`]: that keeps it dyn-compatible, and avoids a
/// `for<'a> Self::Iter<'a>: DoubleEndedIterator` bound (higher-ranked bounds
/// over `where Self: 'a` GATs currently force `Self: 'static`).
pub trait OrderedEntries: MapTypes {
    /// Entry with the least key. Named like `BTreeMap::first_key_value`
    /// (`&self`) so the trait never outranks std's `first_entry(&mut self)`.
    fn first_key_value(&self) -> Option<(&Self::Key, &Self::Value)>;
    /// Entry with the greatest key.
    fn last_key_value(&self) -> Option<(&Self::Key, &Self::Value)>;
}

/// Bounded traversal of an ordered map by borrowed bounds.
///
/// # Panics
/// Implementations panic on the same inverted or empty-excluded bounds that
/// `BTreeMap::range` rejects, so every ordered representation behaves alike.
pub trait RangeEntries<Q: ?Sized>: MapTypes {
    /// Iterator over the entries within a range.
    type Range<'a>: DoubleEndedIterator<Item = (&'a Self::Key, &'a Self::Value)>
    where
        Self: 'a;
    /// Entries whose keys fall in `range`, ascending.
    fn range_entries<R: RangeBounds<Q>>(&self, range: R) -> Self::Range<'_>;
}

/// Membership test that promises no reference to a stored element.
///
/// This is the capability a compressed or computed set can honestly offer.
pub trait SetContains<Q: ?Sized> {
    /// `true` if an element equivalent to `query` is a member.
    fn contains(&self, query: &Q) -> bool;
}

/// Counts distinct stored keys that start with a borrowed prefix, without allocation.
/// An empty prefix counts every key. The prefix itself need not be a stored key.
pub trait PrefixCount<Q: ?Sized> {
    /// Number of keys beginning with `prefix`.
    fn prefix_count(&self, prefix: &Q) -> usize;
}

/// Exact membership and allocation-free lookup of stored prefixes of a query.
/// Matches borrow the query, so a string match always ends on a UTF-8 boundary.
pub trait PrefixLookup<Q: ?Sized>: SetContains<Q> + PrefixCount<Q> {
    /// Longest stored prefix of `query`, including the empty key if stored.
    /// Returns `None` when no stored key is a prefix.
    fn longest_prefix<'q>(&self, query: &'q Q) -> Option<&'q Q>;

    /// Visits every stored prefix of `query` once, from shortest to longest.
    fn common_prefixes<'q>(&self, query: &'q Q, visit: &mut dyn FnMut(&'q Q));
}

/// Allocation-free prefix lookup on a map. Matched keys borrow the query and
/// matched values borrow the map.
pub trait PrefixMapLookup<Q: ?Sized>: ValueRef<Q> + PrefixCount<Q> {
    /// Longest stored prefix of `query` and its value, or `None` if none matches.
    fn longest_prefix_entry<'q>(&self, query: &'q Q) -> Option<(&'q Q, &Self::Value)>;

    /// Values whose keys start with `prefix`, in byte-lexicographic key order.
    /// The slice length equals `prefix_count(prefix)`, including for an empty prefix.
    fn values_with_prefix(&self, prefix: &Q) -> &[Self::Value]
    where
        Self::Value: Sized;
}

/// Order statistics for distinct keys in ascending order, without allocation.
/// For every stored key `k`, `select(rank(&k))` returns `Some(k)`.
pub trait RankSelect<K> {
    /// Number of stored keys strictly less than `key`, including when `key` is absent.
    fn rank(&self, key: &K) -> usize;

    /// Key at zero-based `index`, or `None` when the index is out of range.
    fn select(&self, index: usize) -> Option<K>;

    /// Least stored key greater than or equal to `key`, or `None` if none exists.
    fn next_geq(&self, key: &K) -> Option<K>;

    /// Greatest stored key less than or equal to `key`, or `None` if none exists.
    fn prev_leq(&self, key: &K) -> Option<K>;
}

/// Retrieve the stored representative element for a query.
pub trait SetGet<Q: ?Sized>: SetContains<Q> + ElementType {
    /// Stored element equivalent to `query`.
    fn get(&self, query: &Q) -> Option<&Self::Item>;
}

/// Ordered sets: least and greatest element.
pub trait OrderedElements: ElementType {
    /// Least element.
    fn first_element(&self) -> Option<&Self::Item>;
    /// Greatest element.
    fn last_element(&self) -> Option<&Self::Item>;
}

/// Bounded traversal of an ordered set.
///
/// # Panics
/// Same bound validation as `BTreeSet::range`.
pub trait RangeElements<Q: ?Sized>: Elements {
    /// Iterator over elements within a range.
    type Range<'a>: DoubleEndedIterator<Item = &'a Self::Item>
    where
        Self: 'a;
    /// Elements in `range`, ascending.
    fn range_elements<R: RangeBounds<Q>>(&self, range: R) -> Self::Range<'_>;
}

/// Logical front/back of a double-ended sequence.
pub trait DequeRead: ElementType {
    /// First element in logical order.
    fn front(&self) -> Option<&Self::Item>;
    /// Last element in logical order.
    fn back(&self) -> Option<&Self::Item>;
}

/// Ring storage exposed as two borrowed slices in logical order.
///
/// Not implemented for contiguous types: obtaining one slice there is
/// `AsRef<[T]>`. Not emulated by copying.
pub trait TwoSlices: ElementType {
    /// `(head, tail)`; concatenated they are the logical sequence.
    fn as_slices(&self) -> (&[Self::Item], &[Self::Item]);
}

/// The priority element of a heap. Heap traversal order is storage order, not
/// priority order; this trait is the only priority-aware read.
pub trait PriorityRead: ElementType {
    /// Greatest element under the heap's ordering.
    fn peek(&self) -> Option<&Self::Item>;
}

/// Positional access to entries of an insertion-ordered map.
pub trait IndexedEntries: MapTypes {
    /// Entry at `index` in insertion (or explicitly reordered) order.
    fn get_index(&self, index: usize) -> Option<(&Self::Key, &Self::Value)>;
}

/// Position of a key in an insertion-ordered map.
pub trait IndexOf<Q: ?Sized>: IndexedEntries {
    /// Position of the entry equivalent to `query`.
    fn get_index_of(&self, query: &Q) -> Option<usize>;
}

// ---------------------------------------------------------------------------
// Batch reads. Each `*_batch` method checks `queries.len() == out.len()`
// before it evaluates a query or writes an output slot.
// ---------------------------------------------------------------------------

/// Panics unless a batch has as many output slots as queries.
///
/// Every batch method calls this before it evaluates a query or writes to
/// `out`, so a length mismatch leaves `out` unchanged, also on an empty
/// collection. Implementations that override a batch method must call it
/// first as well.
///
/// # Panics
/// When `queries != out`, naming `method` and both lengths.
#[track_caller]
#[inline]
pub fn check_batch_len(method: &'static str, queries: usize, out: usize) {
    assert!(
        queries == out,
        "{method}: queries.len() is {queries} but out.len() is {out}; the lengths must be equal"
    );
}

/// Approximate membership of the distinct keys used to build a filter.
///
/// Every build key must return `true`. An empty filter always returns `false`.
/// A positive result for any other key is a false positive.
///
/// # Security
///
/// [`false_positive_bound`](Self::false_positive_bound) is a model-based
/// theoretical upper bound for distinct, uniformly distributed 64-bit digests
/// independent of the filter seed. Colliding digests share a result. For
/// adversarial inputs, use a secret per-deployment seed. Never use an
/// approximate filter as the sole basis for authorization. Verify positive
/// results against the exact store, for example through a verified
/// `Prefiltered<F, C>`.
pub trait MayContain<Q: ?Sized> {
    /// Returns whether `query` could be a build key.
    fn may_contain(&self, query: &Q) -> bool;

    /// Writes the scalar result for each borrowed query in input order.
    ///
    /// # Panics
    /// When the slice lengths differ, before evaluating a query or writing a result.
    #[track_caller]
    fn may_contain_ref_batch(&self, queries: &[&Q], out: &mut [bool]) {
        check_batch_len("may_contain_ref_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.may_contain(query);
        }
    }

    /// Writes the scalar result for each query in a contiguous slice in input order.
    ///
    /// # Panics
    /// When the slice lengths differ, before evaluating a query or writing a result.
    #[track_caller]
    fn may_contain_batch(&self, queries: &[Q], out: &mut [bool])
    where
        Q: Sized,
    {
        check_batch_len("may_contain_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.may_contain(query);
        }
    }

    /// Upper bound on the false-positive probability under the trait's digest model.
    fn false_positive_bound(&self) -> f64;

    /// Number of distinct build keys, counted before deduplicating their digests.
    fn exact_len(&self) -> usize;
}

/// Evaluates a keyless static function. Each build key yields its associated
/// value. Other queries on a nonempty function yield an unspecified stored
/// value. Callers needing a membership decision must verify the key separately.
pub trait StaticFunction<Q: ?Sized> {
    /// Value borrowed from the function.
    type Value: ?Sized;

    /// Evaluates a query, returning its exact value when it is a build key.
    ///
    /// # Panics
    /// If and only if the function is empty.
    #[track_caller]
    fn eval_unchecked_member(&self, query: &Q) -> &Self::Value {
        self.eval_if_nonempty(query)
            .expect("cannot evaluate an empty static function")
    }

    /// Returns `None` exactly when the function is empty. Otherwise returns
    /// a stored value for every query, including keys outside the build set.
    fn eval_if_nonempty(&self, query: &Q) -> Option<&Self::Value>;

    /// Writes [`eval_unchecked_member`](Self::eval_unchecked_member) results
    /// in query order. Two empty slices require no evaluations.
    ///
    /// # Panics
    /// When the slice lengths differ, before evaluating a query or writing a
    /// result. An empty function also panics when given a nonempty batch.
    #[track_caller]
    fn eval_unchecked_member_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [&'a Self::Value]) {
        check_batch_len("eval_unchecked_member_ref_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.eval_unchecked_member(query);
        }
    }
}

/// Membership for many queries at once, in caller order.
///
/// Slot `i` of `out` receives `self.contains(queries[i])`. The provided
/// methods allocate nothing; engines may override them to dispatch on their
/// layout once per batch. The trait is dyn-compatible, including for unsized
/// `Q` such as `str` (the `Q: Sized` methods are then unavailable).
pub trait BatchContains<Q: ?Sized>: SetContains<Q> {
    /// Membership of each borrowed query.
    ///
    /// # Panics
    /// When `queries.len() != out.len()`, before any query or write.
    #[track_caller]
    fn contains_ref_batch(&self, queries: &[&Q], out: &mut [bool]) {
        check_batch_len("contains_ref_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.contains(query);
        }
    }

    /// Number of borrowed queries that are members, counting repeats.
    fn count_ref_present(&self, queries: &[&Q]) -> usize {
        queries.iter().filter(|q| self.contains(q)).count()
    }

    /// Membership of each query in a contiguous slice.
    ///
    /// # Panics
    /// When `queries.len() != out.len()`, before any query or write.
    #[track_caller]
    fn contains_batch(&self, queries: &[Q], out: &mut [bool])
    where
        Q: Sized,
    {
        check_batch_len("contains_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.contains(query);
        }
    }

    /// Number of queries in a contiguous slice that are members, counting
    /// repeats.
    fn count_present(&self, queries: &[Q]) -> usize
    where
        Q: Sized,
    {
        queries.iter().filter(|q| self.contains(q)).count()
    }
}

/// Value lookup for many queries at once, in caller order.
///
/// Slot `i` of `out` receives `self.get_ref(queries[i])`. `Self::Value` may be
/// unsized (for example `str`). The trait is dyn-compatible.
pub trait BatchValueRef<Q: ?Sized>: ValueRef<Q> {
    /// Value of each borrowed query.
    ///
    /// # Panics
    /// When `queries.len() != out.len()`, before any query or write.
    #[track_caller]
    fn get_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [Option<&'a Self::Value>]) {
        check_batch_len("get_ref_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.get_ref(query);
        }
    }

    /// Value of each query in a contiguous slice.
    ///
    /// # Panics
    /// When `queries.len() != out.len()`, before any query or write.
    #[track_caller]
    fn get_batch<'a>(&'a self, queries: &[Q], out: &mut [Option<&'a Self::Value>])
    where
        Q: Sized,
    {
        check_batch_len("get_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.get_ref(query);
        }
    }
}

/// All values stored under one key of a multimap, as one borrowed slice.
///
/// A key with no value and an absent key both give the empty slice.
pub trait MultimapSliceRef<Q: ?Sized> {
    /// Stored value type.
    type Value;
    /// Values stored under the key equivalent to `query`, in the multimap's
    /// documented per-key order.
    fn get_values(&self, query: &Q) -> &[Self::Value];
}

/// Multimap value slices for many queries at once, in caller order.
///
/// Slot `i` of `out` receives `self.get_values(queries[i])`. The trait is
/// dyn-compatible.
pub trait BatchMultimapSliceRef<Q: ?Sized>: MultimapSliceRef<Q> {
    /// Value slice of each borrowed query.
    ///
    /// # Panics
    /// When `queries.len() != out.len()`, before any query or write.
    #[track_caller]
    fn get_values_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [&'a [Self::Value]]) {
        check_batch_len("get_values_ref_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.get_values(query);
        }
    }

    /// Value slice of each query in a contiguous slice.
    ///
    /// # Panics
    /// When `queries.len() != out.len()`, before any query or write.
    #[track_caller]
    fn get_values_batch<'a>(&'a self, queries: &[Q], out: &mut [&'a [Self::Value]])
    where
        Q: Sized,
    {
        check_batch_len("get_values_batch", queries.len(), out.len());
        for (slot, query) in out.iter_mut().zip(queries) {
            *slot = self.get_values(query);
        }
    }
}

impl<B: MayContain<Q>, Q: ?Sized> MayContain<Q> for crate::Frozen<B> {
    fn may_contain(&self, query: &Q) -> bool {
        self.backend().may_contain(query)
    }

    #[track_caller]
    fn may_contain_ref_batch(&self, queries: &[&Q], out: &mut [bool]) {
        self.backend().may_contain_ref_batch(queries, out);
    }

    #[track_caller]
    fn may_contain_batch(&self, queries: &[Q], out: &mut [bool])
    where
        Q: Sized,
    {
        self.backend().may_contain_batch(queries, out);
    }

    fn false_positive_bound(&self) -> f64 {
        self.backend().false_positive_bound()
    }

    fn exact_len(&self) -> usize {
        self.backend().exact_len()
    }
}

impl<B: StaticFunction<Q>, Q: ?Sized> StaticFunction<Q> for crate::Frozen<B> {
    type Value = B::Value;

    #[track_caller]
    fn eval_unchecked_member(&self, query: &Q) -> &Self::Value {
        self.backend().eval_unchecked_member(query)
    }

    fn eval_if_nonempty(&self, query: &Q) -> Option<&Self::Value> {
        self.backend().eval_if_nonempty(query)
    }

    #[track_caller]
    fn eval_unchecked_member_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [&'a Self::Value]) {
        self.backend().eval_unchecked_member_ref_batch(queries, out);
    }
}

impl<B: PrefixCount<Q>, Q: ?Sized> PrefixCount<Q> for crate::Frozen<B> {
    fn prefix_count(&self, prefix: &Q) -> usize {
        self.backend().prefix_count(prefix)
    }
}

impl<B: PrefixLookup<Q>, Q: ?Sized> PrefixLookup<Q> for crate::Frozen<B> {
    fn longest_prefix<'q>(&self, query: &'q Q) -> Option<&'q Q> {
        self.backend().longest_prefix(query)
    }

    fn common_prefixes<'q>(&self, query: &'q Q, visit: &mut dyn FnMut(&'q Q)) {
        self.backend().common_prefixes(query, visit);
    }
}

impl<B: PrefixMapLookup<Q>, Q: ?Sized> PrefixMapLookup<Q> for crate::Frozen<B> {
    fn longest_prefix_entry<'q>(&self, query: &'q Q) -> Option<(&'q Q, &Self::Value)> {
        self.backend().longest_prefix_entry(query)
    }

    fn values_with_prefix(&self, prefix: &Q) -> &[Self::Value]
    where
        Self::Value: Sized,
    {
        self.backend().values_with_prefix(prefix)
    }
}

impl<B: RankSelect<K>, K> RankSelect<K> for crate::Frozen<B> {
    fn rank(&self, key: &K) -> usize {
        self.backend().rank(key)
    }

    fn select(&self, index: usize) -> Option<K> {
        self.backend().select(index)
    }

    fn next_geq(&self, key: &K) -> Option<K> {
        self.backend().next_geq(key)
    }

    fn prev_leq(&self, key: &K) -> Option<K> {
        self.backend().prev_leq(key)
    }
}

// ---------------------------------------------------------------------------
// Slices and arrays participate in `core`-only builds.
// ---------------------------------------------------------------------------

impl<T> ContiguousSlice for [T] {
    type Item = T;

    #[inline]
    fn as_slice(&self) -> &[T] {
        self
    }
}

impl<T> Len for [T] {
    fn len(&self) -> usize {
        <[T]>::len(self)
    }
}

impl<T> ElementType for [T] {
    type Item = T;
}

impl<T> Elements for [T] {
    type Iter<'a>
        = core::slice::Iter<'a, T>
    where
        Self: 'a;
    fn elements(&self) -> Self::Iter<'_> {
        self.iter()
    }
}

impl<T, const N: usize> ContiguousSlice for [T; N] {
    type Item = T;

    #[inline]
    fn as_slice(&self) -> &[T] {
        self
    }
}

impl<T, const N: usize> Len for [T; N] {
    fn len(&self) -> usize {
        N
    }
}

impl<T, const N: usize> ElementType for [T; N] {
    type Item = T;
}

impl<T, const N: usize> Elements for [T; N] {
    type Iter<'a>
        = core::slice::Iter<'a, T>
    where
        Self: 'a;
    fn elements(&self) -> Self::Iter<'_> {
        self.iter()
    }
}
