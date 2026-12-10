//! Keyless static function [`FrozenStaticFunc<K, V>`] backed by
//! [`MphfIndex`](crate::MphfIndex) with zero stored key bytes.
//!
//! `FrozenStaticFunc` discards its build keys after constructing the minimal
//! perfect hash index and stores only slot-ordered values alongside the index.
//! It exposes [`frost_core::read::StaticFunction`], [`frost_core::read::Len`],
//! and [`frost_core::SnapshotValue`], and deliberately omits membership and
//! map-read traits (`ValueRef`, `LookupRef`, `SetContains`, `Entries`, and
//! `FrozenMapEngine`) so callers cannot mistake keyless evaluation for exact
//! membership lookup (`[STATIC-FUNC-DOMAIN]`).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::hash::Hash;
use core::marker::PhantomData;

use frost_core::__private::{rejected, sealed};
use frost_core::read::{Len, StaticFunction, check_batch_len};
use frost_core::{Rejected, SnapshotValue};

use crate::index::MphfIndex;
use crate::policy::{MphfError, MphfPolicy};

/// Keyless static function mapping each build-set key `K` to its associated
/// value `V` without retaining keys in memory.
///
/// Build-time construction computes a runtime [`MphfIndex`] over unique keys,
/// places every value into its bijective slot in `0..n`, and drops all keys so
/// [`key_retained_bytes`](Self::key_retained_bytes) is always `0`.
///
/// # Evaluation semantics (`[STATIC-FUNC-DOMAIN]`)
///
/// - Every key present in the build input evaluates to its exact associated
///   `&V`.
/// - On a non-empty function, querying a key outside the build set returns an
///   unspecified stored `&V` without panicking; callers needing exact
///   membership verification must use [`FrozenMphfMap`](crate::FrozenMphfMap)
///   or check membership separately.
/// - On an empty function, [`eval_if_nonempty`](Self::eval_if_nonempty)
///   returns `None` and [`eval_unchecked_member`](Self::eval_unchecked_member)
///   panics.
/// - Build-time duplicate keys or seed retry exhaustion return the original
///   `Vec<(K, V)>` intact via [`Rejected`] with zero entries dropped, including
///   when neither `K` nor `V` implements `Clone`.
///
/// # Positive `StaticFunction` control
///
/// ```
/// use frost_core::read::StaticFunction;
/// use frost_mphf::FrozenStaticFunc;
///
/// fn eval_via_trait<T: StaticFunction<str, Value = u32>>(func: &T, key: &str) -> u32 {
///     *func.eval_unchecked_member(key)
/// }
///
/// let func = FrozenStaticFunc::try_from_entries(vec![
///     ("alpha".to_string(), 10_u32),
///     ("beta".to_string(), 20_u32),
/// ])
/// .expect("unique keys build FrozenStaticFunc");
///
/// assert_eq!(eval_via_trait(&func, "alpha"), 10);
/// assert_eq!(func.eval_if_nonempty("beta"), Some(&20));
/// assert_eq!(func.key_retained_bytes(), 0);
/// ```
///
/// # Compile-time semantic firewalls (`E0277`)
///
/// `FrozenStaticFunc` is not an exact map or set and must fail to compile when
/// bound by `ValueRef`, `LookupRef`, `SetContains`, `Entries`, or
/// `FrozenMapEngine`:
///
/// ```compile_fail,E0277
/// use frost_core::read::ValueRef;
/// use frost_mphf::FrozenStaticFunc;
///
/// fn need_value_ref<T: ValueRef<str>>() {}
/// need_value_ref::<FrozenStaticFunc<String, u32>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::read::LookupRef;
/// use frost_mphf::FrozenStaticFunc;
///
/// fn need_lookup_ref<T: LookupRef<str>>() {}
/// need_lookup_ref::<FrozenStaticFunc<String, u32>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::read::SetContains;
/// use frost_mphf::FrozenStaticFunc;
///
/// fn need_set_contains<T: SetContains<str>>() {}
/// need_set_contains::<FrozenStaticFunc<String, u32>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::read::Entries;
/// use frost_mphf::FrozenStaticFunc;
///
/// fn need_entries<T: Entries>() {}
/// need_entries::<FrozenStaticFunc<String, u32>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_core::profile::FrozenMapEngine;
/// use frost_mphf::FrozenStaticFunc;
///
/// fn need_frozen_map_engine<T: FrozenMapEngine>() {}
/// need_frozen_map_engine::<FrozenStaticFunc<String, u32>>();
/// ```
pub struct FrozenStaticFunc<K, V> {
    index: MphfIndex,
    values: Box<[V]>,
    _key: PhantomData<K>,
}

