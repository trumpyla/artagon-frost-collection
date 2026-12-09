//! Deterministic plain-data workload factories and reference matching oracles
//! for Phase E5 exotic frozen structures (`CR-BOUND-1`).
//!
//! Provides zero-network, fixed-seed, pure-`std` corpora for:
//! - **Prefix tries (`T52`)**: [`hierarchical_urn_8k`] (`n = 8,192` hierarchical
//!   URNs with deep shared prefixes, query batches, prefix-count probes, and
//!   ancestor chains), [`utf8_multibyte_prefix_corpus`] (accented Latin, Greek,
//!   CJK, Devanagari, and 4-byte emoji sharing leading UTF-8 code units), and
//!   [`binary_edge_prefix_corpus`] (`b""`, `0x00`, `0xFF`, embedded NULs, high
//!   non-UTF-8 bytes, and prefix chains).
//! - **Succinct Elias-Fano & rank/select bitsets (`T53`)**: [`monotone_gap16`]
//!   (`l = 4`, `n = 8,192`), [`monotone_gap256`] (`l = 8`, `n = 8,192`),
//!   [`elias_fano_seam_8k_span_32767`] (`n = 8,192`, `span = 32,767`, `l = 1`),
//!   [`elias_fano_u64_extremes`], [`sparse_long_zero_runs_bitset`], and
//!   [`dense_long_one_runs_bitset`] (`U = 262,144` and `U = 1,048,576`).
//! - **Minimal perfect hash functions (`T54`)**: [`random_u64_1k`],
//!   [`random_u64_100k`], and [`random_u64_keys`] paired with guaranteed-disjoint
//!   absent-key query sets.
//! - **CIDR / `BitPrefix` longest-prefix match (`T55`)**: [`ipv4_bgp_10k_overlapping`]
//!   (`n = 10,000` canonical host-bit-masked overlapping IPv4 `/0..=/32` rules),
//!   [`ipv6_bgp_2k_overlapping`] (canonical overlapping IPv6 `/0..=/128` rules
//!   including `/63`, `/64`, `/65` word-seam prefixes),
//!   [`bitnet4_exhaustive_corpus`] (`0..=4`-bit prefixes over `0..16`), and
//!   independent linear max-prefix reference helpers ([`oracle_lpm_ipv4`],
//!   [`oracle_lpm_ipv6`], [`oracle_lpm_bitnet4`]).

use crate::workload::Rng;
use std::collections::BTreeSet;

/// Canonical key count (`8,192`) for [`hierarchical_urn_8k`] and calibrated Elias-Fano corpora.
pub const HIERARCHICAL_URN_8K_LEN: usize = 8_192;

/// Canonical calibrated key count (`8,192`) for [`monotone_gap16`] and [`monotone_gap256`].
pub const EF_CALIBRATED_LEN: usize = 8_192;

/// Exact worst-case seam span (`32,767`, giving `32_767 / 8_192 == 3` -> `l = 1`) for [`elias_fano_seam_8k_span_32767`].
pub const EF_WORST_CASE_SPAN: u64 = 32_767;

/// Smaller normative universe size (`262,144` bits = `512` aligned 512-bit superblocks) for rank/select bitsets.
pub const BITSET_UNIVERSE_256K: usize = 262_144;

/// Larger normative universe size (`1,048,576` bits = `2,048` aligned 512-bit superblocks) for rank/select bitsets.
pub const BITSET_UNIVERSE_1M: usize = 1_048_576;

/// Canonical small MPHF key count (`1,000`).
pub const MPHF_1K_LEN: usize = 1_000;

/// Canonical large MPHF and filter key count (`100,000`).
pub const MPHF_100K_LEN: usize = 100_000;

/// Canonical overlapping IPv4 BGP rule count (`10,000`).
pub const IPV4_BGP_10K_LEN: usize = 10_000;

/// Canonical overlapping IPv6 BGP rule count (`2,000`).
pub const IPV6_BGP_2K_LEN: usize = 2_000;

const SEED_URN_8K: u64 = 0x4535_5052_4546_384B;
const SEED_UTF8: u64 = 0x4535_5554_4638_0001;
const SEED_BINARY: u64 = 0x4535_4249_4E5F_0002;
const SEED_EF_GAP16: u64 = 0x4535_4546_0010_8192;
const SEED_EF_GAP256: u64 = 0x4535_4546_0100_8192;
const SEED_EF_SEAM: u64 = 0x4535_4546_7FFF_8192;
const SEED_BITSET: u64 = 0x4535_5253_4249_5453;
const SEED_MPHF_1K: u64 = 0x4535_4D50_4846_03E8;
const SEED_MPHF_100K: u64 = 0x4535_4D50_4846_186A;
const SEED_IPV4_10K: u64 = 0x4535_4C50_4D34_2710;
const SEED_IPV6_2K: u64 = 0x4535_4C50_4D36_07D0;
const SEED_BITNET4: u64 = 0x4535_424E_4554_0004;

fn shuffle_vec<T>(rng: &mut Rng, values: &mut [T]) {
    for i in (1..values.len()).rev() {
        let bound = u64::try_from(i + 1).expect("index fits u64");
        let j = usize::try_from(rng.below(bound)).expect("index fits usize");
        values.swap(i, j);
    }
}

// ===========================================================================
// 1. Prefix String & Binary Corpora (T52)
// ===========================================================================

/// `(query, expected_longest_prefix, expected_common_prefixes_ascending)` UTF-8 ancestor probe.
pub type StringAncestorProbe = (String, Option<String>, Vec<String>);

/// `(query, expected_longest_prefix, expected_common_prefixes_ascending)` binary ancestor probe.
pub type BinaryAncestorProbe = (Vec<u8>, Option<Vec<u8>>, Vec<Vec<u8>>);

/// Plain-data UTF-8 prefix corpus with present/absent queries, prefix-count
/// probes, and ancestor (`longest_prefix` / `common_prefixes`) reference expectations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixStringCorpus {
    /// Strictly ascending distinct UTF-8 keys.
    pub keys: Vec<String>,
    /// Deterministic shuffled permutation of `keys` for unsorted construction.
    pub shuffled_keys: Vec<String>,
    /// Deterministic sample of keys guaranteed present in `keys`.
    pub present_queries: Vec<String>,
    /// Deterministic queries guaranteed absent from `keys`.
    pub absent_queries: Vec<String>,
    /// `(prefix, exact_matching_key_count)` probes verified by `str::starts_with`.
    pub prefix_probes: Vec<(String, usize)>,
    /// `(query, expected_longest_prefix, expected_common_prefixes_ascending)` probes.
    pub ancestor_probes: Vec<StringAncestorProbe>,
}

/// Plain-data binary `[u8]` prefix corpus covering `b""`, `0x00`, `0xFF`,
/// embedded NULs, non-UTF-8 byte sequences, and multi-step prefix chains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryPrefixCorpus {
    /// Strictly ascending distinct byte slices.
    pub keys: Vec<Vec<u8>>,
    /// Deterministic shuffled permutation of `keys`.
    pub shuffled_keys: Vec<Vec<u8>>,
    /// Deterministic sample of byte slices guaranteed present in `keys`.
    pub present_queries: Vec<Vec<u8>>,
    /// Deterministic byte slices guaranteed absent from `keys`.
    pub absent_queries: Vec<Vec<u8>>,
    /// `(prefix, exact_matching_key_count)` probes verified by `slice::starts_with`.
    pub prefix_probes: Vec<(Vec<u8>, usize)>,
    /// `(query, expected_longest_prefix, expected_common_prefixes_ascending)` probes.
    pub ancestor_probes: Vec<BinaryAncestorProbe>,
}

