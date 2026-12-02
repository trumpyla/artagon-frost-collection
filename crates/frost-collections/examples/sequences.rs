//! Preserve inline storage or explicitly shrink/freeze it through transparent adapters.
#![forbid(unsafe_code)]

use frost::adapters::{ArrayVecAdapter, SmallVecAdapter};
use frost::backend::{arrayvec::ArrayVec, smallvec::SmallVec};
use frost::prelude::*;
use frost::write::TryPush;

fn main() {
    let mut fixed = ArrayVecAdapter::new(ArrayVec::<u32, 2>::new());
    TryPush::try_push(&mut fixed, 2).unwrap();
    TryPush::try_push(&mut fixed, 3).unwrap();
    assert_eq!(TryPush::try_push(&mut fixed, 5).unwrap_err().value, 5);
    let frozen = fixed.seal();
    assert_eq!(frozen.iter().sum::<u32>(), 5);

    let mut small = SmallVec::<[u32; 4]>::new();
    small.extend([2, 3]);
    let frozen = SmallVecAdapter::new(small).seal();
    assert!(!frozen.spilled());
    let shrunk = frozen.into_inner().freeze_with(Shrink);
    assert_eq!(shrunk.as_ref(), &[2, 3]);
}

#[test]
fn example() {
    main();
}
