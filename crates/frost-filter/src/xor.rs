//! Frozen 3-wise XOR filters (`FrozenXor8<K>`, `FrozenXor16<K>`) and the
//! crate-private peeling core that the binary fuse filters reuse.
//!
//! A 3-wise XOR filter stores one fingerprint per slot. Each distinct 64-bit
//! key digest maps to three slots, and a member's fingerprint equals the XOR of
//! the fingerprints in its three slots. Construction peels the 3-uniform
//! hypergraph of digests to a stack and assigns slots in reverse peel order.
//! The XOR layout places the three slots in three equal blocks of
//! `ceil((floor(1.23 m) + 32) / 3)` slots for `m` distinct digests.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::hash::Hash;
use core::mem::size_of;
use core::ops::BitXor;

use frost_core::read::check_batch_len;

use crate::hash::{SipKey, attempt_seed, hash_key_64_with_key, mix64};
use crate::policy::{FilterError, FilterPolicy};

/// Domain-separation salt for fingerprints (`"FLTFNGPR"`).
const FINGERPRINT_SALT: u64 = 0x464c_5446_4e47_5052;

/// Maps `hash` uniformly onto `0..range` with a 128-bit multiply-high.
#[inline]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the high word of hash * range is below range, which fits in usize"
)]
pub(crate) fn reduce(hash: u64, range: usize) -> usize {
    ((u128::from(hash) * range as u128) >> 64) as usize
}

/// Fixed-width filter fingerprint.
pub(crate) trait Fingerprint: Copy + Eq + Default + BitXor<Output = Self> {
    /// Fingerprint width in bits.
    const BITS: u32;

    /// Fingerprint of `digest`, independent of its slot positions.
    fn of_digest(digest: u64) -> Self;
}

impl Fingerprint for u8 {
    const BITS: u32 = 8;

    #[inline]
    fn of_digest(digest: u64) -> Self {
        let [low, ..] = mix64(digest ^ FINGERPRINT_SALT).to_le_bytes();
        low
    }
}

impl Fingerprint for u16 {
    const BITS: u32 = 16;

    #[inline]
    fn of_digest(digest: u64) -> Self {
        let [b0, b1, ..] = mix64(digest ^ FINGERPRINT_SALT).to_le_bytes();
        Self::from_le_bytes([b0, b1])
    }
}

/// Slot layout of a 3-wise peeling filter.
pub(crate) trait Layout: Copy + fmt::Debug {
    /// Plans the layout for `distinct >= 1` distinct digests, or returns
    /// `None` when a checked size computation overflows.
    fn plan(distinct: usize) -> Option<Self>;

    /// Number of fingerprint slots.
    fn array_len(&self) -> usize;

    /// Three distinct slot positions below [`array_len`](Self::array_len) for a
    /// 64-bit SipHash-1-3 `digest`.
    fn positions(&self, hash: u64) -> [usize; 3];
}

/// Layout of a classic 3-wise XOR filter: three equal blocks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct XorLayout {
    block_len: usize,
}

impl Layout for XorLayout {
    fn plan(distinct: usize) -> Option<Self> {
        // capacity = floor(1.23 * m) + 32, rounded up to a multiple of 3.
        let scaled = (u128::try_from(distinct).ok()? * 123) / 100;
        let capacity = usize::try_from(scaled).ok()?;
        let capacity = capacity.checked_add(32)?;
        let block_len = capacity.div_ceil(3);
        block_len.checked_mul(3)?;
        Some(Self { block_len })
    }

    #[inline]
    fn array_len(&self) -> usize {
        self.block_len * 3
    }

    #[inline]
    fn positions(&self, hash: u64) -> [usize; 3] {
        let len = self.block_len;
        [
            reduce(hash, len),
            len + reduce(hash.rotate_left(21), len),
            2 * len + reduce(hash.rotate_left(42), len),
        ]
    }
}

/// Retained state of a built 3-wise peeling filter.
pub(crate) struct Core<F, L> {
    /// `None` for an empty filter, which stores no table.
    layout: Option<L>,
    /// Precomputed SipHash-1-3 key of the successful construction attempt.
    sip_key: SipKey,
    table: Box<[F]>,
    exact_len: usize,
}

impl<F: Fingerprint, L: Layout> Core<F, L> {
    /// Empty filter state. Allocates nothing.
    pub(crate) fn empty(policy: FilterPolicy) -> Self {
        Self {
            layout: None,
            sip_key: SipKey::new(policy.seed()),
            table: Box::default(),
            exact_len: 0,
        }
    }

