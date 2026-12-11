//! Parameterized contract conformance, boundary, structural-sharing, and
//! multi-version branching oracle suite for `frost-integer::persistent`
//! (`PersistentIntSet<K>`, `PersistentIntSetLimits`, `PersistentIntSetError`,
//! and the optional `int-set` conversion bridge).
#![cfg(feature = "persistent-int-set")]
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::error::Error as _;
use std::hash::{Hash, Hasher};

use frost_core::SnapshotValue;
use frost_core::read::{Cardinality, SetContains, ValueElements};
use frost_domain::{Domain, WordCodec};
use frost_integer::persistent::{
    DEFAULT_MAX_CHUNKS, DEFAULT_MAX_PAYLOAD_BYTES, PersistentIntSet, PersistentIntSetError,
    PersistentIntSetLimits,
};
use frost_test_support::contracts::ContractScope;
use frost_test_support::{
    assert_frost_iter, assert_frost_read, assert_frost_set_laws, assert_frost_value,
};

/// Records the exact sequence of `Hasher` write events to verify canonical
/// shape-independent hashing (`[persistent-integer-storage §6]`).
#[derive(Default)]
struct RecordingHasher {
    events: Vec<(u8, Vec<u8>)>,
}

impl Hasher for RecordingHasher {
    fn finish(&self) -> u64 {
        0
    }
    fn write(&mut self, bytes: &[u8]) {
        self.events.push((0, bytes.to_vec()));
    }
    fn write_u8(&mut self, i: u8) {
        self.events.push((1, i.to_le_bytes().to_vec()));
    }
    fn write_u64(&mut self, i: u64) {
        self.events.push((2, i.to_le_bytes().to_vec()));
    }
    fn write_usize(&mut self, i: usize) {
        self.events.push((3, i.to_le_bytes().to_vec()));
    }
}

fn hash_events<T: Hash>(value: &T) -> Vec<(u8, Vec<u8>)> {
    let mut h = RecordingHasher::default();
    value.hash(&mut h);
    h.events
}

fn require_snapshot<T: SnapshotValue>() {}

const fn chunk_key(chunk: u64, low: u16) -> u64 {
    (chunk << 16) | (low as u64)
}

