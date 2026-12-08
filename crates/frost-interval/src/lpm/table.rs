use super::alloc::{boxed::Box, vec::Vec};
use core::{fmt, mem};
use frost_core::{
    SnapshotValue,
    plan::Rejected,
    read::{Len, SetContains, ValueRef, check_batch_len},
};

use super::{BitPrefix, LpmPolicy, prefix::mask};

const NONE: u32 = u32::MAX;

// The first child, if present, immediately follows its parent. The first
// child's exclusive subtree end is the second child's index, when present.
// Storing just one end index per node keeps IPv4 nodes at 20 bytes.
#[derive(Clone, Debug)]
pub(super) struct Node<P> {
    pub(super) prefix: P,
    pub(super) end: u32,
    parent: u32,
    value: u32,
}

/// A compact Patricia table could not represent all input positions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct LpmBuildError;

impl fmt::Display for LpmBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LPM table exceeds its compact index capacity")
    }
}

impl core::error::Error for LpmBuildError {}

/// Allocation-free longest-match queries over an address slice.
pub trait BatchLpm {
    /// Address type accepted by the table.
    type Addr;

    /// One match borrowed from the table.
    type Match<'a>
    where
        Self: 'a;

    /// Most specific matching rule for one address.
    fn longest_match(&self, addr: &Self::Addr) -> Option<Self::Match<'_>>;

    /// Writes matches in input order.
    ///
    /// # Panics
    /// Panics on unequal input and output lengths before any lookup or write.
    #[track_caller]
    fn longest_match_batch<'a>(
        &'a self,
        addrs: &[Self::Addr],
        out: &mut [Option<Self::Match<'a>>],
    ) {
        check_batch_len("longest_match_batch", addrs.len(), out.len());
        for (slot, addr) in out.iter_mut().zip(addrs) {
            *slot = self.longest_match(addr);
        }
    }
}

/// Frozen longest-prefix-match table preserving the whole rule hierarchy.
///
/// Equal input prefixes retain the last payload. Prefix reads are exact.
/// Use [`longest_match`](Self::longest_match) for address lookups.
///
/// ```
/// use core::net::Ipv4Addr;
/// use frost_interval::lpm::{FrozenLpmMap, Ipv4Net};
/// use frost_core::{SnapshotValue, read::ValueRef};
/// let addr = Ipv4Addr::new(192, 0, 2, 7);
/// let host = Ipv4Net::new(addr, 32).unwrap();
/// let map = FrozenLpmMap::try_from_entries(vec![(host, 9)]).unwrap();
/// assert_eq!(ValueRef::<Ipv4Net>::get_ref(&map, &host), Some(&9));
/// assert_eq!(map.longest_match(&addr), Some((&host, &9)));
/// fn snapshot<T: SnapshotValue>(_: &T) {}
/// snapshot(&map);
/// ```
///
/// ```compile_fail,E0277
/// use core::net::Ipv4Addr;
/// use frost_interval::lpm::{FrozenLpmMap, Ipv4Net};
/// use frost_core::read::ValueRef;
/// fn needs_address<T: ValueRef<Ipv4Addr>>() {}
/// needs_address::<FrozenLpmMap<Ipv4Net, u32>>();
/// ```
///
/// ```compile_fail,E0277
/// use core::net::Ipv6Addr;
/// use frost_interval::lpm::{FrozenLpmMap, Ipv6Net};
/// use frost_core::read::ValueRef;
/// fn needs_address<T: ValueRef<Ipv6Addr>>() {}
/// needs_address::<FrozenLpmMap<Ipv6Net, u32>>();
/// ```
#[derive(Clone, Debug)]
pub struct FrozenLpmMap<P, T> {
    pub(super) nodes: Box<[Node<P>]>,
    values: Box<[T]>,
}

impl<P, T> Default for FrozenLpmMap<P, T> {
    fn default() -> Self {
        Self {
            nodes: Box::default(),
            values: Box::default(),
        }
    }
}

impl<P: BitPrefix, T> FrozenLpmMap<P, T> {
    /// Builds a compact table from rules in input order.
    ///
    /// # Errors
    /// Returns the original entries if their worst-case index count cannot
    /// fit the table.
    pub fn try_from_entries(
        entries: Vec<(P, T)>,
    ) -> Result<Self, Rejected<Vec<(P, T)>, LpmBuildError>> {
        Self::try_from_entries_with_policy(entries, LpmPolicy::compact())
    }

