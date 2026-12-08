//! Longest-prefix matching for canonical bit prefixes.
//!
//! Frozen Patricia tables preserve each stored rule and its hierarchy.
//! Exact prefix lookup and address coverage use separate methods.

extern crate alloc;

#[cfg(feature = "interval")]
mod bridge;
#[cfg(any(feature = "cidr-0_3", feature = "ipnet-2"))]
mod interop;
mod prefix;
mod table;

pub use prefix::{BitNet, BitPrefix, BitWord, Ipv4Net, Ipv6Net, PrefixError};
pub use table::{BatchLpm, FrozenLpmMap, FrozenLpmSet, LpmBuildError};

/// Construction policy for frozen longest-prefix-match tables.
///
/// The compact policy selects a compressed Patricia table. The optional IPv4
/// stride-table policy is deferred pending calibration.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct LpmPolicy;

impl LpmPolicy {
    /// Selects the compact Patricia representation.
    #[must_use]
    pub const fn compact() -> Self {
        Self
    }
}
