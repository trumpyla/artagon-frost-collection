//! Exact candidate prices and the staged, validated plan for ranked storage.
//!
//! A plan reads the untouched input by reference. It validates every key,
//! sorts `(code, input index)` pairs, selects unique codes and the per-key
//! plan, prices every candidate layout with checked `u128` arithmetic, checks
//! the policy budgets, and checks the five-stage staging ledger against the
//! target's addressable allocation size. Only then does a caller commit,
//! which moves payloads out of the input. A rejected plan has touched no
//! input element, so the caller can return the input unchanged.
//!
//! Stage contents (see [`IntRankedLedger`]):
//!
//! | Stage | Live allocations |
//! | --- | --- |
//! | 1 | input, pairs |
//! | 2 | input, pairs, unique codes, plan, accumulators |
//! | 3 | input, unique codes, plan, accumulators |
//! | 4 | input, unique codes, plan, accumulators, stored layout, rank directory, shared header |
//! | 5 | input (being consumed), plan, accumulators, stored layout, rank directory, shared header, input-to-slot map, `Option` slots, output values |
//!
//! The plan is one `usize` winner per key when the last duplicate wins, or
//! `n` entry indices and `keys + 1` fiber offsets when every entry is kept.
//! Sorted storage takes over the unique-code buffer in stage 4; dense and
//! chunked storage free it after the build.
//!
//! A selecting plan ([`StagingShape::plan_selected`]) calls a hook once per
//! distinct key, in ascending code order, after every key has passed
//! validation and before any price is computed. The hook borrows the key's
//! entries and returns `None` to omit the key or `Some(accumulator)` to keep
//! it. The accumulator buffer holds one slot per distinct key; it is zero
//! bytes for the unit accumulator of an ordinary plan. Omitted keys are
//! neither priced nor stored.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::cmp::Ordering;
use core::mem::size_of;

use frost_domain::IntWord as _;

use super::super::Shared as Arc;
use super::super::chunked::{Chunked, Container};
use super::super::dense::Dense;
use super::super::policy::{
    IntRankRepr, IntRankedLayout, IntRankedLedger, IntRankedPolicy, IntRankedPrice, IntRankedPrices,
};
use super::super::{IntKey, IntSetError};
use super::rank::RankIndex;
use super::ranked_math::{
    Candidate, ChunkCensus, ChunkShape, LedgerTerms, Prices, RANK_MISS, add_bytes, array_bytes,
    choose_auto, chunked_directory_bytes, chunked_rank_bytes, chunked_storage_bytes, clamp_budget,
    dense_rank_bytes, dense_words, least, saturating_sum, stage_sum,
};
use super::{Storage, Word};

/// The target's addressable allocation size.
const MAX_ALLOC: u128 = isize::MAX as u128;

/// Element layouts of the staging buffers that depend on the caller's types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StagingShape {
    /// One input element.
    pub(crate) input: Layout,
    /// One `Option<V>` commit slot.
    pub(crate) slot: Layout,
    /// One output value.
    pub(crate) output: Layout,
}

impl StagingShape {
    /// Shape for input elements `T` and output values `V`.
    pub(crate) const fn of<T, V>() -> Self {
        Self {
            input: Layout::new::<T>(),
            slot: Layout::new::<Option<V>>(),
            output: Layout::new::<V>(),
        }
    }
}

/// How entries with the same code are planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Duplicates {
    /// Keep the last entry for each code (map semantics).
    Last,
    /// Keep every entry, grouped by code in input order (fiber semantics).
    All,
}

/// A validated, priced, budget-checked plan. Committing it cannot fail.
#[derive(Debug)]
pub(crate) struct RankedPlan<W: Word> {
    words: Vec<W>,
    /// `Last`: the winning input index per rank. `All`: every input index,
    /// ordered by code and then by input position.
    order: Vec<usize>,
    /// `All`: fiber offsets into `order`, `keys + 1` entries. `Last`: empty.
    offsets: Vec<usize>,
    candidate: Candidate,
    chunks: usize,
    input_len: usize,
    prices: IntRankedPrices,
}

/// Committed storage, rank directory, values, and fiber offsets.
pub(crate) struct RankedCommit<W: Word, V> {
    pub(crate) storage: Arc<Storage<W>>,
    pub(crate) rank: RankIndex,
    /// `Last`: one value per rank. `All`: every value, by rank, then input order.
    pub(crate) values: Box<[V]>,
    /// `All`: `keys + 1` offsets into `values`. `Last`: empty.
    pub(crate) offsets: Box<[usize]>,
}

