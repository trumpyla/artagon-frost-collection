//! Compact two-level skewed pilot-seed minimal perfect hash index (`MphfIndex`).
//!
//! Pure-`core` (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, zero
//! external dependencies) CHD/PtrHash-inspired construction:
//!
//! 1. Keys are hashed once per seed attempt into `(h1, h2)` via SipHash-1-3-128.
//! 2. `h1` assigns each key to one of `B = ceil(n / 3.6)` buckets using a
//!    piecewise-linear skew (60% of keys into the first 30% of buckets so large
//!    buckets are placed early when occupancy is low, and tail buckets have
//!    size 1–2).
//! 3. Buckets are processed in descending size order to assign a collision-free
//!    pilot seed into `num_slots >= n` slots (`alpha ~ 0.985` at large `n`).
//!    Pilots `< 255` live directly in `Box<[u8]>`; rare pilots `>= 255` set
//!    sentinel `255` and store `(bucket_id, pilot)` in a small sorted overflow
//!    table.
//! 4. Occupied excess slots in `n..num_slots` are remapped 1-to-1 to unoccupied
//!    slots in `0..n` via `remap: Box<[u32]>`. Unused entries in `remap` store
//!    `0`, so every query on a non-empty index produces an in-bounds slot
//!    `< n` in O(1) without panicking.
//!
//! `MphfIndex` is factored cleanly so both exact stored-key collections
//! (`FrozenMphfSet`, `FrozenMphfMap`, `MphfBimapSide`) and keyless
//! `FrozenStaticFunc` (`E6` `T62`) reuse it directly.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::hash::Hash;
use core::mem::size_of;

use frost_core::__private::sealed;
use frost_core::SnapshotValue;

use crate::hash::{SipKey, fast_range_from_u32, fast_range32, hash_128_with_key, mix64};
use crate::policy::{MphfError, MphfPolicy};

/// 60% threshold on the upper 32 bits of `h1` (`floor(0.6 * 2^32)`).
const SKEW_THRESHOLD_U32: u32 = 0x9999_999a;

/// Sentinel pilot byte indicating the bucket's pilot lives in `overflow`.
const OVERFLOW_SENTINEL: u8 = u8::MAX;

/// Precomputed scalar header copied inline onto [`MphfIndex`],
/// [`FrozenMphfSet`](crate::FrozenMphfSet), and
/// [`FrozenMphfMap`](crate::FrozenMphfMap) so query hashing and branchless
/// bucket mapping start without dereferencing the shared heap table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IndexScalars {
    pub(crate) len: usize,
    pub(crate) sip_key: SipKey,
    pub(crate) num_slots: u32,
    pub(crate) skew_threshold: u32,
    pub(crate) p1_buckets: u32,
    pub(crate) p2_buckets: u32,
}

impl IndexScalars {
    pub(crate) const EMPTY: Self = Self {
        len: 0,
        sip_key: SipKey::ZERO,
        num_slots: 0,
        skew_threshold: 0,
        p1_buckets: 0,
        p2_buckets: 0,
    };

    #[inline]
    pub(crate) const fn singleton(seed: u64) -> Self {
        Self {
            len: 1,
            sip_key: SipKey::new(seed),
            num_slots: 1,
            skew_threshold: 0,
            p1_buckets: 0,
            p2_buckets: 0,
        }
    }

    #[inline]
    pub(crate) const fn new(
        len: usize,
        sip_key: SipKey,
        num_slots: u32,
        num_buckets: u32,
        p1_buckets: u32,
    ) -> Self {
        let skew_threshold = if p1_buckets == 0 {
            0
        } else {
            SKEW_THRESHOLD_U32
        };
        Self {
            len,
            sip_key,
            num_slots,
            skew_threshold,
            p1_buckets,
            p2_buckets: num_buckets - p1_buckets,
        }
    }

    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "upper and lower 32-bit halves fit u32 and bucket index fits usize"
    )]
    pub(crate) const fn bucket_of(&self, h1: u64) -> usize {
        let sel = (h1 >> 32) as u32;
        let low = h1 as u32;
        let in_p1 = sel < self.skew_threshold;
        let base = if in_p1 { 0 } else { self.p1_buckets };
        let span = if in_p1 {
            self.p1_buckets
        } else {
            self.p2_buckets
        };
        (base as usize) + fast_range_from_u32(low, span)
    }

    #[inline]
    pub(crate) fn hash_and_bucket<Q: Hash + ?Sized>(&self, query: &Q) -> (usize, u64) {
        let (h1, h2) = hash_128_with_key(self.sip_key, query);
        (self.bucket_of(h1), h2)
    }
}

/// Compact minimal perfect hash function mapping `n` build-set keys bijectively
/// onto `0..n`.
///
/// For any key in the build set, [`lookup`](Self::lookup) returns its unique
/// slot in `0..self.len()`. For a key outside the build set, `lookup` returns
/// `None` when the index is empty and otherwise returns an arbitrary in-bounds
/// slot `< self.len()` without panicking; callers requiring exact membership
/// (such as [`FrozenMphfSet`](crate::FrozenMphfSet) and
/// [`FrozenMphfMap`](crate::FrozenMphfMap)) verify the stored key at that slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MphfIndex {
    seed: u64,
    scalars: IndexScalars,
    pilots: Box<[u8]>,
    overflow: Box<[(u32, u32)]>,
    remap: Box<[u32]>,
}

