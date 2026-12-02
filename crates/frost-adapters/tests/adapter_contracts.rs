//! Transparent layout, borrowed `AdapterRef`, `SnapshotValue`, and migrated
//! adapter contract tests.
#![forbid(unsafe_code)]

extern crate frost_adapters as frost;

use core::mem::{align_of, size_of};
use frost::{Adapter, AdapterRef};

#[test]
fn adapter_and_adapter_ref_have_zero_size_overhead_and_copy_ref() {
    struct NonCopy(#[allow(dead_code)] String);

    assert_eq!(size_of::<Adapter<NonCopy>>(), size_of::<NonCopy>());
    assert_eq!(align_of::<Adapter<NonCopy>>(), align_of::<NonCopy>());
    assert_eq!(size_of::<AdapterRef<'_, NonCopy>>(), size_of::<&NonCopy>());
    assert_eq!(
        align_of::<AdapterRef<'_, NonCopy>>(),
        align_of::<&NonCopy>()
    );
    assert_eq!(size_of::<AdapterRef<'_, [u8]>>(), size_of::<&[u8]>());

    let value = NonCopy(String::from("hello"));
    let r1 = AdapterRef::new(&value);
    let r2 = r1;
    let r3 = r2;
    assert_eq!(r1.inner().0, "hello");
    assert_eq!(r3.inner().0, "hello");
}

#[cfg(feature = "hashbrown-0_17")]
#[test]
fn hashbrown_adapter_uses_equivalent() {
    use frost::backend::hashbrown::HashMap;
    use frost::prelude::*;
    use frost::{HashbrownMap, SnapshotValue};

    fn assert_snapshot<T: SnapshotValue>(_: &T) {}
    fn count_hits<M: LookupRef<Q>, Q: ?Sized>(m: &M, qs: &[&Q]) -> usize {
        qs.iter().filter(|q| m.contains_key(q)).count()
    }

    let mut m = HashMap::with_hasher(std::collections::hash_map::RandomState::new());
    m.insert(String::from("a"), 1_i32);
    assert_eq!(count_hits::<_, str>(&Adapter::borrow(&m), &["a", "b"]), 1);
    let f = HashbrownMap::new(m).seal();
    assert_snapshot(&f);
    assert_eq!(LookupRef::get(&f, "a"), Some(&1));
    assert_eq!(count_hits::<_, str>(&f, &["a", "b"]), 1);
}

#[cfg(feature = "indexmap-2")]
#[test]
fn indexmap_adapter_keeps_insertion_order_and_positions() {
    use frost::backend::indexmap::IndexMap;
    use frost::prelude::*;
    use frost::{IndexMapAdapter, Shrink, SnapshotValue};

    fn assert_snapshot<T: SnapshotValue>(_: &T) {}

    let mut m = IndexMap::with_hasher(std::collections::hash_map::RandomState::new());
    m.insert("z", 1);
    m.insert("a", 2);
    m.insert("z", 3); // keeps position 0
    let f = IndexMapAdapter::new(m).freeze_with(Shrink);
    assert_snapshot(&f);
    assert_eq!(IndexedEntries::get_index(&f, 0), Some((&"z", &3)));
    assert_eq!(IndexOf::get_index_of(&f, "a"), Some(1));
    assert_eq!(
        Entries::entries(&f).map(|(k, _)| *k).collect::<Vec<_>>(),
        ["z", "a"]
    );
}

#[cfg(feature = "hashbrown-0_17")]
#[test]
fn hashbrown_set_supports_borrowed_mutation_capabilities() {
    use frost::HashbrownSet;
    use frost::backend::hashbrown::HashSet;
    use frost::write::{SetInsert, SetRemove};

    let mut set = HashbrownSet::new(HashSet::with_hasher(std::hash::RandomState::new()));
    assert!(SetInsert::insert(&mut set, String::from("alpha")));
    assert!(!SetInsert::insert(&mut set, String::from("alpha")));
    assert!(SetRemove::remove(&mut set, "alpha"));
    assert!(!SetRemove::remove(&mut set, "alpha"));
}

#[cfg(feature = "indexmap-2")]
#[test]
fn insertion_ordered_set_keeps_explicit_removal_choice() {
    use frost::IndexSetAdapter;
    use frost::backend::indexmap::IndexSet;
    use frost::write::SetInsert;

    let mut set = IndexSetAdapter::new(IndexSet::with_hasher(std::hash::RandomState::new()));
    for value in ["b", "a", "c", "a"] {
        SetInsert::insert(&mut set, value);
    }
    assert_eq!(
        set.inner().iter().copied().collect::<Vec<_>>(),
        ["b", "a", "c"]
    );
    assert!(set.inner_mut().shift_remove("b"));
    assert_eq!(set.inner().iter().copied().collect::<Vec<_>>(), ["a", "c"]);
}

#[cfg(feature = "smallvec-1")]
#[test]
fn smallvec_adapter_unlocks_contiguous_slice_deref_and_snapshot() {
    use frost::backend::smallvec::SmallVec;
    use frost::prelude::*;
    use frost::{Shrink, SmallVecAdapter, SnapshotValue};

    fn assert_snapshot<T: SnapshotValue>(_: &T) {}

    let mut v = SmallVec::<[u32; 4]>::new();
    v.extend([10, 20, 30]);
    let frozen = SmallVecAdapter::new(v).freeze_with(Shrink);
    assert_snapshot(&frozen);
    let slice: &[u32] = &frozen;
    assert_eq!(slice, &[10, 20, 30]);
    let as_ref: &[u32] = frozen.as_ref();
    assert_eq!(as_ref, &[10, 20, 30]);
}

#[cfg(feature = "arrayvec-0_7")]
#[test]
fn arrayvec_adapter_unlocks_contiguous_slice_deref_and_snapshot() {
    use frost::backend::arrayvec::ArrayVec;
    use frost::prelude::*;
    use frost::{ArrayVecAdapter, ArrayVecFrozenExt, SnapshotValue};

    fn assert_snapshot<T: SnapshotValue>(_: &T) {}

    let mut v = ArrayVec::<u32, 4>::new();
    v.push(1);
    v.push(2);
    let frozen = ArrayVecAdapter::new(v).seal();
    assert_snapshot(&frozen);
    assert_eq!(frozen.capacity(), 4);
    let slice: &[u32] = &frozen;
    assert_eq!(slice, &[1, 2]);
}

#[cfg(feature = "fixedbitset-0_5")]
mod dense {
    use frost::backend::fixedbitset::FixedBitSet;
    use frost::read::Cardinality;
    use frost::{FixedBitSetAdapter, FixedBitSetOps, FreezeWith, Frozen, Retain};

    const WORD: usize = usize::BITS as usize;
    const POSITIONS: [usize; 6] = [0, WORD - 1, WORD, WORD + 1, 2 * WORD - 1, 2 * WORD];
    const LENGTHS: [usize; 8] = [
        0,
        1,
        WORD - 1,
        WORD,
        WORD + 1,
        2 * WORD - 1,
        2 * WORD,
        2 * WORD + 1,
    ];

    fn bitmap(len: usize, mask: u8, dirty_padding: bool) -> Frozen<FixedBitSetAdapter> {
        let mut blocks = vec![0; len.div_ceil(WORD)];
        for (bit, position) in POSITIONS.into_iter().enumerate() {
            if mask & (1 << bit) != 0 {
                assert!(position < len);
                blocks[position / WORD] |= 1 << (position % WORD);
            }
        }
        if dirty_padding && !len.is_multiple_of(WORD) {
            *blocks.last_mut().unwrap() |= usize::MAX << (len % WORD);
        }
        FixedBitSetAdapter::new(FixedBitSet::with_capacity_and_blocks(len, blocks))
            .freeze_with(Retain)
    }

    fn expected(mask: u8) -> Vec<usize> {
        POSITIONS
            .into_iter()
            .enumerate()
            .filter_map(|(bit, position)| (mask & (1 << bit) != 0).then_some(position))
            .collect()
    }

    fn check_result(result: Frozen<FixedBitSetAdapter>, mask: u8, len: usize) {
        assert_eq!(result.universe_len(), len);
        assert_eq!(result.ones().collect::<Vec<_>>(), expected(mask));
        assert_eq!(result.cardinality(), u64::from(mask.count_ones()));
        assert!(
            result
                .into_inner()
                .into_inner()
                .ones()
                .all(|position| position < len)
        );
    }

    #[test]
    fn bitmap_algebra_exhausts_boundary_members_and_dirty_padding() {
        // These six independent membership bits straddle three machine words.
        // Enumerate all valid masks at eight logical lengths, independently
        // choosing clean or all-one trailing padding on each input.
        let inputs: Vec<_> = LENGTHS
            .into_iter()
            .flat_map(|len| {
                (0_u8..64).filter_map(move |mask| {
                    expected(mask)
                        .iter()
                        .all(|&position| position < len)
                        .then_some((len, mask))
                })
            })
            .collect();
        for &(left_len, left_mask) in &inputs {
            for &(right_len, right_mask) in &inputs {
                for padding in 0..4 {
                    let left = bitmap(left_len, left_mask, padding & 1 != 0);
                    let right = bitmap(right_len, right_mask, padding & 2 != 0);
                    let masks = [
                        left_mask | right_mask,
                        left_mask & right_mask,
                        left_mask & !right_mask,
                        left_mask ^ right_mask,
                    ];
                    assert_eq!(
                        [
                            left.union_len(&right),
                            left.intersection_len(&right),
                            left.difference_len(&right),
                            left.symmetric_difference_len(&right)
                        ],
                        masks.map(|mask| usize::try_from(mask.count_ones()).unwrap())
                    );
                    assert_eq!(left.is_subset(&right), left_mask & !right_mask == 0);
                    assert_eq!(left.is_superset(&right), right_mask & !left_mask == 0);
                    assert_eq!(left.is_disjoint(&right), left_mask & right_mask == 0);
                    check_result(left.union(&right), masks[0], left_len.max(right_len));
                    check_result(left.intersection(&right), masks[1], left_len.min(right_len));
                    check_result(left.difference(&right), masks[2], left_len);
                    check_result(
                        left.symmetric_difference(&right),
                        masks[3],
                        left_len.max(right_len),
                    );
                }
            }
        }
    }
}
