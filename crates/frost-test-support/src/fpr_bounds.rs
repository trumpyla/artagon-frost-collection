//! Deterministic false-positive-rate (`FPR`) calibration envelopes, space
//! ceilings, and constant-hash collision test wrappers for Phase E6
//! probabilistic filters (`design/05` §6.2, `design/04` §5.1).
//!
//! Nothing in this module depends on a Frost library crate (`CR-BOUND-1`).

use std::fmt;
use std::hash::{Hash, Hasher};

/// Constant 64-bit word written to every [`Hasher`] by [`ConstantHashKey`].
pub const CONSTANT_HASH_WORD: u64 = 0;

/// Alias for [`FprBounds`] for callers referring to a two-sided FPR envelope.
pub type FprEnvelope = FprBounds;

/// Failure returned when a filter calibration run violates its [`FprBounds`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FprCheckFailure {
    /// At least one inserted member probed `false` (`[FILTER-NO-FN]` violation).
    FalseNegatives {
        /// Number of inserted keys that erroneously probed negative.
        fn_count: usize,
    },
    /// Observed false-positive count fell below the two-sided lower bound.
    FalsePositivesBelowMin {
        /// Observed false positives across the absent query batch.
        fp_count: usize,
        /// Required inclusive minimum false positives.
        min_fp: usize,
    },
    /// Observed false-positive count exceeded the allowed upper bound.
    FalsePositivesAboveMax {
        /// Observed false positives across the absent query batch.
        fp_count: usize,
        /// Inclusive upper bound enforced by this check.
        max_fp: usize,
        /// Optional engineering upper cap when distinct from `max_fp`.
        upper_cap: Option<usize>,
    },
    /// Reported `bits_per_key` was `NaN`, infinite, or negative.
    InvalidBitsPerKey {
        /// Invalid `bits_per_key` observation.
        bits_per_key: f64,
    },
    /// Reported `bits_per_key` exceeded the normative ceiling.
    BitsPerKeyExceeded {
        /// Observed `bits_per_key`.
        bits_per_key: f64,
        /// Inclusive normative maximum `bits_per_key`.
        max_bits_per_key: f64,
    },
}

impl fmt::Display for FprCheckFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::FalseNegatives { fn_count } => {
                write!(f, "expected 0 false negatives, observed {fn_count}")
            }
            Self::FalsePositivesBelowMin { fp_count, min_fp } => {
                write!(
                    f,
                    "false-positive count {fp_count} is below inclusive minimum {min_fp}"
                )
            }
            Self::FalsePositivesAboveMax {
                fp_count,
                max_fp,
                upper_cap: Some(cap),
            } => {
                write!(
                    f,
                    "false-positive count {fp_count} exceeds inclusive maximum {max_fp} (engineering cap {cap})"
                )
            }
            Self::FalsePositivesAboveMax {
                fp_count,
                max_fp,
                upper_cap: None,
            } => {
                write!(
                    f,
                    "false-positive count {fp_count} exceeds inclusive maximum {max_fp}"
                )
            }
            Self::InvalidBitsPerKey { bits_per_key } => {
                write!(
                    f,
                    "bits_per_key must be finite and non-negative, got {bits_per_key}"
                )
            }
            Self::BitsPerKeyExceeded {
                bits_per_key,
                max_bits_per_key,
            } => {
                write!(
                    f,
                    "bits_per_key {bits_per_key:.4} exceeds inclusive maximum {max_bits_per_key:.4}"
                )
            }
        }
    }
}

impl std::error::Error for FprCheckFailure {}

/// Deterministic CI calibration envelope for a Phase E6 probabilistic filter
/// (`design/05` §6.2).
///
/// Enforces:
/// 1. `fn_count == 0` (mandatory zero false negatives `[FILTER-NO-FN]`),
/// 2. finite non-negative `bits_per_key <= max_bits_per_key`, and
/// 3. two-sided false-positive count `fp_count in min_fp..=max_fp` across
///    `query_len` independent absent queries (with an optional looser
///    engineering `upper_cap` via [`FprBounds::check_within_upper_cap`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FprBounds {
    /// Human-readable name of the filter family and target regime.
    pub name: &'static str,
    /// Primary normative build key count `n`.
    pub primary_build_len: usize,
    /// Optional secondary calibrated build key count (for `Xor8` and `Xor16`).
    pub secondary_build_len: Option<usize>,
    /// Required independent absent-key query batch size `Q`.
    pub query_len: usize,
    /// Optional per-block distinct bit-probe count `k` (`BlockedBloom` only).
    pub hash_probes: Option<u32>,
    /// Inclusive lower bound on observed false positives over `query_len` absent queries.
    pub min_fp: usize,
    /// Inclusive statistical upper bound (`~5-sigma` / §6.2 envelope) on false positives.
    pub max_fp: usize,
    /// Optional engineering upper cap (`BlockedBloom` only).
    pub upper_cap: Option<usize>,
    /// Inclusive normative upper bound on retained filter bits per key.
    pub max_bits_per_key: f64,
}

