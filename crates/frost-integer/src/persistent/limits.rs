//! Budgets, errors, and diagnostics for [`super::PersistentIntSet`].

use core::fmt;

/// Default maximum number of occupied 2^16-code chunks per result (`65_536`).
pub const DEFAULT_MAX_CHUNKS: u64 = 1 << 16;

/// Default maximum logically reachable chunk payload bytes per result (`64 MiB`).
pub const DEFAULT_MAX_PAYLOAD_BYTES: u64 = 64 * 1024 * 1024;

/// Per-result chunk and payload-byte limits retained by a [`super::PersistentIntSet`].
///
/// Limits bound the number of occupied 2^16-code chunks and the sum of chunk
/// payload buffer bytes logically reachable from one result (`2 * len` bytes
/// for an array container, `8_192` bytes for a bitmap container, `0` bytes for
/// a full 65,536-member container). Shared allocations still count toward every
/// result that reaches them so sharing cannot bypass limits.
///
/// These limits exclude tree directory nodes, reference-count headers,
/// allocator metadata, temporary staging buffers, and memory retained by other
/// historical snapshots.
///
/// Commutative binary operations (`try_union`, `try_intersection`,
/// `try_symmetric_difference`) inherit the componentwise minimum of both
/// operands' limits; `try_difference` inherits the left operand's limits.
/// Explicit `*_with_limits` methods override the inherited limits for their
/// result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PersistentIntSetLimits {
    max_chunks: u64,
    max_payload_bytes: u64,
}

impl PersistentIntSetLimits {
    /// Construct explicit per-result chunk and payload-byte limits.
    pub const fn new(max_chunks: u64, max_payload_bytes: u64) -> Self {
        Self {
            max_chunks,
            max_payload_bytes,
        }
    }

    /// Limits that impose no explicit cap below `u64::MAX`.
    pub const fn unbounded() -> Self {
        Self {
            max_chunks: u64::MAX,
            max_payload_bytes: u64::MAX,
        }
    }

    /// Replace the maximum occupied chunk limit.
    #[must_use]
    pub const fn with_max_chunks(self, max_chunks: u64) -> Self {
        Self { max_chunks, ..self }
    }

    /// Replace the maximum reachable chunk payload-byte limit.
    #[must_use]
    pub const fn with_max_payload_bytes(self, max_payload_bytes: u64) -> Self {
        Self {
            max_payload_bytes,
            ..self
        }
    }

    /// Maximum occupied 2^16-code chunks permitted in one result.
    pub const fn max_chunks(self) -> u64 {
        self.max_chunks
    }

    /// Maximum logically reachable chunk payload bytes permitted in one result.
    pub const fn max_payload_bytes(self) -> u64 {
        self.max_payload_bytes
    }

    /// Componentwise minimum for commutative binary set operations.
    pub(crate) const fn common(self, other: Self) -> Self {
        let max_chunks = if self.max_chunks < other.max_chunks {
            self.max_chunks
        } else {
            other.max_chunks
        };
        let max_payload_bytes = if self.max_payload_bytes < other.max_payload_bytes {
            self.max_payload_bytes
        } else {
            other.max_payload_bytes
        };
        Self {
            max_chunks,
            max_payload_bytes,
        }
    }

    /// Check result chunk count and logical payload bytes against these limits.
    pub(crate) const fn check(
        self,
        chunks: u64,
        payload_bytes: u128,
    ) -> Result<(), PersistentIntSetError> {
        if chunks > self.max_chunks {
            return Err(PersistentIntSetError::ChunkLimit {
                required: chunks,
                max: self.max_chunks,
            });
        }
        if payload_bytes > self.max_payload_bytes as u128 {
            return Err(PersistentIntSetError::PayloadLimit {
                required_bytes: payload_bytes,
                max_bytes: self.max_payload_bytes,
            });
        }
        Ok(())
    }
}

impl Default for PersistentIntSetLimits {
    fn default() -> Self {
        Self {
            max_chunks: DEFAULT_MAX_CHUNKS,
            max_payload_bytes: DEFAULT_MAX_PAYLOAD_BYTES,
        }
    }
}

/// Checked failure returned by [`super::PersistentIntSet`] construction,
/// updates, and algebra.
///
/// Separate from `IntSetError` so enabling `persistent-int-set` never alters
/// any existing error type's representation (`CR-DEP-1`). No variant promises
/// recovery from allocator out-of-memory aborts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PersistentIntSetError {
    /// A key did not survive its observed encode/decode round trip.
    CodecRoundTrip {
        /// Zero-based input position.
        index: usize,
    },
    /// An encoded input was rejected by its key type.
    InvalidCode {
        /// Zero-based position in the validation pass.
        index: usize,
    },
    /// Decoding and re-encoding changed an accepted code.
    NonCanonicalCode {
        /// Zero-based position in the validation pass.
        index: usize,
    },
    /// Adjacent distinct codes did not decode to strictly ascending keys.
    NonMonotonicEncoding {
        /// Position in the normalized code sequence.
        index: usize,
    },
    /// The resulting cardinality exceeds the public `u64` domain.
    CardinalityOverflow,
    /// The result requires more occupied 2^16-code chunks than allowed.
    ChunkLimit {
        /// Required occupied chunks for the candidate result.
        required: u64,
        /// Configured chunk limit.
        max: u64,
    },
    /// The result requires more reachable chunk payload bytes than allowed.
    PayloadLimit {
        /// Required logical chunk payload bytes, computed in `u128`.
        required_bytes: u128,
        /// Configured byte limit.
        max_bytes: u64,
    },
}

impl fmt::Display for PersistentIntSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CodecRoundTrip { index } => {
                write!(f, "integer key at input {index} did not round-trip")
            }
            Self::InvalidCode { index } => {
                write!(f, "invalid integer code at validation position {index}")
            }
            Self::NonCanonicalCode { index } => {
                write!(
                    f,
                    "noncanonical integer code at validation position {index}"
                )
            }
            Self::NonMonotonicEncoding { index } => write!(
                f,
                "integer codec violates ascending order at normalized position {index}"
            ),
            Self::CardinalityOverflow => {
                f.write_str("persistent integer set cardinality exceeds u64")
            }
            Self::ChunkLimit { required, max } => {
                write!(
                    f,
                    "persistent integer set requires {required} chunks; limit is {max}"
                )
            }
            Self::PayloadLimit {
                required_bytes,
                max_bytes,
            } => write!(
                f,
                "persistent integer set requires {required_bytes} payload bytes; limit is {max_bytes}"
            ),
        }
    }
}

impl core::error::Error for PersistentIntSetError {}

/// Structural diagnostics for a [`super::PersistentIntSet`].
///
/// `payload_bytes` sums the logical chunk payload buffers reachable from this
/// version (`2 * len` for arrays, `8_192` for bitmaps, `0` for full chunks),
/// excluding directory nodes, reference headers, allocator overhead, and other
/// retained versions. It is a deterministic structural accounting quantity, not
/// a measured resident-memory figure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PersistentIntSetStats {
    /// Total number of logical members.
    pub cardinality: u64,
    /// Number of occupied 2^16-code chunks.
    pub chunk_count: u64,
    /// Sum of logical chunk payload bytes reachable from this root.
    pub payload_bytes: u128,
    /// Height of the persistent directory tree (`0` when empty, `1` for a single leaf).
    pub tree_height: u32,
}
