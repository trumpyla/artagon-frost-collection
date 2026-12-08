//! Finite formal model for `[PREFIX-COMMON]`: compressed byte-prefix radix trie
//! semantics (`longest_prefix`, `common_prefixes` shortest-first,
//! `keys_with_prefix`, `values_with_prefix`, `prefix_count`) against
//! `BTreeSet`/`BTreeMap` across empty keys, `0x00`/`0xFF` binary edges, in-edge
//! prefixes, and multi-byte UTF-8 char-boundary preservation on `str`.

use std::collections::{BTreeMap, BTreeSet};

use frost_core::read::{PrefixCount, PrefixLookup, PrefixMapLookup, SetContains, ValueRef};
use frost_test_support::exotic_workloads::{
    binary_edge_prefix_corpus, utf8_multibyte_prefix_corpus,
};

#[derive(Clone, Debug)]
struct Edge {
    first_byte: u8,
    label: Vec<u8>,
    child: usize,
}

#[derive(Clone, Debug, Default)]
struct Node {
    value_slot: Option<usize>,
    subtree_start: usize,
    subtree_len: usize,
    edges: Vec<Edge>,
}

/// Flat DFS-preorder compressed radix trie model storing values in byte-sorted
/// preorder so `values_with_prefix` borrows a contiguous slice `&[V]`.
#[derive(Clone, Debug)]
struct RadixMapModel<V> {
    nodes: Vec<Node>,
    keys_sorted: Vec<Vec<u8>>,
    values_sorted: Vec<V>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DuplicateKey;

impl<V> RadixMapModel<V> {
    fn from_iter_last_wins(entries: impl IntoIterator<Item = (Vec<u8>, V)>) -> Self {
        let dedup: BTreeMap<Vec<u8>, V> = entries.into_iter().collect();
        Self::build_from_sorted_unique(dedup.into_iter().collect())
            .expect("BTreeMap entries are sorted and unique")
    }

    fn try_from_sorted_unique(entries: Vec<(Vec<u8>, V)>) -> Result<Self, DuplicateKey> {
        if entries.windows(2).any(|w| w[0].0 >= w[1].0) {
            return Err(DuplicateKey);
        }
        Self::build_from_sorted_unique(entries)
    }

    fn build_from_sorted_unique(entries: Vec<(Vec<u8>, V)>) -> Result<Self, DuplicateKey> {
        if entries.windows(2).any(|w| w[0].0 >= w[1].0) {
            return Err(DuplicateKey);
        }
        let mut nodes = vec![Node::default()];
        let mut keys_sorted = Vec::with_capacity(entries.len());
        let mut values_sorted = Vec::with_capacity(entries.len());
        for (slot, (key, val)) in entries.into_iter().enumerate() {
            insert_sorted(&mut nodes, 0, &key, slot);
            keys_sorted.push(key);
            values_sorted.push(val);
        }
        assign_subtree_ranges(&mut nodes, 0, &mut 0);
        Ok(Self {
            nodes,
            keys_sorted,
            values_sorted,
        })
    }

    fn locate_prefix_node(&self, prefix: &[u8], allow_in_edge: bool) -> Option<usize> {
        let mut cur = 0_usize;
        let mut rest = prefix;
        while !rest.is_empty() {
            let edge = self.nodes[cur]
                .edges
                .iter()
                .find(|e| e.first_byte == rest[0])?;
            if rest.len() < edge.label.len() {
                if allow_in_edge && edge.label.starts_with(rest) {
                    return Some(edge.child);
                }
                return None;
            }
            if !rest.starts_with(&edge.label) {
                return None;
            }
            rest = &rest[edge.label.len()..];
            cur = edge.child;
        }
        Some(cur)
    }

