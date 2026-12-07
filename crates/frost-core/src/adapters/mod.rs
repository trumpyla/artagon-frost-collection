//! Framework adapters owned by `frost-core`: `Frozen<B>` implementations and
//! shared `serde` strict-decoding traits.
//!
//! Family and adaptive implementations live in `frost-stored`; third-party
//! transparent adapter implementations live in `frost-adapters`.

#[cfg(feature = "serde-1")]
pub mod serde;

#[cfg(feature = "rayon-1")]
mod rayon;

#[cfg(feature = "arbitrary-1")]
mod arbitrary;

#[cfg(feature = "borsh-1")]
mod borsh;

#[cfg(feature = "schemars-1")]
mod schemars;