    /// Builds a frozen table with the selected construction policy.
    ///
    /// # Errors
    /// Returns the original entries if their worst-case index count cannot
    /// fit the table.
    pub fn try_from_entries_with_policy(
        mut entries: Vec<(P, T)>,
        _policy: LpmPolicy,
    ) -> Result<Self, Rejected<Vec<(P, T)>, LpmBuildError>> {
        if entries.len() > (u32::MAX / 2 + 1) as usize {
            return Err(frost_core::__private::rejected(entries, LpmBuildError));
        }
        entries.sort_by_key(|(prefix, _)| *prefix);
        entries.dedup_by(|later, earlier| {
            if later.0 == earlier.0 {
                mem::swap(later, earlier);
                true
            } else {
                false
            }
        });

        let (prefixes, values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        let mut nodes = Vec::new();
        if !prefixes.is_empty() {
            build(&mut nodes, &prefixes, 0, NONE);
        }
        Ok(Self {
            nodes: nodes.into_boxed_slice(),
            values: values.into_boxed_slice(),
        })
    }

    /// Number of distinct rules.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether there are no rules.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Heap bytes occupied by the frozen node and payload arrays.
    /// Indirect storage owned by individual payloads is excluded.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        mem::size_of_val(self.nodes.as_ref()) + mem::size_of_val(self.values.as_ref())
    }

    /// Finds the most specific rule covering an address.
    pub fn longest_match(&self, addr: &P::Addr) -> Option<(&P, &T)> {
        self.all_matches(addr).next()
    }

    /// Whether any rule covers an address.
    pub fn contains_addr(&self, addr: &P::Addr) -> bool {
        self.longest_match(addr).is_some()
    }

    /// Finds an exactly equal stored prefix and its payload.
    pub fn exact_match(&self, prefix: &P) -> Option<(&P, &T)> {
        let (_, root) = self.locate(prefix.network_bits(), prefix.prefix_len());
        let node = &self.nodes[root? as usize];
        (node.prefix == *prefix).then(|| self.entry(node)).flatten()
    }

    /// Visits all rules covering an address, most specific first.
    pub fn all_matches(&self, addr: &P::Addr) -> impl Iterator<Item = (&P, &T)> + '_ {
        let (ancestor, _) = self.locate(P::addr_bits(addr), P::BITS);
        self.ancestors(ancestor)
    }

    /// Visits rules inside a prefix in network order, including an exact match.
    /// The query prefix need not be stored.
    pub fn subnets(&self, prefix: &P) -> impl Iterator<Item = (&P, &T)> + '_ {
        let (_, root) = self.locate(prefix.network_bits(), prefix.prefix_len());
        let nodes = root.map_or(&self.nodes[..0], |index| {
            let start = index as usize;
            &self.nodes[start..self.nodes[start].end as usize]
        });
        nodes.iter().filter_map(|node| self.entry(node))
    }

    /// Visits rules covering the entire query prefix, most specific first.
    /// Includes an exact match when present.
    pub fn supernets(&self, prefix: &P) -> impl Iterator<Item = (&P, &T)> + '_ {
        let (ancestor, _) = self.locate(prefix.network_bits(), prefix.prefix_len());
        self.ancestors(ancestor)
    }

    /// Visits all stored rules in network and prefix-length order.
    pub fn entries(&self) -> impl Iterator<Item = (&P, &T)> + '_ {
        self.nodes.iter().filter_map(|node| self.entry(node))
    }

    pub(super) fn entry<'a>(&'a self, node: &'a Node<P>) -> Option<(&'a P, &'a T)> {
        self.values
            .get(node.value as usize)
            .map(|value| (&node.prefix, value))
    }

    fn ancestors(&self, first: Option<u32>) -> impl Iterator<Item = (&P, &T)> + '_ {
        core::iter::successors(first, |&index| {
            let parent = self.nodes[index as usize].parent;
            (parent != NONE).then_some(parent)
        })
        .filter_map(|index| self.entry(&self.nodes[index as usize]))
    }

    // Return the deepest ancestor and the root of the contained subtree. An
    // exact node can be both. For an unstored prefix the subtree can start at
    // a more-specific node after a compressed edge.
    fn locate(&self, bits: u128, len: u8) -> (Option<u32>, Option<u32>) {
        let mut ancestor = None;
        let mut index = 0;
        while let Some(node) = self.nodes.get(index as usize) {
            let node_len = node.prefix.prefix_len();
            let compare_len = len.min(node_len);
            if mask(bits, P::BITS, compare_len)
                != mask(node.prefix.network_bits(), P::BITS, compare_len)
            {
                break;
            }
            if node_len >= len {
                return (
                    if node_len == len {
                        Some(index)
                    } else {
                        ancestor
                    },
                    Some(index),
                );
            }
            ancestor = Some(index);
            let first_child = index + 1;
            if first_child == node.end {
                break;
            }
            let child = &self.nodes[first_child as usize];
            index = if branch::<P>(child.prefix.network_bits(), node_len)
                == branch::<P>(bits, node_len)
            {
                first_child
            } else {
                child.end
            };
            if index == node.end {
                break;
            }
        }
        (ancestor, None)
    }
}

