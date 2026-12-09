//! Deterministic construction policy and error types for approximate filters.

use core::error::Error;
use core::fmt;

/// Default deterministic seed (`"FROSTFLT"` in ASCII).
pub(crate) const DEFAULT_SEED: u64 = 0x4652_4f53_5446_4c54;

/// Default maximum number of deterministic retries after the initial attempt.
pub(crate) const DEFAULT_MAX_RETRIES: u32 = 32;

/// Deterministic construction settings for frozen approximate membership filters.
///
/// Construction is deterministic for a fixed `FilterPolicy` and input sequence.
/// Peeling filters try attempt `0` with [`seed`](Self::seed) and derive up to
/// [`max_retries`](Self::max_retries) subsequent seeds deterministically before
/// returning [`FilterError::RetryExhausted`].
///
/// # Security notice
///
/// The default seed is public and intended for deterministic testing and
/// benign workloads. For untrusted inputs or denylists, supply a per-deployment
/// secret seed via [`with_seed`](Self::with_seed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FilterPolicy {
    seed: u64,
    max_retries: u32,
}

impl FilterPolicy {
    /// Policy with the default deterministic seed (`0x4652_4f53_5446_4c54`) and
    /// `32` retry attempts.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            seed: DEFAULT_SEED,
            max_retries: DEFAULT_MAX_RETRIES,
        }
    }

    /// Returns a policy using `seed` as the initial hashing seed.
    #[must_use]
    pub const fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Returns a policy allowing at most `max_retries` deterministic retries
    /// after the initial attempt (`0` runs one attempt).
    #[must_use]
    pub const fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// Initial hashing seed.
    #[must_use]
    pub const fn seed(self) -> u64 {
        self.seed
    }

    /// Maximum number of retries after the initial attempt.
    #[must_use]
    pub const fn max_retries(self) -> u32 {
        self.max_retries
    }
}

impl Default for FilterPolicy {
    fn default() -> Self {
        Self::new()
    }
}

/// Reason a frozen approximate filter or configuration could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FilterError {
    /// Filter layout exceeded checked size limits or fallible reservation failed.
    CapacityExceeded,
    /// Every allowed peeling attempt failed to construct the filter.
    RetryExhausted {
        /// Total number of construction attempts tried (`1 + max_retries`).
        attempts: u64,
    },
    /// Bit budget per key is zero or otherwise invalid.
    InvalidBitsPerKey,
    /// Target false-positive rate is outside `(0.0, 1.0)` or non-finite.
    InvalidTargetFpr,
    /// Requested target false-positive rate cannot be met within representable
    /// filter sizing and modeled digest-collision bounds.
    TargetFprUnattainable,
}

impl fmt::Display for FilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapacityExceeded => f.write_str("filter layout capacity exceeded"),
            Self::RetryExhausted { attempts } => {
                write!(f, "filter construction failed after {attempts} attempts")
            }
            Self::InvalidBitsPerKey => f.write_str("bits per key must be greater than zero"),
            Self::InvalidTargetFpr => {
                f.write_str("target false-positive rate must satisfy 0.0 < p < 1.0")
            }
            Self::TargetFprUnattainable => f.write_str(
                "target false-positive rate is unattainable within representable sizing",
            ),
        }
    }
}

impl Error for FilterError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_defaults_and_builders() {
        let default = FilterPolicy::default();
        assert_eq!(default, FilterPolicy::new());
        assert_eq!(default.seed(), 0x4652_4f53_5446_4c54);
        assert_eq!(default.max_retries(), 32);

        let custom = default.with_seed(7).with_max_retries(0);
        assert_eq!(custom.seed(), 7);
        assert_eq!(custom.max_retries(), 0);
    }

    #[test]
    fn error_display_and_error_trait() {
        let errors: [&dyn Error; 5] = [
            &FilterError::CapacityExceeded,
            &FilterError::RetryExhausted { attempts: 33 },
            &FilterError::InvalidBitsPerKey,
            &FilterError::InvalidTargetFpr,
            &FilterError::TargetFprUnattainable,
        ];
        for err in errors {
            assert_ne!(alloc::format!("{err}"), "");
        }
    }
}