impl FprBounds {
    /// Return the engineering upper cap if configured, or `max_fp` otherwise.
    pub const fn effective_upper_cap(&self) -> usize {
        match self.upper_cap {
            Some(cap) => cap,
            None => self.max_fp,
        }
    }

    /// Return `true` when `n` matches `primary_build_len` or `secondary_build_len`.
    pub const fn accepts_build_len(&self, n: usize) -> bool {
        if n == self.primary_build_len {
            return true;
        }
        match self.secondary_build_len {
            Some(secondary) => n == secondary,
            None => false,
        }
    }

    /// Validate `(fn_count, fp_count, bits_per_key)` against the binding
    /// two-sided `[min_fp, max_fp]` envelope and `max_bits_per_key` ceiling.
    ///
    /// # Errors
    ///
    /// Returns [`FprCheckFailure`] if `fn_count > 0`, `bits_per_key` is `NaN`,
    /// infinite, negative, or above `max_bits_per_key`, or `fp_count` lies
    /// outside `min_fp..=max_fp`.
    #[allow(clippy::similar_names)]
    pub fn check(
        &self,
        fn_count: usize,
        fp_count: usize,
        bits_per_key: f64,
    ) -> Result<(), FprCheckFailure> {
        self.check_with_upper(fn_count, fp_count, bits_per_key, self.max_fp)
    }

    /// Validate `(fn_count, fp_count, bits_per_key)` using
    /// [`FprBounds::effective_upper_cap`] (`upper_cap.unwrap_or(max_fp)`) as
    /// the upper false-positive ceiling while preserving `fn_count == 0`,
    /// `fp_count >= min_fp`, and `bits_per_key <= max_bits_per_key`.
    ///
    /// # Errors
    ///
    /// Returns [`FprCheckFailure`] on any false negative, invalid or excessive
    /// `bits_per_key`, `fp_count < min_fp`, or `fp_count > effective_upper_cap()`.
    #[allow(clippy::similar_names)]
    pub fn check_within_upper_cap(
        &self,
        fn_count: usize,
        fp_count: usize,
        bits_per_key: f64,
    ) -> Result<(), FprCheckFailure> {
        self.check_with_upper(fn_count, fp_count, bits_per_key, self.effective_upper_cap())
    }

    #[allow(clippy::similar_names)]
    fn check_with_upper(
        &self,
        fn_count: usize,
        fp_count: usize,
        bits_per_key: f64,
        allowed_max_fp: usize,
    ) -> Result<(), FprCheckFailure> {
        if fn_count != 0 {
            return Err(FprCheckFailure::FalseNegatives { fn_count });
        }
        if !bits_per_key.is_finite() || bits_per_key < 0.0 {
            return Err(FprCheckFailure::InvalidBitsPerKey { bits_per_key });
        }
        if bits_per_key > self.max_bits_per_key {
            return Err(FprCheckFailure::BitsPerKeyExceeded {
                bits_per_key,
                max_bits_per_key: self.max_bits_per_key,
            });
        }
        if fp_count < self.min_fp {
            return Err(FprCheckFailure::FalsePositivesBelowMin {
                fp_count,
                min_fp: self.min_fp,
            });
        }
        if fp_count > allowed_max_fp {
            return Err(FprCheckFailure::FalsePositivesAboveMax {
                fp_count,
                max_fp: allowed_max_fp,
                upper_cap: self.upper_cap,
            });
        }
        Ok(())
    }

    /// Assert that `(fn_count, fp_count, bits_per_key)` satisfies [`FprBounds::check`].
    ///
    /// # Panics
    ///
    /// Panics with the filter configuration name and [`FprCheckFailure`] diagnostic
    /// if any bound fails.
    #[allow(clippy::similar_names)]
    #[track_caller]
    pub fn assert_valid(&self, fn_count: usize, fp_count: usize, bits_per_key: f64) {
        if let Err(failure) = self.check(fn_count, fp_count, bits_per_key) {
            panic!("{} failed FPR bounds check: {failure}", self.name);
        }
    }
}

/// Normative §6.2 calibration bounds for `FrozenBinaryFuse8`:
/// `n = 100,000`, `Q = 100,000`, `bits/key <= 9.6`, `FN == 0`, `FP in [290, 500]`
/// (`Binomial(100_000, 1/256)`, mean `390.6`, SD `19.73`).
pub const FUSE8_BOUNDS: FprBounds = FprBounds {
    name: "FrozenBinaryFuse8",
    primary_build_len: 100_000,
    secondary_build_len: None,
    query_len: 100_000,
    hash_probes: None,
    min_fp: 290,
    max_fp: 500,
    upper_cap: None,
    max_bits_per_key: 9.6,
};

/// Normative §6.2 calibration bounds for `FrozenXor8`:
/// `n = 4,000` (and `100,000`), `Q = 100,000`, `bits/key <= 10.2`, `FN == 0`,
/// `FP in [290, 500]` (`Binomial(100_000, 1/256)`, mean `390.6`, SD `19.73`).
pub const XOR8_BOUNDS: FprBounds = FprBounds {
    name: "FrozenXor8",
    primary_build_len: 4_000,
    secondary_build_len: Some(100_000),
    query_len: 100_000,
    hash_probes: None,
    min_fp: 290,
    max_fp: 500,
    upper_cap: None,
    max_bits_per_key: 10.2,
};