impl sealed::SnapshotValue for MphfIndex {}
impl SnapshotValue for MphfIndex {}

impl MphfIndex {
    /// Empty index (`len == 0`, zero heap allocations).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            seed: 0,
            scalars: IndexScalars::EMPTY,
            pilots: Box::default(),
            overflow: Box::default(),
            remap: Box::default(),
        }
    }

    /// Singleton index (`len == 1`, zero heap allocations).
    #[must_use]
    fn singleton(seed: u64) -> Self {
        Self {
            seed,
            scalars: IndexScalars::singleton(seed),
            pilots: Box::default(),
            overflow: Box::default(),
            remap: Box::default(),
        }
    }

    /// Builds an [`MphfIndex`] from borrowed keys without moving or cloning any
    /// input item.
    ///
    /// Duplicate keys are detected deterministically before seed search and
    /// reported as [`MphfError::DuplicateKey`] naming the earliest conflicting
    /// `(first, second)` positions (`first < second`, minimizing `(second, first)`).
    ///
    /// # Errors
    /// Returns [`MphfError::DuplicateKey`] if two inputs are equal,
    /// [`MphfError::RetryExhausted`] if every seed attempt exhausts
    /// `policy.max_pilot()`, or [`MphfError::CapacityExceeded`] if the key
    /// count or internal table allocation exceeds limits.
    pub fn try_build<T, K: Eq + Hash>(
        items: &[T],
        key: impl Fn(&T) -> &K,
        policy: MphfPolicy,
    ) -> Result<Self, MphfError> {
        Ok(Self::try_build_core(items, key, policy, false)?.0)
    }

    /// Builds an [`MphfIndex`] together with the `0..n` destination slot for
    /// each input index so callers can permute owned items without re-hashing.
    pub(crate) fn try_build_with_slots<T, K: Eq + Hash>(
        items: &[T],
        key: impl Fn(&T) -> &K,
        policy: MphfPolicy,
    ) -> Result<(Self, Vec<u32>), MphfError> {
        let (index, slots) = Self::try_build_core(items, key, policy, true)?;
        Ok((index, slots.expect("requested input_to_slot vector")))
    }

    fn try_build_core<T, K: Eq + Hash>(
        items: &[T],
        key: impl Fn(&T) -> &K,
        policy: MphfPolicy,
        want_slots: bool,
    ) -> Result<(Self, Option<Vec<u32>>), MphfError> {
        let n = items.len();
        if n == 0 {
            return Ok((Self::empty(), want_slots.then(Vec::new)));
        }
        if n == 1 {
            let slots = if want_slots {
                let mut v = Vec::new();
                v.try_reserve_exact(1)
                    .map_err(|_| MphfError::CapacityExceeded)?;
                v.push(0);
                Some(v)
            } else {
                None
            };
            return Ok((Self::singleton(policy.seed()), slots));
        }

        let n_u32 = u32::try_from(n).map_err(|_| MphfError::CapacityExceeded)?;
        let num_slots = choose_num_slots(n)?;
        let num_buckets = choose_num_buckets(n)?;
        let p1_buckets = choose_p1_buckets(num_buckets);
        let nb = usize::try_from(num_buckets).map_err(|_| MphfError::CapacityExceeded)?;
        let ns = usize::try_from(num_slots).map_err(|_| MphfError::CapacityExceeded)?;

        // Attempt 0 hashes also power O(n log n) duplicate detection.
        let mut reused_hashes = Vec::new();
        reused_hashes
            .try_reserve_exact(n)
            .map_err(|_| MphfError::CapacityExceeded)?;
        let seed0 = policy.seed();
        let sip_key0 = SipKey::new(seed0);
        for item in items {
            reused_hashes.push(hash_128_with_key(sip_key0, key(item)));
        }

        detect_duplicates(items, &key, &reused_hashes)?;

        let mut scratch = PlacementScratch::try_new(n, nb, ns, want_slots)?;
        let max_attempts = policy.max_retries().saturating_add(1);

        for attempt in 0..max_attempts {
            let (seed, sip_key) = if attempt == 0 {
                (seed0, sip_key0)
            } else {
                let s = derive_attempt_seed(seed0, attempt);
                let sk = SipKey::new(s);
                for (slot, item) in reused_hashes.iter_mut().zip(items) {
                    *slot = hash_128_with_key(sk, key(item));
                }
                (s, sk)
            };

            let scalars = IndexScalars::new(n, sip_key, num_slots, num_buckets, p1_buckets);
            if try_place_with_scratch(
                n_u32,
                nb,
                &scalars,
                policy.max_pilot(),
                &reused_hashes,
                want_slots,
                &mut scratch,
            )? {
                // Drop `reused_hashes` and transient placement vectors before
                // allocating final index tables and optional `input_to_slot`.
                drop(reused_hashes);
                return finalize_placed_index(n, nb, ns, seed, scalars, want_slots, scratch);
            }
        }

        Err(MphfError::RetryExhausted {
            attempts: max_attempts,
        })
    }

    #[inline]
    pub(crate) const fn scalars(&self) -> IndexScalars {
        self.scalars
    }

    /// Number of keys mapped by this index.
    #[inline]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.scalars.len
    }

    /// `true` when the index maps zero keys.
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.scalars.len == 0
    }

    /// Seed selected during construction.
    #[inline]
    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// Number of pilot buckets allocated.
    #[inline]
    #[must_use]
    pub fn num_buckets(&self) -> usize {
        self.pilots.len()
    }

    /// Number of buckets using an extended `u32` overflow pilot.
    #[inline]
    #[must_use]
    pub fn overflow_count(&self) -> usize {
        self.overflow.len()
    }

    /// Length of the excess-slot remap table (`num_slots - len` for `len >= 2`).
    #[inline]
    #[must_use]
    pub fn remap_len(&self) -> usize {
        self.remap.len()
    }

    /// Maps `query` to a slot index in `0..self.len()`, or `None` iff
    /// `self.is_empty()`.
    ///
    /// For every build-set key, the returned slot is unique across `0..self.len()`.
    /// For keys not in the build set (when non-empty), the returned slot is an
    /// arbitrary valid index `< self.len()`; exact collections must verify the
    /// stored key at that slot.
    #[inline]
    #[must_use]
    pub fn lookup<Q: Hash + ?Sized>(&self, query: &Q) -> Option<usize> {
        if self.scalars.len <= 1 {
            return (self.scalars.len == 1).then_some(0);
        }
        let (bucket, h2) = self.scalars.hash_and_bucket(query);
        Some(self.slot_from_bucket_h2(&self.scalars, bucket, h2))
    }

    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "remapped slot index is bounded by n <= usize::MAX"
    )]
    pub(crate) fn slot_from_bucket_h2(
        &self,
        scalars: &IndexScalars,
        bucket: usize,
        h2: u64,
    ) -> usize {
        let raw_pilot = self.pilots[bucket];
        let pilot = if raw_pilot < OVERFLOW_SENTINEL {
            u32::from(raw_pilot)
        } else {
            self.lookup_overflow(bucket)
        };
        let slot = slot_of(h2, pilot, scalars.num_slots);
        if slot < scalars.len {
            slot
        } else {
            self.remap[slot - scalars.len] as usize
        }
    }

    /// 4-way software-pipelined slot evaluation for `scalars.len >= 2`.
    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "remapped slot index is bounded by n <= usize::MAX"
    )]
    pub(crate) fn slots_4<Q: Hash + ?Sized>(
        &self,
        scalars: &IndexScalars,
        q0: &Q,
        q1: &Q,
        q2: &Q,
        q3: &Q,
    ) -> [usize; 4] {
        let (b0, h2_0) = scalars.hash_and_bucket(q0);
        let (b1, h2_1) = scalars.hash_and_bucket(q1);
        let (b2, h2_2) = scalars.hash_and_bucket(q2);
        let (b3, h2_3) = scalars.hash_and_bucket(q3);

        let pilots = &*self.pilots;
        let r0 = pilots[b0];
        let r1 = pilots[b1];
        let r2 = pilots[b2];
        let r3 = pilots[b3];

        let p0 = if r0 < OVERFLOW_SENTINEL {
            u32::from(r0)
        } else {
            self.lookup_overflow(b0)
        };
        let p1 = if r1 < OVERFLOW_SENTINEL {
            u32::from(r1)
        } else {
            self.lookup_overflow(b1)
        };
        let p2 = if r2 < OVERFLOW_SENTINEL {
            u32::from(r2)
        } else {
            self.lookup_overflow(b2)
        };
        let p3 = if r3 < OVERFLOW_SENTINEL {
            u32::from(r3)
        } else {
            self.lookup_overflow(b3)
        };

        let ns = scalars.num_slots;
        let s0 = slot_of(h2_0, p0, ns);
        let s1 = slot_of(h2_1, p1, ns);
        let s2 = slot_of(h2_2, p2, ns);
        let s3 = slot_of(h2_3, p3, ns);

        let len = scalars.len;
        let remap = &*self.remap;
        [
            if s0 < len {
                s0
            } else {
                remap[s0 - len] as usize
            },
            if s1 < len {
                s1
            } else {
                remap[s1 - len] as usize
            },
            if s2 < len {
                s2
            } else {
                remap[s2 - len] as usize
            },
            if s3 < len {
                s3
            } else {
                remap[s3 - len] as usize
            },
        ]
    }

    #[cold]
    #[inline(never)]
    fn lookup_overflow(&self, bucket: usize) -> u32 {
        let bucket_u32 = u32::try_from(bucket).unwrap_or(0);
        self.overflow
            .binary_search_by_key(&bucket_u32, |&(b, _)| b)
            .map_or(0, |pos| self.overflow[pos].1)
    }

    /// Total bytes retained by this index (struct header plus all owned pilot,
    /// overflow, and remap heap buffers; excludes stored keys and values).
    #[must_use]
    pub fn index_retained_bytes(&self) -> usize {
        size_of::<Self>()
            + self.pilots.len() * size_of::<u8>()
            + self.overflow.len() * size_of::<(u32, u32)>()
            + self.remap.len() * size_of::<u32>()
    }

    /// Retained index bits per key (`0.0` when empty).
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        reason = "reporting bits-per-key metric in f64 matches FootprintReport conventions"
    )]
    pub fn index_bits_per_key(&self) -> f64 {
        if self.scalars.len == 0 {
            0.0
        } else {
            (self.index_retained_bytes() as f64) * 8.0 / (self.scalars.len as f64)
        }
    }
}

