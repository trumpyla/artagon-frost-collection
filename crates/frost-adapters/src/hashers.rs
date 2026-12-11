//! Fast, non-cryptographic [`core::hash::BuildHasher`] adapters (`rapidhash-4`
//! and `foldhash-0_2`).
//!
//! Both backends keep their upstream crate types private behind Frost-owned
//! wrappers so enabling either feature adds zero fields, bounds, or default
//! hasher changes to any existing Frost type (`CR-DEP-1`, `ADR-0033`).
//!
//! # Security
//!
//! Deterministic constructors (`with_seed`, `fixed`) provide **no `HashDoS`
//! resistance**. Use them only for trusted inputs, benchmarks, or reproducible
//! snapshots. Under `std`, `new_random` and `Default` seed each builder from
//! `std::collections::hash_map::RandomState`; neither algorithm is
//! cryptographic.

#[cfg(feature = "std")]
#[inline]
fn random_u64_seed() -> u64 {
    use core::hash::BuildHasher as _;
    std::collections::hash_map::RandomState::new().hash_one(0_u64)
}

#[cfg(feature = "rapidhash-4")]
mod rapidhash_impl {
    use core::fmt;
    use core::hash::{BuildHasher, Hasher};

    /// Streaming hasher produced by [`RapidBuildHasher`], wrapping the fast
    /// `rapidhash` 4.x variant (`AVALANCHE = false`, `SPONGE = true`, zero
    /// `unsafe`).
    #[repr(transparent)]
    #[derive(Clone)]
    pub struct RapidHasher(rapidhash::fast::RapidHasher<'static>);

    impl RapidHasher {
        /// Create a deterministic `RapidHasher` initialized with `seed`.
        ///
        /// Fixed seeds provide no `HashDoS` resistance.
        #[inline]
        #[must_use]
        pub const fn with_seed(seed: u64) -> Self {
            Self(rapidhash::fast::RapidHasher::new(seed))
        }
    }

    impl fmt::Debug for RapidHasher {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("RapidHasher").finish_non_exhaustive()
        }
    }

    impl Hasher for RapidHasher {
        #[inline]
        fn finish(&self) -> u64 {
            self.0.finish()
        }

        #[inline]
        fn write(&mut self, bytes: &[u8]) {
            self.0.write(bytes);
        }

        #[inline]
        fn write_u8(&mut self, i: u8) {
            self.0.write_u8(i);
        }

        #[inline]
        fn write_u16(&mut self, i: u16) {
            self.0.write_u16(i);
        }

        #[inline]
        fn write_u32(&mut self, i: u32) {
            self.0.write_u32(i);
        }

        #[inline]
        fn write_u64(&mut self, i: u64) {
            self.0.write_u64(i);
        }

        #[inline]
        fn write_u128(&mut self, i: u128) {
            self.0.write_u128(i);
        }

        #[inline]
        fn write_usize(&mut self, i: usize) {
            self.0.write_usize(i);
        }

        #[inline]
        fn write_i8(&mut self, i: i8) {
            self.0.write_i8(i);
        }

        #[inline]
        fn write_i16(&mut self, i: i16) {
            self.0.write_i16(i);
        }

        #[inline]
        fn write_i32(&mut self, i: i32) {
            self.0.write_i32(i);
        }

        #[inline]
        fn write_i64(&mut self, i: i64) {
            self.0.write_i64(i);
        }

        #[inline]
        fn write_i128(&mut self, i: i128) {
            self.0.write_i128(i);
        }

        #[inline]
        fn write_isize(&mut self, i: isize) {
            self.0.write_isize(i);
        }
    }

