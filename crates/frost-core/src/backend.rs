//! Public framework dependencies re-exported by `frost-core`, gated by
//! versioned features. Third-party collection crates live in `frost-adapters`
//! and `frost-concurrent`, never in `frost-core`.

#[cfg(feature = "arbitrary-1")]
pub use arbitrary;
#[cfg(feature = "borsh-1")]
pub use borsh;
#[cfg(feature = "rayon-1")]
pub use rayon;
#[cfg(feature = "schemars-1")]
pub use schemars;
#[cfg(feature = "serde-1")]
pub use serde;