impl Default for MphfIndex {
    fn default() -> Self {
        Self::empty()
    }
}

#[inline]
fn derive_attempt_seed(base: u64, attempt: usize) -> u64 {
    if attempt == 0 {
        base
    } else {
        let step = u64::try_from(attempt).unwrap_or(u64::MAX);
        mix64(base ^ step.wrapping_mul(0x9e37_79b9_7f4a_7c15))
    }
}

fn choose_num_slots(n: usize) -> Result<u32, MphfError> {
    let extra = if n < 64 {
        (n / 8).max(4)
    } else if n < 4_096 {
        // alpha ~ 0.9756: fast placement with <= 0.80 b/k remap at n = 1,000.
        n.div_ceil(40)
    } else {
        // alpha ~ 0.9846: <= 0.50 b/k remap at n = 100,000.
        n.div_ceil(64)
    };
    let slots = n.checked_add(extra).ok_or(MphfError::CapacityExceeded)?;
    u32::try_from(slots).map_err(|_| MphfError::CapacityExceeded)
}

fn choose_num_buckets(n: usize) -> Result<u32, MphfError> {
    // Average bucket size lambda ~ 3.6 -> ~2.22 bits/key for 1-byte pilots.
    let scaled = n.checked_mul(10).ok_or(MphfError::CapacityExceeded)?;
    let buckets = scaled.div_ceil(36).max(2);
    u32::try_from(buckets).map_err(|_| MphfError::CapacityExceeded)
}