fn bytes(layout_size: usize, count: usize, stage: u8) -> Result<u128, IntSetError> {
    let count = count as u128;
    let size = layout_size as u128;
    array_bytes(count, size, MAX_ALLOC).ok_or(IntSetError::StagingOverflow {
        stage,
        required_bytes: count.saturating_mul(size),
    })
}

fn stage_total(stage: u8, parts: &[u128]) -> Result<u128, IntSetError> {
    stage_sum(parts, MAX_ALLOC).ok_or(IntSetError::StagingOverflow {
        stage,
        required_bytes: saturating_sum(parts),
    })
}

/// One priced candidate, with the limits it meets besides the total budget.
#[derive(Clone, Copy)]
struct Priced {
    price: IntRankedPrice,
    /// Storage and rank directory are addressable allocations whose sum is
    /// at most `isize::MAX`, and a chunked directory fits its `u32` slots.
    addressable: bool,
    /// Every limit except the total budget holds: the candidate is
    /// addressable and, for dense, its payload fits the dense budget.
    within_limits: bool,
}

impl Priced {
    /// Price one candidate. `storage` and `rank` are `None` beyond the
    /// addressable limit (or, for a chunked rank directory, beyond `u32`
    /// slots); the report then carries the wide size, never a sentinel.
    fn new(
        storage: Option<u128>,
        wide_storage: u128,
        rank: Option<u128>,
        wide_rank: u128,
        cap: u128,
    ) -> Self {
        let total = match (storage, rank) {
            (Some(storage), Some(rank)) => add_bytes(storage, rank, MAX_ALLOC),
            _ => None,
        };
        Self {
            price: IntRankedPrice {
                storage_bytes: storage.unwrap_or(wide_storage),
                rank_bytes: rank.unwrap_or(wide_rank),
                eligible: total.is_some_and(|total| total <= cap),
            },
            addressable: total.is_some(),
            within_limits: total.is_some(),
        }
    }

    /// The total when the candidate is eligible.
    fn eligible_total(self) -> Option<u128> {
        self.price.eligible.then(|| self.price.total_bytes())
    }

    /// The total when only the total budget can reject the candidate.
    fn budget_limited_total(self) -> Option<u128> {
        self.within_limits.then(|| self.price.total_bytes())
    }
}

/// A clamped cap as the `usize` that a budget error reports.
fn reported_cap(cap: u128) -> usize {
    // `clamp_budget` keeps every cap at or below `isize::MAX`.
    usize::try_from(cap).unwrap_or(usize::MAX)
}

fn census<W: Word>(words: &[W]) -> ChunkCensus {
    let mut census = ChunkCensus::default();
    let mut current = None;
    let mut members = 0_u128;
    for word in words {
        let key = word.to_u64() >> 16;
        if current != Some(key) {
            if current.is_some() {
                census.close(members);
            }
            current = Some(key);
            members = 0;
        }
        members += 1;
    }
    if current.is_some() {
        census.close(members);
    }
    census
}

fn chunk_shape() -> ChunkShape {
    ChunkShape {
        pointer: size_of::<Arc<Container>>() as u128,
        node: (size_of::<Container>() + 2 * size_of::<usize>()) as u128,
    }
}

/// Validate, normalize, price and budget-check `input` without moving it.
///
/// `key_of` must return the same key for the same element on every call;
/// it is called once per element here.
///
/// # Errors
/// A codec-law violation (with the original input index, or the position in
/// the sorted unique sequence for an order or revalidation failure), a
/// rejected layout budget, or a staging stage beyond the addressable limit.
/// Panics in user codec or ordering code propagate; the input is unchanged.
pub(crate) fn plan<K: IntKey, T>(
    input: &[T],
    key_of: impl Fn(&T) -> K,
    shape: StagingShape,
    duplicates: Duplicates,
    policy: IntRankedPolicy,
) -> Result<RankedPlan<K::Word>, IntSetError> {
    shape
        .plan_selected(input, key_of, duplicates, policy, |_| Ok(Some(())))
        .map(|(plan, _)| plan)
}