    /// Plans and builds a filter over `keys`, which are only borrowed, so a
    /// failure leaves the caller's input untouched.
    pub(crate) fn build<K: Eq + Hash>(
        keys: &[K],
        policy: FilterPolicy,
    ) -> Result<Self, FilterError> {
        if keys.is_empty() {
            return Ok(Self::empty(policy));
        }
        let base_sip_key = SipKey::new(policy.seed());
        let (mut digests, exact_len) = initial_distinct_digests(keys, &base_sip_key)?;
        let mut scratch = PeelScratch::empty();
        for attempt in 0..=policy.max_retries() {
            let sip_key = if attempt == 0 {
                base_sip_key
            } else {
                let sk = SipKey::new(attempt_seed(policy.seed(), attempt));
                digests.clear();
                digests.extend(keys.iter().map(|key| hash_key_64_with_key(&sk, key)));
                digests.sort_unstable();
                digests.dedup();
                sk
            };
            let layout = L::plan(digests.len()).ok_or(FilterError::CapacityExceeded)?;
            if let Some(table) = peel::<F, L>(&digests, &layout, &mut scratch)? {
                return Ok(Self {
                    layout: Some(layout),
                    sip_key,
                    table,
                    exact_len,
                });
            }
        }
        Err(FilterError::RetryExhausted {
            attempts: u64::from(policy.max_retries()) + 1,
        })
    }

    /// Whether `query` may be a build key.
    #[inline]
    pub(crate) fn contains<Q: Hash + ?Sized>(&self, query: &Q) -> bool {
        let Some(layout) = &self.layout else {
            return false;
        };
        let digest = hash_key_64_with_key(&self.sip_key, query);
        let [a, b, c] = layout.positions(digest);
        let table = &*self.table;
        F::of_digest(digest) == table[a] ^ table[b] ^ table[c]
    }

    #[track_caller]
    pub(crate) fn contains_ref_batch<Q: Hash + ?Sized>(&self, queries: &[&Q], out: &mut [bool]) {
        check_batch_len("may_contain_ref_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let Some(layout) = &self.layout else {
            out.fill(false);
            return;
        };
        let sip_key = &self.sip_key;
        let table = &*self.table;
        let (q_chunks, q_rem) = queries.as_chunks::<4>();
        let (o_chunks, o_rem) = out.as_chunks_mut::<4>();
        for (&[q0, q1, q2, q3], out_chunk) in q_chunks.iter().zip(o_chunks) {
            let d0 = hash_key_64_with_key(sip_key, q0);
            let d1 = hash_key_64_with_key(sip_key, q1);
            let d2 = hash_key_64_with_key(sip_key, q2);
            let d3 = hash_key_64_with_key(sip_key, q3);

            let [a0, b0, c0] = layout.positions(d0);
            let [a1, b1, c1] = layout.positions(d1);
            let [a2, b2, c2] = layout.positions(d2);
            let [a3, b3, c3] = layout.positions(d3);

            let x0 = table[a0] ^ table[b0] ^ table[c0];
            let x1 = table[a1] ^ table[b1] ^ table[c1];
            let x2 = table[a2] ^ table[b2] ^ table[c2];
            let x3 = table[a3] ^ table[b3] ^ table[c3];

            out_chunk[0] = F::of_digest(d0) == x0;
            out_chunk[1] = F::of_digest(d1) == x1;
            out_chunk[2] = F::of_digest(d2) == x2;
            out_chunk[3] = F::of_digest(d3) == x3;
        }
        for (slot, &q) in o_rem.iter_mut().zip(q_rem) {
            let d = hash_key_64_with_key(sip_key, q);
            let [a, b, c] = layout.positions(d);
            *slot = F::of_digest(d) == table[a] ^ table[b] ^ table[c];
        }
    }

