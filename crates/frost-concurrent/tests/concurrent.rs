//! Live backend contracts and frozen snapshot publication tests.
#![forbid(unsafe_code)]

// The package under test, under the name its users import.
#[allow(
    unused_extern_crates,
    reason = "used by feature-gated concurrent test modules"
)]
extern crate frost_concurrent as frost;

#[path = "concurrent/live.rs"]
mod live;

#[cfg(feature = "arc-swap-1")]
#[path = "concurrent/snapshot.rs"]
mod snapshot;