impl<K, V> FrozenStaticFunc<K, V> {
    /// Empty static function. Allocates no index or value buffers.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            index: MphfIndex::empty(),
            values: Box::default(),
            _key: PhantomData,
        }
    }

    /// Builds a keyless static function from unique `(K, V)` entries under
    /// [`MphfPolicy::default`].
    ///
    /// Keys are dropped once values are placed in their MPHF slots.
    ///
    /// # Errors
    /// Returns the original `entries` vector intact with zero entries dropped
    /// on [`MphfError::DuplicateKey`], [`MphfError::RetryExhausted`], or
    /// [`MphfError::CapacityExceeded`].
    pub fn try_from_entries(entries: Vec<(K, V)>) -> Result<Self, Rejected<Vec<(K, V)>, MphfError>>
    where
        K: Eq + Hash,
    {
        Self::try_from_entries_with_policy(entries, MphfPolicy::default())
    }

    /// Builds a keyless static function from unique `(K, V)` entries under an
    /// explicit [`MphfPolicy`].
    ///
    /// Keys are dropped once values are placed in their MPHF slots.
    ///
    /// # Errors
    /// Returns the original `entries` vector intact with zero entries dropped
    /// on [`MphfError::DuplicateKey`], [`MphfError::RetryExhausted`], or
    /// [`MphfError::CapacityExceeded`].
    ///
    /// # Panics
    /// Panics only if `K`'s `Hash` or `Eq` implementation is inconsistent
    /// (it gives different results for the same key during the build), which
    /// breaks the bijection that the [`MphfIndex`] guarantees for build keys.
    pub fn try_from_entries_with_policy(
        entries: Vec<(K, V)>,
        policy: MphfPolicy,
    ) -> Result<Self, Rejected<Vec<(K, V)>, MphfError>>
    where
        K: Eq + Hash,
    {
        let n = entries.len();
        if n == 0 {
            return Ok(Self::empty());
        }

        let index = match MphfIndex::try_build(&entries, |(k, _)| k, policy) {
            Ok(index) => index,
            Err(err) => return Err(rejected(entries, err)),
        };

        let mut staged: Vec<Option<V>> = Vec::new();
        if staged.try_reserve_exact(n).is_err() {
            return Err(rejected(entries, MphfError::CapacityExceeded));
        }
        staged.resize_with(n, || None);

        // Keys drop here, one by one, after their value moves to its slot.
        for (key, value) in entries {
            let slot = index
                .lookup(&key)
                .expect("non-empty MphfIndex returns a slot for every build key");
            debug_assert!(staged[slot].is_none(), "MphfIndex must be bijective");
            staged[slot] = Some(value);
        }

        let values: Box<[V]> = staged
            .into_iter()
            .map(|slot| slot.expect("every value slot in 0..n is populated"))
            .collect();

        Ok(Self {
            index,
            values,
            _key: PhantomData,
        })
    }

    /// Number of stored values (equal to the build-set cardinality).
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// `true` when the function maps zero keys.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Borrows the underlying [`MphfIndex`].
    #[inline]
    #[must_use]
    pub fn index(&self) -> &MphfIndex {
        &self.index
    }

    /// Retained bytes of the index structure alone (excluding stored values).
    #[inline]
    #[must_use]
    pub fn index_retained_bytes(&self) -> usize {
        self.index.index_retained_bytes()
    }

    /// Retained index bits per key (`0.0` when empty).
    #[inline]
    #[must_use]
    pub fn index_bits_per_key(&self) -> f64 {
        self.index.index_bits_per_key()
    }

    /// Retained key bytes (`0`, because `FrozenStaticFunc` discards all keys at
    /// build time).
    #[inline]
    #[must_use]
    pub const fn key_retained_bytes(&self) -> usize {
        0
    }

    /// Borrows all stored values in MPHF slot order.
    #[inline]
    #[must_use]
    pub fn values(&self) -> &[V] {
        &self.values
    }

    /// Returns `None` iff `self.is_empty()`. Otherwise returns the exact
    /// associated `&V` for every build-set key and an unspecified stored `&V`
    /// for non-member queries without panicking or allocating.
    #[inline]
    #[must_use]
    pub fn eval_if_nonempty<Q>(&self, query: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + ?Sized,
    {
        let slot = self.index.lookup(query)?;
        Some(&self.values[slot])
    }

    /// Evaluates `query`, returning its exact associated `&V` when `query` is a
    /// build-set key and an unspecified stored `&V` otherwise.
    ///
    /// # Panics
    /// Panics if and only if `self.is_empty()`.
    #[inline]
    #[must_use]
    #[track_caller]
    pub fn eval_unchecked_member<Q>(&self, query: &Q) -> &V
    where
        K: Borrow<Q>,
        Q: Hash + ?Sized,
    {
        <Self as StaticFunction<Q>>::eval_unchecked_member(self, query)
    }

    /// Writes [`eval_unchecked_member`](Self::eval_unchecked_member) results in
    /// query order. Two empty slices require no evaluations, including when
    /// `self.is_empty()`.
    ///
    /// # Panics
    /// Panics before evaluating any query or writing `out` when
    /// `queries.len() != out.len()`, or when `self.is_empty()` and
    /// `!queries.is_empty()`.
    #[inline]
    #[track_caller]
    pub fn eval_unchecked_member_ref_batch<'a, Q>(&'a self, queries: &[&Q], out: &mut [&'a V])
    where
        K: Borrow<Q>,
        Q: Hash + ?Sized,
    {
        <Self as StaticFunction<Q>>::eval_unchecked_member_ref_batch(self, queries, out);
    }
}

impl<K, V> Default for FrozenStaticFunc<K, V> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<K, V: Clone> Clone for FrozenStaticFunc<K, V> {
    fn clone(&self) -> Self {
        Self {
            index: self.index.clone(),
            values: self.values.clone(),
            _key: PhantomData,
        }
    }
}

/// Prints the length and slot-ordered values. The index, and its build seed,
/// are omitted, and no key is printed because none is stored.
impl<K, V: fmt::Debug> fmt::Debug for FrozenStaticFunc<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrozenStaticFunc")
            .field("len", &self.values.len())
            .field("values", &self.values)
            .finish_non_exhaustive()
    }
}

