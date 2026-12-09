//! Finite formal model for `[MPHF-EXACT]`: 2-level pilot-seed `MphfIndex`
//! bijection onto `0..n` paired with exact stored-key verification
//! (`FrozenMphfSet` / `FrozenMphfMap`) matching `HashSet` / `HashMap` with
//! `0` false positives and deterministic duplicate-key rejection.

use core::hash::{Hash, Hasher};
use std::collections::{HashMap, HashSet};

use frost_core::read::{LookupRef, MapTypes, SetContains, ValueRef};
use frost_test_support::exotic_workloads::random_u64_1k;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MphfBuildError {
    DuplicateKey,
    RetryExhausted,
}

#[derive(Clone, Copy)]
struct MphfBehavior {
    verify_stored_key: bool,
    enforce_slot_disjointness: bool,
    reject_duplicates: bool,
}

const REFERENCE_MPHF: MphfBehavior = MphfBehavior {
    verify_stored_key: true,
    enforce_slot_disjointness: true,
    reject_duplicates: true,
};

#[derive(Default)]
struct SplitMixHasher {
    state: u64,
}

impl Hasher for SplitMixHasher {
    fn finish(&self) -> u64 {
        let mut z = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.state = self
                .state
                .rotate_left(13)
                .wrapping_mul(0x517C_C1B7_2722_0A95)
                ^ u64::from(b);
        }
    }
}

fn keyed_digest<K: Hash + ?Sized>(key: &K, seed: u64) -> u64 {
    let mut h = SplitMixHasher { state: seed };
    key.hash(&mut h);
    h.finish()
}

/// 2-level pilot-seed CHD/PtrHash-style minimal perfect hash index mapping `n`
/// distinct keys bijectively onto `0..n`.
#[derive(Clone, Debug)]
struct MphfIndexModel {
    len: usize,
    seed: u64,
    pilots: Vec<u32>,
}

impl MphfIndexModel {
    fn try_build<K: Hash + Eq>(keys: &[K], behavior: MphfBehavior) -> Result<Self, MphfBuildError> {
        let n = keys.len();
        if behavior.reject_duplicates {
            let mut seen = HashSet::with_capacity(n);
            for k in keys {
                if !seen.insert(k) {
                    return Err(MphfBuildError::DuplicateKey);
                }
            }
        }
        if n == 0 {
            return Ok(Self {
                len: 0,
                seed: 0,
                pilots: Vec::new(),
            });
        }
        let num_buckets = n.div_ceil(2).max(1);
        let key_count_u64 = u64::try_from(n).expect("fits u64");
        let bucket_count_u64 = u64::try_from(num_buckets).expect("fits u64");

        'retry: for attempt in 0_u64..32 {
            let seed = 0x4D50_4846_0000_0001_u64.wrapping_add(attempt.wrapping_mul(0x9E37_79B9));
            let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); num_buckets];
            for (idx, key) in keys.iter().enumerate() {
                let b = usize::try_from(keyed_digest(key, seed) % bucket_count_u64)
                    .expect("fits usize");
                buckets[b].push(idx);
            }
            let mut order: Vec<usize> = (0..num_buckets).collect();
            order.sort_by_key(|&b| core::cmp::Reverse(buckets[b].len()));

            let mut occupied = vec![false; n];
            let mut pilots = vec![0_u32; num_buckets];
            let mut candidate_slots = Vec::new();

            for b in order {
                if buckets[b].is_empty() {
                    continue;
                }
                let mut placed = false;
                for pilot in 0_u32..4_096 {
                    candidate_slots.clear();
                    let pilot_mix = seed ^ (u64::from(pilot).wrapping_mul(0xD6E8_FEB8_6659_FD93));
                    let mut ok = true;
                    for &key_idx in &buckets[b] {
                        let slot = usize::try_from(
                            keyed_digest(&keys[key_idx], pilot_mix) % key_count_u64,
                        )
                        .expect("fits usize");
                        if behavior.enforce_slot_disjointness
                            && (occupied[slot] || candidate_slots.contains(&slot))
                        {
                            ok = false;
                            break;
                        }
                        candidate_slots.push(slot);
                    }
                    if ok {
                        for &s in &candidate_slots {
                            occupied[s] = true;
                        }
                        pilots[b] = pilot;
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    continue 'retry;
                }
            }
            return Ok(Self {
                len: n,
                seed,
                pilots,
            });
        }
        Err(MphfBuildError::RetryExhausted)
    }

    fn slot<Q: Hash + ?Sized>(&self, query: &Q) -> Option<usize> {
        if self.len == 0 {
            return None;
        }
        let bucket_count_u64 = u64::try_from(self.pilots.len()).expect("fits u64");
        let key_count_u64 = u64::try_from(self.len).expect("fits u64");
        let b =
            usize::try_from(keyed_digest(query, self.seed) % bucket_count_u64).expect("fits usize");
        let pilot = self.pilots[b];
        let pilot_mix = self.seed ^ (u64::from(pilot).wrapping_mul(0xD6E8_FEB8_6659_FD93));
        Some(usize::try_from(keyed_digest(query, pilot_mix) % key_count_u64).expect("fits usize"))
    }
}

