//! Explicit conversions between [`PersistentIntSet`] and
//! [`FrozenIntSet`](crate::integer::FrozenIntSet), compiled when both
//! `persistent-int-set` and `int-set` are active (`ADR-0024`).
//!
//! Conversions stay explicit and never alter `FrozenIntSet`'s fixed candidate
//! set or `IntSetError`.

use alloc::vec::Vec;

use frost_domain::IntWord as _;

use crate::integer::{FrozenIntSet, IntKey, IntSetError, IntSetPolicy};
use crate::layout::{ARRAY_MAX, LOW_BITS, SPAN};
use crate::shared::Shared;

use super::PersistentIntSet;
use super::container::{Container, boxed_words};
use super::limits::{PersistentIntSetError, PersistentIntSetLimits};
use super::tree::from_sorted_chunks;

impl<K: IntKey> PersistentIntSet<K> {
    /// Convert a [`FrozenIntSet`] into a [`PersistentIntSet`] under explicit
    /// per-result `limits`.
    ///
    /// Streams coalesced encoded runs directly from `set` without decoding
    /// logical keys, normalizing every 2^16-code chunk canonically before
    /// enforcing `limits`.
    ///
    /// # Errors
    /// Returns [`PersistentIntSetError::ChunkLimit`] or
    /// [`PersistentIntSetError::PayloadLimit`] if the converted tree exceeds
    /// `limits`.
    pub fn try_from_frozen(
        set: &FrozenIntSet<K>,
        limits: PersistentIntSetLimits,
    ) -> Result<Self, PersistentIntSetError> {
        let mut chunks: Vec<(u64, Shared<Container>)> = Vec::new();
        let mut active_prefix: Option<u64> = None;
        let mut active_runs: Vec<(u16, u16)> = Vec::new();

        for (lo_word, hi_word) in set.word_runs() {
            let mut cur = lo_word.to_u64();
            let end = hi_word.to_u64();
            loop {
                let prefix = cur >> LOW_BITS;
                let chunk_end = (prefix << LOW_BITS) | u64::from(u16::MAX);
                let seg_hi = end.min(chunk_end);
                #[allow(clippy::cast_possible_truncation)]
                let lo_low = cur as u16;
                #[allow(clippy::cast_possible_truncation)]
                let hi_low = seg_hi as u16;

                if active_prefix != Some(prefix) {
                    if let Some(prev_prefix) = active_prefix.take() {
                        chunks.push((prev_prefix, Shared::new(container_from_runs(&active_runs))));
                        active_runs.clear();
                    }
                    active_prefix = Some(prefix);
                }
                active_runs.push((lo_low, hi_low));

                if seg_hi == end {
                    break;
                }
                cur = seg_hi + 1;
            }
        }
        if let Some(prev_prefix) = active_prefix.take() {
            chunks.push((prev_prefix, Shared::new(container_from_runs(&active_runs))));
        }

        let tree = from_sorted_chunks(&chunks);
        Self::from_tree_checked(tree, limits)
    }

    /// Convert this persistent set into a [`FrozenIntSet`] under an explicit
    /// [`IntSetPolicy`].
    ///
    /// # Errors
    /// Returns any codec or representation-budget error reported by
    /// [`FrozenIntSet::try_from_encoded`].
    pub fn try_to_frozen(&self, policy: IntSetPolicy) -> Result<FrozenIntSet<K>, IntSetError> {
        FrozenIntSet::try_from_encoded(self.encoded_values(), policy)
    }
}

impl<K: IntKey> FrozenIntSet<K> {
    /// Convert this frozen integer set into a [`PersistentIntSet`] under
    /// explicit per-result `limits`.
    ///
    /// # Errors
    /// Returns [`PersistentIntSetError::ChunkLimit`] or
    /// [`PersistentIntSetError::PayloadLimit`] if the converted tree exceeds
    /// `limits`.
    pub fn try_to_persistent(
        &self,
        limits: PersistentIntSetLimits,
    ) -> Result<PersistentIntSet<K>, PersistentIntSetError> {
        PersistentIntSet::try_from_frozen(self, limits)
    }
}

/// Build a canonical non-empty [`Container`] from strictly ascending disjoint
/// inclusive `u16` runs inside one 2^16 chunk.
#[allow(clippy::cast_possible_truncation)]
fn container_from_runs(runs: &[(u16, u16)]) -> Container {
    let total: u32 = runs
        .iter()
        .map(|&(lo, hi)| u32::from(hi) - u32::from(lo) + 1)
        .sum();
    if total == SPAN {
        return Container::Full;
    }
    if total as usize <= ARRAY_MAX {
        let mut lows = Vec::with_capacity(total as usize);
        for &(lo, hi) in runs {
            lows.extend(lo..=hi);
        }
        return Container::Array(lows.into_boxed_slice());
    }
    let mut words = boxed_words(0);
    for &(lo, hi) in runs {
        let start_word = usize::from(lo >> 6);
        let end_word = usize::from(hi >> 6);
        let start_bit = lo & 63;
        let end_bit = hi & 63;
        if start_word == end_word {
            let mask = (u64::MAX << start_bit) & (u64::MAX >> (63 - end_bit));
            words[start_word] |= mask;
        } else {
            words[start_word] |= u64::MAX << start_bit;
            for word in &mut words[start_word + 1..end_word] {
                *word = u64::MAX;
            }
            words[end_word] |= u64::MAX >> (63 - end_bit);
        }
    }
    Container::Bitmap(words, total)
}