impl StagingShape {
    /// Validate and group `input` like [`plan`], then let `select` keep or
    /// omit each distinct key before pricing.
    ///
    /// `select` is called once per distinct key, in ascending code order,
    /// after every key has passed validation. It receives the key's
    /// `(code, input index)` entries in input order (never empty), and
    /// returns `Ok(Some(accumulator))` to keep the key, `Ok(None)` to omit
    /// it, or `Err` to reject the whole input. Omitted keys are not priced,
    /// stored or committed. The returned accumulators are in rank order, one
    /// per kept key; their buffer is part of the staging ledger.
    ///
    /// # Errors
    /// The first error of [`plan`] (converted by `From`), or the first error
    /// of `select`. No input element is moved or dropped either way.
    // The five stages read top to bottom; splitting them would hide the ledger.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn plan_selected<K: IntKey, T, A, X: From<IntSetError>>(
        self,
        input: &[T],
        key_of: impl Fn(&T) -> K,
        duplicates: Duplicates,
        policy: IntRankedPolicy,
        mut select: impl FnMut(&[(K::Word, usize)]) -> Result<Option<A>, X>,
    ) -> Result<(RankedPlan<K::Word>, Vec<A>), X> {
        let shape = self;
        let n = input.len();
        let input_bytes = bytes(shape.input.size(), n, 1)?;
        let pair_bytes = bytes(size_of::<(K::Word, usize)>(), n, 1)?;
        let mut terms = LedgerTerms {
            input: input_bytes,
            pairs: pair_bytes,
            ..LedgerTerms::default()
        };
        let stage1 = stage_total(1, &terms.stage1())?;

        // Stage 1: encode and validate in input order.
        let mut pairs = Vec::with_capacity(n);
        for (index, item) in input.iter().enumerate() {
            let key = key_of(item);
            let word = key.encode();
            let decoded = K::decode(&word).ok_or(IntSetError::InvalidCode { index })?;
            if decoded != key || decoded.cmp(&key) != Ordering::Equal {
                return Err(IntSetError::CodecRoundTrip { index }.into());
            }
            if decoded.encode() != word {
                return Err(IntSetError::NonCanonicalCode { index }.into());
            }
            pairs.push((word, index));
        }

        // Stage 2: order by code, then input position; select unique codes.
        pairs.sort_unstable();
        let distinct = 1 + pairs
            .windows(2)
            .filter(|pair| pair[0].0 != pair[1].0)
            .count();
        let distinct = if n == 0 { 0 } else { distinct };
        let word_bytes = bytes(size_of::<K::Word>(), distinct, 2)?;
        let plan_bytes = match duplicates {
            Duplicates::Last => bytes(size_of::<usize>(), distinct, 2)?,
            Duplicates::All => {
                bytes(size_of::<usize>(), n, 2)? + bytes(size_of::<usize>(), distinct + 1, 2)?
            }
        };
        let accumulator_bytes = bytes(size_of::<A>(), distinct, 2)?;
        terms.words = word_bytes;
        terms.plan = plan_bytes;
        terms.accumulators = accumulator_bytes;
        let stage2 = stage_total(2, &terms.stage2())?;

        let mut words = Vec::with_capacity(distinct);
        for (position, &(word, _)) in pairs.iter().enumerate() {
            if pairs.get(position + 1).is_none_or(|next| next.0 != word) {
                words.push(word);
            }
        }

        // Revalidate the unique codes in code order; decoded keys must ascend.
        // Every key is checked before `select` sees any of them.
        let mut previous: Option<K> = None;
        for (index, word) in words.iter().enumerate() {
            let key = K::decode(word).ok_or(IntSetError::InvalidCode { index })?;
            if key.encode() != *word {
                return Err(IntSetError::NonCanonicalCode { index }.into());
            }
            if previous.is_some_and(|prior| prior.cmp(&key) != Ordering::Less) {
                return Err(IntSetError::NonMonotonicEncoding { index }.into());
            }
            previous = Some(key);
        }

        // Select each key in code order and build the per-key plan.
        let mut accumulators = Vec::with_capacity(distinct);
        let mut order = Vec::with_capacity(match duplicates {
            Duplicates::Last => distinct,
            Duplicates::All => n,
        });
        let mut offsets = Vec::with_capacity(match duplicates {
            Duplicates::Last => 0,
            Duplicates::All => distinct + 1,
        });
        if duplicates == Duplicates::All {
            offsets.push(0);
        }
        let mut kept = 0;
        let mut start = 0;
        for rank in 0..distinct {
            let word = words[rank];
            let end = start
                + pairs[start..]
                    .iter()
                    .take_while(|pair| pair.0 == word)
                    .count();
            let fiber = &pairs[start..end];
            start = end;
            let Some(accumulator) = select(fiber)? else {
                continue;
            };
            accumulators.push(accumulator);
            words[kept] = word;
            kept += 1;
            match duplicates {
                Duplicates::Last => order.push(fiber[fiber.len() - 1].1),
                Duplicates::All => {
                    order.extend(fiber.iter().map(|&(_, index)| index));
                    offsets.push(order.len());
                }
            }
        }
        words.truncate(kept);
        drop(pairs);
        let stage3 = stage_total(3, &terms.stage3())?;

        // Price every kept candidate before allocating any of them. A part
        // beyond the addressable limit is also priced by its wide size
        // (`max_alloc = u128::MAX`); counts are far below `u128` overflow,
        // so the `u128::MAX` fallbacks are unreachable.
        let cap = clamp_budget(policy.max_total_bytes as u128, MAX_ALLOC);
        let dense_cap = clamp_budget(policy.max_dense_bytes as u128, MAX_ALLOC);
        let distinct_u128 = kept as u128;
        let usize_bytes = size_of::<usize>() as u128;
        let kept_word_bytes = bytes(size_of::<K::Word>(), kept, 3)?;
        let sorted = Priced::new(Some(kept_word_bytes), kept_word_bytes, Some(0), 0, cap);
        let (dense, dense_payload) = match (words.first(), words.last()) {
            (Some(low), Some(high)) => {
                let window = dense_words(low.to_u64(), high.to_u64());
                let wide_payload = window.saturating_mul(8);
                let mut dense = Priced::new(
                    array_bytes(window, 8, MAX_ALLOC),
                    wide_payload,
                    dense_rank_bytes(window, distinct_u128, usize_bytes, MAX_ALLOC),
                    dense_rank_bytes(window, distinct_u128, usize_bytes, u128::MAX)
                        .unwrap_or(u128::MAX),
                    cap,
                );
                let within_dense_budget = wide_payload <= dense_cap;
                dense.price.eligible &= within_dense_budget;
                dense.within_limits &= within_dense_budget;
                (dense, wide_payload)
            }
            _ => (Priced::new(Some(0), 0, Some(0), 0, cap), 0),
        };
        let census = census(&words);
        let chunked = Priced::new(
            chunked_storage_bytes(census, chunk_shape(), MAX_ALLOC),
            chunked_storage_bytes(census, chunk_shape(), u128::MAX).unwrap_or(u128::MAX),
            chunked_rank_bytes(census, MAX_ALLOC),
            chunked_directory_bytes(census, u128::MAX).unwrap_or(u128::MAX),
            cap,
        );
        let values = order.len();
        let payload_bytes = (values as u128).saturating_mul(shape.output.size() as u128);
        let candidate = match policy.layout {
            IntRankedLayout::Auto => choose_auto(Prices {
                distinct: distinct_u128,
                sorted_total: sorted.price.total_bytes(),
                sorted: sorted.eligible_total(),
                dense: dense.eligible_total(),
                chunked: chunked.eligible_total(),
                payload: payload_bytes,
                bitmap_or_full_members: census.bitmap_or_full_members,
            })
            // Only candidates that the total budget alone rejects are
            // compared. Sorted is always among them, so the least is at most
            // `isize::MAX`, exceeds the cap, and a budget of it succeeds.
            .ok_or(IntSetError::BudgetExceeded {
                required_bytes: least(
                    sorted.price.total_bytes(),
                    dense.budget_limited_total(),
                    chunked.budget_limited_total(),
                ),
                max_bytes: reported_cap(cap),
            })?,
            IntRankedLayout::Sorted => forced(Candidate::Sorted, sorted, cap)?,
            IntRankedLayout::Dense => {
                if dense_payload > dense_cap {
                    return Err(IntSetError::DenseBudgetExceeded {
                        required_bytes: dense_payload,
                        max_bytes: reported_cap(dense_cap),
                    }
                    .into());
                }
                forced(Candidate::Dense, dense, cap)?
            }
            IntRankedLayout::Chunked => forced(Candidate::Chunked, chunked, cap)?,
        };
        let selected = match candidate {
            Candidate::Sorted => sorted.price,
            Candidate::Dense => dense.price,
            Candidate::Chunked => chunked.price,
        };

        // Stages 4 and 5 for the selected layout. The code buffer becomes
        // the sorted storage; if keys were omitted, shrinking it can hold the
        // old and the new buffer at once, so it is counted again.
        terms.layout = selected.total_bytes();
        terms.header = (size_of::<Storage<K::Word>>() + 2 * size_of::<usize>()) as u128;
        terms.reuses_words = candidate == Candidate::Sorted && kept == distinct;
        let stage4 = stage_total(4, &terms.stage4())?;
        terms.slot_map = bytes(size_of::<usize>(), n, 5)?;
        terms.slots = bytes(shape.slot.size(), values, 5)?;
        terms.output = bytes(shape.output.size(), values, 5)?;
        let stage5 = stage_total(5, &terms.stage5())?;

        let chunks = usize::try_from(census.chunks).map_err(|_| IntSetError::StagingOverflow {
            stage: 4,
            required_bytes: census.chunks,
        })?;
        let saturate = |value: u128| u64::try_from(value).unwrap_or(u64::MAX);
        let plan = RankedPlan {
            words,
            order,
            offsets,
            candidate,
            chunks,
            input_len: n,
            prices: IntRankedPrices {
                distinct_keys: saturate(distinct_u128),
                payload_bytes,
                bitmap_or_full_members: saturate(census.bitmap_or_full_members),
                sorted: sorted.price,
                dense: dense.price,
                chunked: chunked.price,
                selected: repr(candidate),
                ledger: IntRankedLedger {
                    stages: [stage1, stage2, stage3, stage4, stage5],
                },
            },
        };
        Ok((plan, accumulators))
    }
}