/// Deterministic `splitmix64` generator for multi-version branching tests.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound).expect("bound")).expect("usize")
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn persistent_int_read_iter_value_and_signed_unsigned_extremes() {
    let scope = ContractScope::new("PersistentIntSet", "persistent-int-set");
    require_snapshot::<PersistentIntSet<u32>>();
    require_snapshot::<PersistentIntSet<u64>>();
    require_snapshot::<PersistentIntSet<i64>>();

    let lim = PersistentIntSetLimits::default();
    assert_eq!(lim.max_chunks(), DEFAULT_MAX_CHUNKS);
    assert_eq!(lim.max_payload_bytes(), DEFAULT_MAX_PAYLOAD_BYTES);

    // Parameterized read contract (`R`) across 0/1/2/3/17 + u64 extremes + duplicates.
    let fixtures: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton_zero", vec![0]),
        ("singleton_max", vec![u64::MAX]),
        ("pair_extremes", vec![u64::MAX, u64::MIN]),
        ("triple_dups", vec![10, 5, 10, 20]),
        ("descending", vec![500, 400, 300, 200, 100]),
        ("n17", (0_u64..17).map(|i| i * 7 + 3).collect()),
    ];
    assert_frost_read!(
        scope: scope.clone(),
        fixtures: &fixtures,
        build: |xs: &Vec<u64>| PersistentIntSet::try_from_iter(xs.iter().copied(), lim).expect("set"),
        oracle: |xs: &Vec<u64>| xs.iter().copied().collect::<BTreeSet<_>>().into_iter().collect(),
        len: |s: &PersistentIntSet<u64>| usize::try_from(s.cardinality()).expect("small"),
        trait_len: |s: &PersistentIntSet<u64>| {
            usize::try_from(<PersistentIntSet<u64> as Cardinality>::cardinality(s)).expect("small")
        },
        is_empty: PersistentIntSet::is_empty,
        trait_is_empty: |s: &PersistentIntSet<u64>| {
            <PersistentIntSet<u64> as Cardinality>::cardinality(s) == 0
        },
        observe: |s: &PersistentIntSet<u64>| {
            let a: Vec<u64> = s.iter().collect();
            let b: Vec<u64> = s.into_iter().collect();
            let c: Vec<u64> = <PersistentIntSet<u64> as ValueElements>::values(s).collect();
            assert_eq!(a, b);
            assert_eq!(a, c);
            assert_eq!(s.try_len(), Some(a.len()));
            for &x in &a {
                assert!(s.contains(&x));
                assert!(<PersistentIntSet<u64> as SetContains<u64>>::contains(s, &x));
            }
            a
        },
        normalize: |v| v,
    );

    // Parameterized iterator contract (`I`): fusion, size_hint, count, clone, fold.
    let iter_set =
        PersistentIntSet::try_from_iter([0_u64, 1, 65_535, 65_536, 131_072, u64::MAX], lim)
            .unwrap();
    let expected_iter = vec![0_u64, 1, 65_535, 65_536, 131_072, u64::MAX];
    assert_frost_iter!(
        scope: scope.clone(),
        step: "persistent_iter",
        model: &expected_iter,
        make_iter: || iter_set.iter(),
        flags: [fused],
    );
    assert_frost_iter!(
        scope: scope.clone(),
        step: "persistent_encoded_values",
        model: &expected_iter,
        make_iter: || iter_set.encoded_values(),
        flags: [fused],
    );
    assert_eq!(iter_set.iter().count(), expected_iter.len());
    assert_eq!(iter_set.encoded_values().count(), expected_iter.len());
    let mut partial_enc = iter_set.encoded_values();
    assert_eq!(partial_enc.next(), Some(0));
    assert_eq!(partial_enc.size_hint(), (5, Some(5)));
    let rest_enc = partial_enc.fold(Vec::new(), |mut out, w| {
        out.push(w);
        out
    });
    assert_eq!(rest_enc, expected_iter[1..]);

    // Signed and narrow integer extremes (`u8`, `i8`, `u32`, `i64`).
    let u8_set = PersistentIntSet::try_from_iter([u8::MAX, 0_u8, 1, 127, 128], lim).expect("u8");
    assert_eq!(u8_set.bounds(), Some((0, 255)));
    assert_eq!(u8_set.iter().collect::<Vec<_>>(), vec![0, 1, 127, 128, 255]);

    let i8_set = PersistentIntSet::try_from_iter([i8::MAX, 0_i8, i8::MIN, -1, 1], lim).expect("i8");
    assert_eq!(i8_set.bounds(), Some((i8::MIN, i8::MAX)));
    assert_eq!(i8_set.iter().collect::<Vec<_>>(), vec![-128, -1, 0, 1, 127]);

    let u32_set =
        PersistentIntSet::try_from_encoded([u32::MAX, 0_u32, 65_535, 65_536], lim).expect("u32");
    assert_eq!(u32_set.bounds(), Some((0, u32::MAX)));
    assert_eq!(
        u32_set.iter().collect::<Vec<_>>(),
        vec![0, 65_535, 65_536, u32::MAX]
    );

    let i64_set =
        PersistentIntSet::try_from_iter([i64::MAX, i64::MIN, -1, 0, 1], lim).expect("i64");
    assert_eq!(i64_set.bounds(), Some((i64::MIN, i64::MAX)));
    assert_eq!(
        i64_set.iter().collect::<Vec<_>>(),
        vec![i64::MIN, -1, 0, 1, i64::MAX]
    );

    // Value laws (`Eq`, `Hash`, `Ord`, `Clone`, `Debug`) and exact Hasher event
    // stream identity across distinct tree shapes, histories, and limits.
    let keys: Vec<u64> = (0_u64..80).map(|c| (c << 16) | (c % 17)).collect();
    let from_bulk = PersistentIntSet::try_from_iter(keys.iter().copied(), lim).unwrap();
    let mut from_seq = PersistentIntSet::with_limits(PersistentIntSetLimits::unbounded());
    for &k in keys.iter().rev() {
        from_seq = from_seq.try_with_inserted(k).unwrap();
    }
    // Insert extras and remove them to produce a third distinct split/merge tree shape.
    let mut from_edit = from_bulk.clone();
    for extra in 80_u64..130 {
        from_edit = from_edit.try_with_inserted((extra << 16) | 3).unwrap();
    }
    for extra in 80_u64..130 {
        from_edit = from_edit.try_with_removed(&((extra << 16) | 3)).unwrap();
    }
    let different = from_bulk.try_with_inserted((999_u64 << 16) | 1).unwrap();
    assert!(!from_bulk.shares_root_with(&from_seq));
    assert_eq!(hash_events(&from_bulk), hash_events(&from_seq));
    assert_eq!(hash_events(&from_bulk), hash_events(&from_edit));

    // Also verify contiguous single-run hash events vs empty and non-contiguous.
    let empty_a = PersistentIntSet::<u64>::default();
    let empty_b = PersistentIntSet::<u64>::with_limits(PersistentIntSetLimits::new(0, 0));
    assert_eq!(hash_events(&empty_a), hash_events(&empty_b));
    assert_eq!(empty_a.bounds(), None);
    assert_eq!(empty_a.stats().tree_height, 0);

    let run_a = PersistentIntSet::try_from_iter(100_u64..200, lim).unwrap();
    let mut run_b = PersistentIntSet::new();
    for x in (100_u64..200).rev() {
        run_b = run_b.try_with_inserted(x).unwrap();
    }
    assert_eq!(hash_events(&run_a), hash_events(&run_b));

    let ord_less = PersistentIntSet::try_from_iter([0_u64], lim).unwrap();
    let ord_more = PersistentIntSet::try_from_iter([u64::MAX], lim).unwrap();
    assert_frost_value!(
        scope: scope.clone(),
        a: &from_bulk,
        equal: &from_seq,
        different: &different,
        ascending: &[empty_a.clone(), ord_less, from_bulk.clone(), ord_more],
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: scope.clone(),
        original: &from_bulk,
        observe: |s: &PersistentIntSet<u64>| s.iter().collect::<Vec<_>>(),
        mutate_clone: None::<fn(&mut PersistentIntSet<u64>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_a),
        nonempty: &from_bulk,
        check_debug: |is_empty, compact, _pretty| {
            if is_empty {
                assert_eq!(compact, "{}");
            } else {
                assert!(compact.starts_with('{') && compact.ends_with('}'));
            }
        },
        flags: [debug],
    );
    // Strict lexicographical Ord across tricky chunk-boundary lengths (`[1, 65536] > [1, 2]`).
    let ord_chain = [
        PersistentIntSet::try_from_iter(Vec::<u64>::new(), lim).unwrap(),
        PersistentIntSet::try_from_iter([1_u64], lim).unwrap(),
        PersistentIntSet::try_from_iter([1_u64, 2], lim).unwrap(),
        PersistentIntSet::try_from_iter([1_u64, 65_536], lim).unwrap(),
        PersistentIntSet::try_from_iter([2_u64], lim).unwrap(),
    ];
    for i in 0..ord_chain.len() {
        assert_eq!(ord_chain[i].cmp(&ord_chain[i]), std::cmp::Ordering::Equal);
        for j in (i + 1)..ord_chain.len() {
            assert!(
                ord_chain[i] < ord_chain[j],
                "ord_chain[{i}] < ord_chain[{j}]"
            );
            assert!(
                ord_chain[j] > ord_chain[i],
                "ord_chain[{j}] > ord_chain[{i}]"
            );
        }
    }
    assert_eq!(from_bulk.cmp(&from_seq), std::cmp::Ordering::Equal);
}

