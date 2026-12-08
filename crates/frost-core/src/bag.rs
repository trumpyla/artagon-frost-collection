//! Shared bag count errors.

use core::fmt;

/// A multiplicity, or the total of a bag, would exceed `u64::MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BagCountOverflow;

impl fmt::Display for BagCountOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bag count exceeds u64::MAX")
    }
}

impl core::error::Error for BagCountOverflow {}
