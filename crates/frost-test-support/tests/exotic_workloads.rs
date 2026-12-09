//! Determinism, structural invariants, canonical masking, and oracle tests for
//! Phase E5 plain-data exotic workload factories (`exotic_workloads`).
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use frost_test_support::exotic_workloads::{
    BITSET_UNIVERSE_1M, BITSET_UNIVERSE_256K, EF_CALIBRATED_LEN, EF_WORST_CASE_SPAN,
    HIERARCHICAL_URN_8K_LEN, IPV4_BGP_10K_LEN, IPV6_BGP_2K_LEN, MPHF_1K_LEN, MPHF_100K_LEN,
    binary_edge_prefix_corpus, bitnet4_exhaustive_corpus, dense_long_one_runs_bitset,
    elias_fano_seam_8k_span_32767, elias_fano_u64_extremes, hierarchical_urn_8k,
    ipv4_bgp_10k_overlapping, ipv6_bgp_2k_overlapping, mask_bitnet4, mask_ipv4, mask_ipv6,
    monotone_gap16, monotone_gap256, oracle_lpm_bitnet4, oracle_lpm_ipv4, oracle_lpm_ipv6,
    random_u64_1k, random_u64_100k, random_u64_keys, sparse_long_zero_runs_bitset,
    utf8_multibyte_prefix_corpus,
};

fn adjacent_lcp_len(left: &[u8], right: &[u8]) -> usize {
    left.iter()
        .zip(right.iter())
        .take_while(|(a, b)| a == b)
        .count()
}

#[test]
fn prefix_urn_8k_is_deterministic_sorted_unique_and_prefix_compressible() {
    let first = hierarchical_urn_8k();
    let second = hierarchical_urn_8k();
    assert_eq!(first, second, "hierarchical_urn_8k must be deterministic");
    assert_eq!(first.keys.len(), HIERARCHICAL_URN_8K_LEN);
    assert!(
        first.keys.windows(2).all(|w| w[0] < w[1]),
        "keys must be strictly ascending and unique"
    );

    let mut sorted_shuffled = first.shuffled_keys.clone();
    assert_ne!(
        first.shuffled_keys, first.keys,
        "shuffled_keys must permute key order"
    );
    sorted_shuffled.sort();
    assert_eq!(sorted_shuffled, first.keys);

    for query in &first.present_queries {
        assert!(first.keys.binary_search(query).is_ok());
    }
    for query in &first.absent_queries {
        assert!(first.keys.binary_search(query).is_err());
    }
    for (prefix, expected_count) in &first.prefix_probes {
        let actual = first
            .keys
            .iter()
            .filter(|k| k.starts_with(prefix.as_str()))
            .count();
        assert_eq!(actual, *expected_count);
    }

    let mut saw_multi_ancestor = false;
    for (query, longest, common) in &first.ancestor_probes {
        let expected_common: Vec<String> = first
            .keys
            .iter()
            .filter(|k| query.starts_with(k.as_str()))
            .cloned()
            .collect();
        assert_eq!(common, &expected_common);
        assert_eq!(longest.as_ref(), expected_common.last());
        if common.len() >= 2 {
            saw_multi_ancestor = true;
        }
    }
    assert!(
        saw_multi_ancestor,
        "URN corpus must include stored internal ancestor prefixes"
    );

    let raw_bytes: usize = first.keys.iter().map(String::len).sum();
    let shared_bytes: usize = first
        .keys
        .windows(2)
        .map(|w| adjacent_lcp_len(w[0].as_bytes(), w[1].as_bytes()))
        .sum();
    assert!(
        shared_bytes * 4 >= raw_bytes * 3,
        "adjacent LCP sharing ({shared_bytes}/{raw_bytes}) must save >= 75% of raw string bytes"
    );
}

#[test]
fn prefix_utf8_and_binary_edge_corpora_cover_multibyte_and_nul_boundaries() {
    let utf8_a = utf8_multibyte_prefix_corpus();
    let utf8_b = utf8_multibyte_prefix_corpus();
    assert_eq!(utf8_a, utf8_b);
    assert!(utf8_a.keys.windows(2).all(|w| w[0] < w[1]));
    for required in ["", "café", "αβγ", "नमस्ते", "東京都", "🦀", "🦁"] {
        assert!(
            utf8_a.keys.binary_search(&required.to_string()).is_ok(),
            "missing required UTF-8 edge key {required:?}"
        );
    }
    // '🦀' (F0 9F A6 80) and '🦁' (F0 9F A6 81) share their first 3 UTF-8 bytes!
    assert_eq!(
        adjacent_lcp_len("🦀".as_bytes(), "🦁".as_bytes()),
        3,
        "4-byte emoji pair must share 3 leading UTF-8 code units"
    );
    for miss in &utf8_a.absent_queries {
        assert!(utf8_a.keys.binary_search(miss).is_err());
    }

    let bin_a = binary_edge_prefix_corpus();
    let bin_b = binary_edge_prefix_corpus();
    assert_eq!(bin_a, bin_b);
    assert!(bin_a.keys.windows(2).all(|w| w[0] < w[1]));
    for required in [
        b"".as_slice(),
        &[0x00],
        &[0xFF],
        b"alpha\0beta",
        &[0x7F, 0x80, 0xC0, 0xFE],
    ] {
        assert!(bin_a.keys.binary_search(&required.to_vec()).is_ok());
    }
    assert!(
        bin_a.keys.iter().any(|k| std::str::from_utf8(k).is_err()),
        "binary corpus must contain non-UTF-8 byte slices"
    );
    assert!(bin_a.keys.iter().any(|k| k.len() == 32));
    for miss in &bin_a.absent_queries {
        assert!(bin_a.keys.binary_search(miss).is_err());
    }
    for (prefix, count) in &bin_a.prefix_probes {
        let actual = bin_a
            .keys
            .iter()
            .filter(|k| k.starts_with(prefix.as_slice()))
            .count();
        assert_eq!(actual, *count);
    }
}

