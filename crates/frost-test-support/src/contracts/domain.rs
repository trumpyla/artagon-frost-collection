//! Value domain and word-codec (`D`) conformance runners and macros.
//!
//! Verifies order-preserving encoding/decoding, exact extrema, discrete
//! predecessor/successor adjacency (or dense continuum non-invention), and
//! rejection of invalid/gap raw codes.

use std::cmp::Ordering;
use std::fmt::Debug;

use crate::contracts::ContractScope;

/// Verify domain codec, ordering, discrete/continuum neighbor, and invalid-code
/// contracts (`D`):
///
/// 1. Every sample in `ascending_samples` round-trips through `encode` -> `decode`
///    and compares identically in value order (`compare_val`) and encoded word
///    order (`compare_word`) across all `(i, j)` pairs.
/// 2. For every sample, `pred` and `succ` agree with independent expected
///    neighbors (`expected_pred` / `expected_succ`) — supporting both discrete
///    stepped domains (with `None` at `min`/`max`) and dense continuum domains
///    (where callers pass `None` and do not invent successors).
/// 3. For every `raw` in `invalid_words`, `decode(raw)` returns `Err(_)`.
///
/// # Panics
///
/// Panics if codec round-trip, order preservation, neighbor checks, or invalid
/// word rejection fails.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_domain_contract<V, W, Err, Enc, Dec, CmpV, CmpW, Pred, Succ, ExpPred, ExpSucc>(
    scope: &ContractScope,
    step: &str,
    ascending_samples: &[V],
    invalid_words: &[W],
    mut encode: Enc,
    mut decode: Dec,
    mut compare_val: CmpV,
    mut compare_word: CmpW,
    mut pred: Pred,
    mut succ: Succ,
    mut expected_pred: ExpPred,
    mut expected_succ: ExpSucc,
) where
    V: PartialEq + Debug,
    W: Clone + Debug,
    Enc: FnMut(&V) -> W,
    Dec: FnMut(&W) -> Result<V, Err>,
    CmpV: FnMut(&V, &V) -> Ordering,
    CmpW: FnMut(&W, &W) -> Ordering,
    Pred: FnMut(&V) -> Option<V>,
    Succ: FnMut(&V) -> Option<V>,
    ExpPred: FnMut(&V) -> Option<V>,
    ExpSucc: FnMut(&V) -> Option<V>,
{
    let n = ascending_samples.len();
    let ctx = scope.label(n, "domain", step);
    let encoded: Vec<W> = ascending_samples.iter().map(&mut encode).collect();

    for (idx, (sample, word)) in ascending_samples.iter().zip(&encoded).enumerate() {
        let decoded = decode(word).unwrap_or_else(|_| {
            panic!("{ctx}: valid encoded word {word:?} at {idx} failed decode")
        });
        assert_eq!(
            &decoded, sample,
            "{ctx}: decode(encode(sample)) round-trip mismatch at {idx}"
        );

        let got_pred = pred(sample);
        let want_pred = expected_pred(sample);
        assert_eq!(
            got_pred, want_pred,
            "{ctx}: pred({sample:?}) mismatch at {idx}"
        );
        if let Some(ref p) = got_pred {
            assert_eq!(
                compare_val(p, sample),
                Ordering::Less,
                "{ctx}: pred({sample:?}) = {p:?} is not strictly less"
            );
            assert_eq!(
                succ(p).as_ref(),
                Some(sample),
                "{ctx}: succ(pred({sample:?})) must recover sample"
            );
        }

        let got_succ = succ(sample);
        let want_succ = expected_succ(sample);
        assert_eq!(
            got_succ, want_succ,
            "{ctx}: succ({sample:?}) mismatch at {idx}"
        );
        if let Some(ref s) = got_succ {
            assert_eq!(
                compare_val(sample, s),
                Ordering::Less,
                "{ctx}: succ({sample:?}) = {s:?} is not strictly greater"
            );
            assert_eq!(
                pred(s).as_ref(),
                Some(sample),
                "{ctx}: pred(succ({sample:?})) must recover sample"
            );
        }
    }

    // Strict order congruence between logical values and encoded words.
    for i in 0..n {
        for j in 0..n {
            let expected = i.cmp(&j);
            assert_eq!(
                compare_val(&ascending_samples[i], &ascending_samples[j]),
                expected,
                "{ctx}: value order mismatch for ({i}, {j})"
            );
            assert_eq!(
                compare_word(&encoded[i], &encoded[j]),
                expected,
                "{ctx}: encoded word order disagrees with value order for ({i}, {j})"
            );
        }
    }

    for (idx, raw) in invalid_words.iter().enumerate() {
        if let Ok(decoded) = decode(raw) {
            panic!(
                "{ctx}: invalid word {raw:?} at index {idx} unexpectedly decoded to {decoded:?}"
            );
        }
    }
}

/// Expression-position contract macro verifying domain codecs, order
/// congruence, neighbors, and invalid-word rejection (`D`).
#[macro_export]
macro_rules! assert_frost_domain {
    (
        scope: $scope:expr,
        step: $step:expr,
        samples: $samples:expr,
        invalid_words: $invalid:expr,
        encode: $enc:expr,
        decode: $dec:expr,
        compare_val: $cmp_v:expr,
        compare_word: $cmp_w:expr,
        pred: $pred:expr,
        succ: $succ:expr,
        expected_pred: $exp_pred:expr,
        expected_succ: $exp_succ:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::domain::run_domain_contract(
            &__scope, $step, $samples, $invalid, $enc, $dec, $cmp_v, $cmp_w, $pred, $succ,
            $exp_pred, $exp_succ,
        );
    }};
}
