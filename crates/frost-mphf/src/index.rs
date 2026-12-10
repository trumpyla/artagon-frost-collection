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
use alloc::vec;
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
        let n = items.len();
        if n == 0 {
            return Ok(Self::empty());
        }
        if n == 1 {
            return Ok(Self::singleton(policy.seed()));
        }

        let n_u32 = u32::try_from(n).map_err(|_| MphfError::CapacityExceeded)?;
        let num_slots = choose_num_slots(n)?;
        let num_buckets = choose_num_buckets(n)?;
        let p1_buckets = choose_p1_buckets(num_buckets);

        // Attempt 0 hashes also power O(n log n) duplicate detection.
        let mut initial_hashes = Vec::new();
        initial_hashes
            .try_reserve_exact(n)
            .map_err(|_| MphfError::CapacityExceeded)?;
        let seed0 = policy.seed();
        let sip_key0 = SipKey::new(seed0);
        for item in items {
            initial_hashes.push(hash_128_with_key(sip_key0, key(item)));
        }

        detect_duplicates(items, &key, &initial_hashes)?;

        let mut reused_hashes = initial_hashes;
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
            if let Some(index) = try_place(
                n_u32,
                seed,
                scalars,
                num_buckets,
                policy.max_pilot(),
                &reused_hashes,
            )? {
                return Ok(index);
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

struct BucketLayout {
    offsets: Vec<u32>,
    bucket_h2: Vec<u64>,
    order: Vec<u32>,
}

fn build_bucket_layout(
    n_u32: u32,
    nb: usize,
    scalars: &IndexScalars,
    hashes: &[(u64, u64)],
) -> Result<BucketLayout, MphfError> {
    let n = scalars.len;
    let mut counts = try_zeroed_u32(nb)?;
    for &(h1, _) in hashes {
        let b = scalars.bucket_of(h1);
        counts[b] += 1;
    }

    let mut offsets = try_zeroed_u32(nb + 1)?;
    let mut running = 0_u32;
    for (b, &count) in counts.iter().enumerate() {
        offsets[b] = running;
        running += count;
    }
    offsets[nb] = running;
    debug_assert_eq!(running, n_u32);

    let mut cursors = offsets[..nb].to_vec();
    let mut bucket_h2 = Vec::new();
    bucket_h2
        .try_reserve_exact(n)
        .map_err(|_| MphfError::CapacityExceeded)?;
    bucket_h2.resize(n, 0_u64);
    for &(h1, h2) in hashes {
        let b = scalars.bucket_of(h1);
        let pos = usize::try_from(cursors[b]).expect("cursor fits usize");
        bucket_h2[pos] = h2;
        cursors[b] += 1;
    }

    let mut order = Vec::new();
    order
        .try_reserve_exact(nb)
        .map_err(|_| MphfError::CapacityExceeded)?;
    for (b, &count) in counts.iter().enumerate() {
        if count > 0 {
            order.push(u32::try_from(b).expect("bucket fits u32"));
        }
    }
    order.sort_unstable_by(|&a, &b| {
        let ca = counts[usize::try_from(a).expect("bucket fits usize")];
        let cb = counts[usize::try_from(b).expect("bucket fits usize")];
        cb.cmp(&ca).then_with(|| a.cmp(&b))
    });

    Ok(BucketLayout {
        offsets,
        bucket_h2,
        order,
    })
}

fn build_remap(n: usize, ns: usize, occupied: &[u64]) -> Box<[u32]> {
    let excess = ns - n;
    let mut remap = vec![0_u32; excess];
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
    remap.into_boxed_slice()
}

fn try_place(
    n_u32: u32,
    seed: u64,
    scalars: IndexScalars,
    num_buckets: u32,
    max_pilot: u32,
    hashes: &[(u64, u64)],
) -> Result<Option<MphfIndex>, MphfError> {
    let n = scalars.len;
    let nb = usize::try_from(num_buckets).map_err(|_| MphfError::CapacityExceeded)?;
    let ns = usize::try_from(scalars.num_slots).map_err(|_| MphfError::CapacityExceeded)?;
    let layout = build_bucket_layout(n_u32, nb, &scalars, hashes)?;

    let words_len = ns.div_ceil(64);
    let mut occupied = Vec::new();
    occupied
        .try_reserve_exact(words_len)
        .map_err(|_| MphfError::CapacityExceeded)?;
    occupied.resize(words_len, 0_u64);

    let mut pilots = Vec::new();
    pilots
        .try_reserve_exact(nb)
        .map_err(|_| MphfError::CapacityExceeded)?;
    pilots.resize(nb, 0_u8);

    let mut overflow: Vec<(u32, u32)> = Vec::new();
    let mut placed_slots: Vec<usize> = Vec::new();

    for &bucket_u32 in &layout.order {
        let b = usize::try_from(bucket_u32).expect("bucket fits usize");
        let start = usize::try_from(layout.offsets[b]).expect("offset fits usize");
        let end = usize::try_from(layout.offsets[b + 1]).expect("offset fits usize");
        let keys_h2 = &layout.bucket_h2[start..end];

        if keys_h2.len() >= 2 && has_duplicate_h2(keys_h2) {
            return Ok(None);
        }

        let Some(pilot) = find_bucket_pilot(
            keys_h2,
            scalars.num_slots,
            max_pilot,
            &mut occupied,
            &mut placed_slots,
        ) else {
            return Ok(None);
        };

        if let Ok(byte) = u8::try_from(pilot)
            && byte < OVERFLOW_SENTINEL
        {
            pilots[b] = byte;
        } else {
            pilots[b] = OVERFLOW_SENTINEL;
            overflow.push((bucket_u32, pilot));
        }
    }

    overflow.sort_unstable_by_key(|&(b, _)| b);
    let remap = build_remap(n, ns, &occupied);

    Ok(Some(MphfIndex {
        seed,
        scalars,
        pilots: pilots.into_boxed_slice(),
        overflow: overflow.into_boxed_slice(),
        remap,
    }))
}

fn find_bucket_pilot(
    keys_h2: &[u64],
    num_slots: u32,
    max_pilot: u32,
    occupied: &mut [u64],
    placed_slots: &mut Vec<usize>,
) -> Option<u32> {
    for pilot in 0..=max_pilot {
        placed_slots.clear();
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
            placed_slots.push(slot);
        }
        if ok {
            return Some(pilot);
        }
        for &slot in placed_slots.iter() {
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