#[test]
fn elias_fano_corpora_satisfy_monotonicity_low_bits_and_32767_seam() {
    let gap16 = monotone_gap16();
    assert_eq!(gap16, monotone_gap16());
    assert_eq!(gap16.keys.len(), EF_CALIBRATED_LEN);
    assert_eq!(gap16.suggested_low_bits, 4);

    let gap256 = monotone_gap256();
    assert_eq!(gap256, monotone_gap256());
    assert_eq!(gap256.keys.len(), EF_CALIBRATED_LEN);
    assert_eq!(gap256.suggested_low_bits, 8);

    let seam = elias_fano_seam_8k_span_32767();
    assert_eq!(seam, elias_fano_seam_8k_span_32767());
    assert_eq!(seam.keys.len(), EF_CALIBRATED_LEN);
    assert_eq!(seam.span, EF_WORST_CASE_SPAN);
    assert_eq!(seam.suggested_low_bits, 1);

    for corpus in [&gap16, &gap256, &seam] {
        assert!(corpus.keys.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(corpus.min_key, corpus.keys[0]);
        assert_eq!(corpus.max_key, *corpus.keys.last().expect("non-empty"));
        assert_eq!(corpus.span, corpus.max_key - corpus.min_key);
        assert_eq!(corpus.universe_len, corpus.span + 1);
        assert!(u32::try_from(corpus.universe_len).is_ok());
        for absent in &corpus.absent_queries {
            assert!(corpus.keys.binary_search(absent).is_err());
        }
    }

    let extremes = elias_fano_u64_extremes();
    assert!(extremes.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(extremes.first().copied(), Some(0));
    assert_eq!(extremes.last().copied(), Some(u64::MAX));
}

#[test]
fn rank_select_bitsets_preserve_popcount_word_packing_and_superblock_seams() {
    for universe in [BITSET_UNIVERSE_256K, BITSET_UNIVERSE_1M] {
        let sparse = sparse_long_zero_runs_bitset(universe);
        assert_eq!(sparse, sparse_long_zero_runs_bitset(universe));
        let dense = dense_long_one_runs_bitset(universe);
        assert_eq!(dense, dense_long_one_runs_bitset(universe));

        for corpus in [&sparse, &dense] {
            assert_eq!(corpus.universe_len, universe);
            assert_eq!(corpus.words.len(), universe.div_ceil(64));
            assert!(corpus.set_bits.windows(2).all(|w| w[0] < w[1]));
            let popcount: usize = corpus
                .words
                .iter()
                .map(|w| usize::try_from(w.count_ones()).expect("fits usize"))
                .sum();
            assert_eq!(popcount, corpus.ones_count);
            assert_eq!(corpus.set_bits.len(), corpus.ones_count);
            assert_eq!(corpus.ones_count + corpus.zeros_count, universe);
        }

        assert_eq!(sparse.ones_count, dense.zeros_count);
        assert_eq!(sparse.zeros_count, dense.ones_count);
    }

    // Verify exact 1,024-superblock dense boundary AND > 1,024-superblock sparse block on 1M fixture.
    let sparse_1m = sparse_long_zero_runs_bitset(BITSET_UNIVERSE_1M);
    assert_eq!(sparse_1m.ones_count, 2_048);
    let block0_sb_span = (sparse_1m.set_bits[1_023] / 512) - (sparse_1m.set_bits[0] / 512) + 1;
    assert_eq!(
        block0_sb_span, 1_024,
        "first 1,024-one block must span exactly 1,024 512-bit superblocks"
    );
    let block1_sb_span = (sparse_1m.set_bits[2_047] / 512) - (sparse_1m.set_bits[1_024] / 512) + 1;
    assert!(
        block1_sb_span > 1_024,
        "second 1,024-one block must span > 1,024 superblocks ({block1_sb_span})"
    );
}

#[test]
fn mphf_random_u64_corpora_are_distinct_and_disjoint_from_absent_queries() {
    let c1k = random_u64_1k();
    assert_eq!(c1k, random_u64_1k());
    assert_eq!(c1k.keys.len(), MPHF_1K_LEN);
    assert_eq!(c1k.absent_queries.len(), 10_000);

    let c100k = random_u64_100k();
    assert_eq!(c100k.keys.len(), MPHF_100K_LEN);
    assert_eq!(c100k.absent_queries.len(), 100_000);
    assert_eq!(
        random_u64_keys(128, 256, 0xCAFE_BABE),
        random_u64_keys(128, 256, 0xCAFE_BABE)
    );

    for corpus in [&c1k, &c100k] {
        assert_eq!(corpus.sorted_keys.len(), corpus.keys.len());
        assert!(corpus.sorted_keys.windows(2).all(|w| w[0] < w[1]));
        assert_ne!(
            corpus.keys, corpus.sorted_keys,
            "emission order must be pseudorandom, not pre-sorted"
        );
        let absent_unique: BTreeSet<u64> = corpus.absent_queries.iter().copied().collect();
        assert_eq!(absent_unique.len(), corpus.absent_queries.len());
        for probe in &corpus.absent_queries {
            assert!(corpus.sorted_keys.binary_search(probe).is_err());
        }
    }
}

#[test]
fn lpm_ipv4_ipv6_and_bitnet4_corpora_enforce_canonical_masks_and_oracles() {
    let v4 = ipv4_bgp_10k_overlapping();
    assert_eq!(v4, ipv4_bgp_10k_overlapping());
    assert_eq!(v4.rules.len(), IPV4_BGP_10K_LEN);
    let v4_prefixes: BTreeSet<(u32, u8)> = v4.rules.iter().map(|&(p, _)| p).collect();
    assert_eq!(v4_prefixes.len(), IPV4_BGP_10K_LEN);
    assert!(v4_prefixes.contains(&(0, 0)));
    assert!(v4.rules.iter().any(|&((_, plen), _)| plen == 32));
    for &((net, plen), _) in &v4.rules {
        assert!(plen <= 32);
        assert_eq!(mask_ipv4(net, plen), net);
    }

    let mut saw_v4_deep_overlap = false;
    let mut saw_v4_miss_without_default = false;
    for &addr in &v4.probe_addrs {
        let matched = oracle_lpm_ipv4(&v4.rules, addr).expect("/0 default route matches all");
        let match_count = v4
            .rules
            .iter()
            .filter(|&&((net, plen), _)| mask_ipv4(addr, plen) == net)
            .count();
        if match_count >= 3 {
            saw_v4_deep_overlap = true;
        }
        assert!(
            v4.rules
                .iter()
                .filter(|&&((net, plen), _)| mask_ipv4(addr, plen) == net)
                .all(|&((_, plen), _)| plen <= matched.0.1)
        );
        if oracle_lpm_ipv4(&v4.rules_without_default, addr).is_none() {
            saw_v4_miss_without_default = true;
        }
    }
    assert!(
        saw_v4_deep_overlap,
        "IPv4 probes must hit >= 3-deep overlaps"
    );
    assert!(
        saw_v4_miss_without_default,
        "IPv4 probes must exercise unrouted misses without /0"
    );

    let v6 = ipv6_bgp_2k_overlapping();
    assert_eq!(v6, ipv6_bgp_2k_overlapping());
    assert_eq!(v6.rules.len(), IPV6_BGP_2K_LEN);
    let v6_prefixes: BTreeSet<(u128, u8)> = v6.rules.iter().map(|&(p, _)| p).collect();
    assert_eq!(v6_prefixes.len(), IPV6_BGP_2K_LEN);
    for required_plen in [0_u8, 32, 63, 64, 65, 128] {
        assert!(
            v6.rules.iter().any(|&((_, plen), _)| plen == required_plen),
            "IPv6 corpus must include /{required_plen} prefixes"
        );
    }
    for &((net, plen), _) in &v6.rules {
        assert_eq!(mask_ipv6(net, plen), net);
    }
    for &addr in v6.probe_addrs.iter().take(64) {
        let best = oracle_lpm_ipv6(&v6.rules, addr).expect("/0 default matches all");
        assert_eq!(mask_ipv6(addr, best.0.1), best.0.0);
    }

    let bitnet = bitnet4_exhaustive_corpus();
    assert_eq!(bitnet, bitnet4_exhaustive_corpus());
    assert_eq!(bitnet.all_canonical_prefixes.len(), 31);
    assert_eq!(bitnet.sample_tables.len(), 64);
    for &(net, plen) in &bitnet.all_canonical_prefixes {
        assert!(net < 16 && plen <= 4 && mask_bitnet4(net, plen) == net);
    }
    // Table 3 verifies nested `/0 -> /1 -> /2 -> /3 -> /4` plus duplicate `/2` last-value-wins (`300`).
    assert_eq!(oracle_lpm_bitnet4(&bitnet.sample_tables[0], 7), None);
    assert_eq!(
        oracle_lpm_bitnet4(&bitnet.sample_tables[3], 15),
        Some(((15, 4), 50))
    );
    assert_eq!(
        oracle_lpm_bitnet4(&bitnet.sample_tables[3], 13),
        Some(((12, 2), 300))
    );
}
