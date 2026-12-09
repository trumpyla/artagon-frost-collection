//! [FILTER-NO-FN] and [FILTER-NON-SET] on four keys.
//! The algebra models the reason to withhold exact read capabilities. Type
//! rejection on production filters is checked by downstream compiler probes.

use frost_core::read::MayContain;

const KEY_COUNT: u8 = 4;
const UNIVERSE: u8 = 0b1111;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Build {
    Reference,
    DropFirstFingerprint,
    CountFingerprints,
    EmptyMatch,
    EmptyBound,
}

struct Filter {
    fingerprints: u8,
    distinct: usize,
    behavior: Build,
}

impl Filter {
    fn build(keys: &[u8], behavior: Build) -> Self {
        let logical: std::collections::BTreeSet<_> = keys.iter().copied().collect();
        let mut fingerprints = logical.iter().fold(0, |bits, key| bits | (1 << (key % 2)));
        let distinct = if behavior == Build::CountFingerprints {
            u8::count_ones(fingerprints) as usize
        } else {
            logical.len()
        };
        if behavior == Build::DropFirstFingerprint
            && let Some(first) = keys.first()
        {
            fingerprints &= !(1 << (first % 2));
        }
        Self {
            fingerprints,
            distinct,
            behavior,
        }
    }
}

impl MayContain<u8> for Filter {
    fn may_contain(&self, key: &u8) -> bool {
        (self.behavior == Build::EmptyMatch && self.distinct == 0)
            || self.fingerprints & (1 << (key % 2)) != 0
    }
    fn exact_len(&self) -> usize {
        self.distinct
    }
    fn false_positive_bound(&self) -> f64 {
        if self.behavior == Build::EmptyBound && self.distinct == 0 {
            return 1.0;
        }
        f64::from(self.fingerprints.count_ones()) / 2.0
    }
}

fn no_false_negative_law(behavior: Build) -> bool {
    // All 341 input sequences of length zero through four, including reorderings.
    for length in 0..=4 {
        for mut encoding in 0..4_u32.pow(length) {
            let keys: Vec<_> = (0..length)
                .map(|_| {
                    let key = u8::try_from(encoding % 4).unwrap();
                    encoding /= 4;
                    key
                })
                .collect();
            let f = Filter::build(&keys, behavior);
            if f.exact_len() != (0..KEY_COUNT).filter(|k| keys.contains(k)).count()
                || !keys.iter().all(|k| f.may_contain(k))
                || (keys.is_empty()
                    && ((0..KEY_COUNT).any(|k| f.may_contain(&k))
                        || f.false_positive_bound() != 0.0))
            {
                return false;
            }
        }
    }
    true
}

#[test]
fn inserted_keys_survive_digest_collisions_and_duplicates() {
    assert!(no_false_negative_law(Build::Reference));
    for mutant in [
        Build::DropFirstFingerprint,
        Build::CountFingerprints,
        Build::EmptyMatch,
        Build::EmptyBound,
    ] {
        assert!(!no_false_negative_law(mutant));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Admission {
    Exact,
    MembershipByCoverage,
    AlgebraByContainment,
}

// Check all exact operands. A complement reverses inclusion, as does
// subtracting the candidate on the right. Intersection preserves inclusion.
fn algebra_admits(exact: u8, probes: u8, policy: Admission) -> bool {
    let compare = |smaller: u8, larger: u8| {
        if policy == Admission::AlgebraByContainment {
            smaller & !larger == 0
        } else {
            smaller == larger
        }
    };
    compare(UNIVERSE ^ probes, UNIVERSE ^ exact)
        && (0..=UNIVERSE).all(|rhs| {
            compare(rhs & !probes, rhs & !exact)
                && compare(exact & !rhs, probes & !rhs)
                && compare(exact & rhs, probes & rhs)
        })
}

fn non_set_law(policy: Admission) -> bool {
    for exact in 0..=UNIVERSE {
        for probes in 0..=UNIVERSE {
            if exact & !probes != 0 {
                continue;
            } // Only sound approximations.
            let membership_admits = (0..KEY_COUNT).all(|key| {
                let member = exact & (1 << key) != 0;
                let hit = probes & (1 << key) != 0;
                if policy == Admission::MembershipByCoverage {
                    !member || hit
                } else {
                    member == hit
                }
            });
            // An extra hit witnesses four failures: its singleton intersects
            // only the apparent set, survives difference only against the true
            // set, belongs only to the true complement, and separates equality.
            let false_positive = (0..KEY_COUNT).find(|key| (probes & !exact) & (1 << key) != 0);
            if let Some(key) = false_positive {
                let witness = 1 << key;
                if (witness & probes) == (witness & exact)
                    || (witness & !probes) == (witness & !exact)
                    || (UNIVERSE ^ probes) == (UNIVERSE ^ exact)
                    || probes == exact
                {
                    return false;
                }
            }
            if membership_admits != false_positive.is_none()
                || algebra_admits(exact, probes, policy) != false_positive.is_none()
            {
                return false;
            }
        }
    }
    true
}

#[test]
fn false_positives_separate_filter_observations_from_exact_set_algebra() {
    assert!(non_set_law(Admission::Exact));
    assert!(!non_set_law(Admission::MembershipByCoverage));
    assert!(!non_set_law(Admission::AlgebraByContainment));
}
