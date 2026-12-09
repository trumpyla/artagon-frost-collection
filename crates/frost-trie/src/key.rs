//! Key and query abstractions for prefix tries.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::borrow::Borrow;

mod private {
    pub trait Sealed {}
    impl Sealed for str {}
    impl Sealed for [u8] {}
}

/// A value that exposes the bytes a prefix trie compares.
///
/// Implementations must return the same bytes as their [`Borrow`] target
/// when that target is a [`PrefixQuery`], so that lookups through either form
/// agree. Byte order is lexicographic: the trie orders keys by these bytes.
pub trait PrefixBytes {
    /// The bytes compared by the trie.
    fn prefix_bytes(&self) -> &[u8];
}

/// A borrowed query type of a prefix trie: `str` or `[u8]`.
///
/// Prefix lookups return sub-slices of the query. For `str` every returned
/// slice ends on a UTF-8 character boundary, because every stored key is
/// valid UTF-8. This trait is sealed.
pub trait PrefixQuery: PrefixBytes + private::Sealed {
    /// The first `len` bytes of `self`.
    ///
    /// # Panics
    /// Panics when `len` exceeds the length or, for `str`, splits a
    /// character. The trie calls it only with the length of a stored key
    /// that is a prefix of `self`.
    #[doc(hidden)]
    fn prefix_slice(&self, len: usize) -> &Self;

    /// Reinterprets bytes taken from stored keys, or `None` when they are not
    /// a valid value of this type.
    #[doc(hidden)]
    fn from_prefix_bytes(bytes: &[u8]) -> Option<&Self>;
}

/// A key of a prefix trie.
///
/// A key owns its bytes and borrows as its [`Query`](Self::Query) type. The
/// trie stores compressed edge labels, not keys: it rebuilds a key from its
/// bytes with [`from_query`](Self::from_query) when a key is returned by
/// value. Use [`newtype_prefix_key!`](crate::newtype_prefix_key) for a
/// newtype over a supported key.
pub trait PrefixKey: PrefixBytes + Borrow<Self::Query> {
    /// Borrowed query type: `str` for string keys, `[u8]` for byte keys.
    type Query: ?Sized + PrefixQuery;

    /// Builds a key from the bytes of a stored key.
    fn from_query(query: &Self::Query) -> Self;
}

impl PrefixBytes for str {
    #[inline]
    fn prefix_bytes(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl PrefixQuery for str {
    #[inline]
    fn prefix_slice(&self, len: usize) -> &Self {
        &self[..len]
    }

    #[inline]
    fn from_prefix_bytes(bytes: &[u8]) -> Option<&Self> {
        core::str::from_utf8(bytes).ok()
    }
}

impl PrefixBytes for [u8] {
    #[inline]
    fn prefix_bytes(&self) -> &[u8] {
        self
    }
}

impl PrefixQuery for [u8] {
    #[inline]
    fn prefix_slice(&self, len: usize) -> &Self {
        &self[..len]
    }

    #[inline]
    fn from_prefix_bytes(bytes: &[u8]) -> Option<&Self> {
        Some(bytes)
    }
}

macro_rules! owned_key {
    ($owned:ty, $query:ty, $build:expr) => {
        impl PrefixBytes for $owned {
            #[inline]
            fn prefix_bytes(&self) -> &[u8] {
                <$query as PrefixBytes>::prefix_bytes(self)
            }
        }

        impl PrefixKey for $owned {
            type Query = $query;

            #[inline]
            fn from_query(query: &$query) -> Self {
                $build(query)
            }
        }
    };
}

owned_key!(String, str, String::from);
owned_key!(Box<str>, str, Box::from);
owned_key!(Vec<u8>, [u8], <[u8]>::to_vec);
owned_key!(Box<[u8]>, [u8], Box::from);

/// Implements [`PrefixKey`] for a single-field tuple newtype over a supported
/// key type (`String`, `Box<str>`, `Vec<u8>`, or `Box<[u8]>`), spelled as one
/// of those four names. For a newtype over another `PrefixKey`, name its query
/// type: `newtype_prefix_key!(Outer(Inner => str))`.
///
/// The macro implements [`PrefixBytes`], `Borrow` of the inner query type, and
/// [`PrefixKey`]. Derive `PartialEq`, `Eq`, `PartialOrd`, `Ord` and `Hash` on
/// the newtype so they agree with the borrowed query, as `Borrow` requires.
///
/// ```
/// use frost_trie::{FrozenPrefixSet, newtype_prefix_key};
///
/// #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// struct Urn(String);
/// newtype_prefix_key!(Urn(String));
///
/// let set: FrozenPrefixSet<Urn> =
///     [Urn("urn:a:b".into()), Urn("urn:a".into())].into_iter().collect();
/// assert!(set.contains("urn:a"));
/// assert_eq!(set.longest_prefix("urn:a:c"), Some("urn:a"));
/// ```
#[macro_export]
macro_rules! newtype_prefix_key {
    ($name:ident(String)) => {
        $crate::newtype_prefix_key!($name($crate::__private::String => str));
    };
    ($name:ident(Box<str>)) => {
        $crate::newtype_prefix_key!($name($crate::__private::Box<str> => str));
    };
    ($name:ident(Vec<u8>)) => {
        $crate::newtype_prefix_key!($name($crate::__private::Vec<u8> => [u8]));
    };
    ($name:ident(Box<[u8]>)) => {
        $crate::newtype_prefix_key!($name($crate::__private::Box<[u8]> => [u8]));
    };
    // A newtype over another `PrefixKey` names that key's query type.
    ($name:ident($inner:ty => $query:ty)) => {
        impl $crate::PrefixBytes for $name {
            #[inline]
            fn prefix_bytes(&self) -> &[u8] {
                <$inner as $crate::PrefixBytes>::prefix_bytes(&self.0)
            }
        }

        impl ::core::borrow::Borrow<$query> for $name {
            #[inline]
            fn borrow(&self) -> &$query {
                ::core::borrow::Borrow::borrow(&self.0)
            }
        }

        impl $crate::PrefixKey for $name {
            type Query = $query;

            #[inline]
            fn from_query(query: &$query) -> Self {
                Self(<$inner as $crate::PrefixKey>::from_query(query))
            }
        }
    };
}

/// Returns the canonical trie bytes via the sealed [`PrefixQuery`] target of `K`.
#[inline]
pub(crate) fn key_bytes<K: PrefixKey>(key: &K) -> &[u8] {
    key.borrow().prefix_bytes()
}

/// Rebuilds a key from bytes copied out of the trie.
pub(crate) fn key_from_bytes<K: PrefixKey>(bytes: &[u8]) -> K {
    K::from_query(query_from_bytes::<K>(bytes))
}

/// Reinterprets bytes copied out of the trie as the query type of `K`.
pub(crate) fn query_from_bytes<K: PrefixKey>(bytes: &[u8]) -> &K::Query {
    K::Query::from_prefix_bytes(bytes).expect("stored key bytes form a valid key")
}
