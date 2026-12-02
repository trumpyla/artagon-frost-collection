//! `IntervalSet` against sorted-set models, `Direct` proptest seed replay, and
//! public-API phase-split unwind safety.
#![allow(
    clippy::many_single_char_names,
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::needless_bitwise_bool,
    clippy::items_after_statements,
    unreachable_pub,
    reason = "test code"
)]
mod support;

use frost_interval::{
    CoveredDomain, Dense, DenseDomain, Discrete, DiscreteDomain, Domain, FrozenIntervalSet,
    Greatest, IntervalSet, Least, LowerBounded, NoGreatest, NoLeast, OrderedDomain,
    OrderedDomainExt, UpperBounded, WordCodec,
};
use proptest::prelude::*;
use proptest::test_runner::{Config as ProptestConfig, FileFailurePersistence, TestRunner};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use support::demo::Month;

fn month(v: u8) -> Month {
    Month::new(v).unwrap()
}

fn frozen_months(mask: u16) -> FrozenIntervalSet<Month> {
    FrozenIntervalSet::from_intervals(
        (1..=12u8)
            .filter(|k| mask >> (k - 1) & 1 == 1)
            .map(|k| Month::singleton(month(k))),
    )
}

/// All 4,096 subsets of `Month` against every single insert and remove.
#[test]
fn month_insert_remove_exhaustive() {
    for mask in 0u16..4096 {
        let frozen = frozen_months(mask);
        for k in 1..=12u8 {
            let bit = 1u16 << (k - 1);
            let mut s = IntervalSet::from(&frozen);
            assert_eq!(s.insert(month(k)), mask & bit == 0);
            assert_eq!(
                s.freeze(),
                frozen_months(mask | bit),
                "insert {k} into {mask:#014b}"
            );
            let mut s = IntervalSet::from(&frozen);
            assert_eq!(s.remove(&month(k)), mask & bit != 0);
            assert_eq!(
                s.freeze(),
                frozen_months(mask & !bit),
                "remove {k} from {mask:#014b}"
            );
            // The complement is O(1) and stays correct under updates.
            let mut c = IntervalSet::from(&frozen).complement();
            c.insert(month(k));
            assert_eq!(c.freeze(), frozen_months((!mask | bit) & 0xfff));
        }
        for k in 1..=12u8 {
            assert_eq!(
                IntervalSet::from(&frozen).contains(&month(k)),
                mask >> (k - 1) & 1 == 1
            );
        }
    }
}

/// Every subset, built from empty by inserts in a scrambled order and
/// from `all()` by removes.
#[test]
fn month_build_by_updates_exhaustive() {
    let order = [7u8, 1, 12, 4, 9, 2, 11, 6, 3, 10, 5, 8];
    for mask in 0u16..4096 {
        let mut up = IntervalSet::<Month>::empty();
        let mut down = IntervalSet::<Month>::all();
        for &k in &order {
            if mask >> (k - 1) & 1 == 1 {
                up.insert(month(k));
            } else {
                down.remove(&month(k));
            }
        }
        let want = frozen_months(mask);
        assert_eq!(up.freeze(), want);
        assert_eq!(down.freeze(), want);
        assert_eq!(up.interval_count(), want.interval_count());
    }
}

#[test]
fn edges_of_bounded_and_gapped_domains() {
    let mut s = IntervalSet::<u8>::empty();
    s.insert(0);
    s.insert(255);
    assert_eq!(
        s.boundary_count(),
        2,
        "MIN is the start flag and MAX has no upper boundary"
    );
    assert_eq!(
        s.freeze(),
        FrozenIntervalSet::from_intervals([0..=0, 255..=255])
    );
    s.extend(1..=254);
    assert!(s.is_all());
    s.remove(&0);
    s.remove(&255);
    assert_eq!(s.freeze(), FrozenIntervalSet::of(1..=254));

    let mut w = IntervalSet::<i64>::empty();
    w.extend([i64::MIN, i64::MAX, -1, 0]);
    assert_eq!(
        w.freeze(),
        FrozenIntervalSet::from_intervals([i64::MIN..=i64::MIN, -1..=0, i64::MAX..=i64::MAX])
    );

    // The two values around the surrogate gap are neighbors in `char`.
    let mut c = IntervalSet::<char>::empty();
    c.insert('\u{D7FF}');
    c.insert('\u{E000}');
    assert_eq!(c.interval_count(), 1);
    assert_eq!(c.freeze(), FrozenIntervalSet::of('\u{D7FF}'..='\u{E000}'));
}