    /// Fast [`BuildHasher`] backed by `rapidhash` 4.x (`rapidhash-4`, `#![no_std]`).
    ///
    /// Suitable for `FrozenHashMap`, `FrozenHashSet`, `HashbrownMap`,
    /// `HashbrownSet`, `IndexMapAdapter`, and `RpdsHashMap`/`RpdsHashSet` on
    /// trusted inputs.
    ///
    /// # Security
    ///
    /// Fixed seeds (`with_seed`, `fixed`) provide no `HashDoS` resistance. Under
    /// `std`, [`new_random`](Self::new_random) and [`Default`] draw a fresh
    /// randomized seed per instance from `std::collections::hash_map::RandomState`.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct RapidBuildHasher {
        seed: u64,
    }

    impl RapidBuildHasher {
        /// Create a deterministic builder using `seed`.
        #[inline]
        #[must_use]
        pub const fn with_seed(seed: u64) -> Self {
            Self { seed }
        }

        /// Create a deterministic builder using the default fixed seed (`0`).
        #[inline]
        #[must_use]
        pub const fn fixed() -> Self {
            Self::with_seed(0)
        }

        /// Return the configured `u64` seed.
        #[inline]
        #[must_use]
        pub const fn seed(&self) -> u64 {
            self.seed
        }

        /// Create a builder initialized with a fresh randomized seed under `std`.
        #[cfg(feature = "std")]
        #[inline]
        #[must_use]
        pub fn new_random() -> Self {
            Self::with_seed(super::random_u64_seed())
        }
    }

    #[cfg(feature = "std")]
    impl Default for RapidBuildHasher {
        #[inline]
        fn default() -> Self {
            Self::new_random()
        }
    }

    impl fmt::Debug for RapidBuildHasher {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("RapidBuildHasher").finish_non_exhaustive()
        }
    }

    impl BuildHasher for RapidBuildHasher {
        type Hasher = RapidHasher;

        #[inline]
        fn build_hasher(&self) -> Self::Hasher {
            RapidHasher::with_seed(self.seed)
        }
    }

    /// High-quality streaming hasher produced by [`RapidQualityBuildHasher`],
    /// wrapping `rapidhash::quality::RapidHasher` (`AVALANCHE = true`, zero
    /// `unsafe`).
    #[repr(transparent)]
    #[derive(Clone)]
    pub struct RapidQualityHasher(rapidhash::quality::RapidHasher<'static>);

    impl RapidQualityHasher {
        /// Create a deterministic `RapidQualityHasher` initialized with `seed`.
        ///
        /// Fixed seeds provide no `HashDoS` resistance.
        #[inline]
        #[must_use]
        pub const fn with_seed(seed: u64) -> Self {
            Self(rapidhash::quality::RapidHasher::new(seed))
        }
    }

    impl fmt::Debug for RapidQualityHasher {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("RapidQualityHasher").finish_non_exhaustive()
        }
    }

    impl Hasher for RapidQualityHasher {
        #[inline]
        fn finish(&self) -> u64 {
            self.0.finish()
        }

        #[inline]
        fn write(&mut self, bytes: &[u8]) {
            self.0.write(bytes);
        }

        #[inline]
        fn write_u8(&mut self, i: u8) {
            self.0.write_u8(i);
        }

        #[inline]
        fn write_u16(&mut self, i: u16) {
            self.0.write_u16(i);
        }

        #[inline]
        fn write_u32(&mut self, i: u32) {
            self.0.write_u32(i);
        }

        #[inline]
        fn write_u64(&mut self, i: u64) {
            self.0.write_u64(i);
        }

        #[inline]
        fn write_u128(&mut self, i: u128) {
            self.0.write_u128(i);
        }

        #[inline]
        fn write_usize(&mut self, i: usize) {
            self.0.write_usize(i);
        }

        #[inline]
        fn write_i8(&mut self, i: i8) {
            self.0.write_i8(i);
        }

        #[inline]
        fn write_i16(&mut self, i: i16) {
            self.0.write_i16(i);
        }

        #[inline]
        fn write_i32(&mut self, i: i32) {
            self.0.write_i32(i);
        }

        #[inline]
        fn write_i64(&mut self, i: i64) {
            self.0.write_i64(i);
        }

        #[inline]
        fn write_i128(&mut self, i: i128) {
            self.0.write_i128(i);
        }

        #[inline]
        fn write_isize(&mut self, i: isize) {
            self.0.write_isize(i);
        }
    }

    /// High-quality avalanche [`BuildHasher`] backed by `rapidhash` 4.x
    /// (`rapidhash-4`, `#![no_std]`).
    ///
    /// Enables the final avalanche mix step for stronger output dispersion on
    /// sketches and collision-sensitive tables.
    ///
    /// # Security
    ///
    /// Fixed seeds (`with_seed`, `fixed`) provide no `HashDoS` resistance. Under
    /// `std`, [`new_random`](Self::new_random) and [`Default`] draw a fresh
    /// randomized seed per instance from `std::collections::hash_map::RandomState`.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct RapidQualityBuildHasher {
        seed: u64,
    }

    impl RapidQualityBuildHasher {
        /// Create a deterministic builder using `seed`.
        #[inline]
        #[must_use]
        pub const fn with_seed(seed: u64) -> Self {
            Self { seed }
        }

        /// Create a deterministic builder using the default fixed seed (`0`).
        #[inline]
        #[must_use]
        pub const fn fixed() -> Self {
            Self::with_seed(0)
        }

        /// Return the configured `u64` seed.
        #[inline]
        #[must_use]
        pub const fn seed(&self) -> u64 {
            self.seed
        }

        /// Create a builder initialized with a fresh randomized seed under `std`.
        #[cfg(feature = "std")]
        #[inline]
        #[must_use]
        pub fn new_random() -> Self {
            Self::with_seed(super::random_u64_seed())
        }
    }

    #[cfg(feature = "std")]
    impl Default for RapidQualityBuildHasher {
        #[inline]
        fn default() -> Self {
            Self::new_random()
        }
    }

    impl fmt::Debug for RapidQualityBuildHasher {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("RapidQualityBuildHasher")
                .finish_non_exhaustive()
        }
    }

    impl BuildHasher for RapidQualityBuildHasher {
        type Hasher = RapidQualityHasher;

        #[inline]
        fn build_hasher(&self) -> Self::Hasher {
            RapidQualityHasher::with_seed(self.seed)
        }
    }
}

