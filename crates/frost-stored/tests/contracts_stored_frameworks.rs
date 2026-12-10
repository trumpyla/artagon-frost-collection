//! Parameterized contract conformance suite for `frost-stored` optional
//! framework adapters (`rayon-1`, `arbitrary-1`, `borsh-1`, `serde-1`,
//! `schemars-1`).

#[cfg(feature = "rayon-1")]
mod rayon_contracts {
    use std::collections::{BTreeMap, BTreeSet};

    use frost_stored::adaptive::{
        AdaptiveFrozenHashMap, AdaptiveHash, AdaptiveHashMap, AdaptiveOrdered, AdaptiveOrderedMap,
        InlineFrozenVec, InlineVec,
    };
    use frost_stored::family::{
        FrozenHashMap, FrozenHashSet, FrozenOrderedMap, FrozenOrderedSet, FrozenVec,
        MutableHashMap, MutableHashSet, MutableOrderedMap, MutableOrderedSet, MutableVec,
    };
    use frost_test_support::assert_frost_adapter;
    use frost_test_support::contracts::{ContractScope, DeterministicBuildHasher};
    use rayon::prelude::*;

    #[test]
    fn rayon_sequences_borrowed_mut_owned_collect_extend_and_indexed_contracts() {
        let fixtures: Vec<(&str, Vec<u32>)> = vec![
            ("empty", vec![]),
            ("one", vec![7]),
            ("n17", (0_u32..17).collect()),
        ];
        let malformed: Vec<(&str, ())> = vec![];

        assert_frost_adapter!(
            scope: ContractScope::new("rayon_sequences", "rayon-1"),
            step: "seq_par_parity",
            valid_fixtures: &fixtures,
            malformed_inputs: &malformed,
            adapt: Clone::clone,
            operation: |xs| {
                let mut mv: MutableVec<u32> = xs.par_iter().copied().collect();
                mv.par_extend(xs.par_iter().copied());
                mv.par_iter_mut().for_each(|x| *x += 1);
                let mv_borrowed: Vec<u32> = mv.par_iter().copied().collect();
                let mv_owned: Vec<u32> = mv.into_par_iter().enumerate().map(|(_, v)| v).collect();

                let fv: FrozenVec<u32> = xs.par_iter().copied().collect();
                let fv_borrowed: Vec<u32> = fv.par_iter().copied().collect();
                let fv_owned_it = fv.into_par_iter();
                assert!(format!("{fv_owned_it:?}").contains("SeqIntoParIter"));
                assert_eq!(fv_owned_it.len(), xs.len());
                let fv_owned: Vec<u32> = fv_owned_it.zip((0..xs.len()).into_par_iter()).map(|(v, _)| v).collect();

                let mut inline_mut: InlineVec<u32, 3> = xs.par_iter().copied().collect();
                inline_mut.par_extend(xs.par_iter().copied());
                inline_mut.par_iter_mut().for_each(|x| *x += 1);
                let inline_mut_ref: Vec<u32> = inline_mut.par_iter().copied().collect();
                let inline_mut_owned: Vec<u32> = inline_mut.into_par_iter().collect();

                let frozen_inline: InlineFrozenVec<u32, 3> = xs.par_iter().copied().collect();
                let frozen_inline_ref: Vec<u32> = frozen_inline.par_iter().copied().collect();
                let frozen_inline_owned: Vec<u32> = frozen_inline.into_par_iter().collect();

                (
                    mv_borrowed,
                    mv_owned,
                    fv_borrowed,
                    fv_owned,
                    inline_mut_ref,
                    inline_mut_owned,
                    frozen_inline_ref,
                    frozen_inline_owned,
                )
            },
            model: |xs| {
                let mut doubled: Vec<u32> = xs.iter().copied().chain(xs.iter().copied()).map(|x| x + 1).collect();
                let mut single = xs.clone();
                // Preserve order for sequence comparisons.
                let d_copy = doubled.clone();
                let s_copy = single.clone();
                doubled.clear();
                single.clear();
                (
                    d_copy.clone(),
                    d_copy.clone(),
                    s_copy.clone(),
                    s_copy.clone(),
                    d_copy.clone(),
                    d_copy,
                    s_copy.clone(),
                    s_copy,
                )
            },
            decode_malformed: |()| Err::<(), ()>(()),
        );
    }

