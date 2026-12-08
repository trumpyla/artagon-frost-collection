use core::{
    fmt,
    hash::Hash,
    net::{Ipv4Addr, Ipv6Addr},
    ops::RangeInclusive,
};

mod sealed {
    #[derive(Debug)]
    pub struct Canonical(());
    pub(super) const CANONICAL: Canonical = Canonical(());

    pub trait Prefix<A> {
        fn addr_bits(addr: &A) -> u128;
        fn addr_from_bits(bits: u128) -> A;
        fn network_bits(self) -> u128;
        fn from_canonical_bits(bits: u128, len: u8, _: Canonical) -> Self;
    }

    pub trait Word {
        fn to_bits(self) -> u128;
        fn from_bits(bits: u128) -> Self;
    }
}

/// Why a bit prefix could not be constructed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PrefixError {
    /// The requested domain width exceeds the storage word width.
    InvalidWidth {
        /// Requested domain width.
        width: u8,
        /// Width of the storage word.
        word_width: u8,
    },
    /// The prefix length exceeds the domain width.
    InvalidLength {
        /// Requested prefix length.
        len: u8,
        /// Width of the address domain.
        width: u8,
    },
    /// An address is outside a reduced-width bit domain.
    AddressOutOfRange,
    /// At least one host bit was set.
    HostBits,
}

impl fmt::Display for PrefixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidWidth { width, word_width } => {
                write!(f, "domain width {width} exceeds word width {word_width}")
            }
            Self::InvalidLength { len, width } => {
                write!(f, "prefix length {len} exceeds address width {width}")
            }
            Self::AddressOutOfRange => f.write_str("address exceeds the bit domain"),
            Self::HostBits => f.write_str("nonzero host bits in prefix"),
        }
    }
}

impl core::error::Error for PrefixError {}

/// A canonical prefix of a fixed-width address domain.
///
/// Prefixes sort by network address and then prefix length. An ancestor
/// precedes its descendants with the same network address.
pub trait BitPrefix: sealed::Prefix<Self::Addr> + Copy + Ord + Hash + fmt::Debug {
    /// An address and the input to longest-match lookups.
    type Addr: Copy + Ord;

    /// Number of bits in one address.
    const BITS: u8;

    /// Canonical first address of the prefix.
    fn network(self) -> Self::Addr {
        Self::addr_from_bits(self.network_bits())
    }

    /// Number of significant high bits.
    fn prefix_len(self) -> u8;

    /// Whether the prefix covers the address.
    fn contains_addr(self, addr: &Self::Addr) -> bool {
        let bits = Self::addr_bits(addr);
        bits <= low_mask(Self::BITS)
            && mask(bits, Self::BITS, self.prefix_len()) == self.network_bits()
    }

    /// Whether this prefix covers all addresses of `other`.
    fn contains_prefix(self, other: &Self) -> bool {
        self.prefix_len() <= other.prefix_len()
            && mask(other.network_bits(), Self::BITS, self.prefix_len()) == self.network_bits()
    }

    /// Inclusive address range, including both the network and last address.
    fn address_range(self) -> RangeInclusive<Self::Addr> {
        self.network()..=Self::addr_from_bits(last_bits(self))
    }
}

/// Unsigned storage words supported by [`BitNet`].
pub trait BitWord: sealed::Word + Copy + Ord + Hash + fmt::Display {
    /// Width of the storage word.
    const BITS: u8;
}

macro_rules! bit_words {
    ($($word:ty => $width:literal),+ $(,)?) => {$(
        impl sealed::Word for $word {
            fn to_bits(self) -> u128 {
                u128::from(self)
            }

            fn from_bits(bits: u128) -> Self {
                Self::try_from(bits).expect("validated bit address")
            }
        }

        impl BitWord for $word {
            const BITS: u8 = $width;
        }
    )+};
}

bit_words!(u8 => 8, u16 => 16, u32 => 32, u64 => 64, u128 => 128);

pub(super) const fn low_mask(bits: u8) -> u128 {
    if bits == 128 {
        u128::MAX
    } else {
        (1_u128 << bits) - 1
    }
}

pub(super) const fn mask(bits: u128, width: u8, len: u8) -> u128 {
    bits & !low_mask(width - len)
}

pub(super) fn last_bits<P: BitPrefix>(prefix: P) -> u128 {
    prefix.network_bits() | low_mask(P::BITS - prefix.prefix_len())
}

fn validate(bits: u128, len: u8, width: u8, word_width: u8) -> Result<u128, PrefixError> {
    if width > word_width {
        return Err(PrefixError::InvalidWidth { width, word_width });
    }
    if len > width {
        return Err(PrefixError::InvalidLength { len, width });
    }
    if bits > low_mask(width) {
        return Err(PrefixError::AddressOutOfRange);
    }
    Ok(mask(bits, width, len))
}