const fn choose_p1_buckets(num_buckets: u32) -> u32 {
    if num_buckets < 10 {
        0
    } else {
        let p1 = (num_buckets / 10) * 3;
        if p1 == 0 || p1 >= num_buckets { 0 } else { p1 }
    }
}

#[inline]
fn slot_of(h2: u64, pilot: u32, num_slots: u32) -> usize {
    let pilot_mix = mix64(u64::from(pilot).wrapping_add(1));
    let mixed = mix64(h2 ^ pilot_mix);
    fast_range32(mixed, num_slots)
}

/// Detects duplicate keys using `(h1, h2)` sorting and returns the earliest
/// duplicate witness `(first, second)` minimizing `(second, first)`.
fn detect_duplicates<T, K: Eq>(
    items: &[T],
    key: &impl Fn(&T) -> &K,
    hashes: &[(u64, u64)],
) -> Result<(), MphfError> {
    let n = items.len();
    let mut order: Vec<(u64, u64, u32)> = Vec::new();
    order
        .try_reserve_exact(n)
        .map_err(|_| MphfError::CapacityExceeded)?;
    for (idx, &(h1, h2)) in hashes.iter().enumerate() {
        let idx_u32 = u32::try_from(idx).map_err(|_| MphfError::CapacityExceeded)?;
        order.push((h1, h2, idx_u32));
    }
    order.sort_unstable();

    let mut best: Option<(usize, usize)> = None;
    let mut start = 0;
    while start < n {
        let (h1, h2, _) = order[start];
        let mut end = start + 1;
        while end < n && order[end].0 == h1 && order[end].1 == h2 {
            end += 1;
        }
        if end - start >= 2 {
            for b in (start + 1)..end {
                let second = usize::try_from(order[b].2).expect("index fits usize");
                if best.is_some_and(|(best_second, _)| second >= best_second) {
                    break;
                }
                let second_key = key(&items[second]);
                for &(_, _, first_u32) in &order[start..b] {
                    let first = usize::try_from(first_u32).expect("index fits usize");
                    if key(&items[first]) == second_key {
                        best = Some((second, first));
                        break;
                    }
                }
            }
        }
        start = end;
    }

    if let Some((second, first)) = best {
        return Err(MphfError::DuplicateKey { first, second });
    }
    Ok(())
}

struct PlacementScratch {
    /// Flat `u32` arena partitioned into:
    /// - `[0 .. nb]`: `counts`
    /// - `[nb .. 2*nb + 1]`: `offsets`
    /// - `[2*nb + 1 .. 3*nb + 1]`: `cursors`
    /// - `[3*nb + 1 .. 4*nb + 1]`: `order` (first `non_empty` entries active)
    /// - `[4*nb + 1 .. 4*nb + 1 + n]`: `bucket_item_idx` (only when `want_slots`)
    u32_arena: Vec<u32>,
    /// Flat `u64` arena partitioned into:
    /// - `[0 .. n]`: `bucket_h2`
    /// - `[n .. n + words_len]`: `occupied` bitset
    u64_arena: Vec<u64>,
    order_len: usize,
    pilots: Vec<u8>,
    overflow: Vec<(u32, u32)>,
    deg_heads_heap: Vec<u32>,
    placed_slots_heap: Vec<usize>,
}

