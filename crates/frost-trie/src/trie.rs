//! Flat compressed radix trie in depth-first preorder.
//!
//! Node `0` is the root, whose edge label is empty. Every other node has a
//! non-empty edge label, and the children of a node are its following nodes in
//! preorder, in ascending order of their first label byte. All arrays are
//! indexed by node number:
//!
//! - `labels[off[i]..off[i + 1]]` is the edge label into node `i`;
//! - `end[i]` is one past the last node of the subtree of node `i`, so the
//!   next sibling of a child `c` is `end[c]`;
//! - `rank[i]` is the number of keys stored at nodes before `i`, and
//!   `rank[nodes]` is the number of keys. Node `i` stores a key exactly when
//!   `rank[i + 1] > rank[i]`, and that key has rank `rank[i]` in ascending
//!   byte order. The keys of the subtree of `i` have ranks
//!   `rank[i]..rank[end[i]]`;
//! - `depth[i]` is the length of the key path that ends at node `i`.
//!
//! The layout is canonical: equal key sets give equal arrays.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::mem::size_of;
use core::ops::Range;

/// The key set needs more than `u32::MAX` nodes, label bytes, or keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CapacityExceeded;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Trie {
    off: Box<[u32]>,
    end: Box<[u32]>,
    rank: Box<[u32]>,
    depth: Box<[u32]>,
    labels: Box<[u8]>,
    max_key_len: u32,
}

#[inline]
fn ix(value: u32) -> usize {
    value as usize
}

#[inline]
fn narrow(value: usize) -> Result<u32, CapacityExceeded> {
    u32::try_from(value).map_err(|_| CapacityExceeded)
}

fn common_len(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

struct Frame {
    node: usize,
    next: usize,
    hi: usize,
    depth: usize,
}

#[derive(Default)]
struct Builder {
    off: Vec<u32>,
    end: Vec<u32>,
    rank: Vec<u32>,
    depth: Vec<u32>,
    labels: Vec<u8>,
    keys: u32,
    max_key_len: u32,
}

impl Builder {
    fn node(
        &mut self,
        label: &[u8],
        terminal: bool,
        depth: usize,
    ) -> Result<usize, CapacityExceeded> {
        let node = self.end.len();
        narrow(node + 1)?;
        self.off.push(narrow(self.labels.len())?);
        self.labels.extend_from_slice(label);
        narrow(self.labels.len())?;
        self.end.push(0);
        self.rank.push(self.keys);
        let depth = narrow(depth)?;
        self.depth.push(depth);
        if terminal {
            self.keys = self.keys.checked_add(1).ok_or(CapacityExceeded)?;
            self.max_key_len = self.max_key_len.max(depth);
        }
        Ok(node)
    }
}

impl Trie {
    /// Builds the trie of `len` keys whose bytes `key(i)` strictly ascend.
    ///
    /// Callers validate the order; other input builds a trie with wrong
    /// answers, never undefined behaviour.
    pub(crate) fn build<'a>(
        len: usize,
        key: impl Fn(usize) -> &'a [u8],
    ) -> Result<Self, CapacityExceeded> {
        let mut b = Builder::default();
        let root_terminal = len > 0 && key(0).is_empty();
        b.node(&[], root_terminal, 0)?;
        let mut stack = alloc::vec![Frame {
            node: 0,
            next: usize::from(root_terminal),
            hi: len,
            depth: 0,
        }];
        while let Some(top) = stack.last_mut() {
            if top.next == top.hi {
                b.end[top.node] = narrow(b.end.len())?;
                stack.pop();
                continue;
            }
            let depth = top.depth;
            let lo = top.next;
            let first = key(lo);
            let byte = first[depth];
            let mut hi = lo + 1;
            while hi < top.hi && key(hi)[depth] == byte {
                hi += 1;
            }
            let shared = depth + common_len(&first[depth..], &key(hi - 1)[depth..]);
            top.next = hi;
            let terminal = first.len() == shared;
            let node = b.node(&first[depth..shared], terminal, shared)?;
            stack.push(Frame {
                node,
                next: lo + usize::from(terminal),
                hi,
                depth: shared,
            });
        }
        b.off.push(narrow(b.labels.len())?);
        b.rank.push(b.keys);
        debug_assert_eq!(ix(b.keys), len);
        Ok(Self {
            off: b.off.into_boxed_slice(),
            end: b.end.into_boxed_slice(),
            rank: b.rank.into_boxed_slice(),
            depth: b.depth.into_boxed_slice(),
            labels: b.labels.into_boxed_slice(),
            max_key_len: b.max_key_len,
        })
    }

    /// Number of stored keys.
    #[inline]
    pub(crate) fn len(&self) -> usize {
        ix(self.rank[self.end.len()])
    }

    /// Length in bytes of the longest stored key.
    #[inline]
    pub(crate) fn max_key_len(&self) -> usize {
        ix(self.max_key_len)
    }

    /// Bytes owned by the trie's arrays.
    pub(crate) fn heap_bytes(&self) -> usize {
        (self.off.len() + self.end.len() + self.rank.len() + self.depth.len()) * size_of::<u32>()
            + self.labels.len()
    }

    #[inline]
    fn label(&self, node: usize) -> &[u8] {
        &self.labels[ix(self.off[node])..ix(self.off[node + 1])]
    }

    #[inline]
    fn is_terminal(&self, node: usize) -> bool {
        self.rank[node + 1] != self.rank[node]
    }

    /// Child of `node` whose label starts with `byte`.
    #[inline]
    fn child(&self, node: usize, byte: u8) -> Option<usize> {
        let stop = ix(self.end[node]);
        let mut child = node + 1;
        while child < stop {
            let first = self.labels[ix(self.off[child])];
            if first == byte {
                return Some(child);
            }
            if first > byte {
                return None;
            }
            child = ix(self.end[child]);
        }
        None
    }

    /// Rank of the stored key equal to `query`.
    pub(crate) fn rank_of(&self, query: &[u8]) -> Option<usize> {
        let mut node = 0;
        let mut pos = 0;
        while pos < query.len() {
            let child = self.child(node, query[pos])?;
            let label = self.label(child);
            if !query[pos..].starts_with(label) {
                return None;
            }
            pos += label.len();
            node = child;
        }
        self.is_terminal(node).then(|| ix(self.rank[node]))
    }

    /// Highest node whose subtree holds exactly the keys that start with
    /// `prefix`. The prefix may end inside the node's edge label.
    fn locus(&self, prefix: &[u8]) -> Option<usize> {
        let mut node = 0;
        let mut pos = 0;
        while pos < prefix.len() {
            let child = self.child(node, prefix[pos])?;
            let label = self.label(child);
            let rest = &prefix[pos..];
            if rest.len() <= label.len() {
                return label.starts_with(rest).then_some(child);
            }
            if !rest.starts_with(label) {
                return None;
            }
            pos += label.len();
            node = child;
        }
        Some(node)
    }

    /// Ranks of the keys that start with `prefix`, ascending. Empty when no
    /// key matches.
    pub(crate) fn prefix_range(&self, prefix: &[u8]) -> Range<usize> {
        self.locus(prefix).map_or(0..0, |node| {
            ix(self.rank[node])..ix(self.rank[ix(self.end[node])])
        })
    }

    /// Stored prefixes of `query`, shortest first, as `(length, rank)`.
    pub(crate) fn prefixes<'t, 'q>(&'t self, query: &'q [u8]) -> Prefixes<'t, 'q> {
        Prefixes {
            trie: self,
            query,
            node: 0,
            pos: 0,
            started: false,
            done: false,
        }
    }

    /// Writes the key of rank `rank` into `buf`, replacing its contents.
    ///
    /// # Panics
    /// Panics when `rank >= self.len()`.
    pub(crate) fn key_into(&self, rank: usize, buf: &mut Vec<u8>) {
        assert!(rank < self.len(), "key rank out of range");
        let target = narrow(rank).expect("rank fits u32");
        buf.clear();
        let mut node = 0;
        while !(self.is_terminal(node) && self.rank[node] == target) {
            let mut child = node + 1;
            while target >= self.rank[ix(self.end[child])] {
                child = ix(self.end[child]);
            }
            buf.extend_from_slice(self.label(child));
            node = child;
        }
    }

    /// Preorder cursor over the keys that start with `prefix`.
    ///
    /// `buf` receives each key in turn. It allocates nothing when its
    /// capacity is at least [`max_key_len`](Self::max_key_len).
    pub(crate) fn cursor(&self, prefix: &[u8], mut buf: Vec<u8>) -> Cursor<'_> {
        buf.clear();
        match self.locus(prefix) {
            Some(node) => {
                let start = ix(self.depth[node]) - self.label(node).len();
                buf.extend_from_slice(&prefix[..start]);
                Cursor {
                    trie: self,
                    next: node,
                    stop: ix(self.end[node]),
                    remaining: ix(self.rank[ix(self.end[node])] - self.rank[node]),
                    buf,
                }
            }
            None => Cursor {
                trie: self,
                next: 0,
                stop: 0,
                remaining: 0,
                buf,
            },
        }
    }
}