/// The forced candidate, or why it cannot be built: a stored layout beyond
/// the addressable limit (or beyond `u32` chunk slots) is a stage-4 staging
/// overflow, and an addressable layout over the clamped cap is a budget
/// excess whose `required_bytes` exceeds `max_bytes`.
fn forced(candidate: Candidate, priced: Priced, cap: u128) -> Result<Candidate, IntSetError> {
    if priced.price.eligible {
        Ok(candidate)
    } else if priced.addressable {
        Err(IntSetError::BudgetExceeded {
            required_bytes: priced.price.total_bytes(),
            max_bytes: reported_cap(cap),
        })
    } else {
        Err(IntSetError::StagingOverflow {
            stage: 4,
            required_bytes: priced.price.total_bytes(),
        })
    }
}

const fn repr(candidate: Candidate) -> IntRankRepr {
    match candidate {
        Candidate::Sorted => IntRankRepr::SortedZeroCost,
        Candidate::Dense => IntRankRepr::DenseSuperblocks,
        Candidate::Chunked => IntRankRepr::ChunkedDirectory,
    }
}

impl<W: Word> RankedPlan<W> {
    /// Prices, selected layout, and ledger of this plan.
    pub(crate) const fn prices(&self) -> IntRankedPrices {
        self.prices
    }

