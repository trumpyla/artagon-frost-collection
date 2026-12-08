//! Construction errors.

use core::fmt;

use frost_core::NotSortedUnique;

/// Why a prefix trie cannot be built from the given keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PrefixBuildError {
    /// The keys are not in strictly ascending byte order, or a key repeats.
    NotSortedUnique(NotSortedUnique),
    /// The trie would need more than `u32::MAX` nodes, label bytes, or keys.
    CapacityExceeded,
}

impl fmt::Display for PrefixBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSortedUnique(error) => fmt::Display::fmt(error, f),
            Self::CapacityExceeded => {
                f.write_str("the prefix trie needs more than u32::MAX nodes, label bytes, or keys")
            }
        }
    }
}

impl core::error::Error for PrefixBuildError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::NotSortedUnique(error) => Some(error),
            Self::CapacityExceeded => None,
        }
    }
}

/// First index `i >= 1` whose bytes do not strictly exceed those of `i - 1`.
pub(crate) fn first_unsorted<T>(items: &[T], bytes: impl Fn(&T) -> &[u8]) -> Option<usize> {
    (1..items.len()).find(|&i| bytes(&items[i - 1]) >= bytes(&items[i]))
}