fn branch<P: BitPrefix>(address: u128, parent_len: u8) -> bool {
    address & (1_u128 << (P::BITS - parent_len - 1)) != 0
}

fn index32(index: usize) -> u32 {
    u32::try_from(index).expect("LPM node capacity checked before construction")
}

fn build<P: BitPrefix>(nodes: &mut Vec<Node<P>>, rules: &[P], offset: usize, parent: u32) {
    let first = rules[0];
    let last = rules[rules.len() - 1];
    let common_bits =
        (first.network_bits() ^ last.network_bits()).leading_zeros() - u32::from(128 - P::BITS);
    let len = first
        .prefix_len()
        .min(last.prefix_len())
        .min(u8::try_from(common_bits).unwrap());
    let prefix =
        super::prefix::from_canonical_bits::<P>(mask(first.network_bits(), P::BITS, len), len);
    let index = nodes.len();
    let has_rule = first == prefix;
    nodes.push(Node {
        prefix,
        end: 0,
        parent,
        value: if has_rule { index32(offset) } else { NONE },
    });
    let skip = usize::from(has_rule);
    let children = &rules[skip..];
    if !children.is_empty() {
        let split = children.partition_point(|p| !branch::<P>(p.network_bits(), len));
        let (left, right) = children.split_at(split);
        if !left.is_empty() {
            build(nodes, left, offset + skip, index32(index));
        }
        if !right.is_empty() {
            build(nodes, right, offset + skip + split, index32(index));
        }
    }
    nodes[index].end = index32(nodes.len());
}

impl<P: BitPrefix, T> Len for FrozenLpmMap<P, T> {
    fn len(&self) -> usize {
        self.len()
    }
}

impl<P: BitPrefix, T> SetContains<P> for FrozenLpmMap<P, T> {
    fn contains(&self, prefix: &P) -> bool {
        self.exact_match(prefix).is_some()
    }
}

impl<P: BitPrefix, T> ValueRef<P> for FrozenLpmMap<P, T> {
    type Value = T;

    fn get_ref(&self, prefix: &P) -> Option<&T> {
        self.exact_match(prefix).map(|(_, value)| value)
    }
}

impl<P: BitPrefix, T> BatchLpm for FrozenLpmMap<P, T> {
    type Addr = P::Addr;
    type Match<'a>
        = (&'a P, &'a T)
    where
        Self: 'a;

    fn longest_match(&self, addr: &P::Addr) -> Option<Self::Match<'_>> {
        self.longest_match(addr)
    }
}

impl<P: BitPrefix, T> frost_core::__private::sealed::SnapshotValue for FrozenLpmMap<P, T> {}
impl<P: BitPrefix, T> SnapshotValue for FrozenLpmMap<P, T> {}

