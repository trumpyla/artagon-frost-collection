//! Stored bidirectional maps. Each endpoint owns one key per pair.

use core::fmt;

mod frozen;
#[cfg(feature = "std")]
mod hashed;
mod mutable;
mod ordered;
mod side;

pub use frozen::{BimapSet, FrozenBimap};
#[cfg(feature = "std")]
pub use hashed::HashedBimapSide;
#[cfg(feature = "std")]
pub use mutable::MutableHashBimap;
pub use mutable::MutableOrderedBimap;
pub use ordered::OrderedBimapSide;

/// Why a bimap constructor, insertion, or union was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BimapConflict {
    /// Two pairs have equivalent left endpoints.
    LeftConflict {
        /// Index of the first pair.
        first: usize,
        /// Index of the second pair.
        second: usize,
    },
    /// Two pairs have equivalent right endpoints.
    RightConflict {
        /// Index of the first pair.
        first: usize,
        /// Index of the second pair.
        second: usize,
    },
    /// Both endpoints conflict. An exact duplicate is included in strict builds.
    BothConflict {
        /// The two indices witnessing the left conflict.
        left: (usize, usize),
        /// The two indices witnessing the right conflict.
        right: (usize, usize),
    },
    /// An endpoint index could not reserve capacity.
    CapacityExceeded,
}

impl BimapConflict {
    fn from_witnesses(left: Option<(usize, usize)>, right: Option<(usize, usize)>) -> Option<Self> {
        match (left, right) {
            (Some(left), Some(right)) => Some(Self::BothConflict { left, right }),
            (Some((first, second)), None) => Some(Self::LeftConflict { first, second }),
            (None, Some((first, second))) => Some(Self::RightConflict { first, second }),
            (None, None) => None,
        }
    }
}

impl fmt::Display for BimapConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LeftConflict { first, second } => {
                write!(f, "pairs {first} and {second} share a left endpoint")
            }
            Self::RightConflict { first, second } => {
                write!(f, "pairs {first} and {second} share a right endpoint")
            }
            Self::BothConflict { left, right } => {
                write!(
                    f,
                    "left endpoints conflict at {left:?}, right endpoints at {right:?}"
                )
            }
            Self::CapacityExceeded => f.write_str("bimap index capacity exceeded"),
        }
    }
}

impl core::error::Error for BimapConflict {}