#[cfg(feature = "rapidhash-4")]
pub use rapidhash_impl::{
    RapidBuildHasher, RapidHasher, RapidQualityBuildHasher, RapidQualityHasher,
};

#[cfg(feature = "foldhash-0_2")]
mod foldhash_impl {
    use core::fmt;
    use core::hash::{BuildHasher, Hasher};

    /// Streaming hasher produced by [`FoldBuildHasher`], wrapping the fast
    /// `foldhash` 0.2.x variant privately so no `0.x` upstream type leaks into
    /// Frost signatures.
    #[repr(transparent)]
    #[derive(Clone)]
    pub struct FoldHasher(foldhash::fast::FoldHasher<'static>);

    impl FoldHasher {
        /// Create a deterministic `FoldHasher` initialized with `seed`.
        ///
        /// Fixed seeds provide no `HashDoS` resistance.
        #[inline]
        #[must_use]
        pub fn with_seed(seed: u64) -> Self {
            Self(foldhash::fast::FixedState::with_seed(seed).build_hasher())
        }
    }

    impl fmt::Debug for FoldHasher {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("FoldHasher").finish_non_exhaustive()
        }
    }

    impl Hasher for FoldHasher {
        #[inline]
        fn finish(&self) -> u64 {
            self.0.finish()
        }

        #[inline]
        fn write(&mut self, bytes: &[u8]) {
            self.0.write(bytes);
        }

        #[inline]
        fn write_u8(&mut self, i: u8) {
            self.0.write_u8(i);
        }

        #[inline]
        fn write_u16(&mut self, i: u16) {
            self.0.write_u16(i);
        }

        #[inline]
        fn write_u32(&mut self, i: u32) {
            self.0.write_u32(i);
        }

        #[inline]
        fn write_u64(&mut self, i: u64) {
            self.0.write_u64(i);
        }

        #[inline]
        fn write_u128(&mut self, i: u128) {
            self.0.write_u128(i);
        }

        #[inline]
        fn write_usize(&mut self, i: usize) {
            self.0.write_usize(i);
        }
    }

    /// Fast [`BuildHasher`] backed by `foldhash` 0.2.x (`foldhash-0_2`,
    /// `#![no_std]`, zero `alloc`).
    ///
    /// # Security and portability
    ///
    /// Fixed seeds (`with_seed`, `fixed`) provide no `HashDoS` resistance. Under
    /// `std`, [`new_random`](Self::new_random) and [`Default`] draw a fresh
    /// randomized seed per instance from `std::collections::hash_map::RandomState`.
    /// Upstream `foldhash` 0.2.0 compiles `core::sync::atomic::AtomicUsize` in
    /// its `no_std` seeding module, so targets must provide pointer-width
    /// atomics (`thumbv7em-none-eabihf` and hosted targets; not `thumbv6m`).
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct FoldBuildHasher {
        seed: u64,
    }

    impl FoldBuildHasher {
        /// Create a deterministic builder using `seed`.
        #[inline]
        #[must_use]
        pub const fn with_seed(seed: u64) -> Self {
            Self { seed }
        }

        /// Create a deterministic builder using the default fixed seed (`0`).
        #[inline]
        #[must_use]
        pub const fn fixed() -> Self {
            Self::with_seed(0)
        }

        /// Return the configured `u64` seed.
        #[inline]
        #[must_use]
        pub const fn seed(&self) -> u64 {
            self.seed
        }

        /// Create a builder initialized with a fresh randomized seed under `std`.
        #[cfg(feature = "std")]
        #[inline]
        #[must_use]
        pub fn new_random() -> Self {
            Self::with_seed(super::random_u64_seed())
        }
    }

