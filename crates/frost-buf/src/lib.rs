//! Fixed-capacity inline storage with explicit ownership invariants for Frost.
//!
//! This Tier 0 `#![no_std]` + `alloc` crate is the **sole** workspace package
//! permitted to contain `unsafe` code (`CRATES.md` `CR-BOUND-3`). All `unsafe`
//! blocks live in `src/buf.rs` with single-operation `SAFETY` invariants; this
//! crate root, its integration tests, and its Kani proof harness stay safe.
//!
//! This package is internal. Depend on `frost-collections` (imported as `frost`)
//! rather than on `frost-buf` directly.
#![no_std]
#![deny(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

mod buf;

pub use buf::{InlineBuf, InlineIntoIter};
