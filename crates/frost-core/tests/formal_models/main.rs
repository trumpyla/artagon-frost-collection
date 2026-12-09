//! Finite formal models of the collection-algebra laws in `docs/design/algebra`.
//!
//! Each module owns one chapter. Laws are checked by exhausting a small stated
//! domain against reference definitions written here, not imported from Frost.
//! Domains come from `exhaust` and `itertools`; sampled domains and operation
//! sequences from `proptest` and `proptest-state-machine`.
//! Where Frost implements the operation (frozen set algebra, frozen interior
//! mutability), the same inputs also run through the real types.
//!
//! Each law checker is a function of the operation it checks. Tests apply it to
//! the reference definition, which must pass, and to deliberately wrong
//! definitions, which must fail; that shows the check pins the definition.
//!
//! A passing model covers only its finite domain. It is not a proof and says
//! nothing about operations Frost does not implement yet.
#![cfg(feature = "std")]
#![forbid(unsafe_code)]

// The stored collection families under test, under the name users import.
extern crate frost_stored as frost;

mod bags;
mod bimaps;
mod common;
mod computed;
mod domains;
mod elias_fano;
mod filters;
mod frozen;
mod interval_trees;
mod intervals;
mod lpm;
mod maps;
mod mphf;
mod prefiltered;
mod prefix;
mod relations;
mod sequences;
mod sets;
mod stateful;
mod static_func;
mod weighted;