    #[test]
    fn rayon_ordered_maps_and_sets_contracts() {
        let pairs: Vec<(u32, u32)> = (0_u32..17).map(|i| (i, i * 10)).collect();
        let expected: Vec<(u32, u32)> = pairs.clone();

        // FrozenOrderedMap: indexed SortedParIter (len, zip, Debug), owned, FromParallelIterator.
        let fm: FrozenOrderedMap<u32, u32> = pairs.par_iter().copied().collect();
        let fm_direct: Vec<(u32, u32)> = fm.par_iter().map(|(k, v)| (*k, *v)).collect();
        assert_eq!(fm_direct, expected);
        let fm_it = fm.par_iter();
        assert!(format!("{fm_it:?}").contains("SortedParIter"));
        assert_eq!(fm_it.len(), 17);
        let fm_zipped: Vec<(u32, u32)> = fm_it
            .zip((0..17_usize).into_par_iter())
            .map(|((k, v), _)| (*k, *v))
            .collect();
        assert_eq!(fm_zipped, expected);
        assert_eq!(fm.into_par_iter().collect::<Vec<_>>(), expected);

        // MutableOrderedMap: borrowed, mut, owned, FromParallelIterator, ParallelExtend, Debug.
        let mut mm: MutableOrderedMap<u32, u32> = pairs[..8].par_iter().copied().collect();
        mm.par_extend(pairs[8..].par_iter().copied());
        assert!(format!("{:?}", mm.par_iter()).contains("TreeParIter"));
        assert!(format!("{:?}", mm.par_iter_mut()).contains("TreeParIterMut"));
        mm.par_iter_mut().for_each(|(_, v)| *v += 1);
        let mut bumped: Vec<(u32, u32)> = mm.par_iter().map(|(k, v)| (*k, *v)).collect();
        bumped.sort_unstable();
        let mut owned: Vec<(u32, u32)> = mm.into_par_iter().collect();
        owned.sort_unstable();
        assert_eq!(bumped, owned);

        // AdaptiveOrderedMap: both Sorted & Tree variants (borrowed, mut, owned, collect, par_extend).
        for max in [32_usize, 2] {
            let mut am = AdaptiveOrderedMap::with_policy(AdaptiveOrdered::sorted_up_to(max));
            am.par_extend(pairs.par_iter().copied());
            assert!(format!("{:?}", am.par_iter()).contains("AdaptiveOrderedParIter"));
            assert!(format!("{:?}", am.par_iter_mut()).contains("AdaptiveOrderedParIterMut"));
            am.par_iter_mut().for_each(|(_, v)| *v += 2);
            let mut got_ref: Vec<(u32, u32)> = am.par_iter().map(|(k, v)| (*k, *v)).collect();
            got_ref.sort_unstable();
            let got_owned: Vec<(u32, u32)> = am.into_par_iter().collect();
            assert_eq!(got_ref, got_owned);
        }
        let collected_am: AdaptiveOrderedMap<u32, u32> = pairs.par_iter().copied().collect();
        assert_eq!(collected_am.len(), 17);

        // FrozenOrderedSet & MutableOrderedSet.
        let keys: Vec<u32> = (0_u32..17).rev().collect();
        let fs: FrozenOrderedSet<u32> = keys.par_iter().copied().collect();
        let sorted_keys: Vec<u32> = (0_u32..17).collect();
        assert_eq!(fs.par_iter().copied().collect::<Vec<_>>(), sorted_keys);
        assert_eq!(fs.into_par_iter().collect::<Vec<_>>(), sorted_keys);

        let mut ms: MutableOrderedSet<u32> = keys[..8].par_iter().copied().collect();
        ms.par_extend(keys[8..].par_iter().copied());
        assert!(format!("{:?}", ms.par_iter()).contains("TreeSetParIter"));
        let mut ms_ref: Vec<u32> = ms.par_iter().copied().collect();
        ms_ref.sort_unstable();
        let mut ms_owned: Vec<u32> = ms.into_par_iter().collect();
        ms_owned.sort_unstable();
        assert_eq!(ms_ref, sorted_keys);
        assert_eq!(ms_owned, sorted_keys);
    }

