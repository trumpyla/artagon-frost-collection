//! `borsh` 1.x (feature `borsh-1`) for [`Frozen<B>`].

use ::borsh::io::{Read, Result, Write};
use ::borsh::{BorshDeserialize, BorshSerialize};

use crate::{Eligible, Frozen};

impl<B: BorshSerialize> BorshSerialize for Frozen<B> {
    fn serialize<W: Write>(&self, w: &mut W) -> Result<()> {
        self.backend().serialize(w)
    }
}

/// Backend semantics (exact-wrapper rule); eligibility-gated.
impl<B: Eligible + BorshDeserialize> BorshDeserialize for Frozen<B> {
    fn deserialize_reader<R: Read>(r: &mut R) -> Result<Self> {
        B::deserialize_reader(r).map(Frozen::new_unchecked)
    }
}