#[test]
#[allow(clippy::too_many_lines)]
fn persistent_int_container_boundaries_0_to_65536() {
    let lim = PersistentIntSetLimits::unbounded();

    // Verify exact boundary cardinalities and logical payload bytes:
    // 0 -> 0B, 1 -> 2B, 2 -> 4B, 3 -> 6B, 4095 -> 8190B, 4096 -> 8192B (Array),
    // 4097 -> 8192B (Bitmap), 65535 -> 8192B (Bitmap), 65536 -> 0B (Full).
    let expected_bytes: [(u32, u128); 9] = [
        (0, 0),
        (1, 2),
        (2, 4),
        (3, 6),
        (4_095, 8_190),
        (4_096, 8_192),
        (4_097, 8_192),
        (65_535, 8_192),
        (65_536, 0),
    ];
    for (n, bytes) in expected_bytes {
        let set = PersistentIntSet::try_from_iter(0_u32..n, lim).unwrap();
        assert_eq!(set.cardinality(), u64::from(n), "n={n}");
        assert_eq!(set.payload_bytes(), bytes, "payload_bytes at n={n}");
        assert_eq!(set.chunk_count(), u64::from(n > 0), "chunk_count at n={n}");
        assert_eq!(set.is_empty(), n == 0);
        if n > 0 {
            assert_eq!(set.bounds(), Some((0, n - 1)));
            assert!(set.contains(&0));
            assert!(set.contains(&(n - 1)));
            assert!(!set.contains(&n));
        }
    }

    // Point transition 4095 -> 4096 -> 4097 (Array -> Bitmap) -> 4096 (Bitmap -> Array).
    let s4095 = PersistentIntSet::try_from_iter(0_u32..4_095, lim).unwrap();
    let s4096 = s4095.try_with_inserted(4_095).unwrap();
    let s4097 = s4096.try_with_inserted(4_096).unwrap();
    let back_4096 = s4097.try_with_removed(&4_096).unwrap();
    assert_eq!(s4095.cardinality(), 4_095);
    assert_eq!(s4096.cardinality(), 4_096);
    assert_eq!(s4097.cardinality(), 4_097);
    assert_eq!(back_4096, s4096);
    assert_eq!(hash_events(&back_4096), hash_events(&s4096));

    // Point transition 65535 -> 65536 (Bitmap -> Full, 8192B -> 0B) -> 65535 (Full -> Bitmap, 0B -> 8192B).
    let s65535 = PersistentIntSet::try_from_iter(0_u32..65_535, lim).unwrap();
    let s65536 = s65535.try_with_inserted(65_535).unwrap();
    assert_eq!(s65535.payload_bytes(), 8_192);
    assert_eq!(s65536.payload_bytes(), 0);
    assert_eq!(s65536.cardinality(), 65_536);
    assert_eq!(s65536.bounds(), Some((0, 65_535)));
    let demoted_from_full = s65536.try_with_removed(&32_768).unwrap();
    assert_eq!(demoted_from_full.cardinality(), 65_535);
    assert_eq!(demoted_from_full.payload_bytes(), 8_192);
    assert!(!demoted_from_full.contains(&32_768));
    assert!(s65536.contains(&32_768));

    // Tight payload limit rejects demoting a Full chunk (0B -> 8192B) transactionally!
    let full_tight = s65536
        .with_rechecked_limits(PersistentIntSetLimits::new(1, 4_096))
        .unwrap();
    let err = full_tight.try_with_removed(&0).unwrap_err();
    assert_eq!(
        err,
        PersistentIntSetError::PayloadLimit {
            required_bytes: 8_192,
            max_bytes: 4_096,
        }
    );
    assert_eq!(full_tight.cardinality(), 65_536);

    // Cross-chunk boundary (`65535, 65536, 65537`) and top-of-u64 full chunk (`u64::MAX - 65535..=u64::MAX`).
    let cross = PersistentIntSet::try_from_iter([65_535_u64, 65_536, 65_537], lim).unwrap();
    assert_eq!(cross.chunk_count(), 2);
    assert_eq!(
        cross.iter().collect::<Vec<_>>(),
        vec![65_535, 65_536, 65_537]
    );

    let top_start = u64::MAX - 65_535;
    let mut mixed_members: Vec<u64> = vec![0, 5, 65_535]; // chunk 0: Array
    mixed_members.extend((0_u64..4_097).map(|l| (1_u64 << 16) | l)); // chunk 1: Bitmap
    mixed_members.extend(top_start..=u64::MAX); // top chunk: Full
    let mixed = PersistentIntSet::try_from_iter(mixed_members.iter().copied(), lim).unwrap();
    assert_eq!(mixed.chunk_count(), 3);
    assert_eq!(mixed.cardinality(), mixed_members.len() as u64);
    assert_eq!(mixed.bounds(), Some((0, u64::MAX)));
    assert_eq!(mixed.payload_bytes(), 6 + 8_192);

    // Partial next + fold across Array, Bitmap, and Full boundaries!
    for consumed in [0_usize, 1, 3, 4, 70, 4_100, 4_101, 69_635] {
        let mut it = mixed.iter();
        for _ in 0..consumed {
            assert!(it.next().is_some());
        }
        assert_eq!(it.clone().count(), mixed_members.len() - consumed);
        let folded = it.fold(Vec::new(), |mut out, x| {
            out.push(x);
            out
        });
        assert_eq!(folded, mixed_members[consumed..]);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn persistent_int_set_algebra_laws_and_multilevel_btree_oracle() {
    let scope = ContractScope::new("PersistentIntSet", "persistent-int-set");
    let lim = PersistentIntSetLimits::unbounded();

    // Exhaustive Boolean set laws via `assert_frost_set_laws!`.
    assert_frost_set_laws!(
        scope: scope,
        universe: &[0_u64, 1, 2, 3],
        build: |xs: &[u64]| PersistentIntSet::try_from_iter(xs.iter().copied(), lim).expect("set"),
        project: |s: &PersistentIntSet<u64>| s.iter().collect::<Vec<_>>(),
        union: |a: &PersistentIntSet<u64>, b: &PersistentIntSet<u64>| a.try_union(b).expect("union"),
        intersection: |a: &PersistentIntSet<u64>, b: &PersistentIntSet<u64>| {
            a.try_intersection(b).expect("intersection")
        },
        difference: |a: &PersistentIntSet<u64>, b: &PersistentIntSet<u64>| {
            a.try_difference(b).expect("difference")
        },
        symmetric_difference: |a: &PersistentIntSet<u64>, b: &PersistentIntSet<u64>| {
            a.try_symmetric_difference(b).expect("sym_diff")
        },
        union_count: |a: &PersistentIntSet<u64>, b: &PersistentIntSet<u64>| {
            usize::try_from(a.try_union_len(b).expect("union_len")).expect("usize")
        },
        intersection_count: |a: &PersistentIntSet<u64>, b: &PersistentIntSet<u64>| {
            usize::try_from(a.intersection_len(b)).expect("usize")
        },
        difference_count: |a: &PersistentIntSet<u64>, b: &PersistentIntSet<u64>| {
            usize::try_from(a.difference_len(b)).expect("usize")
        },
        symmetric_difference_count: |a: &PersistentIntSet<u64>, b: &PersistentIntSet<u64>| {
            usize::try_from(a.try_symmetric_difference_len(b).expect("sym_len")).expect("usize")
        },
        is_subset: PersistentIntSet::is_subset,
        is_superset: PersistentIntSet::is_superset,
        is_disjoint: PersistentIntSet::is_disjoint,
    );

    // Multi-level tree algebra across height 1, height 2, and height 3 trees:
    // disjoint, gap-falling, partial overlap, 1-to-many overlap, and self-ops.
    let left_tall_keys: Vec<u64> = (0_u64..1_400)
        .filter(|c| c % 5 != 2)
        .map(|c| chunk_key(c, (c % 31) as u16))
        .collect();
    let right_tall_keys: Vec<u64> = (200_u64..1_950)
        .filter(|c| c % 3 != 1)
        .map(|c| chunk_key(c, (c % 29) as u16))
        .collect();
    let small_mid_keys: Vec<u64> = [
        chunk_key(2, 9), // falls in a gap of tall_a
        chunk_key(500, 500 % 31),
        chunk_key(501, 77),
    ]
    .to_vec();
    let small_wide_keys: Vec<u64> = (0_u64..10).map(|i| chunk_key(i * 120 + 7, 3)).collect();
    let disjoint_right_keys: Vec<u64> = (5_000_u64..5_080).map(|c| chunk_key(c, 1)).collect();
    let empty_keys: Vec<u64> = Vec::new();

    let sets: Vec<(&str, PersistentIntSet<u64>, BTreeSet<u64>)> = [
        ("empty", empty_keys),
        ("tall_a", left_tall_keys),
        ("tall_b", right_tall_keys),
        ("small_mid", small_mid_keys),
        ("small_wide", small_wide_keys),
        ("disjoint_right", disjoint_right_keys),
    ]
    .into_iter()
    .map(|(name, ks)| {
        let s = PersistentIntSet::try_from_iter(ks.iter().copied(), lim).unwrap();
        let o: BTreeSet<u64> = ks.into_iter().collect();
        (name, s, o)
    })
    .collect();

    assert_eq!(sets[1].1.tree_height(), 3);
    assert_eq!(sets[2].1.tree_height(), 3);
    assert_eq!(sets[3].1.tree_height(), 1);
    assert_eq!(sets[5].1.tree_height(), 2);

    for (na, sa, oa) in &sets {
        for (nb, sb, ob) in &sets {
            let u = sa.try_union(sb).unwrap();
            let i = sa.try_intersection(sb).unwrap();
            let d = sa.try_difference(sb).unwrap();
            let x = sa.try_symmetric_difference(sb).unwrap();

            let exp_u: Vec<u64> = oa.union(ob).copied().collect();
            let exp_i: Vec<u64> = oa.intersection(ob).copied().collect();
            let exp_d: Vec<u64> = oa.difference(ob).copied().collect();
            let exp_x: Vec<u64> = oa.symmetric_difference(ob).copied().collect();

            assert_eq!(u.iter().collect::<Vec<_>>(), exp_u, "union({na},{nb})");
            assert_eq!(i.iter().collect::<Vec<_>>(), exp_i, "inter({na},{nb})");
            assert_eq!(d.iter().collect::<Vec<_>>(), exp_d, "diff({na},{nb})");
            assert_eq!(x.iter().collect::<Vec<_>>(), exp_x, "xor({na},{nb})");

            assert_eq!(sa.intersection_len(sb), exp_i.len() as u64);
            assert_eq!(sa.union_len_wide(sb), exp_u.len() as u128);
            assert_eq!(sa.difference_len(sb), exp_d.len() as u64);
            assert_eq!(sa.symmetric_difference_len_wide(sb), exp_x.len() as u128);
            assert_eq!(sa.is_subset(sb), oa.is_subset(ob));
            assert_eq!(sa.is_superset(sb), oa.is_superset(ob));
            assert_eq!(sa.is_disjoint(sb), oa.is_disjoint(ob));
        }
    }

    // Verify whole-subtree sharing on disjoint union (`tall_a ∪ disjoint_right`)
    // and symmetric/asymmetric/empty/disjoint diagnostic counts.
    let joined = sets[1].1.try_union(&sets[5].1).unwrap();
    assert_eq!(joined.shared_chunks(&sets[1].1), sets[1].1.chunk_count());
    assert_eq!(joined.shared_chunks(&sets[5].1), sets[5].1.chunk_count());
    assert!(joined.shared_nodes(&sets[1].1) >= 20);
    assert!(joined.shared_nodes(&sets[5].1) >= 1);
    assert_eq!(
        sets[5].1.shared_nodes(&joined),
        joined.shared_nodes(&sets[5].1)
    );
    assert_eq!(sets[0].1.shared_chunks(&sets[1].1), 0);
    assert_eq!(sets[0].1.shared_nodes(&sets[1].1), 0);
    assert_eq!(sets[1].1.shared_chunks(&sets[5].1), 0);
    assert_eq!(sets[1].1.shared_nodes(&sets[5].1), 0);

    // Trigger internal-level borrow-from-left by packing 1,536 chunks (height-3 root
    // with left internal = 32 leaves, right internal = 16 leaves) and deleting from the right.
    let mut iborrow =
        PersistentIntSet::try_from_iter((0_u64..1_536).map(|c| (c << 16) | 1), lim).unwrap();
    assert_eq!(iborrow.tree_height(), 3);
    for c in (1_500_u64..1_536).rev() {
        iborrow = iborrow.try_with_removed(&((c << 16) | 1)).unwrap();
    }
    assert_eq!(iborrow.cardinality(), 1_500);

    // Self-ops share exact root on union/intersection and return empty on diff/xor.
    let self_u = sets[1].1.try_union(&sets[1].1).unwrap();
    let self_i = sets[1].1.try_intersection(&sets[1].1).unwrap();
    let self_d = sets[1].1.try_difference(&sets[1].1).unwrap();
    let self_x = sets[1].1.try_symmetric_difference(&sets[1].1).unwrap();
    assert!(self_u.shares_root_with(&sets[1].1));
    assert!(self_i.shares_root_with(&sets[1].1));
    assert!(self_d.is_empty());
    assert!(self_x.is_empty());
}

#[test]
#[allow(clippy::too_many_lines)]
fn persistent_int_snapshot_isolation_branching_history_and_sharing() {
    let lim = PersistentIntSetLimits::unbounded();

    // 1. Structural sharing proof on a 1,100-chunk height-3 base snapshot:
    //    single-key insert/remove copies ONLY the O(h) path and shares 1,099 chunks &
    //    almost all directory nodes!
    let base_keys: Vec<u64> = (0_u64..1_100).map(|c| chunk_key(c, 10)).collect();
    let base = PersistentIntSet::try_from_iter(base_keys.iter().copied(), lim).unwrap();
    assert_eq!(base.tree_height(), 3);
    assert_eq!(base.chunk_count(), 1_100);

    let cloned = base.clone();
    assert!(cloned.shares_root_with(&base));
    assert_eq!(cloned.shared_chunks(&base), 1_100);
    assert!(cloned.shared_nodes(&base) >= 35);

    let inserted = base.try_with_inserted(chunk_key(550, 20)).unwrap();
    assert!(!inserted.shares_root_with(&base));
    assert_eq!(inserted.shared_chunks(&base), 1_099);
    assert!(inserted.shared_nodes(&base) >= 30);
    assert!(!base.contains(&chunk_key(550, 20)));
    assert!(inserted.contains(&chunk_key(550, 20)));

    let removed = base.try_with_removed(&chunk_key(550, 10)).unwrap();
    assert_eq!(removed.chunk_count(), 1_099);
    assert_eq!(removed.shared_chunks(&base), 1_099);
    assert!(removed.shared_nodes(&base) >= 25);
    assert!(base.contains(&chunk_key(550, 10)));
    assert!(!removed.contains(&chunk_key(550, 10)));

    // No-op insert and no-op remove reuse exact root pointer.
    let noop_ins = base.try_with_inserted(chunk_key(550, 10)).unwrap();
    let noop_rem = base.try_with_removed(&chunk_key(550, 99)).unwrap();
    assert!(noop_ins.shares_root_with(&base));
    assert!(noop_rem.shares_root_with(&base));

    // Bulk insert/remove iterators preserve base and share untouched chunks.
    let bulk_ins = base
        .try_with_inserted_iter([chunk_key(5, 99), chunk_key(1_095, 99)])
        .unwrap();
    assert_eq!(bulk_ins.shared_chunks(&base), 1_098);
    assert_eq!(bulk_ins.cardinality(), 1_102);
    assert_eq!(base.cardinality(), 1_100);
    let noop_bulk_ins = base.try_with_inserted_iter(std::iter::empty()).unwrap();
    assert!(noop_bulk_ins.shares_root_with(&base));

    let del_keys = [chunk_key(5, 10), chunk_key(1_095, 10)];
    let bulk_rem = base.try_with_removed_iter(&del_keys).unwrap();
    assert_eq!(bulk_rem.shared_chunks(&base), 1_098);
    assert_eq!(bulk_rem.cardinality(), 1_098);
    assert_eq!(base.cardinality(), 1_100);
    let empty_rem = base.try_with_removed_iter(&[] as &[u64]).unwrap();
    assert!(empty_rem.shares_root_with(&base));

    // 2. Multi-version branching DAG oracle (`persistent-integer-storage §9`):
    //    Retain EVERY historical version and verify EVERY retained version against
    //    its independent `BTreeSet<u64>` oracle after EVERY derivation step.
    let mut rng = Rng(0xDEAD_BEEF_CAFE_BABE);
    let mut versions: Vec<(PersistentIntSet<u64>, BTreeSet<u64>)> = vec![
        (PersistentIntSet::with_limits(lim), BTreeSet::new()),
        (
            PersistentIntSet::try_from_iter((0_u64..80).map(|c| (c << 16) | (c % 5)), lim).unwrap(),
            (0_u64..80).map(|c| (c << 16) | (c % 5)).collect(),
        ),
    ];

    for step in 0..48 {
        let src = rng.below(versions.len());
        let (next_set, next_oracle) = match step % 6 {
            0 => {
                // Single-key persistent insert across 0..120 chunks.
                let k = ((rng.next() % 120) << 16) | (rng.next() % 16);
                let s = versions[src].0.try_with_inserted(k).unwrap();
                let mut o = versions[src].1.clone();
                o.insert(k);
                (s, o)
            }
            1 => {
                // Single-key persistent remove (present or absent).
                let k = if !versions[src].1.is_empty() && rng.next().is_multiple_of(2) {
                    let pick = rng.below(versions[src].1.len());
                    *versions[src].1.iter().nth(pick).unwrap()
                } else {
                    ((rng.next() % 120) << 16) | (rng.next() % 16)
                };
                let s = versions[src].0.try_with_removed(&k).unwrap();
                let mut o = versions[src].1.clone();
                o.remove(&k);
                (s, o)
            }
            2 => {
                // Bulk insert batch.
                let batch: Vec<u64> = (0..6)
                    .map(|_| ((rng.next() % 120) << 16) | (rng.next() % 16))
                    .collect();
                let s = versions[src]
                    .0
                    .try_with_inserted_iter(batch.iter().copied())
                    .unwrap();
                let mut o = versions[src].1.clone();
                o.extend(batch);
                (s, o)
            }
            3 => {
                // Bulk remove batch.
                let batch: Vec<u64> = (0..6)
                    .map(|_| ((rng.next() % 120) << 16) | (rng.next() % 16))
                    .collect();
                let s = versions[src].0.try_with_removed_iter(&batch).unwrap();
                let mut o = versions[src].1.clone();
                for k in &batch {
                    o.remove(k);
                }
                (s, o)
            }
            4 => {
                // Binary union or intersection with another retained snapshot.
                let rhs = rng.below(versions.len());
                if rng.next().is_multiple_of(2) {
                    let s = versions[src].0.try_union(&versions[rhs].0).unwrap();
                    let o = versions[src].1.union(&versions[rhs].1).copied().collect();
                    (s, o)
                } else {
                    let s = versions[src].0.try_intersection(&versions[rhs].0).unwrap();
                    let o = versions[src]
                        .1
                        .intersection(&versions[rhs].1)
                        .copied()
                        .collect();
                    (s, o)
                }
            }
            _ => {
                // Binary difference or symmetric difference with another retained snapshot.
                let rhs = rng.below(versions.len());
                if rng.next().is_multiple_of(2) {
                    let s = versions[src].0.try_difference(&versions[rhs].0).unwrap();
                    let o = versions[src]
                        .1
                        .difference(&versions[rhs].1)
                        .copied()
                        .collect();
                    (s, o)
                } else {
                    let s = versions[src]
                        .0
                        .try_symmetric_difference(&versions[rhs].0)
                        .unwrap();
                    let o = versions[src]
                        .1
                        .symmetric_difference(&versions[rhs].1)
                        .copied()
                        .collect();
                    (s, o)
                }
            }
        };
        versions.push((next_set, next_oracle));

        // Verify EVERY retained snapshot remains bit-for-bit equal to its oracle!
        for (v_idx, (vs, vo)) in versions.iter().enumerate() {
            assert_eq!(vs.cardinality(), vo.len() as u64, "step={step} v={v_idx}");
            assert_eq!(
                vs.bounds(),
                vo.first().copied().zip(vo.last().copied()),
                "bounds step={step} v={v_idx}"
            );
            assert!(
                vs.iter().eq(vo.iter().copied()),
                "iter mismatch step={step} v={v_idx}"
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct BadRoundTrip(u32);
impl Domain for BadRoundTrip {}
impl WordCodec for BadRoundTrip {
    type Word = u32;
    fn encode(&self) -> u32 {
        self.0
    }
    fn decode(word: &u32) -> Option<Self> {
        Some(Self(word.wrapping_add(1)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct RejectOdd(u32);
impl Domain for RejectOdd {}
impl WordCodec for RejectOdd {
    type Word = u32;
    fn encode(&self) -> u32 {
        self.0
    }
    fn decode(word: &u32) -> Option<Self> {
        if word.is_multiple_of(2) {
            Some(Self(*word))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct NonCanonicalEven(u32);
impl Domain for NonCanonicalEven {}
impl WordCodec for NonCanonicalEven {
    type Word = u32;
    fn encode(&self) -> u32 {
        self.0 & !1
    }
    fn decode(word: &u32) -> Option<Self> {
        Some(Self(word & !1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ReversedOrder(u32);
impl Domain for ReversedOrder {}
impl WordCodec for ReversedOrder {
    type Word = u32;
    fn encode(&self) -> u32 {
        u32::MAX - self.0
    }
    fn decode(word: &u32) -> Option<Self> {
        Some(Self(u32::MAX - *word))
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn persistent_int_limits_inheritance_transactional_errors_and_codecs() {
    let lim_a = PersistentIntSetLimits::new(10, 4096);
    let lim_b = PersistentIntSetLimits::new(4, 8192);
    let left_set = PersistentIntSet::try_from_iter([1_u64, 65_537, 131_073], lim_a).unwrap();
    let right_set = PersistentIntSet::try_from_iter([1_u64, 196_609], lim_b).unwrap();

    // Limit inheritance: min(a, b) for union/intersection/XOR; left limits for difference.
    let union_res = left_set.try_union(&right_set).unwrap();
    let inter_res = left_set.try_intersection(&right_set).unwrap();
    let xor_res = left_set.try_symmetric_difference(&right_set).unwrap();
    let diff_res = left_set.try_difference(&right_set).unwrap();
    assert_eq!(union_res.limits(), PersistentIntSetLimits::new(4, 4096));
    assert_eq!(inter_res.limits(), PersistentIntSetLimits::new(4, 4096));
    assert_eq!(xor_res.limits(), PersistentIntSetLimits::new(4, 4096));
    assert_eq!(diff_res.limits(), lim_a);

    // Explicit `*_with_limits` overrides and transactional error checks on tight limits,
    // including self-ops, no-ops, and empty-operand shortcuts!
    let tight_chunks = PersistentIntSetLimits::new(2, 4096);
    let tight_bytes = PersistentIntSetLimits::new(10, 4);
    assert_eq!(
        left_set.with_rechecked_limits(tight_chunks).unwrap_err(),
        PersistentIntSetError::ChunkLimit {
            required: 3,
            max: 2
        }
    );
    assert_eq!(
        left_set.with_rechecked_limits(tight_bytes).unwrap_err(),
        PersistentIntSetError::PayloadLimit {
            required_bytes: 6,
            max_bytes: 4
        }
    );
    // No-op insert / remove still enforces tight result limits.
    assert!(matches!(
        left_set.try_with_inserted_with_limits(1, tight_chunks),
        Err(PersistentIntSetError::ChunkLimit {
            required: 3,
            max: 2
        })
    ));
    assert!(matches!(
        left_set.try_with_removed_with_limits(&999, tight_chunks),
        Err(PersistentIntSetError::ChunkLimit {
            required: 3,
            max: 2
        })
    ));
    // Self-union / self-intersection / empty-operand union / empty-operand difference
    // all enforce tight result limits!
    let empty = PersistentIntSet::<u64>::with_limits(PersistentIntSetLimits::new(0, 0));
    assert!(matches!(
        left_set.try_union_with_limits(&left_set, tight_chunks),
        Err(PersistentIntSetError::ChunkLimit {
            required: 3,
            max: 2
        })
    ));
    assert!(matches!(
        left_set.try_intersection_with_limits(&left_set, tight_bytes),
        Err(PersistentIntSetError::PayloadLimit {
            required_bytes: 6,
            max_bytes: 4
        })
    ));
    assert!(matches!(
        empty.try_union_with_limits(&left_set, tight_chunks),
        Err(PersistentIntSetError::ChunkLimit {
            required: 3,
            max: 2
        })
    ));
    assert!(matches!(
        left_set.try_difference_with_limits(&empty, tight_chunks),
        Err(PersistentIntSetError::ChunkLimit {
            required: 3,
            max: 2
        })
    ));
    // Empty result succeeds even under (0, 0) limits.
    assert!(
        left_set
            .try_difference_with_limits(&left_set, PersistentIntSetLimits::new(0, 0))
            .unwrap()
            .is_empty()
    );
    assert!(
        empty
            .try_intersection_with_limits(&left_set, PersistentIntSetLimits::new(0, 0))
            .unwrap()
            .is_empty()
    );
    assert!(
        left_set
            .try_intersection_with_limits(&empty, PersistentIntSetLimits::new(0, 0))
            .unwrap()
            .is_empty()
    );

    // Original snapshots completely unchanged after every error.
    assert_eq!(
        left_set.iter().collect::<Vec<_>>(),
        vec![1, 65_537, 131_073]
    );
    assert_eq!(right_set.iter().collect::<Vec<_>>(), vec![1, 196_609]);

    // Codec error validation across try_from_iter, try_from_encoded, and try_with_inserted.
    let lim = PersistentIntSetLimits::default();
    let e_rt = PersistentIntSet::try_from_iter([BadRoundTrip(5)], lim).unwrap_err();
    assert_eq!(e_rt, PersistentIntSetError::CodecRoundTrip { index: 0 });
    assert!(e_rt.source().is_none());

    let e_inv_iter =
        PersistentIntSet::try_from_iter([RejectOdd(2), RejectOdd(3)], lim).unwrap_err();
    assert_eq!(e_inv_iter, PersistentIntSetError::InvalidCode { index: 1 });
    let e_inv_enc = PersistentIntSet::<RejectOdd>::try_from_encoded([2, 3], lim).unwrap_err();
    assert_eq!(e_inv_enc, PersistentIntSetError::InvalidCode { index: 1 });

    let e_nc_enc = PersistentIntSet::<NonCanonicalEven>::try_from_encoded([3], lim).unwrap_err();
    assert_eq!(
        e_nc_enc,
        PersistentIntSetError::NonCanonicalCode { index: 0 }
    );

    let e_nm =
        PersistentIntSet::try_from_iter([ReversedOrder(1), ReversedOrder(2)], lim).unwrap_err();
    assert_eq!(
        e_nm,
        PersistentIntSetError::NonMonotonicEncoding { index: 1 }
    );

    // Monotonicity rejection on single-key try_with_inserted (both predecessor & successor!).
    let single_rev = PersistentIntSet::try_from_iter([ReversedOrder(10)], lim).unwrap();
    // ReversedOrder(20) has smaller code than ReversedOrder(10), so ReversedOrder(10) is its succ.
    assert_eq!(
        single_rev.try_with_inserted(ReversedOrder(20)).unwrap_err(),
        PersistentIntSetError::NonMonotonicEncoding { index: 0 }
    );
    // ReversedOrder(5) has larger code than ReversedOrder(10), so ReversedOrder(10) is its pred.
    assert_eq!(
        single_rev.try_with_inserted(ReversedOrder(5)).unwrap_err(),
        PersistentIntSetError::NonMonotonicEncoding { index: 0 }
    );
    // Also test cross-chunk non-monotonicity and bitmap-chunk neighbor check!
    let cross_rev = PersistentIntSet::try_from_iter([ReversedOrder(100_000)], lim).unwrap();
    assert_eq!(
        cross_rev.try_with_inserted(ReversedOrder(1)).unwrap_err(),
        PersistentIntSetError::NonMonotonicEncoding { index: 0 }
    );

    // Exercise bitmap-container `max_low_below` / `min_low_above` word-scan paths on insert.
    let mut bmp_seed: Vec<u32> = (0_u32..5_000).collect();
    bmp_seed.extend(60_000_u32..60_500);
    let bmp_set = PersistentIntSet::try_from_iter(bmp_seed, lim).unwrap();
    // Insert in the empty gap between word 78 and word 937 (scans backward and forward across zero words).
    let bmp_mid = bmp_set.try_with_inserted(30_000).unwrap();
    assert!(bmp_mid.contains(&30_000));
    // Insert at 0 and 65_535 when bitmap has neither.
    let bmp_shifted = PersistentIntSet::try_from_iter(100_u32..4_200, lim).unwrap();
    let bmp_zero = bmp_shifted.try_with_inserted(0).unwrap();
    let bmp_max = bmp_zero.try_with_inserted(65_535).unwrap();
    assert!(bmp_max.contains(&0) && bmp_max.contains(&65_535));
}

#[cfg(feature = "int-set")]
#[test]
fn persistent_int_frozen_round_trip_and_interop() {
    use frost_integer::integer::{FrozenIntSet, IntSetError, IntSetPolicy};

    let lim = PersistentIntSetLimits::unbounded();
    let policies = [
        IntSetPolicy::auto(),
        IntSetPolicy::sorted(),
        IntSetPolicy::dense(),
        IntSetPolicy::roaring(),
        IntSetPolicy::chunked(),
    ];

    // Round-trip across all 5 FrozenIntSet policies for empty, small, 4096/4097, and full 65536 chunks.
    let datasets: Vec<(&str, Vec<u64>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![42]),
        ("array_4096", (0_u64..4_096).collect()),
        ("bitmap_4097", (0_u64..4_097).collect()),
        (
            "bitmap_with_short_runs",
            (0_u64..5_000)
                .filter(|x| x % 3 != 0)
                .chain(10_000..12_000)
                .collect(),
        ),
        (
            "cross_chunk_full_and_sparse",
            (0_u64..65_536)
                .chain(65_536..65_600)
                .chain([131_072, 131_075])
                .collect(),
        ),
    ];

    for (name, keys) in &datasets {
        for policy in policies {
            let frozen = FrozenIntSet::try_from_iter(keys.iter().copied(), policy).unwrap();
            let pers_a = frozen.try_to_persistent(lim).unwrap();
            let pers_b = PersistentIntSet::try_from_frozen(&frozen, lim).unwrap();
            assert_eq!(pers_a, pers_b, "from_frozen parity for {name}");
            assert_eq!(
                pers_a.iter().collect::<Vec<_>>(),
                frozen.iter().collect::<Vec<_>>(),
                "persistent vs frozen for {name}"
            );
            let round_trip = pers_a.try_to_frozen(policy).unwrap();
            assert_eq!(round_trip, frozen, "round-trip for {name}");
        }
    }

    // Signed i64 extremes and top-of-u64 full run conversion.
    let signed_frozen =
        FrozenIntSet::try_from_iter([i64::MIN, -1, 0, 1, i64::MAX], IntSetPolicy::auto()).unwrap();
    let signed_pers = signed_frozen.try_to_persistent(lim).unwrap();
    assert_eq!(signed_pers.bounds(), Some((i64::MIN, i64::MAX)));
    assert_eq!(
        signed_pers.try_to_frozen(IntSetPolicy::sorted()).unwrap(),
        signed_frozen
    );

    // Error propagation in both directions.
    let wide = PersistentIntSet::try_from_iter([0_u64, 1_u64 << 40], lim).unwrap();
    let dense_err = wide
        .try_to_frozen(IntSetPolicy::dense().with_dense_budget(64))
        .unwrap_err();
    assert!(matches!(dense_err, IntSetError::DenseBudgetExceeded { .. }));

    let multi_chunk =
        FrozenIntSet::try_from_iter([0_u64, 65_536, 131_072], IntSetPolicy::chunked()).unwrap();
    let chunk_err = multi_chunk
        .try_to_persistent(PersistentIntSetLimits::new(2, 4096))
        .unwrap_err();
    assert_eq!(
        chunk_err,
        PersistentIntSetError::ChunkLimit {
            required: 3,
            max: 2
        }
    );
}