impl<K, V> sealed::SnapshotValue for FrozenStaticFunc<K, V> {}
impl<K, V> SnapshotValue for FrozenStaticFunc<K, V> {}

impl<K, V> Len for FrozenStaticFunc<K, V> {
    #[inline]
    fn len(&self) -> usize {
        Self::len(self)
    }
}

impl<K: Borrow<Q>, V, Q: Hash + ?Sized> StaticFunction<Q> for FrozenStaticFunc<K, V> {
    type Value = V;

    #[inline]
    fn eval_if_nonempty(&self, query: &Q) -> Option<&Self::Value> {
        Self::eval_if_nonempty(self, query)
    }

    #[track_caller]
    fn eval_unchecked_member_ref_batch<'a>(&'a self, queries: &[&Q], out: &mut [&'a Self::Value]) {
        check_batch_len("eval_unchecked_member_ref_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let values = &*self.values;
        assert!(
            !values.is_empty(),
            "cannot evaluate an empty static function"
        );
        if values.len() == 1 {
            out.fill(&values[0]);
            return;
        }

        let scalars = self.index.scalars();
        let (q_chunks, q_rem) = queries.as_chunks::<4>();
        let (o_chunks, o_rem) = out.as_chunks_mut::<4>();
        for (&[q0, q1, q2, q3], out_chunk) in q_chunks.iter().zip(o_chunks) {
            let [s0, s1, s2, s3] = self.index.slots_4(&scalars, q0, q1, q2, q3);
            out_chunk[0] = &values[s0];
            out_chunk[1] = &values[s1];
            out_chunk[2] = &values[s2];
            out_chunk[3] = &values[s3];
        }
        for (slot, &q) in o_rem.iter_mut().zip(q_rem) {
            let (bucket, h2) = scalars.hash_and_bucket(q);
            let s = self.index.slot_from_bucket_h2(&scalars, bucket, h2);
            *slot = &values[s];
        }
    }
}