    fn keys_with_prefix(&self, prefix: &[u8], allow_in_edge: bool) -> &[Vec<u8>] {
        let Some(node_idx) = self.locate_prefix_node(prefix, allow_in_edge) else {
            return &[];
        };
        let node = &self.nodes[node_idx];
        &self.keys_sorted[node.subtree_start..node.subtree_start + node.subtree_len]
    }
}

fn insert_sorted(nodes: &mut Vec<Node>, root: usize, key: &[u8], slot: usize) {
    let mut cur = root;
    let mut rest = key;
    while !rest.is_empty() {
        let pos = nodes[cur]
            .edges
            .iter()
            .position(|e| e.first_byte == rest[0]);
        let Some(edge_idx) = pos else {
            let child = nodes.len();
            nodes.push(Node {
                value_slot: Some(slot),
                ..Node::default()
            });
            nodes[cur].edges.push(Edge {
                first_byte: rest[0],
                label: rest.to_vec(),
                child,
            });
            nodes[cur].edges.sort_by_key(|e| e.first_byte);
            return;
        };
        let lcp = nodes[cur].edges[edge_idx]
            .label
            .iter()
            .zip(rest.iter())
            .take_while(|(a, b)| a == b)
            .count();
        if lcp == nodes[cur].edges[edge_idx].label.len() {
            cur = nodes[cur].edges[edge_idx].child;
            rest = &rest[lcp..];
            continue;
        }
        let old_child = nodes[cur].edges[edge_idx].child;
        let old_suffix = nodes[cur].edges[edge_idx].label[lcp..].to_vec();
        let mid_idx = nodes.len();
        let mut mid = Node::default();
        mid.edges.push(Edge {
            first_byte: old_suffix[0],
            label: old_suffix,
            child: old_child,
        });
        let rest_after = &rest[lcp..];
        if rest_after.is_empty() {
            mid.value_slot = Some(slot);
        } else {
            let leaf_idx = nodes.len() + 1;
            mid.edges.push(Edge {
                first_byte: rest_after[0],
                label: rest_after.to_vec(),
                child: leaf_idx,
            });
            mid.edges.sort_by_key(|e| e.first_byte);
            nodes.push(mid);
            nodes.push(Node {
                value_slot: Some(slot),
                ..Node::default()
            });
            nodes[cur].edges[edge_idx].label.truncate(lcp);
            nodes[cur].edges[edge_idx].child = mid_idx;
            return;
        }
        nodes.push(mid);
        nodes[cur].edges[edge_idx].label.truncate(lcp);
        nodes[cur].edges[edge_idx].child = mid_idx;
        return;
    }
    nodes[cur].value_slot = Some(slot);
}

fn assign_subtree_ranges(nodes: &mut [Node], idx: usize, cursor: &mut usize) {
    let start = *cursor;
    if let Some(slot) = nodes[idx].value_slot {
        assert_eq!(slot, *cursor, "DFS preorder must match sorted key slots");
        *cursor += 1;
    }
    let children: Vec<usize> = nodes[idx].edges.iter().map(|e| e.child).collect();
    for child in children {
        assign_subtree_ranges(nodes, child, cursor);
    }
    nodes[idx].subtree_start = start;
    nodes[idx].subtree_len = *cursor - start;
}

impl<V> SetContains<[u8]> for RadixMapModel<V> {
    fn contains(&self, query: &[u8]) -> bool {
        self.get_ref(query).is_some()
    }
}

impl<V> ValueRef<[u8]> for RadixMapModel<V> {
    type Value = V;

    fn get_ref(&self, query: &[u8]) -> Option<&Self::Value> {
        let node_idx = self.locate_prefix_node(query, false)?;
        let slot = self.nodes[node_idx].value_slot?;
        Some(&self.values_sorted[slot])
    }
}

impl<V> PrefixCount<[u8]> for RadixMapModel<V> {
    fn prefix_count(&self, prefix: &[u8]) -> usize {
        self.locate_prefix_node(prefix, true)
            .map_or(0, |idx| self.nodes[idx].subtree_len)
    }
}

impl<V> PrefixLookup<[u8]> for RadixMapModel<V> {
    fn longest_prefix<'q>(&self, query: &'q [u8]) -> Option<&'q [u8]> {
        let mut last = None;
        self.common_prefixes(query, &mut |matched| last = Some(matched));
        last
    }

    fn common_prefixes<'q>(&self, query: &'q [u8], visit: &mut dyn FnMut(&'q [u8])) {
        let mut cur = 0_usize;
        let mut consumed = 0_usize;
        if self.nodes[cur].value_slot.is_some() {
            visit(&query[..0]);
        }
        while consumed < query.len() {
            let rest = &query[consumed..];
            let Some(edge) = self.nodes[cur]
                .edges
                .iter()
                .find(|e| e.first_byte == rest[0])
            else {
                break;
            };
            if !rest.starts_with(&edge.label) {
                break;
            }
            consumed += edge.label.len();
            cur = edge.child;
            if self.nodes[cur].value_slot.is_some() {
                visit(&query[..consumed]);
            }
        }
    }
}

impl<V> PrefixMapLookup<[u8]> for RadixMapModel<V> {
    fn longest_prefix_entry<'q>(&self, query: &'q [u8]) -> Option<(&'q [u8], &Self::Value)> {
        let mut cur = 0_usize;
        let mut consumed = 0_usize;
        let mut best = self.nodes[cur]
            .value_slot
            .map(|slot| (&query[..0], &self.values_sorted[slot]));
        while consumed < query.len() {
            let rest = &query[consumed..];
            let Some(edge) = self.nodes[cur]
                .edges
                .iter()
                .find(|e| e.first_byte == rest[0])
            else {
                break;
            };
            if !rest.starts_with(&edge.label) {
                break;
            }
            consumed += edge.label.len();
            cur = edge.child;
            if let Some(slot) = self.nodes[cur].value_slot {
                best = Some((&query[..consumed], &self.values_sorted[slot]));
            }
        }
        best
    }

    fn values_with_prefix(&self, prefix: &[u8]) -> &[Self::Value] {
        let Some(node_idx) = self.locate_prefix_node(prefix, true) else {
            return &[];
        };
        let node = &self.nodes[node_idx];
        &self.values_sorted[node.subtree_start..node.subtree_start + node.subtree_len]
    }
}