    #[test]
    fn rayon_hash_and_adaptive_hash_contracts() {
        let pairs: Vec<(u32, u32)> = (0_u32..17).map(|i| (i, i * 10)).collect();
        let oracle_map: BTreeMap<u32, u32> = pairs.iter().copied().collect();

        // MutableHashMap & FrozenHashMap.
        let mut hm: MutableHashMap<u32, u32, DeterministicBuildHasher> =
            pairs[..8].par_iter().copied().collect();
        hm.par_extend(pairs[8..].par_iter().copied());
        assert!(format!("{:?}", hm.par_iter()).contains("HashParIter"));
        assert!(format!("{:?}", hm.par_iter_mut()).contains("HashParIterMut"));
        hm.par_iter_mut().for_each(|(_, v)| *v += 1);
        let hm_ref: BTreeMap<u32, u32> = hm.par_iter().map(|(k, v)| (*k, *v)).collect();
        let hm_owned: BTreeMap<u32, u32> = hm.into_par_iter().collect();
        assert_eq!(hm_ref, hm_owned);

        let fhm: FrozenHashMap<u32, u32, DeterministicBuildHasher> =
            pairs.par_iter().copied().collect();
        let fhm_ref: BTreeMap<u32, u32> = fhm.par_iter().map(|(k, v)| (*k, *v)).collect();
        let fhm_owned: BTreeMap<u32, u32> = fhm.into_par_iter().collect();
        assert_eq!(fhm_ref, oracle_map);
        assert_eq!(fhm_owned, oracle_map);

        // AdaptiveHashMap & AdaptiveFrozenHashMap (both Linear and Table variants!).
        for max in [32_usize, 2] {
            let mut ahm = AdaptiveHashMap::with_hasher_and_policy(
                DeterministicBuildHasher::new(3),
                AdaptiveHash::linear_up_to(max),
            );
            ahm.par_extend(pairs.par_iter().copied());
            assert!(format!("{:?}", ahm.par_iter()).contains("AdaptiveHashParIter"));
            assert!(format!("{:?}", ahm.par_iter_mut()).contains("AdaptiveHashParIterMut"));
            ahm.par_iter_mut().for_each(|(_, v)| *v += 5);
            let ahm_ref: BTreeMap<u32, u32> = ahm.par_iter().map(|(k, v)| (*k, *v)).collect();
            let frozen_adaptive = ahm.clone().freeze();
            let frozen_adaptive_ref: BTreeMap<u32, u32> =
                frozen_adaptive.par_iter().map(|(k, v)| (*k, *v)).collect();
            let frozen_adaptive_owned: BTreeMap<u32, u32> =
                frozen_adaptive.into_par_iter().collect();
            let ahm_owned: BTreeMap<u32, u32> = ahm.into_par_iter().collect();
            assert_eq!(ahm_ref, frozen_adaptive_ref);
            assert_eq!(frozen_adaptive_ref, frozen_adaptive_owned);
            assert_eq!(ahm_owned, frozen_adaptive_owned);
        }
        let collected_mut: AdaptiveHashMap<u32, u32, DeterministicBuildHasher> =
            pairs.par_iter().copied().collect();
        let collected_frozen: AdaptiveFrozenHashMap<u32, u32, DeterministicBuildHasher> =
            pairs.par_iter().copied().collect();
        assert_eq!(collected_mut.len(), 17);
        assert_eq!(collected_frozen.len(), 17);

        // MutableHashSet & FrozenHashSet.
        let keys: Vec<u32> = (0_u32..17).collect();
        let oracle_set: BTreeSet<u32> = keys.iter().copied().collect();
        let mut mhs: MutableHashSet<u32, DeterministicBuildHasher> =
            keys[..8].par_iter().copied().collect();
        mhs.par_extend(keys[8..].par_iter().copied());
        assert!(format!("{:?}", mhs.par_iter()).contains("HashSetParIter"));
        assert_eq!(mhs.par_iter().copied().collect::<BTreeSet<_>>(), oracle_set);
        assert_eq!(mhs.into_par_iter().collect::<BTreeSet<_>>(), oracle_set);

        let fhs: FrozenHashSet<u32, DeterministicBuildHasher> = keys.par_iter().copied().collect();
        assert_eq!(fhs.par_iter().copied().collect::<BTreeSet<_>>(), oracle_set);
        assert_eq!(fhs.into_par_iter().collect::<BTreeSet<_>>(), oracle_set);
    }
}