pub(super) fn from_canonical_bits<P: BitPrefix>(bits: u128, len: u8) -> P {
    P::from_canonical_bits(bits, len, sealed::CANONICAL)
}

fn checked_bits(bits: u128, len: u8, width: u8, word_width: u8) -> Result<u128, PrefixError> {
    if validate(bits, len, width, word_width)? != bits {
        return Err(PrefixError::HostBits);
    }
    Ok(bits)
}

/// Canonical prefix over an unsigned word. A width of zero selects the full
/// width of `W`. For example, `BitNet<u8, 4>` covers addresses 0 through 15.
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BitNet<W: BitWord, const BITS: u8 = 0> {
    network: W,
    len: u8,
}

impl<W: BitWord, const BITS: u8> BitNet<W, BITS> {
    /// Constructs a prefix from a network address with zero host bits.
    ///
    /// # Errors
    /// Rejects invalid widths, lengths, addresses, or nonzero host bits.
    pub fn new(addr: W, len: u8) -> Result<Self, PrefixError> {
        checked_bits(addr.to_bits(), len, Self::BITS, W::BITS)?;
        Ok(Self { network: addr, len })
    }

    /// Constructs a prefix, explicitly clearing host bits in the address.
    ///
    /// # Errors
    /// Rejects invalid widths, lengths, or addresses outside the domain.
    pub fn new_masked(addr: W, len: u8) -> Result<Self, PrefixError> {
        Ok(from_canonical_bits(
            validate(addr.to_bits(), len, Self::BITS, W::BITS)?,
            len,
        ))
    }
}

use sealed::Prefix as _;

impl<W: BitWord, const BITS: u8> sealed::Prefix<W> for BitNet<W, BITS> {
    fn addr_bits(addr: &W) -> u128 {
        addr.to_bits()
    }

    fn addr_from_bits(bits: u128) -> W {
        W::from_bits(bits)
    }

    fn network_bits(self) -> u128 {
        self.network.to_bits()
    }

    fn from_canonical_bits(bits: u128, len: u8, _: sealed::Canonical) -> Self {
        Self {
            network: W::from_bits(bits),
            len,
        }
    }
}

impl<W: BitWord, const BITS: u8> BitPrefix for BitNet<W, BITS> {
    type Addr = W;
    const BITS: u8 = if BITS == 0 { W::BITS } else { BITS };

    fn prefix_len(self) -> u8 {
        self.len
    }
}

impl<W: BitWord, const BITS: u8> fmt::Display for BitNet<W, BITS> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.network, self.len)
    }
}

impl<W: BitWord, const BITS: u8> fmt::Debug for BitNet<W, BITS> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

macro_rules! ip_network {
    ($net:ident, $addr:ty, $word:ty, $bits:literal, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $net {
            network: $word,
            len: u8,
        }

        impl $net {
            /// Constructs a prefix from a network address with zero host bits.
            ///
            /// # Errors
            /// Rejects an out-of-range length or nonzero host bits.
            pub fn new(addr: $addr, len: u8) -> Result<Self, PrefixError> {
                let bits = checked_bits(Self::addr_bits(&addr), len, $bits, $bits)?;
                Ok(from_canonical_bits(bits, len))
            }

            /// Constructs a prefix, explicitly clearing host bits.
            ///
            /// # Errors
            /// Rejects an out-of-range length.
            pub fn new_masked(addr: $addr, len: u8) -> Result<Self, PrefixError> {
                let bits = validate(Self::addr_bits(&addr), len, $bits, $bits)?;
                Ok(from_canonical_bits(bits, len))
            }
        }

        impl sealed::Prefix<$addr> for $net {
            fn addr_bits(addr: &$addr) -> u128 {
                <$word as sealed::Word>::to_bits(addr.to_bits())
            }

            fn addr_from_bits(bits: u128) -> $addr {
                <$addr>::from_bits(<$word as sealed::Word>::from_bits(bits))
            }

            fn network_bits(self) -> u128 {
                <$word as sealed::Word>::to_bits(self.network)
            }

            fn from_canonical_bits(bits: u128, len: u8, _: sealed::Canonical) -> Self {
                Self {
                    network: <$word as sealed::Word>::from_bits(bits),
                    len,
                }
            }
        }

        impl BitPrefix for $net {
            type Addr = $addr;
            const BITS: u8 = $bits;

            fn prefix_len(self) -> u8 {
                self.len
            }
        }

        impl fmt::Display for $net {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}/{}", self.network(), self.len)
            }
        }

        impl fmt::Debug for $net {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(self, f)
            }
        }
    };
}

ip_network!(Ipv4Net, Ipv4Addr, u32, 32, "Canonical IPv4 network prefix.");
ip_network!(
    Ipv6Net,
    Ipv6Addr,
    u128,
    128,
    "Canonical IPv6 network prefix."
);