impl PlacementScratch {
    fn try_new(n: usize, nb: usize, ns: usize, want_slots: bool) -> Result<Self, MphfError> {
        let words_len = ns.div_ceil(64);
        let u32_len = nb
            .checked_mul(4)
            .and_then(|v| v.checked_add(1))
            .and_then(|v| {
                if want_slots {
                    v.checked_add(n)
                } else {
                    Some(v)
                }
            })
            .ok_or(MphfError::CapacityExceeded)?;
        let u32_arena = try_zeroed_u32(u32_len)?;

        let u64_len = n
            .checked_add(words_len)
            .ok_or(MphfError::CapacityExceeded)?;
        let mut u64_arena = Vec::new();
        u64_arena
            .try_reserve_exact(u64_len)
            .map_err(|_| MphfError::CapacityExceeded)?;
        u64_arena.resize(u64_len, 0_u64);

        let mut pilots = Vec::new();
        pilots
            .try_reserve_exact(nb)
            .map_err(|_| MphfError::CapacityExceeded)?;
        pilots.resize(nb, 0_u8);

        Ok(Self {
            u32_arena,
            u64_arena,
            order_len: 0,
            pilots,
            overflow: Vec::new(),
            deg_heads_heap: Vec::new(),
            placed_slots_heap: Vec::new(),
        })
    }
}

fn populate_bucket_layout(
    n_u32: u32,
    nb: usize,
    scalars: &IndexScalars,
    hashes: &[(u64, u64)],
    want_slots: bool,
    scratch: &mut PlacementScratch,
) -> Result<(), MphfError> {
    let n = scalars.len;
    let (counts, rest) = scratch.u32_arena.split_at_mut(nb);
    let (offsets, rest) = rest.split_at_mut(nb + 1);
    let (cursors, rest) = rest.split_at_mut(nb);
    let (order, bucket_item_idx) = rest.split_at_mut(nb);
    let bucket_h2 = &mut scratch.u64_arena[..n];

    counts.fill(0);
    for &(h1, _) in hashes {
        let b = scalars.bucket_of(h1);
        counts[b] += 1;
    }

    let mut running = 0_u32;
    let mut max_deg = 0_usize;
    let mut non_empty = 0_usize;
    for (b, &count) in counts.iter().enumerate() {
        offsets[b] = running;
        cursors[b] = running;
        running += count;
        if count > 0 {
            non_empty += 1;
            let d = usize::try_from(count).expect("degree fits usize");
            if d > max_deg {
                max_deg = d;
            }
        }
    }
    offsets[nb] = running;
    debug_assert_eq!(running, n_u32);

    if want_slots {
        for (idx, &(h1, h2)) in hashes.iter().enumerate() {
            let b = scalars.bucket_of(h1);
            let pos = usize::try_from(cursors[b]).expect("cursor fits usize");
            bucket_h2[pos] = h2;
            bucket_item_idx[pos] = u32::try_from(idx).expect("item idx fits u32");
            cursors[b] += 1;
        }
    } else {
        for &(h1, h2) in hashes {
            let b = scalars.bucket_of(h1);
            let pos = usize::try_from(cursors[b]).expect("cursor fits usize");
            bucket_h2[pos] = h2;
            cursors[b] += 1;
        }
    }

    // Deterministic O(B) counting sort by descending degree, breaking ties by
    // ascending bucket index. Stack array handles `max_deg < 64` with 0 heap allocs.
    let mut deg_heads_stack = [0_u32; 64];
    let deg_heads: &mut [u32] = if max_deg < deg_heads_stack.len() {
        &mut deg_heads_stack[..=max_deg]
    } else {
        if max_deg >= scratch.deg_heads_heap.len() {
            let extra = (max_deg + 1) - scratch.deg_heads_heap.len();
            scratch
                .deg_heads_heap
                .try_reserve(extra)
                .map_err(|_| MphfError::CapacityExceeded)?;
            scratch.deg_heads_heap.resize(max_deg + 1, 0);
        }
        scratch.deg_heads_heap[..=max_deg].fill(0);
        &mut scratch.deg_heads_heap[..=max_deg]
    };

    for &count in counts.iter() {
        if count > 0 {
            deg_heads[usize::try_from(count).expect("degree fits usize")] += 1;
        }
    }
    let mut head = 0_u32;
    for d in (1..=max_deg).rev() {
        let freq = deg_heads[d];
        deg_heads[d] = head;
        head += freq;
    }
    debug_assert_eq!(usize::try_from(head).unwrap_or(0), non_empty);

    for (b, &count) in counts.iter().enumerate() {
        if count > 0 {
            let d = usize::try_from(count).expect("degree fits usize");
            let out_pos = usize::try_from(deg_heads[d]).expect("pos fits usize");
            order[out_pos] = u32::try_from(b).expect("bucket fits u32");
            deg_heads[d] += 1;
        }
    }
    scratch.order_len = non_empty;
    Ok(())
}