/// Behavior mode so the `[PREFIX-COMMON]` law checker tests both the reference
/// radix trie and realistic wrong-definition mutants.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PrefixModelBehavior {
    Reference,
    OmitEmptyRoot,
    LongestFirst,
    DropInEdgePrefix,
    RawByteLcpMidUtf8,
}

impl PrefixModelBehavior {
    const fn include_empty_root(self) -> bool {
        !matches!(self, Self::OmitEmptyRoot)
    }

    const fn shortest_first(self) -> bool {
        !matches!(self, Self::LongestFirst)
    }

    const fn allow_in_edge_prefix(self) -> bool {
        !matches!(self, Self::DropInEdgePrefix)
    }

    const fn preserve_utf8_terminal_only(self) -> bool {
        !matches!(self, Self::RawByteLcpMidUtf8)
    }
}

const REFERENCE_BEHAVIOR: PrefixModelBehavior = PrefixModelBehavior::Reference;

fn eval_common_bytes<'q>(
    trie: &RadixMapModel<u16>,
    query: &'q [u8],
    behavior: PrefixModelBehavior,
) -> Vec<&'q [u8]> {
    let mut out = Vec::new();
    trie.common_prefixes(query, &mut |slice| {
        if behavior.include_empty_root() || !slice.is_empty() {
            out.push(slice);
        }
    });
    if !behavior.shortest_first() {
        out.reverse();
    }
    out
}

fn eval_str_longest<'q>(
    trie: &RadixMapModel<u16>,
    query: &'q str,
    behavior: PrefixModelBehavior,
) -> Option<&'q str> {
    if !behavior.preserve_utf8_terminal_only() {
        // Wrong definition: walks raw byte LCP along edge bytes even without a terminal key,
        // which can slice mid-codepoint (for example 3 shared bytes of '🦀' vs '🦂')!
        let bytes = query.as_bytes();
        let lcp = trie
            .keys_sorted
            .iter()
            .map(|k| {
                k.iter()
                    .zip(bytes.iter())
                    .take_while(|(a, b)| a == b)
                    .count()
            })
            .max()
            .unwrap_or(0);
        return query.get(..lcp);
    }
    eval_common_bytes(trie, query.as_bytes(), behavior)
        .last()
        .and_then(|b| query.get(..b.len()))
}

fn check_binary_subsets(behavior: PrefixModelBehavior) -> bool {
    let universe: [&[u8]; 7] = [
        b"",
        b"\x00",
        b"\x00\x00",
        b"\x00\xff",
        b"\xff",
        b"\xff\x00",
        b"\xff\xff",
    ];
    let probes: [&[u8]; 10] = [
        b"",
        b"\x00",
        b"\x00\x00",
        b"\x00\x01",
        b"\x00\xff",
        b"\x00\xff\x00",
        b"\x80",
        b"\xff",
        b"\xff\xfe",
        b"\xff\xff\x01",
    ];

    for mask in 0_u32..(1 << universe.len()) {
        let mut entries = Vec::new();
        let mut std_set = BTreeSet::new();
        let mut std_map = BTreeMap::new();
        for (idx, &k) in universe.iter().enumerate() {
            if mask & (1 << idx) != 0 {
                let val = u16::try_from((idx + 1) * 11).expect("fits u16");
                entries.push((k.to_vec(), val));
                std_set.insert(k.to_vec());
                std_map.insert(k.to_vec(), val);
            }
        }
        let trie = RadixMapModel::try_from_sorted_unique(entries).expect("sorted unique");
        for &q in &probes {
            if trie.contains(q) != std_set.contains(q) || trie.get_ref(q) != std_map.get(q) {
                return false;
            }
            let expected_common: Vec<&[u8]> = std_set
                .iter()
                .filter(|k| q.starts_with(k.as_slice()))
                .map(|k| &q[..k.len()])
                .collect();
            let actual_common = eval_common_bytes(&trie, q, behavior);
            if actual_common != expected_common {
                return false;
            }
            if actual_common.last().copied() != expected_common.last().copied() {
                return false;
            }
            let expected_keys: Vec<Vec<u8>> = std_set
                .iter()
                .filter(|k| k.starts_with(q))
                .cloned()
                .collect();
            let actual_keys = trie.keys_with_prefix(q, behavior.allow_in_edge_prefix());
            if actual_keys != expected_keys.as_slice() {
                return false;
            }
            let expected_vals: Vec<u16> = std_map
                .iter()
                .filter(|(k, _)| k.starts_with(q))
                .map(|(_, &v)| v)
                .collect();
            let actual_vals = if behavior.allow_in_edge_prefix() {
                trie.values_with_prefix(q)
            } else {
                trie.locate_prefix_node(q, false).map_or(&[][..], |idx| {
                    let n = &trie.nodes[idx];
                    &trie.values_sorted[n.subtree_start..n.subtree_start + n.subtree_len]
                })
            };
            if actual_vals != expected_vals.as_slice() || actual_vals.len() != expected_keys.len() {
                return false;
            }
        }
    }
    true
}

