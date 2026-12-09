//! Use a filter to reject misses before looking up a service in the exact registry.
#![forbid(unsafe_code)]

use frost::filter::{
    BlockedBloomConfig, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom, FrozenXor8,
    FrozenXor16, Prefiltered,
};
use frost::mphf::FrozenStaticFunc;
use frost::read::{MayContain, SetContains};

fn main() {
    let keys = vec!["http".to_owned(), "https".to_owned()];
    let ports =
        FrozenStaticFunc::try_from_entries(vec![(keys[0].clone(), 80), (keys[1].clone(), 443)])
            .unwrap();
    // The caller knows that https is a member. A keyless function cannot test membership.
    assert_eq!(ports.eval_unchecked_member("https"), &443);

    let fuse8 = FrozenBinaryFuse8::try_from_keys(keys.clone()).unwrap();
    let fuse16 = FrozenBinaryFuse16::try_from_keys(keys.clone()).unwrap();
    let xor8 = FrozenXor8::try_from_keys(keys.clone()).unwrap();
    let xor16 = FrozenXor16::try_from_keys(keys.clone()).unwrap();
    let bloom = FrozenBlockedBloom::try_from_keys(
        keys.clone(),
        BlockedBloomConfig::bits_per_key(10).unwrap(),
    )
    .unwrap();
    // For adversarial inputs, supply a secret deployment seed via FilterPolicy.
    // A positive filter answer alone cannot authorize a request.
    let filters: [&dyn MayContain<str>; 5] = [&fuse8, &fuse16, &xor8, &xor16, &bloom];
    assert!(filters.iter().all(|filter| filter.may_contain("https")));

    #[cfg(feature = "alloc")]
    let services: frost::FrozenSet<String> = keys.into_iter().collect();
    #[cfg(not(feature = "alloc"))]
    let services =
        frost::SealExt::seal(keys.into_iter().collect::<std::collections::BTreeSet<_>>());
    let registry = Prefiltered::try_build_set(services, FrozenBinaryFuse8::try_from_keys).unwrap();
    assert!(registry.contains("https"));
    assert!(!registry.contains("smtp"));
    let (_, exact) = registry.into_inner();
    let checked = Prefiltered::try_from_parts_checked(fuse8, exact).unwrap();
    assert!(!checked.contains("smtp"));
    assert!(checked.contains("http"));
}

#[test]
fn verified_service_registry() {
    main();
}