/// Frozen set of canonical prefixes with exact membership and address coverage.
///
/// ```
/// use core::net::Ipv6Addr;
/// use frost_interval::lpm::{FrozenLpmSet, Ipv6Net};
/// use frost_core::{SnapshotValue, read::SetContains};
/// let any = Ipv6Net::new(Ipv6Addr::UNSPECIFIED, 0).unwrap();
/// let set = FrozenLpmSet::try_from_prefixes(vec![any]).unwrap();
/// assert!(SetContains::<Ipv6Net>::contains(&set, &any));
/// assert!(set.contains_addr(&Ipv6Addr::LOCALHOST));
/// fn snapshot<T: SnapshotValue>(_: &T) {}
/// snapshot(&set);
/// ```
///
/// ```compile_fail,E0277
/// use core::net::Ipv4Addr;
/// use frost_interval::lpm::{FrozenLpmSet, Ipv4Net};
/// use frost_core::read::SetContains;
/// fn needs_address<T: SetContains<Ipv4Addr>>() {}
/// needs_address::<FrozenLpmSet<Ipv4Net>>();
/// ```
///
/// ```compile_fail,E0277
/// use core::net::Ipv6Addr;
/// use frost_interval::lpm::{FrozenLpmSet, Ipv6Net};
/// use frost_core::read::SetContains;
/// fn needs_address<T: SetContains<Ipv6Addr>>() {}
/// needs_address::<FrozenLpmSet<Ipv6Net>>();
/// ```
///
/// ```compile_fail,E0277
/// use frost_interval::lpm::LpmPolicy;
/// use frost_core::profile::{MapProfile, SetProfile};
/// fn needs_profile<P: MapProfile<u8> + SetProfile<u8>>() {}
/// needs_profile::<LpmPolicy>();
/// ```
#[derive(Clone, Debug)]
pub struct FrozenLpmSet<P>(pub(super) FrozenLpmMap<P, ()>);

impl<P> Default for FrozenLpmSet<P> {
    fn default() -> Self {
        Self(FrozenLpmMap::default())
    }
}

impl<P: BitPrefix> FrozenLpmSet<P> {
    /// Builds a set, collapsing duplicate prefixes.
    ///
    /// # Errors
    /// Returns the original prefixes if their worst-case index count cannot
    /// fit the table.
    pub fn try_from_prefixes(prefixes: Vec<P>) -> Result<Self, Rejected<Vec<P>, LpmBuildError>> {
        if prefixes.len() > (u32::MAX / 2 + 1) as usize {
            return Err(frost_core::__private::rejected(prefixes, LpmBuildError));
        }
        let rules = prefixes.into_iter().map(|prefix| (prefix, ())).collect();
        match FrozenLpmMap::try_from_entries(rules) {
            Ok(table) => Ok(Self(table)),
            Err(_) => unreachable!("LPM set capacity checked before construction"),
        }
    }

    /// Number of stored prefixes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the set is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Heap bytes occupied by the frozen node array.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.0.heap_bytes()
    }

    /// Finds the most specific stored prefix covering an address.
    pub fn longest_match(&self, addr: &P::Addr) -> Option<&P> {
        self.0.longest_match(addr).map(|(p, ())| p)
    }

    /// Whether any stored prefix covers the address.
    pub fn contains_addr(&self, addr: &P::Addr) -> bool {
        self.0.contains_addr(addr)
    }

    /// Finds an exactly equal stored prefix.
    pub fn exact_match(&self, prefix: &P) -> Option<&P> {
        self.0.exact_match(prefix).map(|(p, ())| p)
    }

    /// Visits prefixes covering an address, most specific first.
    pub fn all_matches(&self, addr: &P::Addr) -> impl Iterator<Item = &P> + '_ {
        self.0.all_matches(addr).map(|(p, ())| p)
    }

    /// Visits stored prefixes inside the query, including an exact match.
    pub fn subnets(&self, prefix: &P) -> impl Iterator<Item = &P> + '_ {
        self.0.subnets(prefix).map(|(p, ())| p)
    }

    /// Visits stored prefixes covering the query, most specific first.
    pub fn supernets(&self, prefix: &P) -> impl Iterator<Item = &P> + '_ {
        self.0.supernets(prefix).map(|(p, ())| p)
    }

    /// Visits all stored prefixes in network and prefix-length order.
    pub fn iter(&self) -> impl Iterator<Item = &P> + '_ {
        self.0.entries().map(|(p, ())| p)
    }
}

impl<P: BitPrefix> Len for FrozenLpmSet<P> {
    fn len(&self) -> usize {
        self.len()
    }
}

impl<P: BitPrefix> SetContains<P> for FrozenLpmSet<P> {
    fn contains(&self, prefix: &P) -> bool {
        self.exact_match(prefix).is_some()
    }
}

impl<P: BitPrefix> BatchLpm for FrozenLpmSet<P> {
    type Addr = P::Addr;
    type Match<'a>
        = &'a P
    where
        Self: 'a;

    fn longest_match(&self, addr: &P::Addr) -> Option<&P> {
        self.longest_match(addr)
    }
}

impl<P: BitPrefix> frost_core::__private::sealed::SnapshotValue for FrozenLpmSet<P> {}
impl<P: BitPrefix> SnapshotValue for FrozenLpmSet<P> {}
