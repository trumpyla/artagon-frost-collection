//! `FROZEN-STABLE` from `docs/design/algebra/frozen.md`, against a real frozen family.

use core::cell::Cell;
use frost::family::FrozenVec;

/// A frozen sequence fixes its structure, not the state inside its elements.
#[test]
fn frozen_structure_does_not_freeze_interior_state() {
    let frozen: FrozenVec<Cell<u8>> = vec![Cell::new(1)].into();
    let before: Vec<u8> = frozen.iter().map(Cell::get).collect();
    frozen[0].set(2);
    let after: Vec<u8> = frozen.iter().map(Cell::get).collect();
    assert_eq!(frozen.len(), 1);
    assert_eq!((before, after), (vec![1], vec![2]));
}

/// Materializing references keeps them tied to their source.
#[test]
fn materialized_references_still_borrow_their_source() {
    let source = [String::from("a"), String::from("b")];
    let refs: FrozenVec<&String> = source.iter().collect::<Vec<_>>().into();
    assert!(core::ptr::eq(refs[0], source.as_ptr()));
}

#[derive(Debug)]
struct DropWitness {
    index: usize,
    drops: std::rc::Rc<[Cell<usize>; 3]>,
}

impl Drop for DropWitness {
    fn drop(&mut self) {
        let count = &self.drops[self.index];
        count.set(count.get() + 1);
    }
}

type ShortList = frost_core::Rejected<Vec<DropWitness>, frost_core::LengthMismatch>;

fn rejection_is_lossless(reject: impl FnOnce(Vec<DropWitness>) -> ShortList) -> bool {
    let drops = std::rc::Rc::new(std::array::from_fn(|_| Cell::new(0)));
    let input: Vec<_> = (0..drops.len())
        .map(|index| DropWitness {
            index,
            drops: drops.clone(),
        })
        .collect();
    let allocation = input.as_ptr();
    let (returned, error) = reject(input).into_parts();
    let complete = returned.as_ptr() == allocation
        && returned.iter().map(|value| value.index).eq(0..3)
        && (error.expected, error.actual) == (2, 3)
        && drops.iter().all(|count| count.get() == 0);
    drop(returned);
    complete && drops.iter().all(|count| count.get() == 1)
}

#[test]
fn exact_length_rejection_preserves_non_clone_input_and_defers_drops() {
    use frost_core::{ExactLen, TryFreezeWith};

    assert!(rejection_is_lossless(|values| values
        .try_freeze_with(ExactLen::<2>)
        .unwrap_err()));
    assert!(!rejection_is_lossless(|mut values| {
        drop(values.remove(0));
        frost_core::__private::rejected(values, frost_core::__private::length_mismatch(2, 3))
    }));
}