    #[track_caller]
    pub(crate) fn contains_batch<Q: Hash>(&self, queries: &[Q], out: &mut [bool]) {
        check_batch_len("may_contain_batch", queries.len(), out.len());
        if queries.is_empty() {
            return;
        }
        let Some(layout) = &self.layout else {
            out.fill(false);
            return;
        };
        let sip_key = &self.sip_key;
        let table = &*self.table;
        let (q_chunks, q_rem) = queries.as_chunks::<4>();
        let (o_chunks, o_rem) = out.as_chunks_mut::<4>();
        for ([q0, q1, q2, q3], out_chunk) in q_chunks.iter().zip(o_chunks) {
            let d0 = hash_key_64_with_key(sip_key, q0);
            let d1 = hash_key_64_with_key(sip_key, q1);
            let d2 = hash_key_64_with_key(sip_key, q2);
            let d3 = hash_key_64_with_key(sip_key, q3);

            let [a0, b0, c0] = layout.positions(d0);
            let [a1, b1, c1] = layout.positions(d1);
            let [a2, b2, c2] = layout.positions(d2);
            let [a3, b3, c3] = layout.positions(d3);

            let x0 = table[a0] ^ table[b0] ^ table[c0];
            let x1 = table[a1] ^ table[b1] ^ table[c1];
            let x2 = table[a2] ^ table[b2] ^ table[c2];
            let x3 = table[a3] ^ table[b3] ^ table[c3];

            out_chunk[0] = F::of_digest(d0) == x0;
            out_chunk[1] = F::of_digest(d1) == x1;
            out_chunk[2] = F::of_digest(d2) == x2;
            out_chunk[3] = F::of_digest(d3) == x3;
        }
        for (slot, q) in o_rem.iter_mut().zip(q_rem) {
            let d = hash_key_64_with_key(sip_key, q);
            let [a, b, c] = layout.positions(d);
            *slot = F::of_digest(d) == table[a] ^ table[b] ^ table[c];
        }
    }

    /// Number of distinct build keys by `Eq`, counted before digest dedup.
    #[inline]
    pub(crate) fn exact_len(&self) -> usize {
        self.exact_len
    }

    /// Number of fingerprint slots (`0` when empty).
    #[inline]
    pub(crate) fn slots(&self) -> usize {
        self.table.len()
    }

    /// Heap bytes of the fingerprint table.
    #[inline]
    pub(crate) fn table_bytes(&self) -> usize {
        self.table.len() * size_of::<F>()
    }

    /// Model-based false-positive bound for a query with a fresh uniform digest.
    ///
    /// A fresh digest matches a member's fingerprint XOR with probability
    /// `2^-BITS`, and equals one of the `m <= exact_len` stored digests with
    /// probability at most `exact_len * 2^-64`. The union bound of both terms is
    /// rounded up by one unit in the last place.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the collision term is a conservative estimate; rounding is covered by one ulp"
    )]
    pub(crate) fn false_positive_bound(&self) -> f64 {
        if self.layout.is_none() {
            return 0.0;
        }
        let fingerprint = 1.0 / f64::from(1_u32 << F::BITS);
        let collisions = self.exact_len as f64 / 18_446_744_073_709_551_616.0;
        let sum = fingerprint + collisions;
        f64::from_bits(sum.to_bits() + 1).min(1.0)
    }
}

impl<F: Clone, L: Clone> Clone for Core<F, L> {
    fn clone(&self) -> Self {
        Self {
            layout: self.layout.clone(),
            sip_key: self.sip_key,
            table: self.table.clone(),
            exact_len: self.exact_len,
        }
    }
}

/// Computes the attempt-0 sorted distinct digests AND the exact distinct key
/// count by `Eq` in a single hash + sort pass. Equal keys have equal digests,
/// so `Eq` runs only within equal-digest groups; unequal keys with colliding
/// 64-bit digests increment `distinct` separately while emitting one digest.
fn initial_distinct_digests<K: Eq + Hash>(
    keys: &[K],
    sip_key: &SipKey,
) -> Result<(Vec<u64>, usize), FilterError> {
    let mut order = try_with_capacity::<(u64, usize)>(keys.len())?;
    order.extend(
        keys.iter()
            .enumerate()
            .map(|(index, key)| (hash_key_64_with_key(sip_key, key), index)),
    );
    order.sort_unstable_by_key(|&(digest, _)| digest);

    let mut digests = try_with_capacity::<u64>(keys.len())?;
    let mut distinct = 0_usize;
    for group in order.chunk_by(|left, right| left.0 == right.0) {
        for (position, &(_, index)) in group.iter().enumerate() {
            let key = &keys[index];
            if !group[..position]
                .iter()
                .any(|&(_, earlier)| keys[earlier] == *key)
            {
                distinct += 1;
            }
        }
        digests.push(group[0].0);
    }
    Ok((digests, distinct))
}