/// Build the normative `n = 8,192` hierarchical URN prefix corpus (`design/05` §6.2).
///
/// Generates structured OIDC/IAM URNs sharing multi-level namespace, region,
/// tenant, service, and resource prefixes (including stored internal ancestor
/// URNs so internal trie nodes carry terminal keys alongside leaf children).
///
/// # Panics
///
/// Panics only if an internal uniqueness or oracle sanity check fails.
pub fn hierarchical_urn_8k() -> PrefixStringCorpus {
    hierarchical_urn_corpus(HIERARCHICAL_URN_8K_LEN, SEED_URN_8K)
}

/// Build a deterministic hierarchical URN prefix corpus of `n` distinct sorted keys.
///
/// # Panics
///
/// Panics if `n == 0` or if internal invariants fail.
pub fn hierarchical_urn_corpus(n: usize, seed: u64) -> PrefixStringCorpus {
    assert!(n > 0, "hierarchical_urn_corpus requires n >= 1");
    let regions = ["us-east-1", "us-west-2", "eu-central-1", "ap-northeast-1"];
    let services = [
        "token-exchange",
        "policy-engine",
        "session-broker",
        "audit-ledger",
    ];
    let resources = ["binding", "grant", "principal", "delegation"];

    let mut set = BTreeSet::new();
    let mut tenant_idx = 0_usize;
    while set.len() < n {
        let region = regions[tenant_idx % regions.len()];
        let tenant_base =
            format!("urn:frost:enterprise-iam:region-{region}:tenant-{tenant_idx:04}");
        // Insert the tenant ancestor URN itself when space remains so internal prefix nodes terminate keys.
        if set.len() < n && tenant_idx.is_multiple_of(4) {
            set.insert(tenant_base.clone());
        }
        for (svc_slot, service) in services.iter().enumerate() {
            if set.len() >= n {
                break;
            }
            let svc_prefix = format!("{tenant_base}:service-{service}");
            if set.len() < n && (tenant_idx + svc_slot).is_multiple_of(8) {
                set.insert(svc_prefix.clone());
            }
            for resource in &resources {
                for item in 0_usize..8 {
                    if set.len() >= n {
                        break;
                    }
                    set.insert(format!(
                        "{svc_prefix}:resource-{resource}:v01:entry-{item:03}"
                    ));
                }
            }
        }
        tenant_idx += 1;
    }

    let keys: Vec<String> = set.into_iter().collect();
    assert_eq!(keys.len(), n);

    let mut probe_prefixes = vec![
        String::new(),
        "urn:frost:".to_string(),
        "urn:frost:enterprise-iam:region-us-east-1:".to_string(),
        "urn:frost:enterprise-iam:region-us-east-1:tenant-0000".to_string(),
        "urn:frost:enterprise-iam:region-us-east-1:tenant-0000:service-token-exchange".to_string(),
        "urn:frost:nonexistent:".to_string(),
    ];
    probe_prefixes.push(keys[0].clone());
    probe_prefixes.push(keys[keys.len() / 2].clone());

    build_string_corpus_views(keys, &probe_prefixes, seed)
}

/// Build a deterministic multi-byte UTF-8 prefix corpus spanning empty `""`,
/// 2-byte Latin/Greek, 3-byte CJK/Devanagari, and 4-byte emoji sharing leading
/// UTF-8 code units (`'🦀'` `F0 9F A6 80` vs `'🦁'` `F0 9F A6 81`).
///
/// # Panics
///
/// Panics only if an internal oracle sanity check fails.
pub fn utf8_multibyte_prefix_corpus() -> PrefixStringCorpus {
    let raw = [
        "",
        "a",
        "ab",
        "abc",
        "café",
        "café/crème",
        "café/éclair",
        "café/étoile",
        "naïve",
        "naïveté",
        "αβ",
        "αβγ",
        "αβγ/δε",
        "αβγ/δζ",
        "αβδ",
        "नमस्ते",
        "नमस्ते/विश्व",
        "नमस्कार",
        "東京",
        "東京都",
        "東京都/新宿区",
        "東京都/渋谷区",
        "東京都/港区",
        "京都",
        "京都市",
        "🦀",
        "🦀/frost",
        "🦀/frost/trie",
        "🦁",
        "🦁/mane",
        "🧪",
        "🧪/lab",
        "🧬",
        "🧬/seq",
    ];
    let set: BTreeSet<String> = raw.into_iter().map(str::to_string).collect();
    let keys: Vec<String> = set.into_iter().collect();

    let probe_prefixes = [
        "",
        "café",
        "café/é",
        "αβγ",
        "東京",
        "東京都/",
        "🦀",
        "🦁",
        "🦊",
    ]
    .into_iter()
    .map(str::to_string)
    .collect::<Vec<_>>();

    let mut corpus = build_string_corpus_views(keys, &probe_prefixes, SEED_UTF8);
    // Add explicit multi-byte sibling misses that share leading UTF-8 bytes with stored keys.
    for extra_miss in [
        "café/é",
        "αβϵ",
        "東京都/千代田区",
        "🦂",
        "🦀/frost/leaf/extra",
    ] {
        if corpus.keys.binary_search(&extra_miss.to_string()).is_err() {
            corpus.absent_queries.push(extra_miss.to_string());
        }
    }
    corpus
}

fn build_string_corpus_views(
    keys: Vec<String>,
    probe_prefixes: &[String],
    seed: u64,
) -> PrefixStringCorpus {
    let mut rng = Rng::new(seed);
    let mut shuffled_keys = keys.clone();
    shuffle_vec(&mut rng, &mut shuffled_keys);

    let query_target = keys.len().min(1_000);
    let mut present_queries = Vec::with_capacity(query_target);
    let len_u64 = u64::try_from(keys.len()).expect("len fits u64");
    for _ in 0..query_target {
        let idx = usize::try_from(rng.below(len_u64)).expect("idx fits usize");
        present_queries.push(keys[idx].clone());
    }

    let mut absent_queries = Vec::with_capacity(query_target);
    for idx in 0..query_target {
        let base = &keys[idx % keys.len()];
        let candidate = format!("{base}:absent-{idx:04}");
        if keys.binary_search(&candidate).is_err() {
            absent_queries.push(candidate);
        }
        if idx.is_multiple_of(5) && base.len() > 8 {
            // Truncate on a valid UTF-8 char boundary to create mid-edge prefix misses.
            let mut cut = base.len() / 2;
            while cut > 0 && !base.is_char_boundary(cut) {
                cut -= 1;
            }
            let truncated = base[..cut].to_string();
            if keys.binary_search(&truncated).is_err() {
                absent_queries.push(truncated);
            }
        }
    }
    absent_queries.sort();
    absent_queries.dedup();

    let prefix_probes: Vec<(String, usize)> = probe_prefixes
        .iter()
        .map(|p| {
            let count = keys.iter().filter(|k| k.starts_with(p.as_str())).count();
            (p.clone(), count)
        })
        .collect();

    let mut ancestor_queries: Vec<String> = Vec::new();
    for step in [0, keys.len() / 4, keys.len() / 2, (keys.len() * 3) / 4] {
        if let Some(k) = keys.get(step) {
            ancestor_queries.push(k.clone());
            ancestor_queries.push(format!("{k}:child-probe"));
        }
    }
    ancestor_queries.push("zzz:unmatched".to_string());

    let ancestor_probes = ancestor_queries
        .into_iter()
        .map(|q| {
            let common: Vec<String> = keys
                .iter()
                .filter(|k| q.starts_with(k.as_str()))
                .cloned()
                .collect();
            let longest = common.iter().max_by_key(|k| k.len()).cloned();
            (q, longest, common)
        })
        .collect();

    PrefixStringCorpus {
        keys,
        shuffled_keys,
        present_queries,
        absent_queries,
        prefix_probes,
        ancestor_probes,
    }
}