    /// Build the selected storage and its rank directory (stage 4).
    fn build(words: Vec<W>, candidate: Candidate, chunks: usize) -> (Arc<Storage<W>>, RankIndex) {
        let storage = match candidate {
            Candidate::Sorted => Storage::sorted(words),
            Candidate::Dense => Storage::dense(Dense::from_sorted(&words)),
            Candidate::Chunked => Storage::chunked(Chunked::from_sorted_exact(&words, chunks)),
        };
        let rank = RankIndex::build(&storage)
            .expect("the plan selects a ranked layout within u32 chunk slots");
        (Arc::new(storage), rank)
    }

    /// Commit the plan: build storage and ranks, then move each kept input
    /// element through `split` into its slot (stage 5).
    ///
    /// `input` must be the slice this plan was made from. Losing duplicates
    /// (under [`Duplicates::Last`]) are dropped as the input is consumed, after
    /// every check has passed. If `split` panics, the remaining input and the
    /// values already moved are dropped by unwinding; no element is dropped
    /// twice.
    ///
    /// # Panics
    /// Panics if `input.len()` differs from the planned length.
    pub(crate) fn commit<T, V>(
        self,
        input: Vec<T>,
        mut split: impl FnMut(T) -> V,
    ) -> RankedCommit<W, V> {
        assert_eq!(input.len(), self.input_len, "commit uses the planned input");
        let Self {
            words,
            order,
            offsets,
            candidate,
            chunks,
            ..
        } = self;
        let (storage, rank) = Self::build(words, candidate, chunks);
        let mut slot_of = alloc::vec![RANK_MISS; input.len()];
        for (slot, &index) in order.iter().enumerate() {
            slot_of[index] = slot;
        }
        let mut slots: Vec<Option<V>> = Vec::with_capacity(order.len());
        slots.resize_with(order.len(), || None);
        for (index, item) in input.into_iter().enumerate() {
            let slot = slot_of[index];
            if slot != RANK_MISS {
                slots[slot] = Some(split(item));
            }
        }
        let values = slots
            .into_iter()
            .map(|value| value.expect("every planned slot receives its entry"))
            .collect();
        RankedCommit {
            storage,
            rank,
            values,
            offsets: offsets.into_boxed_slice(),
        }
    }
}