/// Reusable flat `u32` / `u64` peeling workspace hoisted across seed retries.
struct PeelScratch {
    /// `[0 .. len]`: `degree`, `[len .. 2*len]`: `queue`, `[2*len .. 2*len + m]`: `stack_slots`.
    u32_buf: Vec<u32>,
    /// `[0 .. len]`: `xor_digest`, `[len .. len + m]`: `stack_digests`.
    u64_buf: Vec<u64>,
}

impl PeelScratch {
    const fn empty() -> Self {
        Self {
            u32_buf: Vec::new(),
            u64_buf: Vec::new(),
        }
    }

    fn prepare(&mut self, len: usize, digest_count: usize) -> Result<(), FilterError> {
        let u32_needed = len
            .checked_mul(2)
            .and_then(|v| v.checked_add(digest_count))
            .ok_or(FilterError::CapacityExceeded)?;
        if self.u32_buf.len() < u32_needed {
            let add = u32_needed - self.u32_buf.len();
            self.u32_buf
                .try_reserve_exact(add)
                .map_err(|_| FilterError::CapacityExceeded)?;
            self.u32_buf.resize(u32_needed, 0_u32);
        } else {
            self.u32_buf[..len].fill(0_u32);
        }

        let u64_needed = len
            .checked_add(digest_count)
            .ok_or(FilterError::CapacityExceeded)?;
        if self.u64_buf.len() < u64_needed {
            let add = u64_needed - self.u64_buf.len();
            self.u64_buf
                .try_reserve_exact(add)
                .map_err(|_| FilterError::CapacityExceeded)?;
            self.u64_buf.resize(u64_needed, 0_u64);
        } else {
            self.u64_buf[..len].fill(0_u64);
        }
        Ok(())
    }
}

/// Peels the hypergraph of `digests` (sorted, distinct, nonempty) and assigns
/// the fingerprint table. Returns `Ok(None)` when the hypergraph has a 2-core,
/// so the caller retries with the next seed reusing `scratch`.
fn peel<F: Fingerprint, L: Layout>(
    digests: &[u64],
    layout: &L,
    scratch: &mut PeelScratch,
) -> Result<Option<Box<[F]>>, FilterError> {
    let m = digests.len();
    let len = layout.array_len();
    // Both digest degrees and slot indices fit in `u32`.
    if u32::try_from(m).is_err() || u32::try_from(len).is_err() {
        return Err(FilterError::CapacityExceeded);
    }

    scratch.prepare(len, m)?;
    scratch.u32_buf[..len].fill(0_u32);
    scratch.u64_buf[..len].fill(0_u64);

    let (degree, rest_u32) = scratch.u32_buf.split_at_mut(len);
    let (queue, stack_slots) = rest_u32.split_at_mut(len);
    let stack_slots = &mut stack_slots[..m];
    let (xor_digest, stack_digests) = scratch.u64_buf.split_at_mut(len);
    let stack_digests = &mut stack_digests[..m];

    for &digest in digests {
        for slot in layout.positions(digest) {
            degree[slot] += 1;
            xor_digest[slot] ^= digest;
        }
    }

    // Each slot enters `queue` at most once: when its degree first equals 1.
    let mut q_len = 0_usize;
    for (slot, &count) in degree.iter().enumerate() {
        if count == 1 {
            queue[q_len] = u32::try_from(slot).expect("checked len fits u32");
            q_len += 1;
        }
    }

    let mut stack_len = 0_usize;
    while q_len > 0 {
        q_len -= 1;
        let slot_u32 = queue[q_len];
        let slot = usize::try_from(slot_u32).expect("slot fits usize");
        if degree[slot] != 1 {
            continue;
        }
        let digest = xor_digest[slot];
        stack_digests[stack_len] = digest;
        stack_slots[stack_len] = slot_u32;
        stack_len += 1;
        for other in layout.positions(digest) {
            degree[other] -= 1;
            xor_digest[other] ^= digest;
            if degree[other] == 1 {
                queue[q_len] = u32::try_from(other).expect("checked len fits u32");
                q_len += 1;
            }
        }
    }

    if stack_len != m {
        return Ok(None);
    }

    let mut table = try_filled(len, F::default())?;
    for idx in (0..stack_len).rev() {
        let digest = stack_digests[idx];
        let slot = usize::try_from(stack_slots[idx]).expect("slot fits usize");
        let [a, b, c] = layout.positions(digest);
        // `table[slot]` is still zero and is one of `a`, `b` and `c`.
        table[slot] = F::of_digest(digest) ^ table[a] ^ table[b] ^ table[c];
    }
    Ok(Some(table.into_boxed_slice()))
}