fn try_build_remap(n: usize, ns: usize, occupied: &[u64]) -> Result<Box<[u32]>, MphfError> {
    let excess = ns - n;
    let mut remap = try_zeroed_u32(excess)?;
    let mut next_free = 0_usize;
    for slot in n..ns {
        if occupied[slot / 64] & (1_u64 << (slot % 64)) != 0 {
            while next_free < n && (occupied[next_free / 64] & (1_u64 << (next_free % 64)) != 0) {
                next_free += 1;
            }
            debug_assert!(
                next_free < n,
                "free slot count equals occupied excess count"
            );
            remap[slot - n] = u32::try_from(next_free).expect("free slot fits u32");
            next_free += 1;
        }
    }
    Ok(remap.into_boxed_slice())
}

fn try_place_with_scratch(
    n_u32: u32,
    nb: usize,
    scalars: &IndexScalars,
    max_pilot: u32,
    hashes: &[(u64, u64)],
    want_slots: bool,
    scratch: &mut PlacementScratch,
) -> Result<bool, MphfError> {
    let n = scalars.len;
    populate_bucket_layout(n_u32, nb, scalars, hashes, want_slots, scratch)?;

    let (_counts, rest) = scratch.u32_arena.split_at(nb);
    let (offsets, rest) = rest.split_at(nb + 1);
    let (_cursors, rest) = rest.split_at(nb);
    let (order, _) = rest.split_at(nb);
    let (bucket_h2, occupied) = scratch.u64_arena.split_at_mut(n);

    occupied.fill(0);
    scratch.pilots.fill(0);
    scratch.overflow.clear();

    let mut placed_stack = [0_usize; 32];
    for &bucket_u32 in &order[..scratch.order_len] {
        let b = usize::try_from(bucket_u32).expect("bucket fits usize");
        let start = usize::try_from(offsets[b]).expect("offset fits usize");
        let end = usize::try_from(offsets[b + 1]).expect("offset fits usize");
        let keys_h2 = &bucket_h2[start..end];

        if keys_h2.len() >= 2 && has_duplicate_h2(keys_h2) {
            return Ok(false);
        }

        let placed_buf: &mut [usize] = if keys_h2.len() <= placed_stack.len() {
            &mut placed_stack[..keys_h2.len()]
        } else {
            if keys_h2.len() > scratch.placed_slots_heap.len() {
                let add = keys_h2.len() - scratch.placed_slots_heap.len();
                scratch
                    .placed_slots_heap
                    .try_reserve(add)
                    .map_err(|_| MphfError::CapacityExceeded)?;
                scratch.placed_slots_heap.resize(keys_h2.len(), 0);
            }
            &mut scratch.placed_slots_heap[..keys_h2.len()]
        };

        let Some(pilot) =
            find_bucket_pilot(keys_h2, scalars.num_slots, max_pilot, occupied, placed_buf)
        else {
            return Ok(false);
        };

        if let Ok(byte) = u8::try_from(pilot)
            && byte < OVERFLOW_SENTINEL
        {
            scratch.pilots[b] = byte;
        } else {
            scratch.pilots[b] = OVERFLOW_SENTINEL;
            if scratch.overflow.len() == scratch.overflow.capacity() {
                scratch
                    .overflow
                    .try_reserve((nb / 64).max(32))
                    .map_err(|_| MphfError::CapacityExceeded)?;
            }
            scratch.overflow.push((bucket_u32, pilot));
        }
    }

    Ok(true)
}

fn finalize_placed_index(
    n: usize,
    nb: usize,
    ns: usize,
    seed: u64,
    scalars: IndexScalars,
    want_slots: bool,
    mut scratch: PlacementScratch,
) -> Result<(MphfIndex, Option<Vec<u32>>), MphfError> {
    drop(scratch.deg_heads_heap);
    drop(scratch.placed_slots_heap);

    scratch.overflow.sort_unstable_by_key(|&(b, _)| b);
    let overflow: Box<[(u32, u32)]> = if scratch.overflow.is_empty() {
        Box::default()
    } else {
        let mut exact = Vec::new();
        exact
            .try_reserve_exact(scratch.overflow.len())
            .map_err(|_| MphfError::CapacityExceeded)?;
        exact.extend_from_slice(&scratch.overflow);
        exact.into_boxed_slice()
    };
    drop(scratch.overflow);

    let remap = try_build_remap(n, ns, &scratch.u64_arena[n..])?;

    let index = MphfIndex {
        seed,
        scalars,
        pilots: scratch.pilots.into_boxed_slice(),
        overflow,
        remap,
    };

    let input_to_slot = if want_slots {
        let mut slots = try_zeroed_u32(n)?;
        let offsets = &scratch.u32_arena[nb..=(2 * nb)];
        let bucket_item_idx = &scratch.u32_arena[4 * nb + 1..4 * nb + 1 + n];
        let bucket_h2 = &scratch.u64_arena[..n];

        for b in 0..nb {
            let start = usize::try_from(offsets[b]).expect("offset fits usize");
            let end = usize::try_from(offsets[b + 1]).expect("offset fits usize");
            if start == end {
                continue;
            }
            let raw_pilot = index.pilots[b];
            let pilot = if raw_pilot < OVERFLOW_SENTINEL {
                u32::from(raw_pilot)
            } else {
                index.lookup_overflow(b)
            };
            for pos in start..end {
                let raw_slot = slot_of(bucket_h2[pos], pilot, scalars.num_slots);
                let final_slot = if raw_slot < n {
                    u32::try_from(raw_slot).expect("slot < n fits u32")
                } else {
                    index.remap[raw_slot - n]
                };
                let item_idx = usize::try_from(bucket_item_idx[pos]).expect("item_idx fits usize");
                slots[item_idx] = final_slot;
            }
        }
        // Validate in all build profiles (including `--release`) that `slots`
        // is a true bijection onto `0..n`, reusing `u64_arena` for 0 extra allocs.
        let words_len = n.div_ceil(64);
        let visited_words = &mut scratch.u64_arena[..words_len];
        visited_words.fill(0);
        assert_slot_bijection_with_words(&slots, n, visited_words);
        Some(slots)
    } else {
        None
    };

    Ok((index, input_to_slot))
}