/// Build a deterministic binary `[u8]` prefix corpus exercising `b""`, `0x00`,
/// `0xFF`, embedded NULs, invalid UTF-8 bytes, and 0..=32-byte prefix chains.
///
/// # Panics
///
/// Panics only if an internal uniqueness check fails.
pub fn binary_edge_prefix_corpus() -> BinaryPrefixCorpus {
    let mut set: BTreeSet<Vec<u8>> = BTreeSet::new();
    let fixed: &[&[u8]] = &[
        b"",
        &[0x00],
        &[0x00, 0x00],
        &[0x00, 0x00, 0x00],
        &[0x00, 0x00, 0xFF],
        &[0x00, 0x01],
        &[0x00, 0xFF],
        &[0x00, 0xFF, 0x00],
        &[0x7F, 0x80, 0xC0, 0xFE],
        &[0x7F, 0x80, 0xC0, 0xFF],
        &[0x80],
        &[0x80, 0x00, 0xFF],
        &[0xFF],
        &[0xFF, 0x00],
        &[0xFF, 0x00, 0x00],
        &[0xFF, 0xFE],
        &[0xFF, 0xFF],
        &[0xFF, 0xFF, 0xFF],
        b"alpha\0",
        b"alpha\0beta",
        b"alpha\0beta\0gamma",
        b"alpha\0delta",
    ];
    for &slice in fixed {
        set.insert(slice.to_vec());
    }
    // Deep binary chain of lengths 1..=32 alternating 0x00, 0xA5, 0xFF.
    let mut chain = Vec::with_capacity(32);
    for step in 0_u8..32 {
        let byte = match step % 3 {
            0 => 0x00,
            1 => 0xA5,
            _ => 0xFF,
        };
        chain.push(byte);
        set.insert(chain.clone());
    }

    let keys: Vec<Vec<u8>> = set.into_iter().collect();
    let mut rng = Rng::new(SEED_BINARY);
    let mut shuffled_keys = keys.clone();
    shuffle_vec(&mut rng, &mut shuffled_keys);

    let present_queries = keys.clone();
    let candidates_absent: &[&[u8]] = &[
        &[0x00, 0x02],
        &[0x00, 0xFF, 0x01],
        &[0x01],
        &[0x7F, 0x80],
        &[0xFE],
        &[0xFF, 0x01],
        &[0xFF, 0xFF, 0xFE],
        b"alpha",
        b"alpha\0beta\0",
    ];
    let absent_queries: Vec<Vec<u8>> = candidates_absent
        .iter()
        .map(|s| s.to_vec())
        .filter(|v| keys.binary_search(v).is_err())
        .collect();

    let probe_list: &[&[u8]] = &[
        b"",
        &[0x00],
        &[0x00, 0x00],
        &[0xFF],
        b"alpha\0",
        &[0x42, 0x42],
    ];
    let prefix_probes = probe_list
        .iter()
        .map(|p| {
            let count = keys.iter().filter(|k| k.starts_with(p)).count();
            (p.to_vec(), count)
        })
        .collect();

    let ancestor_targets: &[&[u8]] = &[
        b"alpha\0beta\0gamma\0leaf",
        &[0x00, 0x00, 0xFF, 0x11],
        &[0xFF, 0xFF, 0xFF, 0x00],
        &[0x12, 0x34],
    ];
    let ancestor_probes = build_binary_ancestor_probes(&keys, ancestor_targets);

    BinaryPrefixCorpus {
        keys,
        shuffled_keys,
        present_queries,
        absent_queries,
        prefix_probes,
        ancestor_probes,
    }
}

fn build_binary_ancestor_probes(keys: &[Vec<u8>], targets: &[&[u8]]) -> Vec<BinaryAncestorProbe> {
    targets
        .iter()
        .map(|q| {
            let mut common: Vec<Vec<u8>> = keys
                .iter()
                .filter(|k| q.starts_with(k.as_slice()))
                .cloned()
                .collect();
            common.sort_by_key(Vec::len);
            let longest = common.last().cloned();
            (q.to_vec(), longest, common)
        })
        .collect()
}

// ===========================================================================
// 2. Succinct Elias-Fano & Rank-Select BitSet Corpora (T53)
// ===========================================================================

/// Plain-data strictly increasing `u64` corpus for `FrozenEliasFanoSet` / `Map`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EliasFanoCorpus {
    /// Strictly increasing `u64` keys (`keys.windows(2).all(|w| w[0] < w[1])`).
    pub keys: Vec<u64>,
    /// Minimum key (`keys[0]`).
    pub min_key: u64,
    /// Maximum key (`keys[keys.len() - 1]`).
    pub max_key: u64,
    /// Exact inclusive span `max_key - min_key`.
    pub span: u64,
    /// Shifted universe length `span + 1` (`<= u32::MAX` on calibrated fixtures).
    pub universe_len: u64,
    /// Expected Elias-Fano low-bit width `l = floor(log2(span / n))` (`0` when `span < n`).
    pub suggested_low_bits: u32,
    /// Deterministic query keys guaranteed absent from `keys` (below, in-gap, and above).
    pub absent_queries: Vec<u64>,
}

/// Build the calibrated `monotone_gap16` Elias-Fano corpus (`n = 8,192`, `l = 4`).
///
/// # Panics
///
/// Panics only if an internal monotonicity or `l = 4` check fails.
pub fn monotone_gap16() -> EliasFanoCorpus {
    monotone_gap16_n(EF_CALIBRATED_LEN, SEED_EF_GAP16)
}

/// Build a `monotone_gap16` corpus of `n` strictly increasing keys (`l = 4`).
///
/// # Panics
///
/// Panics if `n < 2` or if the resulting shifted universe exceeds `u32::MAX`.
pub fn monotone_gap16_n(n: usize, seed: u64) -> EliasFanoCorpus {
    let corpus = build_bounded_gap_ef(n, seed, 1024, 3, 31);
    if n >= 256 {
        assert_eq!(corpus.suggested_low_bits, 4, "gap16 must select l = 4");
    }
    corpus
}

