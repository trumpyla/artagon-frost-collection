//! Deterministic construction policy and rejection reasons for minimal perfect
//! hash structures.

use core::fmt;

/// Default deterministic seed (`"FROSTMPH"` in ASCII).
pub const DEFAULT_SEED: u64 = 0x4652_4f53_544d_5048;

/// Default maximum number of deterministic seed retries after the initial seed.
pub const DEFAULT_MAX_RETRIES: usize = 32;

/// Default maximum pilot value tested per bucket before advancing to the next
/// seed attempt.
pub const DEFAULT_MAX_PILOT: u32 = 65_536;

/// Deterministic construction settings for [`MphfIndex`](crate::MphfIndex),
/// [`FrozenMphfSet`](crate::FrozenMphfSet),
/// [`FrozenMphfMap`](crate::FrozenMphfMap), and
/// [`MphfBimapSide`](crate::MphfBimapSide).
///
/// Construction is deterministic for a fixed `MphfPolicy` and input sequence:
/// if the initial `seed` fails to place every bucket within `max_pilot`, the
/// builder derives up to `max_retries` subsequent seeds deterministically
/// before returning [`MphfError::RetryExhausted`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MphfPolicy {
    seed: u64,
    max_retries: usize,
    max_pilot: u32,
}

impl MphfPolicy {
    /// Policy with deterministic default seed, 32 seed retries, and 65,536
    /// candidate pilots per bucket.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            seed: DEFAULT_SEED,
            max_retries: DEFAULT_MAX_RETRIES,
            max_pilot: DEFAULT_MAX_PILOT,
        }
    }

    /// Returns a policy with `seed` as the starting seed.
    #[must_use]
    pub const fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Returns a policy allowing at most `max_retries` deterministic seed
    /// retries after the initial attempt.
    #[must_use]
    pub const fn with_max_retries(mut self, max_retries: usize) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// Returns a policy searching pilot values `0..=max_pilot` per bucket.
    #[must_use]
    pub const fn with_max_pilot(mut self, max_pilot: u32) -> Self {
        self.max_pilot = max_pilot;
        self
    }

    /// Starting deterministic seed.
    #[must_use]
    pub const fn seed(self) -> u64 {
        self.seed
    }

    /// Maximum number of retries after the initial seed attempt.
    #[must_use]
    pub const fn max_retries(self) -> usize {
        self.max_retries
    }

    /// Maximum pilot value tested per bucket.
    #[must_use]
    pub const fn max_pilot(self) -> u32 {
        self.max_pilot
    }
}

impl Default for MphfPolicy {
    fn default() -> Self {
        Self::new()
    }
}

/// Reason a minimal perfect hash index or collection could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MphfError {
    /// Input positions `first < second` hold equivalent keys.
    DuplicateKey {
        /// Earlier input position.
        first: usize,
        /// Later input position.
        second: usize,
    },
    /// Every allowed deterministic seed attempt exhausted its pilot search
    /// budget without finding a collision-free placement.
    RetryExhausted {
        /// Total number of seed attempts tried (`1 + max_retries`).
        attempts: usize,
    },
    /// Key count or internal index storage exceeded representable limits.
    CapacityExceeded,
}

impl fmt::Display for MphfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateKey { first, second } => {
                write!(
                    f,
                    "input positions {first} and {second} hold equivalent keys"
                )
            }
            Self::RetryExhausted { attempts } => {
                write!(
                    f,
                    "minimal perfect hash construction exhausted {attempts} deterministic seed attempt(s)"
                )
            }
            Self::CapacityExceeded => {
                f.write_str("minimal perfect hash index exceeded capacity limits")
            }
        }
    }
}

impl core::error::Error for MphfError {}