#[test]
fn dense_domain_updates() {
    let mut s = IntervalSet::<String>::empty();
    for w in ["pear", "apple", "fig"] {
        assert!(s.insert(w.to_string()));
    }
    assert!(!s.insert("fig".into()));
    assert!(
        s.contains(&"apple".into()) && !s.contains(&"apple\0".into()) && !s.contains(&"b".into())
    );
    assert_eq!(
        s.boundary_count(),
        6,
        "a value in a dense domain has a Below and an Above boundary"
    );
    let want = FrozenIntervalSet::from_intervals(
        ["apple", "fig", "pear"].map(|w| String::singleton(w.to_string())),
    );
    assert_eq!(s.freeze(), want);
    assert_eq!(IntervalSet::from(&want), s);

    // A dense domain with both extrema: `{MAX}` has one boundary, `{MIN}` none.
    let unit = |x: f64| support::demo::Unit::new(x).unwrap();
    let mut u = IntervalSet::empty();
    u.insert(unit(1.0));
    assert_eq!(u.boundary_count(), 1);
    assert_eq!(
        u.freeze(),
        FrozenIntervalSet::of(support::demo::Unit::singleton(unit(1.0)))
    );
    u.insert(unit(0.0));
    assert_eq!(u.boundary_count(), 2);
    assert!(u.contains(&unit(0.0)) && !u.contains(&unit(0.5)) && u.contains(&unit(1.0)));

    let mut all = IntervalSet::<String>::all();
    all.remove(&String::new());
    all.remove(&"m".to_string());
    assert!(
        !all.contains(&String::new()) && all.contains(&"\0".into()) && !all.contains(&"m".into())
    );
    assert_eq!(
        all.freeze(),
        FrozenIntervalSet::from_intervals([
            String::singleton(String::new()),
            String::singleton("m".into())
        ])
        .complement()
    );
}

fn verify_i64_updates(ops: Vec<(bool, i64)>) -> Result<(), proptest::test_runner::TestCaseError> {
    let mut s = IntervalSet::<i64>::empty();
    let mut model = BTreeSet::new();
    for (add, v) in ops {
        if add {
            prop_assert_eq!(s.insert(v), model.insert(v));
        } else {
            prop_assert_eq!(s.remove(&v), model.remove(&v));
        }
    }
    let want = FrozenIntervalSet::from_intervals(model.iter().map(|&v| v..=v));
    prop_assert_eq!(s.freeze(), want.clone());
    prop_assert_eq!(s.boundary_count(), want.boundary_count());
    for v in -1510i64..1510 {
        prop_assert_eq!(s.contains(&v), model.contains(&v));
    }
    let thawed = IntervalSet::from(&want);
    prop_assert!(thawed == s);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// Random insert and remove sequences on `i64` against a sorted-set model.
    /// About a thousand boundaries: the default tree has height 2 or 3.
    #[test]
    fn i64_updates_match_model(ops in proptest::collection::vec((any::<bool>(), -1500i64..1500), 0..3000)) {
        verify_i64_updates(ops)?;
    }
}

static TEMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempSeedFile {
    path: PathBuf,
    leaked: &'static str,
}

impl TempSeedFile {
    fn new(contents: Option<&str>) -> Self {
        let id = TEMP_SEQ.fetch_add(1, AtomicOrdering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "frost-interval-iset-seed-{}-{id}.proptest-regressions",
            std::process::id()
        ));
        if let Some(body) = contents {
            fs::write(&path, body).expect("write temp proptest regression seed");
        }
        let leaked: &'static str = Box::leak(path.to_string_lossy().into_owned().into_boxed_str());
        TempSeedFile { path, leaked }
    }
}