/// Build the calibrated `monotone_gap256` Elias-Fano corpus (`n = 8,192`, `l = 8`).
///
/// # Panics
///
/// Panics only if an internal monotonicity or `l = 8` check fails.
pub fn monotone_gap256() -> EliasFanoCorpus {
    monotone_gap256_n(EF_CALIBRATED_LEN, SEED_EF_GAP256)
}

/// Build a `monotone_gap256` corpus of `n` strictly increasing keys (`l = 8`).
///
/// # Panics
///
/// Panics if `n < 2` or if the resulting shifted universe exceeds `u32::MAX`.
pub fn monotone_gap256_n(n: usize, seed: u64) -> EliasFanoCorpus {
    let corpus = build_bounded_gap_ef(n, seed, 4096, 145, 383);
    if n >= 256 {
        assert_eq!(corpus.suggested_low_bits, 8, "gap256 must select l = 8");
    }
    corpus
}

fn build_bounded_gap_ef(
    n: usize,
    seed: u64,
    base: u64,
    min_gap: u64,
    max_gap: u64,
) -> EliasFanoCorpus {
    assert!(n >= 2, "Elias-Fano corpus requires n >= 2");
    assert!(min_gap >= 1 && max_gap >= min_gap);
    let mut rng = Rng::new(seed);
    let width = max_gap - min_gap + 1;
    let mut keys = Vec::with_capacity(n);
    let mut cur = base + rng.below(64);
    keys.push(cur);
    for _ in 1..n {
        let gap = min_gap + rng.below(width);
        cur = cur.checked_add(gap).expect("key fits u64");
        keys.push(cur);
    }
    finalize_ef_corpus(keys, &mut rng)
}

/// Build the worst-case Elias-Fano seam corpus (`n = 8,192`, exact `span = 32,767`, `l = 1`).
///
/// Mixes dense contiguous bursts with multi-hundred-code deserts inside an
/// exact `32,767` span (`32_767 / 8_192 == 3` -> `l = 1`), stressing upper-bit
/// unary runs and superblock boundaries (`design/04` §5.1, `design/05` §6.2).
///
/// # Panics
///
/// Panics only if `keys.len() != 8_192`, `span != 32_767`, or `suggested_low_bits != 1`.
pub fn elias_fano_seam_8k_span_32767() -> EliasFanoCorpus {
    let n = EF_CALIBRATED_LEN;
    let base = 65_536_u64;
    let last = base + EF_WORST_CASE_SPAN;
    let mut rng = Rng::new(SEED_EF_SEAM);

    // Deterministically select `n - 2` interior offsets inside `1..EF_WORST_CASE_SPAN`,
    // packing 4,096 dense cluster points and 4,094 scattered points to create
    // uneven unary `high_bits` buckets while locking endpoints to `0` and `32_767`.
    let mut offsets = BTreeSet::new();
    offsets.insert(0_u64);
    offsets.insert(EF_WORST_CASE_SPAN);

    // Dense burst 1 near start (`1..=2048`) and dense burst 2 near middle (`16_000..=18_047`).
    for off in 1_u64..=2_048 {
        offsets.insert(off);
    }
    for off in 16_000_u64..18_048 {
        offsets.insert(off);
    }
    while offsets.len() < n {
        let candidate = 1 + rng.below(EF_WORST_CASE_SPAN - 1);
        offsets.insert(candidate);
    }

    let keys: Vec<u64> = offsets.into_iter().map(|off| base + off).collect();
    assert_eq!(keys.len(), n);
    assert_eq!(keys[0], base);
    assert_eq!(keys[n - 1], last);

    let corpus = finalize_ef_corpus(keys, &mut rng);
    assert_eq!(corpus.span, EF_WORST_CASE_SPAN);
    assert_eq!(corpus.suggested_low_bits, 1);
    corpus
}

fn finalize_ef_corpus(keys: Vec<u64>, rng: &mut Rng) -> EliasFanoCorpus {
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
    let min_key = keys[0];
    let max_key = keys[keys.len() - 1];
    let span = max_key - min_key;
    let universe_len = span + 1;
    assert!(
        u32::try_from(universe_len).is_ok(),
        "calibrated Elias-Fano corpus must satisfy universe_len <= u32::MAX"
    );
    let n_u64 = u64::try_from(keys.len()).expect("len fits u64");
    let ratio = span / n_u64;
    let suggested_low_bits = if ratio <= 1 { 0 } else { ratio.ilog2() };

    let mut absent = BTreeSet::new();
    if min_key > 0 {
        absent.insert(0);
        absent.insert(min_key - 1);
    }
    absent.insert(max_key + 1);
    absent.insert(max_key + 1_024);

    for window in keys.windows(2) {
        if absent.len() >= 1_024 {
            break;
        }
        if window[1] - window[0] > 1 {
            absent.insert(window[0] + 1);
        }
    }
    while absent.len() < 1_024 {
        let probe = max_key + 2 + rng.below(1_048_576);
        if keys.binary_search(&probe).is_err() {
            absent.insert(probe);
        }
    }

    EliasFanoCorpus {
        keys,
        min_key,
        max_key,
        span,
        universe_len,
        suggested_low_bits,
        absent_queries: absent.into_iter().collect(),
    }
}

/// Extreme `u64` endpoint sorted key vector (`0` and `u64::MAX`) for verifying
/// `u128`-safe `base`-shift overflow handling and `universe_len > u32::MAX`
/// `CapacityExceeded` rejection (`design/04` §5.1).
pub fn elias_fano_u64_extremes() -> Vec<u64> {
    vec![0, 1, 2, u64::from(u32::MAX) - 1, u64::MAX]
}

/// Plain-data rank/select bitset fixture (`U = 262,144` or `U = 1,048,576`)
/// with both sorted bit indices and little-endian packed 64-bit words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankSelectBitSetCorpus {
    /// Total bit universe length `U` (`<= u32::MAX`).
    pub universe_len: usize,
    /// Strictly ascending indices `< universe_len` of all `1` bits.
    pub set_bits: Vec<u32>,
    /// Little-endian packed 64-bit words (`words.len() == universe_len.div_ceil(64)`).
    pub words: Vec<u64>,
    /// Exact number of `1` bits in `0..universe_len`.
    pub ones_count: usize,
    /// Exact number of `0` bits in `0..universe_len`.
    pub zeros_count: usize,
    /// Boundary bit positions (`0`, word/superblock seams, `universe_len`, OOB) for `rank0`/`rank1`.
    pub rank_probe_positions: Vec<usize>,
}

