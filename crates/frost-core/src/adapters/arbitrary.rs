//! `arbitrary` 1.x (feature `arbitrary-1`) for [`Frozen<B>`].

use ::arbitrary::{Arbitrary, Result, Unstructured};

use crate::{Eligible, Frozen};

impl<'a, B: Eligible + Arbitrary<'a>> Arbitrary<'a> for Frozen<B> {
    fn arbitrary(u: &mut Unstructured<'a>) -> Result<Self> {
        B::arbitrary(u).map(Frozen::new_unchecked)
    }
    fn arbitrary_take_rest(u: Unstructured<'a>) -> Result<Self> {
        B::arbitrary_take_rest(u).map(Frozen::new_unchecked)
    }
    fn size_hint(depth: usize) -> (usize, Option<usize>) {
        B::size_hint(depth)
    }
}