impl Drop for TempSeedFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Verifies both saved `cc` seeds exist in `tests/tree.proptest-regressions`,
/// replays the `IntervalSet<i64>` seed individually via `proptest 1.12.0`
/// `FileFailurePersistence::Direct` with `cases: 0` (asserting count == 1),
/// and asserts missing/corrupt files yield count == 0.
#[test]
fn direct_replay_saved_interval_set_cc_seed() {
    const ISET_SEED: &str = "3ee2eaf488b0dac804b2cc740f19e549ab097448a04cf47ed6e84906d2b2212c";
    const BTREE_SEED: &str = "12bf46a0325465dfa2a19da46588c249f92b1da24538a9b5e01eb3197852abe4";
    const REGRESSIONS_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/tree.proptest-regressions"
    );

    let text =
        fs::read_to_string(REGRESSIONS_PATH).expect("tests/tree.proptest-regressions must exist");
    let iset_line = text
        .lines()
        .find(|line| line.starts_with(&format!("cc {ISET_SEED}")))
        .expect("saved IntervalSet cc seed missing from tests/tree.proptest-regressions");
    assert!(
        text.lines()
            .any(|line| line.starts_with(&format!("cc {BTREE_SEED}"))),
        "saved BoundaryTree cc seed missing from tests/tree.proptest-regressions"
    );

    // Whole file loaded via Direct must contain both persisted seeds.
    let mut whole_runner = TestRunner::new(ProptestConfig {
        cases: 0,
        failure_persistence: Some(Box::new(FileFailurePersistence::Direct(REGRESSIONS_PATH))),
        ..ProptestConfig::default()
    });
    let whole_count = Cell::new(0usize);
    whole_runner
        .run(&Just(()), |()| {
            whole_count.set(whole_count.get() + 1);
            Ok(())
        })
        .expect("whole regression file must load cleanly");
    assert_eq!(whole_count.get(), 2, "expected exact 2 persisted cc seeds");

    // Individual Direct replay of the IntervalSet cc seed with cases=0 -> count == 1.
    let single = TempSeedFile::new(Some(&format!("{iset_line}\n")));
    let strategy = proptest::collection::vec((any::<bool>(), -1500i64..1500), 0..3000);
    let mut runner = TestRunner::new(ProptestConfig {
        cases: 0,
        failure_persistence: Some(Box::new(FileFailurePersistence::Direct(single.leaked))),
        ..ProptestConfig::default()
    });
    let executed = Cell::new(0usize);
    runner
        .run(&strategy, |ops| {
            executed.set(executed.get() + 1);
            verify_i64_updates(ops)
        })
        .expect("Direct replay of saved IntervalSet cc seed must pass");
    assert_eq!(
        executed.get(),
        1,
        "Direct replay with cases=0 must execute the single saved cc seed exactly once"
    );

    // Non-vacuous negative controls: missing file & corrupt line execute 0 cases.
    let missing = TempSeedFile::new(None);
    let mut missing_runner = TestRunner::new(ProptestConfig {
        cases: 0,
        failure_persistence: Some(Box::new(FileFailurePersistence::Direct(missing.leaked))),
        ..ProptestConfig::default()
    });
    let missing_count = Cell::new(0usize);
    missing_runner
        .run(&strategy, |_| {
            missing_count.set(missing_count.get() + 1);
            Ok(())
        })
        .expect("missing seed file with cases=0 runs no cases");
    assert_eq!(missing_count.get(), 0);

    let corrupt = TempSeedFile::new(Some("cc corrupt_seed_payload\n"));
    let mut corrupt_runner = TestRunner::new(ProptestConfig {
        cases: 0,
        failure_persistence: Some(Box::new(FileFailurePersistence::Direct(corrupt.leaked))),
        ..ProptestConfig::default()
    });
    let corrupt_count = Cell::new(0usize);
    corrupt_runner
        .run(&strategy, |_| {
            corrupt_count.set(corrupt_count.get() + 1);
            Ok(())
        })
        .expect("corrupt seed file with cases=0 runs no cases");
    assert_eq!(corrupt_count.get(), 0);
}