fn check_utf8_and_binary_corpora(behavior: PrefixModelBehavior) -> bool {
    let utf8 = utf8_multibyte_prefix_corpus();
    let entries: Vec<(Vec<u8>, u16)> = utf8
        .keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_bytes().to_vec(), u16::try_from(i + 1).expect("u16")))
        .collect();
    let trie = RadixMapModel::try_from_sorted_unique(entries).expect("utf8 sorted unique");
    let std_set: BTreeSet<&str> = utf8.keys.iter().map(String::as_str).collect();

    // Include '🦂' (F0 9F A6 82) which shares 3 UTF-8 bytes with '🦀' (F0 9F A6 80) and '🦁' (F0 9F A6 81)!
    let mut str_queries: Vec<&str> = utf8.keys.iter().map(String::as_str).collect();
    str_queries.extend(["", "caf", "café/é", "α", "東", "🦀/frost/leaf", "🦂"]);

    for q in str_queries {
        let expected_common: Vec<&str> = (0..=q.len())
            .filter(|&end| q.is_char_boundary(end) && std_set.contains(&q[..end]))
            .map(|end| &q[..end])
            .collect();
        let actual_common_bytes = eval_common_bytes(&trie, q.as_bytes(), behavior);
        let Some(actual_common_strs) = actual_common_bytes
            .iter()
            .map(|b| q.get(..b.len()))
            .collect::<Option<Vec<&str>>>()
        else {
            return false;
        };
        if actual_common_strs != expected_common {
            return false;
        }
        if eval_str_longest(&trie, q, behavior) != expected_common.last().copied() {
            return false;
        }
    }

    let bin = binary_edge_prefix_corpus();
    let bin_entries: Vec<(Vec<u8>, u16)> = bin
        .keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.clone(), u16::try_from(i + 1).expect("u16")))
        .collect();
    let bin_trie = RadixMapModel::from_iter_last_wins(bin_entries);
    for (prefix, expected_count) in &bin.prefix_probes {
        let count = if behavior.allow_in_edge_prefix() {
            bin_trie.prefix_count(prefix)
        } else {
            bin_trie
                .locate_prefix_node(prefix, false)
                .map_or(0, |idx| bin_trie.nodes[idx].subtree_len)
        };
        if count != *expected_count || bin_trie.values_with_prefix(prefix).len() != *expected_count
        {
            return false;
        }
    }
    true
}

fn prefix_common_law(behavior: PrefixModelBehavior) -> bool {
    check_binary_subsets(behavior) && check_utf8_and_binary_corpora(behavior)
}

#[test]
fn prefix_queries_match_byte_prefix_oracle_and_preserve_utf8_boundaries() {
    assert!(prefix_common_law(REFERENCE_BEHAVIOR));

    // Duplicate-key checks: `[SET-REP]` last-value-wins on `from_iter`, strict error on `try_from_sorted_unique`.
    let dup = vec![(b"ab".to_vec(), 1_u16), (b"ab".to_vec(), 9_u16)];
    assert_eq!(
        RadixMapModel::try_from_sorted_unique(dup.clone()).unwrap_err(),
        DuplicateKey
    );
    let dedup = RadixMapModel::from_iter_last_wins(dup);
    assert_eq!(dedup.longest_prefix_entry(b"abc"), Some((&b"ab"[..], &9)));
    assert_eq!(dedup.longest_prefix(b"abc"), Some(&b"ab"[..]));

    // Mutant 1: omitting stored empty root prefix `""` / `b""`.
    assert!(!prefix_common_law(PrefixModelBehavior::OmitEmptyRoot));
    // Mutant 2: emitting `common_prefixes` longest-first instead of shortest-first.
    assert!(!prefix_common_law(PrefixModelBehavior::LongestFirst));
    // Mutant 3: dropping in-edge prefix queries that terminate midway inside a compressed edge.
    assert!(!prefix_common_law(PrefixModelBehavior::DropInEdgePrefix));
    // Mutant 4: slicing raw byte LCP mid-codepoint across 4-byte emoji sharing leading UTF-8 bytes.
    assert!(!prefix_common_law(PrefixModelBehavior::RawByteLcpMidUtf8));
}