/// Stored prefixes of a query, shortest first.
#[derive(Clone, Debug)]
pub(crate) struct Prefixes<'t, 'q> {
    trie: &'t Trie,
    query: &'q [u8],
    node: usize,
    pos: usize,
    started: bool,
    done: bool,
}

impl Iterator for Prefixes<'_, '_> {
    /// `(prefix length, key rank)`.
    type Item = (usize, usize);

    fn next(&mut self) -> Option<(usize, usize)> {
        let trie = self.trie;
        if !self.started {
            self.started = true;
            if trie.is_terminal(0) {
                return Some((0, ix(trie.rank[0])));
            }
        }
        while !self.done {
            let Some(&byte) = self.query.get(self.pos) else {
                break;
            };
            let Some(child) = trie.child(self.node, byte) else {
                break;
            };
            let label = trie.label(child);
            if !self.query[self.pos..].starts_with(label) {
                break;
            }
            self.pos += label.len();
            self.node = child;
            if trie.is_terminal(child) {
                return Some((self.pos, ix(trie.rank[child])));
            }
        }
        self.done = true;
        None
    }
}

impl core::iter::FusedIterator for Prefixes<'_, '_> {}

/// Preorder walk over a subtree that rebuilds each stored key in a buffer.
#[derive(Clone, Debug)]
pub(crate) struct Cursor<'t> {
    trie: &'t Trie,
    next: usize,
    stop: usize,
    remaining: usize,
    buf: Vec<u8>,
}

impl Cursor<'_> {
    /// Bytes and rank of the next key, ascending.
    pub(crate) fn advance(&mut self) -> Option<(&[u8], usize)> {
        let trie = self.trie;
        while self.next < self.stop {
            let node = self.next;
            self.next += 1;
            let label = trie.label(node);
            self.buf.truncate(ix(trie.depth[node]) - label.len());
            self.buf.extend_from_slice(label);
            if trie.is_terminal(node) {
                self.remaining -= 1;
                return Some((&self.buf, ix(trie.rank[node])));
            }
        }
        None
    }

    /// Number of keys not yet returned.
    #[inline]
    pub(crate) fn remaining(&self) -> usize {
        self.remaining
    }

    /// Gives the buffer back to the caller.
    pub(crate) fn into_buf(self) -> Vec<u8> {
        self.buf
    }
}