/// Replays the exact minimized `ops` history recorded beside the `IntervalSet`
/// `cc` seed in `tests/tree.proptest-regressions`.
#[test]
fn minimized_interval_set_regression_history() {
    let ops = vec![
        (false, 0),
        (true, 56),
        (false, 0),
        (false, 57),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (true, 0),
        (true, -2),
        (true, -4),
        (true, -6),
        (false, 1),
        (false, 1),
        (false, 0),
        (true, -5),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (false, 0),
        (true, 0),
        (true, -8),
        (true, 2),
        (false, -22),
        (true, -965),
        (true, 1428),
        (true, 478),
        (true, 1456),
        (true, 426),
        (true, 921),
        (true, -540),
        (true, 783),
        (true, -852),
        (true, 702),
        (true, 908),
        (true, 1057),
        (true, -1178),
        (true, 483),
        (true, 219),
        (true, -683),
        (true, 55),
        (true, -794),
        (true, -449),
        (true, -1346),
        (true, -951),
        (true, -172),
        (true, -1109),
        (true, -307),
        (true, -74),
        (true, -905),
        (true, -1352),
        (true, -48),
        (true, -1137),
    ];
    verify_i64_updates(ops).expect("minimized IntervalSet history must pass");
}

// ------------------------------------ Public-API phase-split unwind sweep

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hook {
    Ord,
    Eq,
    Clone,
    Drop,
}

#[derive(Debug, Default)]
struct UnwindState {
    armed: Option<(Hook, usize)>,
    counts: [usize; 4],
    fired: [usize; 4],
    next_id: u64,
    drops: BTreeMap<u64, usize>,
    live: usize,
    double_drops: usize,
}

#[derive(Clone, Debug, Default)]
struct UnwindTracker(Rc<RefCell<UnwindState>>);

impl UnwindTracker {
    fn new_word(&self, v: u16) -> PublicWord {
        let mut st = self.0.borrow_mut();
        let id = st.next_id;
        st.next_id += 1;
        st.drops.insert(id, 0);
        st.live += 1;
        PublicWord {
            v,
            id,
            tracker: self.clone(),
        }
    }
    fn reset(&self) {
        let mut st = self.0.borrow_mut();
        st.armed = None;
        st.counts = [0; 4];
    }
    fn arm(&self, hook: Hook, step: usize) {
        let mut st = self.0.borrow_mut();
        st.counts = [0; 4];
        st.armed = Some((hook, step));
    }
    fn disarm(&self) {
        self.0.borrow_mut().armed = None;
    }
    fn hit(&self, hook: Hook) -> bool {
        let mut st = self.0.borrow_mut();
        st.counts[hook as usize] += 1;
        let c = st.counts[hook as usize];
        if st.armed == Some((hook, c)) {
            st.armed = None;
            st.fired[hook as usize] += 1;
            true
        } else {
            false
        }
    }
}

#[derive(Debug)]
struct PublicWord {
    v: u16,
    id: u64,
    tracker: UnwindTracker,
}