/// Exact MPHF map model storing `(key, value)` ordered by `MphfIndexModel` slot.
struct MphfMapModel<K, V> {
    index: MphfIndexModel,
    keys: Vec<Option<K>>,
    values: Vec<Option<V>>,
    behavior: MphfBehavior,
}

impl<K: Hash + Eq + Clone, V: Clone> MphfMapModel<K, V> {
    fn try_from_unique(
        entries: Vec<(K, V)>,
        behavior: MphfBehavior,
    ) -> Result<Self, MphfBuildError> {
        let raw_keys: Vec<K> = entries.iter().map(|(k, _)| k.clone()).collect();
        let index = MphfIndexModel::try_build(&raw_keys, behavior)?;
        let n = entries.len();
        let mut keys = vec![None; n];
        let mut values = vec![None; n];
        for (k, v) in entries {
            let slot = index.slot(&k).expect("non-empty when entries non-empty");
            keys[slot] = Some(k);
            values[slot] = Some(v);
        }
        Ok(Self {
            index,
            keys,
            values,
            behavior,
        })
    }

    fn is_bijection_over(&self, build_keys: &[K]) -> bool {
        let mut seen_slots = vec![false; build_keys.len()];
        for k in build_keys {
            let Some(slot) = self.index.slot(k) else {
                return false;
            };
            if slot >= build_keys.len() || seen_slots[slot] {
                return false;
            }
            seen_slots[slot] = true;
        }
        seen_slots.into_iter().all(|hit| hit)
    }
}

impl<K, V> MapTypes for MphfMapModel<K, V> {
    type Key = K;
    type Value = V;
}

impl<K: Hash + Eq> SetContains<K> for MphfMapModel<K, ()> {
    fn contains(&self, query: &K) -> bool {
        self.get_key_value(query).is_some()
    }
}

impl<K: Hash + Eq, V> ValueRef<K> for MphfMapModel<K, V> {
    type Value = V;

    fn get_ref(&self, query: &K) -> Option<&Self::Value> {
        self.get_key_value(query).map(|(_, v)| v)
    }
}

impl<K: Hash + Eq, V> LookupRef<K> for MphfMapModel<K, V> {
    fn get_key_value(&self, query: &K) -> Option<(&Self::Key, &Self::Value)> {
        let slot = self.index.slot(query)?;
        let stored_key = self.keys[slot].as_ref()?;
        let stored_val = self.values[slot].as_ref()?;
        if self.behavior.verify_stored_key && stored_key != query {
            return None;
        }
        Some((stored_key, stored_val))
    }
}

