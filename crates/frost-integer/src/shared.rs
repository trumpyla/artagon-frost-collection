//! Target-selected shared ownership pointer (`Arc` when pointer-width
//! atomics are available, `Rc` otherwise).
//!
//! Keeps allocating integer storage portable to targets without atomic
//! pointers (such as `thumbv6m-none-eabi`) without manual `Send`/`Sync`
//! implementations.

#[cfg(not(target_has_atomic = "ptr"))]
pub(crate) use alloc::rc::Rc as Shared;
#[cfg(target_has_atomic = "ptr")]
pub(crate) use alloc::sync::Arc as Shared;