/// Empty vector with `capacity` reserved fallibly.
fn try_with_capacity<T>(capacity: usize) -> Result<Vec<T>, FilterError> {
    let mut vec = Vec::new();
    vec.try_reserve_exact(capacity)
        .map_err(|_| FilterError::CapacityExceeded)?;
    Ok(vec)
}

/// Vector of `len` copies of `value`, reserved fallibly.
fn try_filled<T: Clone>(len: usize, value: T) -> Result<Vec<T>, FilterError> {
    let mut vec = try_with_capacity(len)?;
    vec.resize(len, value);
    Ok(vec)
}

/// Defines one public frozen 3-wise peeling filter type over [`Core`].
macro_rules! peeling_filter {
    (
        $(#[$meta:meta])*
        $name:ident, $fingerprint:ty, $layout:ty, $bits:literal
    ) => {
        $(#[$meta])*
        ///
        /// # Security
        ///
        /// [`false_positive_bound`](Self::false_positive_bound) is a
        /// model-based bound. It assumes distinct, uniform 64-bit digests and
        /// queries that are independent of the [`FilterPolicy`] seed. Unequal
        /// keys whose digests collide share one membership outcome. For
        /// untrusted input, build with a secret per-deployment seed
        /// ([`FilterPolicy::with_seed`]). Never authorize an untrusted input on
        /// a `true` answer alone: verify every positive answer against an exact
        /// store.
        ///
        /// # Semantic firewall (`[FILTER-NON-SET]`)
        ///
        /// This type implements only
        /// [`MayContain`](frost_core::read::MayContain). It is not a set, so
        /// every exact set or map capability bound fails with `E0277`, and no
        /// profile marker maps to it:
        ///
        #[doc = concat!("```compile_fail,E0277\nfn probe<S: frost_core::read::SetContains<u64>>() {}\nprobe::<frost_filter::", stringify!($name), "<u64>>();\n```")]
        #[doc = concat!("```compile_fail,E0277\nfn probe<S: frost_core::read::BatchContains<u64>>() {}\nprobe::<frost_filter::", stringify!($name), "<u64>>();\n```")]
        #[doc = concat!("```compile_fail,E0277\nfn probe<S: frost_core::read::SetGet<u64>>() {}\nprobe::<frost_filter::", stringify!($name), "<u64>>();\n```")]
        #[doc = concat!("```compile_fail,E0277\nfn probe<S: frost_core::read::ValueRef<u64>>() {}\nprobe::<frost_filter::", stringify!($name), "<u64>>();\n```")]
        #[doc = concat!("```compile_fail,E0277\nfn probe<S: frost_core::profile::FrozenSetEngine>() {}\nprobe::<frost_filter::", stringify!($name), "<u64>>();\n```")]
        #[doc = concat!("```compile_fail,E0277\nfn probe<S: frost_core::profile::FrozenMapEngine>() {}\nprobe::<frost_filter::", stringify!($name), "<u64>>();\n```")]
        ///
        /// The `MayContain` bound compiles, also as a trait object:
        ///
        #[doc = concat!("```\nuse frost_core::read::MayContain;\nuse frost_filter::", stringify!($name), ";\n\nfn probe<F: MayContain<str> + ?Sized>(filter: &F) -> bool {\n    filter.may_contain(\"carol\")\n}\n\nlet keys = vec![String::from(\"alice\"), String::from(\"carol\")];\nlet filter = ", stringify!($name), "::try_from_keys(keys).expect(\"build\");\nlet dyn_filter: &dyn MayContain<str> = &filter;\nassert!(probe(dyn_filter));\nassert_eq!(filter.exact_len(), 2);\n```")]
        pub struct $name<K> {
            core: $crate::xor::Core<$fingerprint, $layout>,
            key: ::core::marker::PhantomData<K>,
        }

        impl<K> $name<K> {
            /// Builds a filter over `keys` under [`FilterPolicy::default`].
            ///
            /// Equal keys count once. Distinct keys are counted by `Eq` within
            /// each equal-digest group, so a degenerate or constant `Hash`
            /// implementation incurs `O(n^2)` equality comparisons regardless of
            /// the filter seed. An empty input builds an empty filter that
            /// allocates no table and answers `false` for every query.
            ///
            /// # Errors
            ///
            /// Returns the original `keys`, in order and with no element
            /// dropped, with [`FilterError::RetryExhausted`] when every allowed
            /// peeling attempt fails, or [`FilterError::CapacityExceeded`] when
            /// a checked size or a fallible reservation fails.
            pub fn try_from_keys(
                keys: ::alloc::vec::Vec<K>,
            ) -> ::core::result::Result<Self, ::frost_core::Rejected<::alloc::vec::Vec<K>, FilterError>>
            where
                K: Eq + ::core::hash::Hash,
            {
                Self::try_from_keys_with_policy(keys, FilterPolicy::default())
            }

            /// Builds a filter over `keys` under an explicit [`FilterPolicy`].
            ///
            /// Attempt `i` in `0..=policy.max_retries()` hashes every key with
            /// a seed derived deterministically from `policy.seed()`. The
            /// filter keeps the seed of the first successful attempt. Distinct
            /// keys are counted by `Eq` within each equal-digest group, so a
            /// degenerate or constant `Hash` implementation incurs `O(n^2)`
            /// equality comparisons regardless of the filter seed.
            ///
            /// # Errors
            ///
            /// Returns the original `keys`, in order and with no element
            /// dropped, with [`FilterError::RetryExhausted`] (`attempts` is
            /// `max_retries + 1`) when every allowed peeling attempt fails, or
            /// [`FilterError::CapacityExceeded`] when a checked size or a
            /// fallible reservation fails.
            pub fn try_from_keys_with_policy(
                keys: ::alloc::vec::Vec<K>,
                policy: FilterPolicy,
            ) -> ::core::result::Result<Self, ::frost_core::Rejected<::alloc::vec::Vec<K>, FilterError>>
            where
                K: Eq + ::core::hash::Hash,
            {
                match $crate::xor::Core::build(&keys, policy) {
                    Ok(core) => Ok(Self {
                        core,
                        key: ::core::marker::PhantomData,
                    }),
                    Err(error) => Err(::frost_core::__private::rejected(keys, error)),
                }
            }

            /// Number of distinct build keys by `Eq`, counted before digest
            /// deduplication.
            #[inline]
            #[must_use]
            pub fn exact_len(&self) -> usize {
                self.core.exact_len()
            }

            /// `true` when the filter was built from no key.
            #[inline]
            #[must_use]
            pub fn is_empty(&self) -> bool {
                self.core.exact_len() == 0
            }

            /// Model-based upper bound on the false-positive probability:
            #[doc = concat!("`2^-", $bits, "` plus the chance that a fresh 64-bit digest equals a")]
            /// stored one, rounded up. `0.0` when empty. See the security
            /// notice on this type.
            #[inline]
            #[must_use]
            pub fn false_positive_bound(&self) -> f64 {
                self.core.false_positive_bound()
            }

            /// Number of fingerprint slots (`0` when empty).
            #[inline]
            #[must_use]
            pub fn slots(&self) -> usize {
                self.core.slots()
            }

            /// Retained bytes: the inline value plus its fingerprint table.
            #[inline]
            #[must_use]
            pub fn retained_bytes(&self) -> usize {
                ::core::mem::size_of::<Self>() + self.core.table_bytes()
            }

            /// Retained bits per distinct build key
            /// (`retained_bytes * 8 / exact_len`, `0.0` when empty).
            #[inline]
            #[must_use]
            #[expect(
                clippy::cast_precision_loss,
                reason = "space reporting tolerates rounding above 2^53"
            )]
            pub fn bits_per_key(&self) -> f64 {
                let len = self.core.exact_len();
                if len == 0 {
                    0.0
                } else {
                    (self.retained_bytes() as f64) * 8.0 / (len as f64)
                }
            }
        }

        impl<K> ::core::clone::Clone for $name<K> {
            fn clone(&self) -> Self {
                Self {
                    core: self.core.clone(),
                    key: ::core::marker::PhantomData,
                }
            }
        }

        /// Prints sizes only. The seed stays private.
        impl<K> ::core::fmt::Debug for $name<K> {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.debug_struct(stringify!($name))
                    .field("exact_len", &self.core.exact_len())
                    .field("slots", &self.core.slots())
                    .finish_non_exhaustive()
            }
        }

        impl<K> ::frost_core::__private::sealed::SnapshotValue for $name<K> {}
        impl<K> ::frost_core::SnapshotValue for $name<K> {}

        impl<K, Q> ::frost_core::read::MayContain<Q> for $name<K>
        where
            K: ::core::borrow::Borrow<Q>,
            Q: ::core::hash::Hash + ?Sized,
        {
            #[inline]
            fn may_contain(&self, query: &Q) -> bool {
                self.core.contains(query)
            }

            #[track_caller]
            fn may_contain_ref_batch(&self, queries: &[&Q], out: &mut [bool]) {
                self.core.contains_ref_batch(queries, out);
            }

            #[track_caller]
            fn may_contain_batch(&self, queries: &[Q], out: &mut [bool])
            where
                Q: Sized,
            {
                self.core.contains_batch(queries, out);
            }

            #[inline]
            fn false_positive_bound(&self) -> f64 {
                self.core.false_positive_bound()
            }

            #[inline]
            fn exact_len(&self) -> usize {
                self.core.exact_len()
            }
        }
    };
}

