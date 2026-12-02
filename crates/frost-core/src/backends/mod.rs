//! Audited standard-library backends owned by `frost-core`.
//!
//! Third-party non-concurrent collection adapters live in `frost-adapters`;
//! live concurrent backends live in `frost-concurrent`.

mod array;

#[cfg(feature = "alloc")]
mod std_seq;

#[cfg(feature = "alloc")]
mod std_btree;

#[cfg(feature = "std")]
mod std_hash;
