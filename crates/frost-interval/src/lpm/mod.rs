//! Longest-prefix matching for canonical bit prefixes.
//!
//! The `lpm` feature makes the construction policy available without any
//! third-party dependencies. Prefix types, frozen tables, and queries will
//! follow in the CIDR/LPM implementation.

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