#[cfg(feature = "arbitrary-1")]
#[test]
fn arbitrary_stored_and_adaptive_families_exercise_arbitrary_take_rest_and_size_hint() {
    use arbitrary::{Arbitrary, Unstructured};
    use frost_stored::adaptive::{
        AdaptiveFrozenHashMap, AdaptiveHashMap, AdaptiveOrderedMap, InlineFrozenVec, InlineVec,
    };
    use frost_stored::family::{
        FrozenHashMap, FrozenHashSet, FrozenOrderedMap, FrozenOrderedSet, FrozenVec,
        MutableHashMap, MutableHashSet, MutableOrderedMap, MutableOrderedSet, MutableVec,
    };

    fn check_arb<T: for<'a> Arbitrary<'a>>(streams: &[&[u8]]) {
        for depth in [0_usize, 1, 2] {
            let (lo, hi) = T::size_hint(depth);
            if let Some(upper) = hi {
                assert!(lo <= upper);
            }
        }
        for &bytes in streams {
            let mut u = Unstructured::new(bytes);
            let _ = T::arbitrary(&mut u).expect("arbitrary succeeds");
            let _ = T::arbitrary_take_rest(Unstructured::new(bytes))
                .expect("arbitrary_take_rest succeeds");
        }
    }

    let streams: [&[u8]; 4] = [
        &[],
        &[0, 1, 2, 3, 4, 5, 6, 7],
        &[1, 5, 10, 20, 30, 40, 50, 60, 70, 80],
        &[0xFF, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08],
    ];

    check_arb::<MutableVec<u8>>(&streams);
    check_arb::<FrozenVec<u8>>(&streams);
    check_arb::<InlineVec<u8, 3>>(&streams);
    check_arb::<InlineFrozenVec<u8, 3>>(&streams);
    check_arb::<FrozenOrderedSet<u8>>(&streams);
    check_arb::<MutableOrderedSet<u8>>(&streams);
    check_arb::<FrozenHashSet<u8>>(&streams);
    check_arb::<MutableHashSet<u8>>(&streams);
    check_arb::<MutableOrderedMap<u8, u8>>(&streams);
    check_arb::<FrozenOrderedMap<u8, u8>>(&streams);
    check_arb::<MutableHashMap<u8, u8>>(&streams);
    check_arb::<FrozenHashMap<u8, u8>>(&streams);
    check_arb::<AdaptiveOrderedMap<u8, u8>>(&streams);
    check_arb::<AdaptiveHashMap<u8, u8>>(&streams);
    check_arb::<AdaptiveFrozenHashMap<u8, u8>>(&streams);
}