/// Synthetic key with coarse 2-bit hash collisions to force multi-key MPHF buckets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CollidingKey(u8);

impl Hash for CollidingKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.0 & 0x03).hash(state);
        self.0.hash(state);
    }
}

fn mphf_exact_law(behavior: MphfBehavior) -> bool {
    // 1. Duplicate input keys MUST be rejected deterministically by `try_from_unique`.
    let dup_entries = vec![(CollidingKey(3), 10_u16), (CollidingKey(3), 20_u16)];
    if MphfMapModel::try_from_unique(dup_entries, behavior).err()
        != Some(MphfBuildError::DuplicateKey)
    {
        return false;
    }

    // 2. Exhaustive over all 64 subsets of 6 colliding keys, probed over 0..12 (6 members + 6 non-members).
    for mask in 0_u32..(1 << 6) {
        let mut entries = Vec::new();
        let mut set_entries = Vec::new();
        let mut std_map = HashMap::new();
        let mut std_set = HashSet::new();
        for k in 0_u8..6 {
            if mask & (1 << k) != 0 {
                let key = CollidingKey(k);
                let val = u16::from(k) * 13 + 7;
                entries.push((key, val));
                set_entries.push((key, ()));
                std_map.insert(key, val);
                std_set.insert(key);
            }
        }
        let build_keys: Vec<CollidingKey> = entries.iter().map(|(k, _)| *k).collect();
        let Ok(mphf_map) = MphfMapModel::try_from_unique(entries, behavior) else {
            return false;
        };
        let Ok(mphf_set) = MphfMapModel::try_from_unique(set_entries, behavior) else {
            return false;
        };
        if !mphf_map.is_bijection_over(&build_keys) {
            return false;
        }
        for q_raw in 0_u8..12 {
            let q = CollidingKey(q_raw);
            if mphf_set.contains(&q) != std_set.contains(&q)
                || mphf_map.get_ref(&q) != std_map.get(&q)
                || mphf_map.get_key_value(&q) != std_map.get_key_value(&q)
            {
                return false;
            }
        }
    }

    // 3. `random_u64_1k` (`1,000` distinct keys + `10,000` disjoint absent queries -> 0 false positives!).
    let corpus = random_u64_1k();
    let entries_1k: Vec<(u64, u32)> = corpus
        .keys
        .iter()
        .enumerate()
        .map(|(i, &k)| (k, u32::try_from(i + 1).expect("u32")))
        .collect();
    let Ok(mphf_1k) = MphfMapModel::try_from_unique(entries_1k, behavior) else {
        return false;
    };
    if !mphf_1k.is_bijection_over(&corpus.keys) {
        return false;
    }
    for (i, &k) in corpus.keys.iter().enumerate() {
        let expected = u32::try_from(i + 1).expect("u32");
        if mphf_1k.get_ref(&k) != Some(&expected) {
            return false;
        }
    }
    for &absent in &corpus.absent_queries {
        if mphf_1k.get_ref(&absent).is_some() {
            return false;
        }
    }
    true
}

#[test]
fn mphf_bijection_and_key_verification_match_exact_hash_collections() {
    assert!(mphf_exact_law(REFERENCE_MPHF));

    // Mutant 1: omitting stored-key verification (keyless `StaticFunction` behavior) produces false positives!
    assert!(!mphf_exact_law(MphfBehavior {
        verify_stored_key: false,
        ..REFERENCE_MPHF
    }));
    // Mutant 2: colliding slot assignment breaks `0..n` bijection and overwrites stored entries!
    assert!(!mphf_exact_law(MphfBehavior {
        enforce_slot_disjointness: false,
        ..REFERENCE_MPHF
    }));
    // Mutant 3: failing to reject duplicate input keys!
    assert!(!mphf_exact_law(MphfBehavior {
        reject_duplicates: false,
        ..REFERENCE_MPHF
    }));
}