pub(crate) use peeling_filter;

peeling_filter! {
    /// Frozen 3-wise XOR filter with 8-bit fingerprints (about `9.84` bits
    /// per key plus `256` bits, false-positive bound near `2^-8`).
    ///
    /// The filter answers "maybe present" or "definitely absent" with zero
    /// false negatives for its build keys. It stores no key. Queries borrow:
    /// a `FrozenXor8<String>` accepts `&str`, and a `FrozenXor8<Vec<u8>>`
    /// accepts `&[u8]`, with no allocation.
    ///
    /// ```
    /// use frost_core::read::MayContain;
    /// use frost_filter::{FilterPolicy, FrozenXor8};
    ///
    /// let keys: Vec<u64> = (0..1_000).collect();
    /// let filter = FrozenXor8::try_from_keys_with_policy(keys, FilterPolicy::new().with_seed(7))
    ///     .expect("build");
    /// assert!((0..1_000_u64).all(|key| filter.may_contain(&key)));
    /// assert!(filter.bits_per_key() < 11.0);
    /// ```
    FrozenXor8, u8, XorLayout, "8"
}

peeling_filter! {
    /// Frozen 3-wise XOR filter with 16-bit fingerprints (about `19.68` bits
    /// per key plus `512` bits, false-positive bound near `2^-16`).
    ///
    /// The filter answers "maybe present" or "definitely absent" with zero
    /// false negatives for its build keys. It stores no key. Queries borrow:
    /// a `FrozenXor16<String>` accepts `&str`, and a `FrozenXor16<Vec<u8>>`
    /// accepts `&[u8]`, with no allocation.
    ///
    /// ```
    /// use frost_core::read::MayContain;
    /// use frost_filter::FrozenXor16;
    ///
    /// let filter = FrozenXor16::try_from_keys(vec![b"ab".to_vec(), b"cd".to_vec()])
    ///     .expect("build");
    /// assert!(filter.may_contain(b"ab".as_slice()));
    /// assert_eq!(filter.exact_len(), 2);
    /// ```
    FrozenXor16, u16, XorLayout, "16"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binary_fuse::FuseLayout;

    #[test]
    fn peel_scratch_reuses_buffers_across_attempts_and_grows_for_larger_layout() {
        let mut scratch = PeelScratch::empty();
        assert_eq!(scratch.u32_buf.capacity(), 0);
        assert_eq!(scratch.u64_buf.capacity(), 0);

        // 1. Construct a synthetic 2-core digest set that fails peeling (`Ok(None)`)
        // under `XorLayout::plan(8)` by collecting digests until a layout fails,
        // or use an intentional duplicate-position collision layout.
        let layout_small = XorLayout::plan(64).expect("plan 64");
        let keys_small: Vec<u64> = (0..64_u64).collect();
        let sk0 = SipKey::new(crate::policy::DEFAULT_SEED);
        let (digests_ok, _) = initial_distinct_digests(&keys_small, &sk0).expect("digests");

        // Attempt 0 allocates exact scratch capacity for `layout_small`.
        let first =
            peel::<u8, XorLayout>(&digests_ok, &layout_small, &mut scratch).expect("peel ok");
        assert!(first.is_some());
        let u32_ptr_0 = scratch.u32_buf.as_ptr();
        let u32_cap_0 = scratch.u32_buf.capacity();
        let u64_ptr_0 = scratch.u64_buf.as_ptr();
        let u64_cap_0 = scratch.u64_buf.capacity();
        assert!(u32_cap_0 >= layout_small.array_len() * 2 + digests_ok.len());
        assert!(u64_cap_0 >= layout_small.array_len() + digests_ok.len());

        // Find a synthetic 2-core (2 distinct digests with identical 3-slot triple under
        // `XorLayout::plan(64)`, or a small overfull set of `array_len + 1` digests so
        // peeling MUST fail with `Ok(None)`), then verify reuse across failed -> succeeded!
        let overfull_digests: Vec<u64> =
            (0..=(layout_small.array_len() as u64)).map(mix64).collect();
        // Calling `peel` with `digests_ok.len()` distinct digests where two share all
        // slots isn't needed: test same-size retry directly via `digests_retry` AND
        // test failed peel with `overfull_digests` followed by smaller reuse!
        let sk1 = SipKey::new(attempt_seed(crate::policy::DEFAULT_SEED, 1));
        let (digests_retry, _) = initial_distinct_digests(&keys_small, &sk1).expect("digests1");
        let second =
            peel::<u8, XorLayout>(&digests_retry, &layout_small, &mut scratch).expect("peel retry");
        assert!(second.is_some());
        assert_eq!(scratch.u32_buf.as_ptr(), u32_ptr_0);
        assert_eq!(scratch.u32_buf.capacity(), u32_cap_0);
        assert_eq!(scratch.u64_buf.as_ptr(), u64_ptr_0);
        assert_eq!(scratch.u64_buf.capacity(), u64_cap_0);

        // Trigger a guaranteed 2-core (`Ok(None)`) where `overfull_digests.len() > layout_small.array_len()`,
        // which also exercises scratch growth to a larger digest count!
        let failed = peel::<u8, XorLayout>(&overfull_digests, &layout_small, &mut scratch)
            .expect("2-core returns Ok(None)");
        assert!(failed.is_none());
        let u32_cap_grown = scratch.u32_buf.capacity();
        let u64_cap_grown = scratch.u64_buf.capacity();
        assert!(u32_cap_grown > u32_cap_0);
        assert!(u64_cap_grown > u64_cap_0);

        // Subsequent peel at `layout_small` (or a same/smaller `FuseLayout`) MUST reuse
        // the already-grown buffers with zero reallocation!
        let u32_ptr_grown = scratch.u32_buf.as_ptr();
        let u64_ptr_grown = scratch.u64_buf.as_ptr();
        let fuse_layout = FuseLayout::plan(64).expect("fuse plan");
        assert!(fuse_layout.array_len() * 2 + digests_ok.len() <= u32_cap_grown);
        let after_fail =
            peel::<u8, FuseLayout>(&digests_ok, &fuse_layout, &mut scratch).expect("fuse peel");
        assert!(after_fail.is_some());
        assert_eq!(scratch.u32_buf.as_ptr(), u32_ptr_grown);
        assert_eq!(scratch.u32_buf.capacity(), u32_cap_grown);
        assert_eq!(scratch.u64_buf.as_ptr(), u64_ptr_grown);
        assert_eq!(scratch.u64_buf.capacity(), u64_cap_grown);

        // 2. Production `Core::build` retry path: keys `0..100_u64` with `seed = 0`
        // fail attempt 0 peeling (`max_retries = 0` -> `RetryExhausted { attempts: 1 }`)
        // and succeed on retry attempt 1 (`max_retries = 1` -> `Ok`), reusing scratch
        // across the production retry loop without reallocating.
        let retry_keys: Vec<u64> = (0..100_u64).collect();
        let err = Core::<u8, XorLayout>::build(
            &retry_keys,
            FilterPolicy::new().with_seed(0).with_max_retries(0),
        )
        .err();
        assert_eq!(err, Some(FilterError::RetryExhausted { attempts: 1 }));
        let rebuilt = Core::<u8, XorLayout>::build(
            &retry_keys,
            FilterPolicy::new().with_seed(0).with_max_retries(1),
        )
        .expect("attempt 1 succeeds");
        assert_eq!(rebuilt.exact_len, 100);
        assert!(retry_keys.iter().all(|k| rebuilt.contains(k)));
    }
}
