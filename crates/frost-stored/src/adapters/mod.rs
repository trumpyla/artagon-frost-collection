//! Framework adapters for `frost-stored`'s mutable/frozen families and adaptive
//! profiles (`serde-1`, `rayon-1`, `arbitrary-1`, `borsh-1`, `schemars-1`).

#[cfg(feature = "serde-1")]
pub mod serde;

#[cfg(feature = "rayon-1")]
pub mod rayon;

#[cfg(feature = "arbitrary-1")]
mod arbitrary;

#[cfg(feature = "borsh-1")]
mod borsh;

#[cfg(feature = "schemars-1")]
mod schemars;
