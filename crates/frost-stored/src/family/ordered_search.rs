//! Pure-safe, zero-bounds-check branchless ordered-slice search kernels for
//! strictly ascending stored tables (`#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! All searches rely exclusively on `Ord::cmp` (never `PartialEq::eq`). Range
//! seeks (`range_indices`) stay in `family::ordered` so their
//! `2 * ceil(log2(n + 1))` comparison budget is unaffected.

use core::cmp::Ordering;
use core::hint::select_unpredictable;

/// Threshold above which upper-level splits skew off exact powers of two using
/// the multiply-free `(len >> 1) - (len >> 7)` (~49.2%) step to eliminate L1D
/// cache-set-0 thrashing on large power-of-two tables while keeping `N <= 4,096`
/// on the zero-overhead exact-halving loop.
const SKEW_THRESHOLD: usize = 4_096;

/// Narrow a strictly ascending `slice` to the sole candidate element `&T`
/// without any bounds-check branch inside the search loops.
#[inline]
pub(crate) fn candidate_ref<T, F>(slice: &[T], mut cmp: F) -> Option<&T>
where
    F: FnMut(&T) -> Ordering,
{
    if slice.is_empty() {
        return None;
    }
    let mut s = slice;
    while s.len() > SKEW_THRESHOLD {
        let half = (s.len() >> 1) - (s.len() >> 7);
        let rem = s.len() - half;
        let is_greater = cmp(&s[half]) == Ordering::Greater;
        s = select_unpredictable(is_greater, &s[..rem], &s[half..]);
    }
    while s.len() > 1 {
        let half = s.len() >> 1;
        let rem = s.len() - half;
        let is_greater = cmp(&s[half]) == Ordering::Greater;
        s = select_unpredictable(is_greater, &s[..rem], &s[half..]);
    }
    s.first()
}

/// Narrow a strictly ascending `slice` to `(candidate_ref, index)` with zero
/// inner-loop bounds checks.
#[inline]
pub(crate) fn candidate_ref_and_index<T, F>(slice: &[T], mut cmp: F) -> Option<(&T, usize)>
where
    F: FnMut(&T) -> Ordering,
{
    if slice.is_empty() {
        return None;
    }
    if core::mem::size_of::<T>() > 0 {
        let cand = candidate_ref(slice, cmp)?;
        let idx =
            (core::ptr::from_ref(cand).addr() - slice.as_ptr().addr()) / core::mem::size_of::<T>();
        return Some((cand, idx));
    }
    let mut s = slice;
    let mut base = 0_usize;
    while s.len() > SKEW_THRESHOLD {
        let half = (s.len() >> 1) - (s.len() >> 7);
        let rem = s.len() - half;
        let is_greater = cmp(&s[half]) == Ordering::Greater;
        s = select_unpredictable(is_greater, &s[..rem], &s[half..]);
        base = select_unpredictable(is_greater, base, base + half);
    }
    while s.len() > 1 {
        let half = s.len() >> 1;
        let rem = s.len() - half;
        let is_greater = cmp(&s[half]) == Ordering::Greater;
        s = select_unpredictable(is_greater, &s[..rem], &s[half..]);
        base = select_unpredictable(is_greater, base, base + half);
    }
    s.first().map(|elem| (elem, base))
}

/// Exact `binary_search_by`-compatible rank search returning `Ok(index)` when
/// found or `Err(insert_at)` when absent.
#[inline]
pub(crate) fn rank_by<T, F>(slice: &[T], mut cmp: F) -> Result<usize, usize>
where
    F: FnMut(&T) -> Ordering,
{
    let Some((elem, idx)) = candidate_ref_and_index(slice, &mut cmp) else {
        return Err(0);
    };
    match cmp(elem) {
        Ordering::Equal => Ok(idx),
        Ordering::Less => Err(idx + 1),
        Ordering::Greater => Err(idx),
    }
}

#[cfg(test)]
mod tests {
    use super::{candidate_ref, candidate_ref_and_index, rank_by};
    use alloc::vec::Vec;
    use core::cmp::Ordering;

    #[test]
    fn ordered_search_seams_and_zst_rank_parity() {
        let cmp_one = |k: &u64| k.cmp(&1);
        let empty: &[u64] = &[];
        assert_eq!(candidate_ref(empty, cmp_one), None);
        assert_eq!(candidate_ref_and_index(empty, cmp_one), None);
        assert_eq!(rank_by(empty, cmp_one), Err(0));
        assert_eq!(candidate_ref(&[1_u64], cmp_one), Some(&1));

        let single = [10_u64];
        assert_eq!(rank_by(&single, |k| k.cmp(&5)), Err(0));
        assert_eq!(rank_by(&single, |k| k.cmp(&10)), Ok(0));
        assert_eq!(rank_by(&single, |k| k.cmp(&15)), Err(1));

        for len in [7_usize, 255, 256, 257, 4_095, 4_096, 4_097, 5_000, 10_000] {
            let data: Vec<u64> = (0..len as u64).map(|i| i * 2 + 2).collect();
            let probes = [
                0_u64,
                2,
                3,
                len as u64,
                (len as u64) + 1,
                (len as u64) * 2,
                (len as u64) * 2 + 2,
            ];
            for q in probes {
                assert_eq!(
                    rank_by(&data, |k| k.cmp(&q)),
                    data.binary_search(&q),
                    "rank mismatch at len={len}, q={q}"
                );
                let cand = candidate_ref(&data, |k| k.cmp(&q)).copied();
                assert_eq!(cand == Some(q), data.binary_search(&q).is_ok());
            }
        }

        // Exercise the zero-sized-type fallback path in `candidate_ref_and_index`
        // both below and above `SKEW_THRESHOLD`.
        let empty_zst: &[()] = &[];
        assert_eq!(
            candidate_ref_and_index(empty_zst, |()| Ordering::Equal),
            None
        );
        let one_zst = [()];
        assert_eq!(rank_by(&one_zst, |()| Ordering::Equal), Ok(0));
        assert_eq!(rank_by(&one_zst, |()| Ordering::Less), Err(1));
        assert_eq!(rank_by(&one_zst, |()| Ordering::Greater), Err(0));

        let wide_zst = alloc::vec![(); 5_000];
        let mut step = 0_usize;
        let hit = candidate_ref_and_index(&wide_zst, |()| {
            step += 1;
            if step.is_multiple_of(2) {
                Ordering::Greater
            } else {
                Ordering::Less
            }
        });
        assert!(matches!(hit, Some(((), idx)) if idx < wide_zst.len()));
    }
}
