use frost_domain::WordCodec;

/// A supported unsigned storage word for encoded integer sets: strictly `u32`
/// or `u64`.
///
/// `frost::integer::IntWord` is the encoded-set subtrait of
/// [`frost_domain::IntWord`] (`frost::domain::IntWord`) that attaches the
/// crate-private integer-storage backend (`u32` and `u64` only). Both traits
/// are sealed to the exact same two primitive types (`u32` and `u64`):
/// `frost::domain::IntWord` carries width-level codec invariants in Tier 0
/// `frost-domain`, while `frost::integer::IntWord` binds those widths to
/// `frost-integer`'s private storage kernels. Applications implement
/// [`frost_domain::Domain`] and [`frost_domain::WordCodec`] (or invoke
/// `newtype_codec!` / `newtype_domain!` / `bounded_domain!`) with `Word = u32`
/// or `Word = u64`; they never implement either `IntWord` trait directly.
///
/// 128-bit keys do not satisfy `IntWord` and are rejected from [`super::FrozenIntSet`]:
///
/// ```compile_fail,E0277
/// # extern crate frost_integer as frost;
/// use frost::domain::{Domain, WordCodec};
/// use frost::integer::FrozenIntSet;
/// #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
/// struct TooWide(u128);
/// impl Domain for TooWide {}
/// impl WordCodec for TooWide {
///     type Word = u128;
///     fn encode(&self) -> u128 { self.0 }
///     fn decode(word: &u128) -> Option<Self> { Some(Self(*word)) }
/// }
/// let _ = FrozenIntSet::<TooWide>::new();
/// ```
#[allow(private_bounds)] // Deliberate sealing boundary; storage types stay private.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a supported `IntWord` storage width",
    label = "only `u32` and `u64` implement `IntWord`",
    note = "encode narrow integers into `u32` and 64-bit keys (`usize`/`isize`) into `u64`; 128-bit keys cannot use the `Encoded` integer profile"
)]
pub trait IntWord: frost_domain::IntWord + super::storage::Word {}

impl IntWord for u32 {}
impl IntWord for u64 {}

/// A `Copy` logical key with one canonical, lossless, order-preserving `u32` or
/// `u64` word codec.
///
/// `IntKey` is blanket-implemented for every `K: WordCodec<Word: IntWord> + Copy`.
/// Built-in codecs (including `bool`, `u8..=u64`, `i8..=i64`, `usize`, `isize`
/// mapped deterministically to `u64`, `char`, `NonZeroU8..=NonZeroU64`,
/// `NonZeroI8..=NonZeroI64`, `Ipv4Addr`, `NotNanF32`, `NotNanF64`, and
/// temporal `u32`/`u64` carriers) come directly from `frost::domain::WordCodec`.
///
/// # Laws
///
/// - `decode(&key.encode())` reconstructs the **complete original value**, not
///   merely a value considered equal by an `Eq` implementation that ignores data.
/// - Every accepted code is canonical: `decode(&word).map(|k| k.encode())` is
///   `Some(word)` whenever decoding succeeds.
/// - Comparing keys has the same result as comparing their encoded words.
/// - Mapping is stable across calls, threads, collections, and time. Mutable
///   globals, runtime dictionaries, and per-set offsets do not belong in a codec.
///
/// Construction checks observed round trips, accepted-code canonicality, and
/// ordering of the normalized input. It cannot prove these laws for unobserved
/// values or detect metadata discarded by a custom equality relation.
///
/// This is a safe trait. Violating its laws can cause an error, a checked panic,
/// or incorrect logical answers, but Frost does not use codec promises to justify
/// unsafe memory access. User callback panics propagate. Iteration checks
/// decoding rather than constructing values through unchecked casts.
///
/// Use the ordinary frozen set family when stored representative metadata matters.
///
/// ```
/// # extern crate frost_integer as frost;
/// use frost::domain::{Domain, WordCodec};
/// use frost::integer::FrozenIntSet;
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
/// struct UserId(u64);
/// impl Domain for UserId {}
/// impl WordCodec for UserId {
///     type Word = u64;
///     fn encode(&self) -> u64 { self.0 }
///     fn decode(word: &u64) -> Option<Self> { Some(Self(*word)) }
/// }
/// let ids: FrozenIntSet<UserId> = [UserId(7), UserId(2)].into_iter().collect();
/// assert_eq!(ids.iter().collect::<Vec<_>>(), [UserId(2), UserId(7)]);
/// ```
///
/// Because `IntKey` is blanket-implemented over `WordCodec<Word: IntWord> + Copy`,
/// attempting a manual `impl IntKey` fails with `E0119`:
///
/// ```compile_fail,E0119
/// # extern crate frost_integer as frost;
/// use frost::domain::{Domain, WordCodec};
/// use frost::integer::IntKey;
/// #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
/// struct Manual(u64);
/// impl Domain for Manual {}
/// impl WordCodec for Manual {
///     type Word = u64;
///     fn encode(&self) -> u64 { self.0 }
///     fn decode(word: &u64) -> Option<Self> { Some(Self(*word)) }
/// }
/// impl IntKey for Manual {}
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not implement `IntKey`",
    label = "encoded integer sets require a `Copy` key implementing `WordCodec` with `Word = u32` or `Word = u64`",
    note = "implement `Domain` and `WordCodec` (or use `newtype_codec!`, `newtype_domain!`, or `bounded_domain!`) with `Word = u32` or `Word = u64`; 128-bit and non-`Copy` keys belong in ordered or interval families"
)]
pub trait IntKey: WordCodec<Word: IntWord> + Copy {}

impl<K> IntKey for K where K: WordCodec<Word: IntWord> + Copy {}
