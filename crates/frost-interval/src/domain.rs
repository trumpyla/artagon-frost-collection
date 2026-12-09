//! Value-domain traits re-exported from Tier 0 [`frost_domain`].
//!
//! All domain traits, seals, built-in carriers, temporal codecs, and macros
//! live in `frost-domain`; `frost-interval` consumes them directly without
//! duplicating trait or carrier definitions.

pub use frost_domain::traits::{
    Above64, AffineDomain, Below64, BoundedCardinality, BoundedDomain, BoundedLattice, CardClass,
    Continuum, CoverPreserving, Covered, CoveredDomain, CyclicDomain, Dense, DenseDomain, Density,
    DensityFor, Discrete, DiscreteDomain, Domain, Exact64, Extensional, ExtensionalDomain,
    FiniteDomain, FullU128, Greatest, HasCover, IntWord, IntervalKey, Lattice, Least, LowerBounded,
    LowerEnd, MachineWord, NoGreatest, NoLeast, OrderedDomain, OrderedDomainExt, Poset,
    PrefixDomain, ProductCardSpec, ProductRankSpec, ProductTable, Ranked, Singleton, UpperBounded,
    UpperEnd, WordCodec,
};

#[cfg(all(test, feature = "interval"))]
mod tests {
    use crate::kernel::{RawBoundary, RawCut, cut_to_boundary};
    use frost_domain::__private::NoSideSlot;
    use frost_domain::Cut;

    #[test]
    fn f4_boundary_of_a_cut_is_total() {
        assert_eq!(
            cut_to_boundary::<u64>(Cut::Above(3)),
            RawCut::At(RawBoundary {
                word: 4,
                side: NoSideSlot,
            })
        );
        assert_eq!(
            cut_to_boundary::<u64>(Cut::Above(u64::MAX)),
            RawCut::AboveAll
        );
    }
}