/// Validates in all build profiles (including `--release`) that `slots` maps
/// `0..n` bijectively onto `0..n`, using pre-zeroed `seen` bitset words.
fn assert_slot_bijection_with_words(slots: &[u32], n: usize, seen: &mut [u64]) {
    assert_eq!(slots.len(), n, "MPHF slot mapping length mismatch");
    for &slot_u32 in slots {
        let s = usize::try_from(slot_u32).expect("slot fits usize");
        assert!(
            s < n,
            "inconsistent Hash/Eq produced out-of-bounds MPHF slot"
        );
        let word = s / 64;
        let mask = 1_u64 << (s % 64);
        assert!(
            seen[word] & mask == 0,
            "inconsistent Hash/Eq violated MPHF slot bijection"
        );
        seen[word] |= mask;
    }
}

/// Permutes `items` in-place so the item originally at `i` moves to `slots[i]`.
///
/// `try_build_with_slots` validates in release builds that `slots` is a true
/// bijection onto `0..n` before returning `slots`, and callers must complete
/// all fallible output reservations before calling `permute_in_place`.
pub(crate) fn permute_in_place<T>(items: &mut [T], mut slots: Vec<u32>) {
    let n = items.len();
    assert_eq!(slots.len(), n, "MPHF slot mapping length mismatch");
    if n == 1 {
        assert_eq!(slots[0], 0, "singleton MPHF slot must be 0");
        return;
    }
    for i in 0..n {
        while usize::try_from(slots[i]).expect("slot fits usize") != i {
            let target = usize::try_from(slots[i]).expect("slot fits usize");
            items.swap(i, target);
            slots.swap(i, target);
        }
    }
}

fn find_bucket_pilot(
    keys_h2: &[u64],
    num_slots: u32,
    max_pilot: u32,
    occupied: &mut [u64],
    placed_slots: &mut [usize],
) -> Option<u32> {
    for pilot in 0..=max_pilot {
        let mut placed_len = 0_usize;
        let mut ok = true;
        for &h2 in keys_h2 {
            let slot = slot_of(h2, pilot, num_slots);
            let word = slot / 64;
            let mask = 1_u64 << (slot % 64);
            if occupied[word] & mask != 0 {
                ok = false;
                break;
            }
            occupied[word] |= mask;
            placed_slots[placed_len] = slot;
            placed_len += 1;
        }
        if ok {
            return Some(pilot);
        }
        for &slot in &placed_slots[..placed_len] {
            occupied[slot / 64] &= !(1_u64 << (slot % 64));
        }
    }
    None
}

#[inline]
fn has_duplicate_h2(keys_h2: &[u64]) -> bool {
    for i in 0..keys_h2.len() {
        for j in (i + 1)..keys_h2.len() {
            if keys_h2[i] == keys_h2[j] {
                return true;
            }
        }
    }
    false
}