#[cfg(feature = "borsh-1")]
#[test]
fn borsh_stored_families_wire_parity_and_malformed_rejection() {
    use frost_stored::adaptive::{AdaptiveOrderedMap, InlineFrozenVec, InlineVec};
    use frost_stored::family::{
        FrozenOrderedMap, FrozenOrderedSet, FrozenVec, MutableOrderedMap, MutableOrderedSet,
        MutableVec,
    };

    // Sequences: wire parity with Vec<u32>.
    let seq = vec![10_u32, 20, 30];
    let expected_seq_bytes = borsh::to_vec(&seq).expect("native vec borsh");
    assert_eq!(
        borsh::to_vec(&MutableVec::from(seq.clone())).expect("ok"),
        expected_seq_bytes
    );
    assert_eq!(
        borsh::to_vec(&FrozenVec::from(seq.clone())).expect("ok"),
        expected_seq_bytes
    );
    assert_eq!(
        borsh::to_vec(&InlineVec::<u32, 2>::from_vec(seq.clone())).expect("ok"),
        expected_seq_bytes
    );
    assert_eq!(
        borsh::to_vec(&InlineFrozenVec::<u32, 2>::from_vec(seq.clone())).expect("ok"),
        expected_seq_bytes
    );
    assert_eq!(
        borsh::from_slice::<MutableVec<u32>>(&expected_seq_bytes)
            .expect("ok")
            .as_slice(),
        seq
    );
    assert_eq!(
        borsh::from_slice::<FrozenVec<u32>>(&expected_seq_bytes)
            .expect("ok")
            .as_slice(),
        seq
    );
    assert_eq!(
        borsh::from_slice::<InlineVec<u32, 2>>(&expected_seq_bytes)
            .expect("ok")
            .as_slice(),
        seq
    );
    assert_eq!(
        borsh::from_slice::<InlineFrozenVec<u32, 2>>(&expected_seq_bytes)
            .expect("ok")
            .as_slice(),
        seq
    );

    // Ordered sets & maps: valid ascending + ZST rejection + non-canonical rejection.
    let fset: FrozenOrderedSet<u32> = [1, 2, 3].into_iter().collect();
    let mset: MutableOrderedSet<u32> = [1, 2, 3].into_iter().collect();
    let set_bytes = borsh::to_vec(&fset).expect("ok");
    assert_eq!(borsh::to_vec(&mset).expect("ok"), set_bytes);
    assert_eq!(
        borsh::from_slice::<FrozenOrderedSet<u32>>(&set_bytes).expect("ok"),
        fset
    );
    assert_eq!(
        borsh::from_slice::<MutableOrderedSet<u32>>(&set_bytes).expect("ok"),
        mset
    );

    let bad_unsorted_set = borsh::to_vec(&vec![2_u32, 1]).expect("ok");
    assert!(borsh::from_slice::<FrozenOrderedSet<u32>>(&bad_unsorted_set).is_err());
    assert!(borsh::from_slice::<MutableOrderedSet<u32>>(&bad_unsorted_set).is_err());
    assert!(borsh::to_vec(&FrozenOrderedSet::<()>::default()).is_err());
    assert!(borsh::from_slice::<FrozenOrderedSet<()>>(&[0, 0, 0, 0]).is_err());

    let fmap: FrozenOrderedMap<u32, u32> = [(1, 10), (2, 20)].into_iter().collect();
    let mmap: MutableOrderedMap<u32, u32> = [(1, 10), (2, 20)].into_iter().collect();
    let amap: AdaptiveOrderedMap<u32, u32> = [(1, 10), (2, 20)].into_iter().collect();
    let map_bytes = borsh::to_vec(&fmap).expect("ok");
    assert_eq!(borsh::to_vec(&mmap).expect("ok"), map_bytes);
    assert_eq!(borsh::to_vec(&amap).expect("ok"), map_bytes);
    assert_eq!(
        borsh::from_slice::<FrozenOrderedMap<u32, u32>>(&map_bytes).expect("ok"),
        fmap
    );
    assert_eq!(
        borsh::from_slice::<MutableOrderedMap<u32, u32>>(&map_bytes).expect("ok"),
        mmap
    );
    assert_eq!(
        borsh::from_slice::<AdaptiveOrderedMap<u32, u32>>(&map_bytes).expect("ok"),
        amap
    );
    let bad_unsorted_map = borsh::to_vec(&vec![(2_u32, 20_u32), (1, 10)]).expect("ok");
    assert!(borsh::from_slice::<FrozenOrderedMap<u32, u32>>(&bad_unsorted_map).is_err());
    assert!(borsh::to_vec(&FrozenOrderedMap::<(), u32>::default()).is_err());
}

#[cfg(all(feature = "borsh-1", feature = "std"))]
#[test]
fn borsh_hashed_families_wire_parity_and_malformed_rejection() {
    use frost_stored::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap};
    use frost_stored::family::{
        FrozenHashMap, FrozenHashSet, FrozenOrderedMap, FrozenOrderedSet, MutableHashMap,
        MutableHashSet,
    };

    let fmap: FrozenOrderedMap<u32, u32> = [(1, 10), (2, 20)].into_iter().collect();
    let map_bytes = borsh::to_vec(&fmap).expect("ok");
    let fset: FrozenOrderedSet<u32> = [1, 2, 3].into_iter().collect();
    let set_bytes = borsh::to_vec(&fset).expect("ok");
    let bad_unsorted_set = borsh::to_vec(&vec![2_u32, 1]).expect("ok");

    let hash_frozen: FrozenHashMap<u32, u32> = [(2, 20), (1, 10)].into_iter().collect();
    let hash_mutable: MutableHashMap<u32, u32> = [(2, 20), (1, 10)].into_iter().collect();
    let hash_adaptive_mut: AdaptiveHashMap<u32, u32> = [(2, 20), (1, 10)].into_iter().collect();
    let hash_adaptive_frozen: AdaptiveFrozenHashMap<u32, u32> =
        [(2, 20), (1, 10)].into_iter().collect();
    assert_eq!(borsh::to_vec(&hash_frozen).expect("ok"), map_bytes);
    assert_eq!(borsh::to_vec(&hash_mutable).expect("ok"), map_bytes);
    assert_eq!(borsh::to_vec(&hash_adaptive_mut).expect("ok"), map_bytes);
    assert_eq!(borsh::to_vec(&hash_adaptive_frozen).expect("ok"), map_bytes);
    assert_eq!(
        borsh::from_slice::<FrozenHashMap<u32, u32>>(&map_bytes).expect("ok"),
        hash_frozen
    );
    assert_eq!(
        borsh::from_slice::<MutableHashMap<u32, u32>>(&map_bytes).expect("ok"),
        hash_mutable
    );
    assert_eq!(
        borsh::from_slice::<AdaptiveHashMap<u32, u32>>(&map_bytes).expect("ok"),
        hash_adaptive_mut
    );
    assert_eq!(
        borsh::from_slice::<AdaptiveFrozenHashMap<u32, u32>>(&map_bytes).expect("ok"),
        hash_adaptive_frozen
    );

    let hash_set_frozen: FrozenHashSet<u32> = [3, 1, 2].into_iter().collect();
    let hash_set_mutable: MutableHashSet<u32> = [3, 1, 2].into_iter().collect();
    assert_eq!(borsh::to_vec(&hash_set_frozen).expect("ok"), set_bytes);
    assert_eq!(borsh::to_vec(&hash_set_mutable).expect("ok"), set_bytes);
    assert_eq!(
        borsh::from_slice::<FrozenHashSet<u32>>(&set_bytes).expect("ok"),
        hash_set_frozen
    );
    assert_eq!(
        borsh::from_slice::<MutableHashSet<u32>>(&set_bytes).expect("ok"),
        hash_set_mutable
    );
    assert!(borsh::from_slice::<FrozenHashSet<u32>>(&bad_unsorted_set).is_err());
}