/// Build a sparse bitset of universe `universe_len` (`262,144` or `1,048,576`)
/// with long `0`-bit runs designed to exercise both the worst-case dense
/// `1,024`-superblock (`524,288`-bit) `select1` binary-search boundary and
/// sparse `> 1,024`-superblock `select1` blocks (`design/04` §5.1).
///
/// # Panics
///
/// Panics if `universe_len == 0` or `universe_len > u32::MAX as usize`.
pub fn sparse_long_zero_runs_bitset(universe_len: usize) -> RankSelectBitSetCorpus {
    assert!(universe_len > 0, "universe_len must be positive");
    let _ = u32::try_from(universe_len - 1).expect("max bit index fits u32");

    let word_len = universe_len.div_ceil(64);
    let mut words = vec![0_u64; word_len];
    let mut rng = Rng::new(SEED_BITSET ^ u64::try_from(universe_len).expect("len fits u64"));

    let set_bit = |words: &mut [u64], pos: usize| {
        if pos < universe_len {
            words[pos / 64] |= 1_u64 << (pos % 64);
        }
    };

    if universe_len >= BITSET_UNIVERSE_1M {
        // Block 0 of 1,024 ones spanning EXACTLY 1,024 aligned 512-bit superblocks
        // (`sb 0 ..= sb 1023`), hitting the worst-case dense `<= 20`-probe path!
        set_bit(&mut words, 0);
        for k in 1_usize..1_023 {
            set_bit(&mut words, k * 512 + (k % 64));
        }
        set_bit(&mut words, 1_023 * 512 + 128);

        // Block 1 of 1,024 ones starting inside `sb 1023` (`1023 * 512 + 256`) and ending
        // at `universe_len - 1` (`sb 2047`), spanning `1,025 > 1,024` superblocks with a
        // >520,000-bit zero desert so the block takes the sparse explicit-positions path!
        set_bit(&mut words, 1_023 * 512 + 256);
        let tail_start = universe_len - 2_048;
        for k in 0_usize..1_022 {
            set_bit(&mut words, tail_start + k * 2);
        }
        set_bit(&mut words, universe_len - 1);
    } else {
        // For U = 262,144 (`512` superblocks), span the entire universe with 1,024+ sparse 1s
        // separated by long zero deserts up to 65,536 bits.
        set_bit(&mut words, 0);
        for k in 1_usize..512 {
            set_bit(&mut words, 64 + k * 128);
        }
        let tail_base = universe_len - 4_096;
        for k in 0_usize..520 {
            let jitter = usize::try_from(rng.below(4)).expect("jitter fits usize");
            set_bit(&mut words, tail_base + k * 7 + jitter);
        }
        set_bit(&mut words, universe_len - 1);
    }

    finalize_bitset_corpus(universe_len, words)
}

/// Build a dense bitset of universe `universe_len` (`262,144` or `1,048,576`)
/// with long `1`-bit runs (the complement of [`sparse_long_zero_runs_bitset`]),
/// exercising `select0` and `rank0` across long opposite-bit runs.
///
/// # Panics
///
/// Panics if `universe_len == 0` or `universe_len > u32::MAX as usize`.
pub fn dense_long_one_runs_bitset(universe_len: usize) -> RankSelectBitSetCorpus {
    let sparse = sparse_long_zero_runs_bitset(universe_len);
    let mut words: Vec<u64> = sparse.words.iter().map(|&w| !w).collect();
    let rem = universe_len % 64;
    if rem != 0
        && let Some(last) = words.last_mut()
    {
        *last &= (1_u64 << rem) - 1;
    }
    finalize_bitset_corpus(universe_len, words)
}

fn finalize_bitset_corpus(universe_len: usize, words: Vec<u64>) -> RankSelectBitSetCorpus {
    let mut set_bits = Vec::new();
    for (word_idx, &word) in words.iter().enumerate() {
        let mut w = word;
        while w != 0 {
            let bit = usize::try_from(w.trailing_zeros()).expect("tz fits usize");
            let pos = word_idx * 64 + bit;
            assert!(
                pos < universe_len,
                "trailing bits >= universe_len must be zero"
            );
            set_bits.push(u32::try_from(pos).expect("bit index fits u32"));
            w &= w - 1;
        }
    }
    let ones_count = set_bits.len();
    let zeros_count = universe_len - ones_count;

    let mut probes = vec![0, 1, 63, 64, 65, 511, 512, 513];
    for frac in [4, 2, 1] {
        let p = universe_len / frac;
        probes.push(p.saturating_sub(1));
        probes.push(p);
        probes.push(p + 1);
    }
    probes.push(universe_len + 64);
    probes.sort_unstable();
    probes.dedup();

    RankSelectBitSetCorpus {
        universe_len,
        set_bits,
        words,
        ones_count,
        zeros_count,
        rank_probe_positions: probes,
    }
}

// ===========================================================================
// 3. MPHF & Static-Function Random u64 Corpora (T54, E6)
// ===========================================================================

/// Plain-data distinct `u64` key corpus with guaranteed-disjoint absent queries
/// for `FrozenMphfSet`, `FrozenMphfMap`, `FrozenStaticFunc`, and `E6` filters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RandomU64Corpus {
    /// Distinct `u64` keys in deterministic pseudorandom emission order (`keys.len() == n`).
    pub keys: Vec<u64>,
    /// Strictly ascending copy of `keys` for `O(log n)` membership checks.
    pub sorted_keys: Vec<u64>,
    /// Distinct `u64` query keys guaranteed 100% disjoint from `keys`.
    pub absent_queries: Vec<u64>,
}

/// Build the normative `n = 1,000` `random_u64` MPHF corpus (`10,000` absent queries).
///
/// # Panics
///
/// Panics only if an internal disjointness check fails.
pub fn random_u64_1k() -> RandomU64Corpus {
    random_u64_keys(MPHF_1K_LEN, 10_000, SEED_MPHF_1K)
}

/// Build the normative `n = 100,000` `random_u64` MPHF & filter calibration corpus
/// (`100,000` independent absent queries).
///
/// # Panics
///
/// Panics only if an internal disjointness check fails.
pub fn random_u64_100k() -> RandomU64Corpus {
    random_u64_keys(MPHF_100K_LEN, 100_000, SEED_MPHF_100K)
}

/// Build a deterministic corpus of `n` distinct `u64` keys and `absent_len`
/// guaranteed-disjoint absent query keys from `seed`.
///
/// # Panics
///
/// Panics only if an internal uniqueness or disjointness check fails.
pub fn random_u64_keys(n: usize, absent_len: usize, seed: u64) -> RandomU64Corpus {
    let mut rng = Rng::new(seed);
    let mut unique = BTreeSet::new();
    let mut keys = Vec::with_capacity(n);
    while keys.len() < n {
        let candidate = rng.next_u64();
        if unique.insert(candidate) {
            keys.push(candidate);
        }
    }
    let sorted_keys: Vec<u64> = unique.into_iter().collect();

    let mut absent_unique = BTreeSet::new();
    let mut absent_queries = Vec::with_capacity(absent_len);
    while absent_queries.len() < absent_len {
        let probe = rng.next_u64();
        if sorted_keys.binary_search(&probe).is_err() && absent_unique.insert(probe) {
            absent_queries.push(probe);
        }
    }

    RandomU64Corpus {
        keys,
        sorted_keys,
        absent_queries,
    }
}

// ===========================================================================
// 4. CIDR / BitPrefix LPM Corpora & Independent Max-Prefix Oracles (T55)
// ===========================================================================

/// Mask all host bits below `prefix_len` (`0..=32`) of an IPv4 `u32` address to zero.
///
/// # Panics
///
/// Panics if `prefix_len > 32`.
pub const fn mask_ipv4(addr: u32, prefix_len: u8) -> u32 {
    assert!(prefix_len <= 32, "IPv4 prefix_len must be <= 32");
    if prefix_len == 0 {
        0
    } else {
        addr & (!0_u32 << (32 - prefix_len))
    }
}