fn try_zeroed_u32(len: usize) -> Result<Vec<u32>, MphfError> {
    let mut out = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|_| MphfError::CapacityExceeded)?;
    out.resize(len, 0_u32);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::too_many_lines)]
    fn placement_scratch_reuses_buffers_across_retries_and_grows_on_large_degree_or_overflow() {
        let n = 1_024_usize;
        let keys: Vec<u64> = (0..n as u64)
            .map(|i| i.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xa5a5_5a5a_f0f0_0f0f)
            .collect();
        let n_u32 = u32::try_from(n).unwrap();
        let num_slots = choose_num_slots(n).unwrap();
        let num_buckets = choose_num_buckets(n).unwrap();
        let p1_buckets = choose_p1_buckets(num_buckets);
        let nb = usize::try_from(num_buckets).unwrap();
        let ns = usize::try_from(num_slots).unwrap();

        // Find a deterministic `(seed0, max_pilot)` that fails at least attempts 0 and 1
        // and succeeds on attempt `k >= 2`.
        let mut pinned = None;
        'search: for max_pilot in [24_u32, 32, 48, 64, 96, 128, 192, 256, 384] {
            for seed_idx in 0_u64..32 {
                let seed0 =
                    0x1234_5678_9abc_def0_u64.wrapping_add(seed_idx.wrapping_mul(0x9e37_79b9));
                let fail2 = MphfPolicy::new()
                    .with_seed(seed0)
                    .with_max_pilot(max_pilot)
                    .with_max_retries(1);
                if MphfIndex::try_build(&keys, |k| k, fail2).is_err() {
                    let ok = MphfPolicy::new()
                        .with_seed(seed0)
                        .with_max_pilot(max_pilot)
                        .with_max_retries(32);
                    if MphfIndex::try_build(&keys, |k| k, ok).is_ok() {
                        pinned = Some((seed0, max_pilot));
                        break 'search;
                    }
                }
            }
        }
        let (seed0, max_pilot) = pinned.expect("deterministic >=2-retry fixture");

        let mut scratch = PlacementScratch::try_new(n, nb, ns, true).expect("scratch alloc");
        let u32_ptr = scratch.u32_arena.as_ptr();
        let u32_cap = scratch.u32_arena.capacity();
        let u64_ptr = scratch.u64_arena.as_ptr();
        let u64_cap = scratch.u64_arena.capacity();
        let pilots_ptr = scratch.pilots.as_ptr();
        let pilots_cap = scratch.pilots.capacity();

        let mut hashes = alloc::vec![(0_u64, 0_u64); n];
        let mut succeeded_attempt = None;
        for attempt in 0_usize..=32 {
            let seed = derive_attempt_seed(seed0, attempt);
            let sk = SipKey::new(seed);
            for (slot, k) in hashes.iter_mut().zip(&keys) {
                *slot = hash_128_with_key(sk, k);
            }
            let scalars = IndexScalars::new(n, sk, num_slots, num_buckets, p1_buckets);
            let placed =
                try_place_with_scratch(n_u32, nb, &scalars, max_pilot, &hashes, true, &mut scratch)
                    .expect("placement does not overflow");
            // Core arenas and pilot buffer MUST stay at exact same allocation & capacity
            // across EVERY failed and successful retry attempt.
            assert_eq!(scratch.u32_arena.as_ptr(), u32_ptr);
            assert_eq!(scratch.u32_arena.capacity(), u32_cap);
            assert_eq!(scratch.u64_arena.as_ptr(), u64_ptr);
            assert_eq!(scratch.u64_arena.capacity(), u64_cap);
            assert_eq!(scratch.pilots.as_ptr(), pilots_ptr);
            assert_eq!(scratch.pilots.capacity(), pilots_cap);
            if placed {
                succeeded_attempt = Some(attempt);
                break;
            }
        }
        let attempt_hit = succeeded_attempt.expect("fixture succeeds within 32 retries");
        assert!(
            attempt_hit >= 2,
            "fixture must exercise >= 2 failed retries before succeeding (got {attempt_hit})"
        );
        assert_eq!(scratch.deg_heads_heap.capacity(), 0);
        assert_eq!(scratch.placed_slots_heap.capacity(), 0);

        // Synthetic high-degree bucket (> 64 keys mapped into bucket 0 via h1 = 0)
        // exercises controlled growth of `deg_heads_heap` and `placed_slots_heap`
        // and subsequent reuse without reallocation.
        let mut high_deg_hashes = hashes.clone();
        for (i, slot) in high_deg_hashes.iter_mut().take(70).enumerate() {
            slot.0 = 0;
            slot.1 = (i as u64 + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        }
        let sk0 = SipKey::new(seed0);
        let scalars0 = IndexScalars::new(n, sk0, num_slots, num_buckets, p1_buckets);
        let _ = try_place_with_scratch(
            n_u32,
            nb,
            &scalars0,
            max_pilot,
            &high_deg_hashes,
            false,
            &mut scratch,
        )
        .expect("high-degree attempt completes");
        assert!(scratch.deg_heads_heap.capacity() >= 71);
        assert!(scratch.placed_slots_heap.capacity() >= 70);
        let deg_ptr = scratch.deg_heads_heap.as_ptr();
        let deg_cap = scratch.deg_heads_heap.capacity();
        let placed_ptr = scratch.placed_slots_heap.as_ptr();
        let placed_cap = scratch.placed_slots_heap.capacity();

        // Re-running with the same degree reuses both grown heap buffers with zero realloc.
        let _ = try_place_with_scratch(
            n_u32,
            nb,
            &scalars0,
            max_pilot,
            &high_deg_hashes,
            false,
            &mut scratch,
        )
        .expect("second high-degree attempt completes");
        assert_eq!(scratch.deg_heads_heap.as_ptr(), deg_ptr);
        assert_eq!(scratch.deg_heads_heap.capacity(), deg_cap);
        assert_eq!(scratch.placed_slots_heap.as_ptr(), placed_ptr);
        assert_eq!(scratch.placed_slots_heap.capacity(), placed_cap);
    }
}