    #[cfg(feature = "std")]
    impl Default for FoldBuildHasher {
        #[inline]
        fn default() -> Self {
            Self::new_random()
        }
    }

    impl fmt::Debug for FoldBuildHasher {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("FoldBuildHasher").finish_non_exhaustive()
        }
    }

    impl BuildHasher for FoldBuildHasher {
        type Hasher = FoldHasher;

        #[inline]
        fn build_hasher(&self) -> Self::Hasher {
            FoldHasher::with_seed(self.seed)
        }
    }

    /// High-quality streaming hasher produced by [`FoldQualityBuildHasher`],
    /// wrapping `foldhash::quality::FoldHasher` privately.
    #[repr(transparent)]
    #[derive(Clone)]
    pub struct FoldQualityHasher(foldhash::quality::FoldHasher<'static>);

    impl FoldQualityHasher {
        /// Create a deterministic `FoldQualityHasher` initialized with `seed`.
        ///
        /// Fixed seeds provide no `HashDoS` resistance.
        #[inline]
        #[must_use]
        pub fn with_seed(seed: u64) -> Self {
            Self(foldhash::quality::FixedState::with_seed(seed).build_hasher())
        }
    }

    impl fmt::Debug for FoldQualityHasher {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("FoldQualityHasher").finish_non_exhaustive()
        }
    }

    impl Hasher for FoldQualityHasher {
        #[inline]
        fn finish(&self) -> u64 {
            self.0.finish()
        }

        #[inline]
        fn write(&mut self, bytes: &[u8]) {
            self.0.write(bytes);
        }

        #[inline]
        fn write_u8(&mut self, i: u8) {
            self.0.write_u8(i);
        }

        #[inline]
        fn write_u16(&mut self, i: u16) {
            self.0.write_u16(i);
        }

        #[inline]
        fn write_u32(&mut self, i: u32) {
            self.0.write_u32(i);
        }

        #[inline]
        fn write_u64(&mut self, i: u64) {
            self.0.write_u64(i);
        }

        #[inline]
        fn write_u128(&mut self, i: u128) {
            self.0.write_u128(i);
        }

        #[inline]
        fn write_usize(&mut self, i: usize) {
            self.0.write_usize(i);
        }
    }

    /// High-quality statistical [`BuildHasher`] backed by `foldhash` 0.2.x
    /// (`foldhash-0_2`, `#![no_std]`, zero `alloc`).
    ///
    /// Adds foldhash's final quality multiply pass for better bit independence
    /// in sketches, filters, and hash-distribution-sensitive structures.
    ///
    /// # Security and portability
    ///
    /// Fixed seeds (`with_seed`, `fixed`) provide no `HashDoS` resistance. Under
    /// `std`, [`new_random`](Self::new_random) and [`Default`] draw a fresh
    /// randomized seed per instance from `std::collections::hash_map::RandomState`.
    /// Upstream `foldhash` 0.2.0 compiles `core::sync::atomic::AtomicUsize` in
    /// its `no_std` seeding module, requiring pointer-width atomics.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct FoldQualityBuildHasher {
        seed: u64,
    }

    impl FoldQualityBuildHasher {
        /// Create a deterministic builder using `seed`.
        #[inline]
        #[must_use]
        pub const fn with_seed(seed: u64) -> Self {
            Self { seed }
        }

        /// Create a deterministic builder using the default fixed seed (`0`).
        #[inline]
        #[must_use]
        pub const fn fixed() -> Self {
            Self::with_seed(0)
        }

        /// Return the configured `u64` seed.
        #[inline]
        #[must_use]
        pub const fn seed(&self) -> u64 {
            self.seed
        }

        /// Create a builder initialized with a fresh randomized seed under `std`.
        #[cfg(feature = "std")]
        #[inline]
        #[must_use]
        pub fn new_random() -> Self {
            Self::with_seed(super::random_u64_seed())
        }
    }

    #[cfg(feature = "std")]
    impl Default for FoldQualityBuildHasher {
        #[inline]
        fn default() -> Self {
            Self::new_random()
        }
    }

    impl fmt::Debug for FoldQualityBuildHasher {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("FoldQualityBuildHasher")
                .finish_non_exhaustive()
        }
    }

    impl BuildHasher for FoldQualityBuildHasher {
        type Hasher = FoldQualityHasher;

        #[inline]
        fn build_hasher(&self) -> Self::Hasher {
            FoldQualityHasher::with_seed(self.seed)
        }
    }
}

#[cfg(feature = "foldhash-0_2")]
pub use foldhash_impl::{FoldBuildHasher, FoldHasher, FoldQualityBuildHasher, FoldQualityHasher};
