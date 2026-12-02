//! Value domains, order-preserving word codecs, canonical cuts, intervals,
//! and temporal domains for Frost.
//!
//! This package is a Tier 0 `#![no_std]` leaf with zero required allocations
//! and `#![forbid(unsafe_code)]`. It is internal: depend on
//! `frost-collections` (imported as `frost`) via the `domain` feature.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
