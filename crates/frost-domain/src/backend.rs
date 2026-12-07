//! Version-matched optional temporal crate re-exports (`jiff`, `time`).

#[cfg(feature = "jiff-0_2")]
pub use ::jiff;

#[cfg(feature = "time-0_3")]
pub use ::time;
