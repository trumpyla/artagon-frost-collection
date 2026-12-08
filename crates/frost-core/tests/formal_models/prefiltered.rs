//! [PREFILTER-EXACT] over all maps from three strings to two values (or absent)
//! and every filter response vector. Only the mutation control changes a map
//! after verification. It models the need for a structurally stable snapshot.

use core::cell::Cell;
use frost_core::read::{BatchContains, BatchValueRef, SetContains, ValueRef};
use std::collections::BTreeMap;

const KEYS: [&str; 3] = ["a", "bb", "ccc"];
type Exact = BTreeMap<String, u8>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pairing {
    Checked,
    SkipVerification,
    TrustPositive,
    MutateAfterCheck,
}

struct Pair {
    positive: Vec<&'static str>,
    store: Exact,
    exact_reads: Cell<usize>,
    behavior: Pairing,
}

impl Pair {
    fn try_from_parts_checked(
        positive: Vec<&'static str>,
        store: Exact,
        behavior: Pairing,
    ) -> Option<Self> {
        if behavior != Pairing::SkipVerification
            && !store.keys().all(|k| positive.contains(&k.as_str()))
        {
            return None;
        }
        Some(Self {
            positive,
            store,
            exact_reads: Cell::new(0),
            behavior,
        })
    }
}

impl<Q: AsRef<str> + ?Sized> ValueRef<Q> for Pair {
    type Value = u8;
    fn get_ref(&self, query: &Q) -> Option<&u8> {
        let key = query.as_ref();
        if !self.positive.contains(&key) {
            return None;
        }
        self.exact_reads.set(self.exact_reads.get() + 1);
        self.store.get(key)
    }
}

impl<Q: AsRef<str> + ?Sized> SetContains<Q> for Pair {
    fn contains(&self, query: &Q) -> bool {
        if self.behavior == Pairing::TrustPositive {
            self.positive.contains(&query.as_ref())
        } else {
            self.get_ref(query).is_some()
        }
    }
}

impl<Q: AsRef<str> + ?Sized> BatchContains<Q> for Pair {}
impl<Q: AsRef<str> + ?Sized> BatchValueRef<Q> for Pair {}

fn reads_match(pair: &Pair, oracle: &Exact) -> bool {
    for key in KEYS {
        let owned = key.to_owned();
        let value = oracle.get(key);
        let before = pair.exact_reads.get();
        if pair.contains(key) != value.is_some()
            || pair.contains(&owned) != value.is_some()
            || pair.get_ref(key) != value
            || pair.get_ref(&owned) != value
            || pair.exact_reads.get() - before != 4 * usize::from(pair.positive.contains(&key))
        {
            return false;
        }
    }

    for first in KEYS {
        for last in KEYS {
            let borrowed = [first, last];
            let owned = borrowed.map(str::to_owned);
            let values = borrowed.map(|q| oracle.get(q));
            let flags = values.map(|v| v.is_some());
            let mut out = [false; 2];
            let mut refs = [None; 2];
            pair.contains_ref_batch(&borrowed, &mut out);
            if out != flags {
                return false;
            }
            out = flags.map(|v| !v);
            pair.contains_batch(&owned, &mut out);
            if out != flags {
                return false;
            }
            pair.get_ref_batch(&borrowed, &mut refs);
            if refs != values {
                return false;
            }
            refs.fill(Some(&u8::MAX));
            pair.get_batch(&owned, &mut refs);
            if refs != values {
                return false;
            }
        }
    }
    true
}

fn pairing_law(behavior: Pairing) -> bool {
    for mut encoding in 0..27 {
        let mut exact = Exact::new();
        for key in KEYS {
            let state = encoding % 3;
            encoding /= 3;
            if state != 0 {
                exact.insert(key.to_owned(), state);
            }
        }
        for mask in 0..8 {
            let positive = KEYS
                .iter()
                .copied()
                .enumerate()
                .filter_map(|(i, k)| (mask & (1 << i) != 0).then_some(k))
                .collect();
            let covered = KEYS
                .iter()
                .enumerate()
                .all(|(i, k)| !exact.contains_key(*k) || mask & (1 << i) != 0);
            match Pair::try_from_parts_checked(positive, exact.clone(), behavior) {
                None if covered => return false,
                None => {}
                Some(mut pair) => {
                    let mut oracle = exact.clone();
                    if behavior == Pairing::MutateAfterCheck
                        && let Some(key) = KEYS.into_iter().find(|k| !pair.positive.contains(k))
                    {
                        pair.store.insert(key.to_owned(), 2);
                        oracle.insert(key.to_owned(), 2);
                    }
                    if !reads_match(&pair, &oracle) || !covered {
                        return false;
                    }
                }
            }
        }
    }
    true
}

#[test]
fn verified_pairs_preserve_exact_owned_borrowed_and_batch_reads() {
    assert!(pairing_law(Pairing::Checked));
    for mutant in [
        Pairing::SkipVerification,
        Pairing::TrustPositive,
        Pairing::MutateAfterCheck,
    ] {
        assert!(!pairing_law(mutant));
    }
}