/// Mask all host bits below `prefix_len` (`0..=128`) of an IPv6 `u128` address to zero.
///
/// # Panics
///
/// Panics if `prefix_len > 128`.
pub const fn mask_ipv6(addr: u128, prefix_len: u8) -> u128 {
    assert!(prefix_len <= 128, "IPv6 prefix_len must be <= 128");
    if prefix_len == 0 {
        0
    } else {
        addr & (!0_u128 << (128 - prefix_len))
    }
}

/// Mask all host bits below `prefix_len` (`0..=4`) of a 4-bit `BitNet` nibble (`0..16`).
///
/// # Panics
///
/// Panics if `prefix_len > 4`.
pub const fn mask_bitnet4(addr: u8, prefix_len: u8) -> u8 {
    assert!(prefix_len <= 4, "4-bit BitNet prefix_len must be <= 4");
    let low4 = addr & 0x0F;
    if prefix_len == 0 {
        0
    } else {
        low4 & ((0x0F_u8 << (4 - prefix_len)) & 0x0F)
    }
}

/// Independent linear longest-prefix-match reference oracle for canonical IPv4 rules.
///
/// When duplicate prefixes appear in `rules`, last-value-wins (`[SET-REP]`) applies.
///
/// # Panics
///
/// Panics if any rule has `prefix_len > 32` or non-zero host bits.
pub fn oracle_lpm_ipv4<V: Copy>(rules: &[((u32, u8), V)], addr: u32) -> Option<((u32, u8), V)> {
    let mut best: Option<((u32, u8), V)> = None;
    for &((net, plen), val) in rules {
        assert_eq!(mask_ipv4(net, plen), net, "non-canonical IPv4 rule");
        if mask_ipv4(addr, plen) == net && best.is_none_or(|((_, best_len), _)| plen >= best_len) {
            best = Some(((net, plen), val));
        }
    }
    best
}

/// Independent linear longest-prefix-match reference oracle for canonical IPv6 rules.
///
/// When duplicate prefixes appear in `rules`, last-value-wins (`[SET-REP]`) applies.
///
/// # Panics
///
/// Panics if any rule has `prefix_len > 128` or non-zero host bits.
pub fn oracle_lpm_ipv6<V: Copy>(rules: &[((u128, u8), V)], addr: u128) -> Option<((u128, u8), V)> {
    let mut best: Option<((u128, u8), V)> = None;
    for &((net, plen), val) in rules {
        assert_eq!(mask_ipv6(net, plen), net, "non-canonical IPv6 rule");
        if mask_ipv6(addr, plen) == net && best.is_none_or(|((_, best_len), _)| plen >= best_len) {
            best = Some(((net, plen), val));
        }
    }
    best
}

/// Independent linear longest-prefix-match reference oracle for canonical 4-bit `BitNet` rules.
///
/// # Panics
///
/// Panics if `addr >= 16` or if any rule has `prefix_len > 4` or non-zero host bits.
pub fn oracle_lpm_bitnet4<V: Copy>(rules: &[((u8, u8), V)], addr: u8) -> Option<((u8, u8), V)> {
    assert!(addr < 16, "4-bit BitNet address must lie in 0..16");
    let mut best: Option<((u8, u8), V)> = None;
    for &((net, plen), val) in rules {
        assert!(net < 16 && mask_bitnet4(net, plen) == net);
        if mask_bitnet4(addr, plen) == net && best.is_none_or(|((_, best_len), _)| plen >= best_len)
        {
            best = Some(((net, plen), val));
        }
    }
    best
}

/// Plain-data overlapping IPv4 BGP routing corpus (`((network_u32, prefix_len), next_hop)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv4LpmCorpus {
    /// Distinct canonical `((network, prefix_len), next_hop)` rules including `/0`..=`/32`.
    pub rules: Vec<((u32, u8), u32)>,
    /// Rules with the `/0` default route removed so unrouted miss addresses occur.
    pub rules_without_default: Vec<((u32, u8), u32)>,
    /// Deterministic probe IPv4 addresses covering deep overlaps, `/32` hosts, and holes.
    pub probe_addrs: Vec<u32>,
}

/// Build the normative `n = 10,000` overlapping IPv4 BGP corpus (`design/05` §6.2).
///
/// # Panics
///
/// Panics only if an internal uniqueness or canonical-mask check fails.
pub fn ipv4_bgp_10k_overlapping() -> Ipv4LpmCorpus {
    ipv4_bgp_overlapping(IPV4_BGP_10K_LEN, SEED_IPV4_10K)
}

/// Build a deterministic overlapping IPv4 BGP corpus of `n` distinct canonical prefixes.
///
/// # Panics
///
/// Panics if `n == 0` or if internal canonical-mask invariants fail.
pub fn ipv4_bgp_overlapping(n: usize, seed: u64) -> Ipv4LpmCorpus {
    assert!(n > 0, "ipv4_bgp_overlapping requires n >= 1");
    let mut rng = Rng::new(seed);
    let mut unique: BTreeSet<(u32, u8)> = BTreeSet::new();
    let mut prefixes: Vec<(u32, u8)> = Vec::with_capacity(n);

    // Seed `/0` default route plus 16 `/8` umbrellas so nested `/12..=/32` children overlap deeply.
    unique.insert((0_u32, 0_u8));
    prefixes.push((0_u32, 0_u8));

    let mut umbrellas = Vec::new();
    for oct in [
        10_u32, 17, 23, 38, 45, 64, 100, 128, 140, 172, 185, 192, 198, 203,
    ] {
        if prefixes.len() >= n {
            break;
        }
        let net8 = mask_ipv4(oct << 24, 8);
        if unique.insert((net8, 8)) {
            prefixes.push((net8, 8));
            umbrellas.push((net8, 8_u8));
        }
    }

    // Add `/12..=/16` regional aggregates under the `/8` umbrellas.
    for &(base8, _) in &umbrellas.clone() {
        for sub in 0_u32..16 {
            if prefixes.len() >= n {
                break;
            }
            let plen = 12 + u8::try_from(sub % 5).expect("fits u8");
            let raw = base8 | ((sub * 19) << 16);
            let net = mask_ipv4(raw, plen);
            if unique.insert((net, plen)) {
                prefixes.push((net, plen));
                umbrellas.push((net, plen));
            }
        }
    }

    // Realistic BGP distribution: ~55% `/24`, ~25% `/17..=/23`, ~15% `/25..=/31`, ~5% `/32`,
    // anchored 75% inside existing umbrellas to guarantee multi-level overlapping hierarchies!
    while prefixes.len() < n {
        let bucket = rng.below(100);
        let plen: u8 = if bucket < 55 {
            24
        } else if bucket < 80 {
            17 + u8::try_from(rng.below(7)).expect("fits u8")
        } else if bucket < 95 {
            25 + u8::try_from(rng.below(7)).expect("fits u8")
        } else {
            32
        };
        let raw_rand = u32::try_from(rng.next_u64() & 0xFFFF_FFFF).expect("fits u32");
        let raw_addr = if !umbrellas.is_empty() && rng.below(4) < 3 {
            let u_idx =
                usize::try_from(rng.below(u64::try_from(umbrellas.len()).expect("len fits u64")))
                    .expect("idx fits usize");
            let (u_net, u_len) = umbrellas[u_idx];
            if plen > u_len {
                let host_mask = !0_u32 >> u_len;
                u_net | (raw_rand & host_mask)
            } else {
                raw_rand
            }
        } else {
            raw_rand
        };
        let net = mask_ipv4(raw_addr, plen);
        if unique.insert((net, plen)) {
            prefixes.push((net, plen));
        }
    }

    shuffle_vec(&mut rng, &mut prefixes);
    let rules: Vec<((u32, u8), u32)> = prefixes
        .iter()
        .enumerate()
        .map(|(idx, &p)| (p, u32::try_from(idx + 1).expect("next hop fits u32")))
        .collect();
    let rules_without_default: Vec<((u32, u8), u32)> = rules
        .iter()
        .copied()
        .filter(|&((_, plen), _)| plen != 0)
        .collect();

    let mut probe_addrs = vec![0_u32, u32::MAX, 0x0A00_0001, 0x7F00_0001];
    for idx in 0_usize..2_044 {
        if idx % 3 == 2 {
            probe_addrs.push(u32::try_from(rng.next_u64() & 0xFFFF_FFFF).expect("fits u32"));
        } else {
            let ((net, plen), _) = rules[(idx * 7) % rules.len()];
            let host_bits = if plen == 32 {
                0
            } else {
                u32::try_from(rng.next_u64() & 0xFFFF_FFFF).expect("fits u32")
                    & (!0_u32 >> plen.max(1))
            };
            probe_addrs.push(net | host_bits);
        }
    }

    Ipv4LpmCorpus {
        rules,
        rules_without_default,
        probe_addrs,
    }
}