#[cfg(feature = "serde-1")]
#[test]
fn serde_stored_families_strict_and_sorted_unique_contracts() {
    use frost_stored::adaptive::{AdaptiveOrderedMap, InlineFrozenVec, InlineVec};
    use frost_stored::family::{
        FrozenOrderedMap, FrozenOrderedSet, FrozenVec, MutableOrderedMap, MutableOrderedSet,
        MutableVec,
    };

    #[derive(serde::Deserialize)]
    struct StrictOrdMap {
        #[serde(deserialize_with = "frost_stored::adapters::serde::unique::deserialize")]
        m: MutableOrderedMap<String, u32>,
        #[serde(deserialize_with = "frost_stored::adapters::serde::sorted_unique::deserialize")]
        a: AdaptiveOrderedMap<String, u32>,
        #[serde(deserialize_with = "frost_stored::adapters::serde::sorted_unique::deserialize")]
        s: MutableOrderedSet<u32>,
    }

    let ok: StrictOrdMap =
        serde_json::from_str(r#"{"m":{"b":2,"a":1},"a":{"a":1,"b":2},"s":[1,2,3]}"#)
            .expect("strict valid");
    assert_eq!(ok.m.len(), 2);
    assert_eq!(ok.a.len(), 2);
    assert_eq!(ok.s.len(), 3);
    assert!(
        serde_json::from_str::<StrictOrdMap>(r#"{"m":{"a":1,"a":2},"a":{"a":1},"s":[1]}"#).is_err()
    );
    assert!(
        serde_json::from_str::<StrictOrdMap>(r#"{"m":{"a":1},"a":{"b":2,"a":1},"s":[1]}"#).is_err()
    );
    assert!(
        serde_json::from_str::<StrictOrdMap>(r#"{"m":{"a":1},"a":{"a":1},"s":[2,1]}"#).is_err()
    );

    let iv: InlineVec<u32, 2> = serde_json::from_str("[1,2,3]").expect("ok");
    let ifv: InlineFrozenVec<u32, 2> = serde_json::from_str("[1,2,3]").expect("ok");
    assert_eq!(serde_json::to_string(&iv).expect("ok"), "[1,2,3]");
    assert_eq!(serde_json::to_string(&ifv).expect("ok"), "[1,2,3]");
    assert_eq!(
        serde_json::to_string(&MutableVec::from([1_u32, 2])).expect("ok"),
        "[1,2]"
    );
    assert_eq!(
        serde_json::to_string(&FrozenVec::from([1_u32, 2])).expect("ok"),
        "[1,2]"
    );
    assert_eq!(
        serde_json::from_str::<FrozenOrderedMap<String, u32>>(r#"{"a":1,"b":2}"#)
            .expect("ok")
            .len(),
        2
    );
    assert_eq!(
        serde_json::from_str::<FrozenOrderedSet<u32>>("[3,1,2]")
            .expect("ok")
            .as_slice(),
        &[1, 2, 3]
    );

    #[cfg(feature = "std")]
    {
        use frost_stored::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap};
        use frost_stored::family::{FrozenHashMap, FrozenHashSet, MutableHashMap, MutableHashSet};

        #[derive(serde::Deserialize)]
        struct StrictHash {
            #[serde(deserialize_with = "frost_stored::adapters::serde::unique::deserialize")]
            mh: MutableHashMap<String, u32>,
            #[serde(deserialize_with = "frost_stored::adapters::serde::unique::deserialize")]
            fh: FrozenHashMap<String, u32>,
            #[serde(deserialize_with = "frost_stored::adapters::serde::unique::deserialize")]
            ah: AdaptiveHashMap<String, u32>,
            #[serde(deserialize_with = "frost_stored::adapters::serde::unique::deserialize")]
            afh: AdaptiveFrozenHashMap<String, u32>,
        }

        let sh: StrictHash =
            serde_json::from_str(r#"{"mh":{"a":1},"fh":{"a":1},"ah":{"a":1},"afh":{"a":1}}"#)
                .expect("strict hash valid");
        assert_eq!(
            (sh.mh.len(), sh.fh.len(), sh.ah.len(), sh.afh.len()),
            (1, 1, 1, 1)
        );
        assert!(
            serde_json::from_str::<StrictHash>(
                r#"{"mh":{"a":1,"a":2},"fh":{"a":1},"ah":{"a":1},"afh":{"a":1}}"#,
            )
            .is_err()
        );
        let hs: FrozenHashSet<u32> = serde_json::from_str("[1,2,2]").expect("ok");
        let mhs: MutableHashSet<u32> = serde_json::from_str("[1,2]").expect("ok");
        assert_eq!((hs.len(), mhs.len()), (2, 2));
    }
}

#[cfg(feature = "schemars-1")]
#[test]
fn schemars_stored_and_adaptive_families_match_native_schemas() {
    use std::collections::{BTreeMap, BTreeSet};

    use frost_stored::adaptive::{AdaptiveOrderedMap, InlineFrozenVec, InlineVec};
    use frost_stored::family::{
        FrozenOrderedMap, FrozenOrderedSet, FrozenVec, MutableOrderedMap, MutableOrderedSet,
        MutableVec,
    };
    use schemars::{JsonSchema, SchemaGenerator};

    fn check_schema<T: JsonSchema, Native: JsonSchema>() {
        assert_eq!(T::inline_schema(), Native::inline_schema());
        assert_eq!(T::schema_name(), Native::schema_name());
        assert_eq!(T::schema_id(), Native::schema_id());
        let mut g1 = SchemaGenerator::default();
        let mut g2 = SchemaGenerator::default();
        assert_eq!(T::json_schema(&mut g1), Native::json_schema(&mut g2));
    }

    check_schema::<MutableVec<u32>, Vec<u32>>();
    check_schema::<FrozenVec<u32>, Vec<u32>>();
    check_schema::<InlineVec<u32, 4>, Vec<u32>>();
    check_schema::<InlineFrozenVec<u32, 4>, Vec<u32>>();
    check_schema::<FrozenOrderedSet<u32>, BTreeSet<u32>>();
    check_schema::<MutableOrderedSet<u32>, BTreeSet<u32>>();
    check_schema::<MutableOrderedMap<String, u32>, BTreeMap<String, u32>>();
    check_schema::<FrozenOrderedMap<String, u32>, BTreeMap<String, u32>>();
    check_schema::<AdaptiveOrderedMap<String, u32>, BTreeMap<String, u32>>();

    #[cfg(feature = "std")]
    {
        use frost_stored::adaptive::{AdaptiveFrozenHashMap, AdaptiveHashMap};
        use frost_stored::family::{FrozenHashMap, FrozenHashSet, MutableHashMap, MutableHashSet};

        check_schema::<MutableHashMap<String, u32>, BTreeMap<String, u32>>();
        check_schema::<FrozenHashMap<String, u32>, BTreeMap<String, u32>>();
        check_schema::<AdaptiveHashMap<String, u32>, BTreeMap<String, u32>>();
        check_schema::<AdaptiveFrozenHashMap<String, u32>, BTreeMap<String, u32>>();
        check_schema::<MutableHashSet<u32>, BTreeSet<u32>>();
        check_schema::<FrozenHashSet<u32>, BTreeSet<u32>>();
    }
}