/// Normative §6.2 calibration bounds for `FrozenBinaryFuse16`:
/// `n = 100,000`, `Q = 1,000,000`, `bits/key <= 19.2`, `FN == 0`, `FP in [0, 45]`
/// (`Binomial(1_000_000, 1/65536)`, mean `15.26`, SD `3.91`).
pub const FUSE16_BOUNDS: FprBounds = FprBounds {
    name: "FrozenBinaryFuse16",
    primary_build_len: 100_000,
    secondary_build_len: None,
    query_len: 1_000_000,
    hash_probes: None,
    min_fp: 0,
    max_fp: 45,
    upper_cap: None,
    max_bits_per_key: 19.2,
};

/// Normative §6.2 calibration bounds for `FrozenXor16`:
/// `n = 4,000` (and `100,000`), `Q = 1,000,000`, `bits/key <= 20.4`, `FN == 0`,
/// `FP in [0, 45]` (`Binomial(1_000_000, 1/65536)`, mean `15.26`, SD `3.91`).
pub const XOR16_BOUNDS: FprBounds = FprBounds {
    name: "FrozenXor16",
    primary_build_len: 4_000,
    secondary_build_len: Some(100_000),
    query_len: 1_000_000,
    hash_probes: None,
    min_fp: 0,
    max_fp: 45,
    upper_cap: None,
    max_bits_per_key: 20.4,
};

/// Normative §6.2 calibration bounds for `FrozenBlockedBloom` at `10 bits/key`:
/// `n = 100,000`, `Q = 100,000`, `k = 7` distinct bits per 512-bit block,
/// `bits/key <= 10.5`, `FN == 0`, two-sided 5-sigma `FP in [805, 1,114]`
/// (`p0 = 0.009597`, mean `959.7`, SD `30.83`), engineering upper cap `<= 1,150`.
pub const BLOCKED_BLOOM_10_BOUNDS: FprBounds = FprBounds {
    name: "FrozenBlockedBloom(10 b/k, k=7)",
    primary_build_len: 100_000,
    secondary_build_len: None,
    query_len: 100_000,
    hash_probes: Some(7),
    min_fp: 805,
    max_fp: 1_114,
    upper_cap: Some(1_150),
    max_bits_per_key: 10.5,
};

/// Normative §6.2 calibration bounds for `FrozenBlockedBloom` at `12 bits/key`:
/// `n = 100,000`, `Q = 100,000`, `k = 8` distinct bits per 512-bit block,
/// `bits/key <= 12.5`, `FN == 0`, two-sided 5-sigma `FP in [307, 509]`
/// (`p0 = 0.004079`, mean `407.9`, SD `20.16`), engineering upper cap `<= 550`.
pub const BLOCKED_BLOOM_12_BOUNDS: FprBounds = FprBounds {
    name: "FrozenBlockedBloom(12 b/k, k=8)",
    primary_build_len: 100_000,
    secondary_build_len: None,
    query_len: 100_000,
    hash_probes: Some(8),
    min_fp: 307,
    max_fp: 509,
    upper_cap: Some(550),
    max_bits_per_key: 12.5,
};

/// All six normative §6.2 filter calibration envelopes in canonical table order.
pub const ALL_NORMATIVE_FPR_BOUNDS: [FprBounds; 6] = [
    FUSE8_BOUNDS,
    XOR8_BOUNDS,
    FUSE16_BOUNDS,
    XOR16_BOUNDS,
    BLOCKED_BLOOM_10_BOUNDS,
    BLOCKED_BLOOM_12_BOUNDS,
];

/// Plain-data key wrapper that delegates `PartialEq`, `Eq`, `PartialOrd`, and
/// `Ord` faithfully to `T` while its [`Hash`] implementation always writes a
/// single constant (`0_u64`).
///
/// Exercises pathological full-collision inputs in Phase E6 filters (`T63`,
/// `design/04` §5.1): filters must count `exact_len` as the distinct logical
/// key count (`Eq`) prior to hash-digest deduplication for peeling while still
/// guaranteeing `0` false negatives (`[FILTER-NO-FN]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConstantHashKey<T>(pub T);

impl<T> ConstantHashKey<T> {
    /// Wrap `value` in a constant-hashing key.
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Borrow the inner value.
    pub const fn get(&self) -> &T {
        &self.0
    }

    /// Unwrap and return the inner value.
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> Hash for ConstantHashKey<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(CONSTANT_HASH_WORD);
    }
}

impl<T> From<T> for ConstantHashKey<T> {
    fn from(value: T) -> Self {
        Self(value)
    }
}

impl<T> AsRef<T> for ConstantHashKey<T> {
    fn as_ref(&self) -> &T {
        &self.0
    }
}
