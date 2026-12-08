//! The `Prefix` profile marker.

/// Selects frozen prefix tries for byte-string and UTF-8 keys.
///
/// `Prefix` is a frozen-only profile. Wave `E5.2` (`T52`) implements the
/// frozen set, map, and bimap-side profile projections for it in this
/// package. No mutable set or mutable map profile is planned: a
/// `MutableSet<_, Prefix>` or `MutableMap<_, _, Prefix>` fails with `E0277`.
///
/// This revision defines the marker only. It has no profile projection yet.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Prefix;