/// Plain-data overlapping IPv6 BGP routing corpus (`((network_u128, prefix_len), next_hop)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv6LpmCorpus {
    /// Distinct canonical `((network, prefix_len), next_hop)` IPv6 rules (`/0`..=`/128`).
    pub rules: Vec<((u128, u8), u32)>,
    /// Rules with `/0` omitted so miss queries occur.
    pub rules_without_default: Vec<((u128, u8), u32)>,
    /// Deterministic IPv6 probe addresses exercising `/63`/`/64`/`/65` word seams, `/128`, and holes.
    pub probe_addrs: Vec<u128>,
}

/// Build the canonical `n = 2,000` overlapping IPv6 BGP corpus.
///
/// # Panics
///
/// Panics only if an internal uniqueness or canonical-mask check fails.
pub fn ipv6_bgp_2k_overlapping() -> Ipv6LpmCorpus {
    ipv6_bgp_overlapping(IPV6_BGP_2K_LEN, SEED_IPV6_2K)
}

/// Build a deterministic overlapping IPv6 BGP corpus of `n` distinct canonical prefixes,
/// explicitly including `/0`, `/32`, `/48`, `/63`, `/64`, `/65` (`u64` word boundary!),
/// `/96`, and `/128` nested routes.
///
/// # Panics
///
/// Panics if `n == 0` or if internal canonical-mask checks fail.
pub fn ipv6_bgp_overlapping(n: usize, seed: u64) -> Ipv6LpmCorpus {
    assert!(n > 0, "ipv6_bgp_overlapping requires n >= 1");
    let mut rng = Rng::new(seed);
    let mut unique: BTreeSet<(u128, u8)> = BTreeSet::new();
    let mut prefixes: Vec<(u128, u8)> = Vec::with_capacity(n);

    unique.insert((0_u128, 0_u8));
    prefixes.push((0_u128, 0_u8));

    let seam_lengths: [u8; 10] = [16, 32, 48, 56, 63, 64, 65, 80, 96, 128];
    let mut roots = Vec::new();
    for block in 0_u128..16 {
        if prefixes.len() >= n {
            break;
        }
        let base32 = mask_ipv6((0x2001_0db8_u128 + block) << 96, 32);
        if unique.insert((base32, 32)) {
            prefixes.push((base32, 32));
            roots.push(base32);
        }
    }

    while prefixes.len() < n {
        let plen = seam_lengths[usize::try_from(
            rng.below(u64::try_from(seam_lengths.len()).expect("fits u64")),
        )
        .expect("fits usize")];
        let rand128 = (u128::from(rng.next_u64()) << 64) | u128::from(rng.next_u64());
        let raw = if !roots.is_empty() && plen > 32 && rng.below(4) < 3 {
            let r_idx =
                usize::try_from(rng.below(u64::try_from(roots.len()).expect("len fits u64")))
                    .expect("idx fits usize");
            roots[r_idx] | (rand128 & (!0_u128 >> 32))
        } else {
            rand128
        };
        let net = mask_ipv6(raw, plen);
        if unique.insert((net, plen)) {
            prefixes.push((net, plen));
        }
    }

    shuffle_vec(&mut rng, &mut prefixes);
    let rules: Vec<((u128, u8), u32)> = prefixes
        .iter()
        .enumerate()
        .map(|(idx, &p)| (p, u32::try_from(idx + 1).expect("next hop fits u32")))
        .collect();
    let rules_without_default = rules
        .iter()
        .copied()
        .filter(|&((_, plen), _)| plen != 0)
        .collect();

    let mut probe_addrs = vec![0_u128, u128::MAX, 1_u128];
    for idx in 0_usize..509 {
        if idx % 3 == 2 {
            probe_addrs.push((u128::from(rng.next_u64()) << 64) | u128::from(rng.next_u64()));
        } else {
            let ((net, plen), _) = rules[(idx * 5) % rules.len()];
            let rand128 = (u128::from(rng.next_u64()) << 64) | u128::from(rng.next_u64());
            let host = if plen == 128 {
                0
            } else {
                rand128 & (!0_u128 >> plen.max(1))
            };
            probe_addrs.push(net | host);
        }
    }

    Ipv6LpmCorpus {
        rules,
        rules_without_default,
        probe_addrs,
    }
}

/// Exhaustive 4-bit `BitNet` (`addr in 0..16`, `prefix_len in 0..=4`) rule corpus
/// for checking Patricia tries and interval-compilation parity against
/// [`oracle_lpm_bitnet4`] over all `16` domain addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitNet4ExhaustiveCorpus {
    /// All `31` canonical `(masked_addr, prefix_len)` 4-bit prefixes (`1 + 2 + 4 + 8 + 16`).
    pub all_canonical_prefixes: Vec<(u8, u8)>,
    /// Suite of overlapping 4-bit routing tables `Vec<((addr, prefix_len), value)>`.
    pub sample_tables: Vec<Vec<((u8, u8), u16)>>,
}