impl Clone for PublicWord {
    fn clone(&self) -> Self {
        assert!(!self.tracker.hit(Hook::Clone), "public Clone panic");
        self.tracker.new_word(self.v)
    }
}
impl PartialEq for PublicWord {
    fn eq(&self, other: &Self) -> bool {
        assert!(!self.tracker.hit(Hook::Eq), "public Eq panic");
        self.v == other.v
    }
}
impl Eq for PublicWord {}
impl PartialOrd for PublicWord {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PublicWord {
    fn cmp(&self, other: &Self) -> Ordering {
        assert!(!self.tracker.hit(Hook::Ord), "public Ord panic");
        self.v.cmp(&other.v)
    }
}
impl Drop for PublicWord {
    fn drop(&mut self) {
        let panic_now = {
            let mut st = self.tracker.0.borrow_mut();
            let e = st.drops.entry(self.id).or_insert(0);
            *e += 1;
            if *e > 1 {
                st.double_drops += 1;
            }
            st.live -= 1;
            st.counts[Hook::Drop as usize] += 1;
            let c = st.counts[Hook::Drop as usize];
            if st.armed == Some((Hook::Drop, c)) && !std::thread::panicking() {
                st.armed = None;
                st.fired[Hook::Drop as usize] += 1;
                true
            } else {
                false
            }
        };
        assert!(!panic_now, "public Drop panic");
    }
}

std::thread_local! {
    static PUBLIC_TRACKER: RefCell<Option<UnwindTracker>> = const { RefCell::new(None) };
}

fn public_tracker() -> UnwindTracker {
    PUBLIC_TRACKER.with(|c| c.borrow().clone().expect("active public tracker"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PublicDisc(u16);

impl Domain for PublicDisc {}
impl WordCodec for PublicDisc {
    type Word = PublicWord;
    fn encode(&self) -> PublicWord {
        public_tracker().new_word(self.0)
    }
    fn decode(word: &PublicWord) -> Option<Self> {
        (word.v <= 511).then_some(PublicDisc(word.v))
    }
}
impl OrderedDomain for PublicDisc {
    type Density = Discrete;
    type Lower = Least;
    type Upper = Greatest;
}
impl CoveredDomain for PublicDisc {
    fn succ(&self) -> Option<Self> {
        (self.0 < 511).then_some(PublicDisc(self.0 + 1))
    }
}
impl DiscreteDomain for PublicDisc {
    fn pred(&self) -> Option<Self> {
        self.0.checked_sub(1).map(PublicDisc)
    }
}
impl LowerBounded for PublicDisc {
    fn least() -> Self {
        PublicDisc(0)
    }
}
impl UpperBounded for PublicDisc {
    fn greatest() -> Self {
        PublicDisc(511)
    }
}

impl Domain for PublicWord {}
impl WordCodec for PublicWord {
    type Word = Self;
    fn encode(&self) -> Self {
        self.clone()
    }
    fn decode(word: &Self) -> Option<Self> {
        Some(word.clone())
    }
    fn into_word(self) -> Self {
        self
    }
    fn with_word<R>(&self, f: impl FnOnce(&Self) -> R) -> R {
        f(self)
    }
}
impl OrderedDomain for PublicWord {
    type Density = Dense;
    type Lower = NoLeast;
    type Upper = NoGreatest;
}
impl DenseDomain for PublicWord {}

fn sweep_public_discrete(tracker: &UnwindTracker) {
    let snapshot = |s: &IntervalSet<PublicDisc>| -> (Vec<u16>, usize) {
        tracker.disarm();
        let members: Vec<u16> = (0..=511u16)
            .filter(|&v| s.contains(&PublicDisc(v)))
            .collect();
        let frozen = s.freeze();
        assert_eq!(IntervalSet::from(&frozen), *s);
        (members, s.boundary_count())
    };

    // (initial_count, is_insert, val):
    // - 32 even points (64 boundaries = 1 full leaf): insert(100) triggers 64->66 leaf split (Clone!).
    // - 33 even points (66 boundaries = 2 leaves): insert(0) atomic MIN flip, insert(3) gap-fill
    //   removing 2 boundaries (deferred Drop), remove(2) & remove(66) leaf merge/shrink (deferred Drop).
    let scenarios: [(u16, bool, u16); 6] = [
        (32, true, 100),
        (33, true, 0),
        (33, true, 3),
        (33, false, 2),
        (33, false, 66),
        (32, true, 511),
    ];

    for &(count, is_insert, val) in &scenarios {
        let build = || {
            tracker.disarm();
            let mut s = IntervalSet::<PublicDisc>::empty();
            for k in 1..=count {
                s.insert(PublicDisc(k * 2));
            }
            s
        };
        let mut base = build();
        let pre = snapshot(&base);
        tracker.reset();
        if is_insert {
            base.insert(PublicDisc(val));
        } else {
            base.remove(&PublicDisc(val));
        }
        let counts = tracker.0.borrow().counts;
        let post_live = tracker.0.borrow().live;
        let post = snapshot(&base);
        drop(base);
        assert_eq!(tracker.0.borrow().live, 0);

        for hook in [Hook::Ord, Hook::Eq, Hook::Clone] {
            for step in 1..=counts[hook as usize] {
                let mut s = build();
                let pre_live = tracker.0.borrow().live;
                tracker.arm(hook, step);
                let res = catch_unwind(AssertUnwindSafe(|| {
                    if is_insert {
                        s.insert(PublicDisc(val));
                    } else {
                        s.remove(&PublicDisc(val));
                    }
                }));
                tracker.disarm();
                assert!(res.is_err());
                assert_eq!(snapshot(&s), pre);
                assert_eq!(tracker.0.borrow().live, pre_live);
                assert_eq!(tracker.0.borrow().double_drops, 0);
                drop(s);
                assert_eq!(tracker.0.borrow().live, 0);
            }
        }
        for step in 1..=counts[Hook::Drop as usize] {
            let mut s = build();
            let pre_live = tracker.0.borrow().live;
            tracker.arm(Hook::Drop, step);
            let res = catch_unwind(AssertUnwindSafe(|| {
                if is_insert {
                    s.insert(PublicDisc(val));
                } else {
                    s.remove(&PublicDisc(val));
                }
            }));
            tracker.disarm();
            assert!(res.is_err());
            let got = snapshot(&s);
            if got == post {
                assert_eq!(tracker.0.borrow().live, post_live);
            } else {
                assert_eq!(got, pre);
                assert_eq!(tracker.0.borrow().live, pre_live);
            }
            assert_eq!(tracker.0.borrow().double_drops, 0);
            drop(s);
            assert_eq!(tracker.0.borrow().live, 0);
        }
    }
}

fn sweep_public_dense(tracker: &UnwindTracker) {
    let build_dense = || {
        tracker.disarm();
        let mut s = IntervalSet::<PublicWord>::empty();
        for k in 0..33u16 {
            s.insert(tracker.new_word(k * 2));
        }
        s
    };
    let dense_snap = |s: &IntervalSet<PublicWord>| -> Vec<u16> {
        tracker.disarm();
        (0..=70u16)
            .filter(|&v| s.contains(&tracker.new_word(v)))
            .collect()
    };
    let mut base = build_dense();
    let pre = dense_snap(&base);
    let arg = tracker.new_word(0);
    tracker.reset();
    base.remove(&arg);
    drop(arg);
    let counts = tracker.0.borrow().counts;
    let post_live = tracker.0.borrow().live;
    let post = dense_snap(&base);
    drop(base);
    assert_eq!(tracker.0.borrow().live, 0);
    for step in 1..=counts[Hook::Drop as usize] {
        let mut s = build_dense();
        let arg = tracker.new_word(0);
        tracker.arm(Hook::Drop, step);
        let res = catch_unwind(AssertUnwindSafe(|| {
            s.remove(&arg);
            drop(arg);
        }));
        tracker.disarm();
        assert!(res.is_err());
        assert_eq!(dense_snap(&s), post);
        assert_eq!(tracker.0.borrow().live, post_live);
        assert_eq!(tracker.0.borrow().double_drops, 0);
        drop(s);
        assert_eq!(tracker.0.borrow().live, 0);
    }
    assert_ne!(pre, post);
}

/// Public-API phase-split unwind sweep on `IntervalSet`: verifies through ONLY
/// public methods (`insert`, `remove`, `contains`, `freeze`, `boundary_count`)
/// that `Ord`/`Eq`/`Clone` panics preserve pre-commit state and deferred `Drop`
/// panics leave committed state valid with zero double drops.
#[test]
fn public_interval_set_phase_split_unwind_sweep() {
    let tracker = UnwindTracker::default();
    PUBLIC_TRACKER.with(|c| *c.borrow_mut() = Some(tracker.clone()));

    sweep_public_discrete(&tracker);
    sweep_public_dense(&tracker);

    let fired = tracker.0.borrow().fired;
    assert!(fired[Hook::Ord as usize] > 0);
    assert!(fired[Hook::Eq as usize] > 0);
    assert!(fired[Hook::Clone as usize] > 0);
    assert!(fired[Hook::Drop as usize] > 0);
    PUBLIC_TRACKER.with(|c| *c.borrow_mut() = None);
}
