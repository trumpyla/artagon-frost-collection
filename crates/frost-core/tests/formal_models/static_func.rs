//! [STATIC-FUNC-DOMAIN] on three build keys, two values and one extra query.

use core::{cell::Cell, ptr};
use frost_core::read::StaticFunction;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Behavior {
    Reference,
    ShiftSlot,
    RejectAbsent,
    ValueOnEmpty,
    WriteBeforePreflight,
}

struct Function {
    seed: usize,
    values: Vec<u8>,
    evaluations: Cell<usize>,
    behavior: Behavior,
}

impl Function {
    // For keys 0..3, a multiplier modulo seven separates every subset
    // into exactly as many slots as there are keys in that subset.
    fn build(rows: [Option<u8>; 3], behavior: Behavior) -> Self {
        let mut entries: Vec<_> = rows
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(key, value)| Some((key, value?)))
            .collect();
        let len = entries.len();
        let seed = (1..7)
            .find(|seed| {
                entries.iter().enumerate().all(|(i, &(key, _))| {
                    entries[..i]
                        .iter()
                        .all(|&(other, _)| key * seed % 7 % len != other * seed % 7 % len)
                })
            })
            .expect("a perfect seed exists on this domain");
        entries.sort_by_key(|&(key, _)| key * seed % 7 % len);
        Self {
            seed,
            values: entries.into_iter().map(|(_, v)| v).collect(),
            evaluations: Cell::new(0),
            behavior,
        }
    }

    fn batch<'a>(&'a self, keys: &[&usize], out: &mut [&'a u8]) {
        if self.behavior == Behavior::WriteBeforePreflight
            && !self.values.is_empty()
            && let (Some(first), Some(slot)) = (keys.first(), out.first_mut())
        {
            *slot = self.eval_unchecked_member(first);
        }
        self.eval_unchecked_member_ref_batch(keys, out);
    }
}

impl StaticFunction<usize> for Function {
    type Value = u8;

    fn eval_if_nonempty(&self, key: &usize) -> Option<&u8> {
        self.evaluations.set(self.evaluations.get() + 1);
        if self.values.is_empty() {
            return (self.behavior == Behavior::ValueOnEmpty).then_some(&0);
        }
        if self.behavior == Behavior::RejectAbsent && *key == 3 {
            return None;
        }
        let slot = key * self.seed % 7 % self.values.len();
        let offset = usize::from(self.behavior == Behavior::ShiftSlot);
        Some(&self.values[(slot + offset) % self.values.len()])
    }
}

fn scalar_law(f: &Function, rows: [Option<u8>; 3]) -> bool {
    let empty = rows.iter().all(Option::is_none);
    (0..=3).all(|key| {
        let expected = rows.get(key).copied().flatten();
        let checked = f.eval_if_nonempty(&key);
        let result = catch_unwind(AssertUnwindSafe(|| f.eval_unchecked_member(&key)));
        match (checked, result) {
            (None, Err(_)) => empty,
            (Some(value), Ok(member)) => {
                !empty
                    && [value, member].into_iter().all(|v| {
                        expected.is_none_or(|want| *v == want)
                            && f.values.iter().any(|stored| ptr::eq(v, stored))
                    })
            }
            _ => false,
        }
    })
}

fn batch_law(f: &Function) -> bool {
    // Include empty slices and unequal slices with a writable common prefix.
    let keys = [&2, &3, &0];
    for inputs in 0..=keys.len() {
        for outputs in 0..=keys.len() {
            let mut out = [&u8::MAX; 3];
            let before = f.evaluations.get();
            let panicked = catch_unwind(AssertUnwindSafe(|| {
                f.batch(&keys[..inputs], &mut out[..outputs]);
            }))
            .is_err();
            if inputs != outputs || inputs == 0 {
                if panicked != (inputs != outputs)
                    || f.evaluations.get() != before
                    || out != [&u8::MAX; 3]
                {
                    return false;
                }
            } else if f.values.is_empty() {
                if !panicked || out != [&u8::MAX; 3] {
                    return false;
                }
            } else if panicked
                || !keys[..inputs]
                    .iter()
                    .zip(&out)
                    .all(|(key, slot)| ptr::eq(*slot, f.eval_unchecked_member(key)))
            {
                return false;
            }
        }
    }
    true
}

fn domain_law(behavior: Behavior) -> bool {
    let states = [None, Some(0), Some(1)];
    for a in states {
        for b in states {
            for c in states {
                let rows = [a, b, c];
                let function = Function::build(rows, behavior);
                if !scalar_law(&function, rows) || !batch_law(&function) {
                    return false;
                }
            }
        }
    }
    true
}

#[test]
fn keyless_evaluation_obeys_build_domain_and_batch_preflight() {
    assert!(domain_law(Behavior::Reference));
    for mutant in [
        Behavior::ShiftSlot,
        Behavior::RejectAbsent,
        Behavior::ValueOnEmpty,
        Behavior::WriteBeforePreflight,
    ] {
        assert!(!domain_law(mutant));
    }
}