/// Build the exhaustive 4-bit `BitNet` rule suite (`31` canonical prefixes and
/// `64` structured + pseudorandom overlapping rule tables).
///
/// # Panics
///
/// Panics only if the generated prefix count differs from `31`.
pub fn bitnet4_exhaustive_corpus() -> BitNet4ExhaustiveCorpus {
    let mut all_canonical_prefixes = Vec::with_capacity(31);
    for plen in 0_u8..=4 {
        let step: u8 = if plen == 0 { 16 } else { 1_u8 << (4 - plen) };
        let mut net = 0_u8;
        while net < 16 {
            assert_eq!(mask_bitnet4(net, plen), net);
            all_canonical_prefixes.push((net, plen));
            net = net.saturating_add(step);
        }
    }
    assert_eq!(all_canonical_prefixes.len(), 31);

    let mut sample_tables: Vec<Vec<((u8, u8), u16)>> = Vec::with_capacity(64);
    // 1. Empty table
    sample_tables.push(Vec::new());
    // 2. Default `/0` only
    sample_tables.push(vec![((0, 0), 1)]);
    // 3. Complete 31-node binary trie
    sample_tables.push(
        all_canonical_prefixes
            .iter()
            .enumerate()
            .map(|(i, &p)| (p, u16::try_from(i + 1).expect("fits u16")))
            .collect(),
    );
    // 4. Nested chain `/0 -> /1 -> /2 -> /3 -> /4` plus duplicate overwrite
    sample_tables.push(vec![
        ((0, 0), 10),
        ((8, 1), 20),
        ((12, 2), 30),
        ((14, 3), 40),
        ((15, 4), 50),
        ((12, 2), 300),
    ]);

    let mut rng = Rng::new(SEED_BITNET4);
    while sample_tables.len() < 64 {
        let len = 1 + usize::try_from(rng.below(18)).expect("fits usize");
        let mut table = Vec::with_capacity(len);
        for slot in 0..len {
            let p_idx = usize::try_from(rng.below(31)).expect("fits usize");
            let val = u16::try_from((slot + 1) * 7 + p_idx).expect("fits u16");
            table.push((all_canonical_prefixes[p_idx], val));
        }
        sample_tables.push(table);
    }

    BitNet4ExhaustiveCorpus {
        all_canonical_prefixes,
        sample_tables,
    }
}

// ===========================================================================
// 5. Probabilistic Filter Calibration Corpora (E6: T63, T64)
// ===========================================================================

/// Canonical small `Xor8` / `Xor16` filter build cardinality (`4,000`).
pub const FILTER_4K_LEN: usize = 4_000;

/// Canonical large filter build cardinality (`100,000`).
pub const FILTER_100K_LEN: usize = 100_000;

/// Canonical absent-query batch size (`100,000`) for 8-bit fuse/xor and blocked Bloom filters.
pub const FILTER_QUERY_100K_LEN: usize = 100_000;

/// Canonical absent-query batch size (`1,000,000`) for 16-bit fuse/xor filters.
pub const FILTER_QUERY_1M_LEN: usize = 1_000_000;

const SEED_FILTER_4K_Q100K: u64 = 0x4536_464C_5434_0100;
const SEED_FILTER_100K_Q100K: u64 = 0x4536_464C_5464_0100;
const SEED_FILTER_100K_Q1M: u64 = 0x4536_464C_5464_1000;
const SEED_FILTER_4K_Q1M: u64 = 0x4536_464C_5434_1000;

/// Plain-data distinct `u64` build-key and guaranteed-disjoint absent-query
/// corpus for Phase E6 probabilistic filter calibration (`design/05` §6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterU64Corpus {
    /// Distinct `u64` build keys in deterministic pseudorandom order (`keys.len() == n`).
    pub keys: Vec<u64>,
    /// Distinct `u64` absent query keys (`absent_queries.len() == absent_q`),
    /// guaranteed strictly disjoint from `keys`.
    pub absent_queries: Vec<u64>,
}

/// Two-stage 64-bit bijection (`SplitMix64` followed by `MoreMur64`) over `counter`.
///
/// Every step is an invertible permutation on `Z / 2^64 Z` (addition, odd-constant
/// multiplication, and right-shift XOR), so disjoint `counter` ranges produce
/// provably unique and mutually disjoint 64-bit keys in `O(1)` per element while
/// decorrelating from any single-stage `SplitMix64` filter hash function.
#[inline]
const fn bijective_filter_u64(seed: u64, counter: u64) -> u64 {
    let mut z = seed.wrapping_add(counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    z = (z ^ (z >> 27)).wrapping_mul(0x3C79_AC49_2BA7_B653);
    z = (z ^ (z >> 33)).wrapping_mul(0x1C69_B3F7_4AC4_AE35);
    z ^ (z >> 27)
}

/// Build the normative `n = 4,000`, `Q = 100,000` absent-query filter corpus
/// (`FrozenXor8` primary §6.2 calibration fixture).
///
/// # Panics
///
/// Panics only if size conversion to `u64` fails.
pub fn filter_random_u64_4k_q100k() -> FilterU64Corpus {
    filter_random_u64_corpus(FILTER_4K_LEN, FILTER_QUERY_100K_LEN, SEED_FILTER_4K_Q100K)
}

/// Build the normative `n = 100,000`, `Q = 100,000` absent-query filter corpus
/// (`FrozenBinaryFuse8`, `FrozenBlockedBloom`, and `FrozenXor8` `100k` §6.2 fixture).
///
/// # Panics
///
/// Panics only if size conversion to `u64` fails.
pub fn filter_random_u64_100k_q100k() -> FilterU64Corpus {
    filter_random_u64_corpus(
        FILTER_100K_LEN,
        FILTER_QUERY_100K_LEN,
        SEED_FILTER_100K_Q100K,
    )
}

/// Build the normative `n = 100,000`, `Q = 1,000,000` absent-query filter corpus
/// (`FrozenBinaryFuse16` and `FrozenXor16` `100k` §6.2 calibration fixture).
///
/// # Panics
///
/// Panics only if size conversion to `u64` fails.
pub fn filter_random_u64_100k_q1m() -> FilterU64Corpus {
    filter_random_u64_corpus(FILTER_100K_LEN, FILTER_QUERY_1M_LEN, SEED_FILTER_100K_Q1M)
}

/// Build the normative `n = 4,000`, `Q = 1,000,000` absent-query filter corpus
/// (`FrozenXor16` primary `4k` §6.2 calibration fixture).
///
/// # Panics
///
/// Panics only if size conversion to `u64` fails.
pub fn filter_random_u64_4k_q1m() -> FilterU64Corpus {
    filter_random_u64_corpus(FILTER_4K_LEN, FILTER_QUERY_1M_LEN, SEED_FILTER_4K_Q1M)
}

/// Build a deterministic filter calibration corpus with `n` distinct `u64`
/// build keys and `absent_q` distinct `u64` absent query keys guaranteed
/// strictly disjoint from `keys`.
///
/// # Panics
///
/// Panics if `n + absent_q` overflows `usize` or `u64`.
pub fn filter_random_u64_corpus(n: usize, absent_q: usize, seed: u64) -> FilterU64Corpus {
    let total = n
        .checked_add(absent_q)
        .expect("n + absent_q must not overflow usize");
    let _ = u64::try_from(total).expect("n + absent_q must fit in u64");

    let mut keys = Vec::with_capacity(n);
    for idx in 0..n {
        let counter = u64::try_from(idx).expect("idx fits u64");
        keys.push(bijective_filter_u64(seed, counter));
    }

    let mut absent_queries = Vec::with_capacity(absent_q);
    for idx in n..total {
        let counter = u64::try_from(idx).expect("idx fits u64");
        absent_queries.push(bijective_filter_u64(seed, counter));
    }

    FilterU64Corpus {
        keys,
        absent_queries,
    }
}
