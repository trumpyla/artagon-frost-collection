//! Option A profile aliases through the `frost` facade: the `Stored` GAT
//! heterogeneous map join (ADR-0017), lifetime covariance of concrete
//! profiles, alias identity, unbounded holders of every frozen family alias,
//! and `CR-DEP-1` inference.
#![cfg(feature = "alloc")]

use core::any::TypeId;

use frost::bimap::BimapEngine;
use frost::family::{
    FrozenOrderedBag, FrozenOrderedMap, FrozenOrderedMultimap, FrozenOrderedSet,
    FrozenOrderedSetMultimap, FrozenVec, MutableOrderedBag, MutableOrderedMap,
    MutableOrderedMultimap, MutableOrderedSetMultimap, MutableVec, OrderedBimapSide,
};
use frost::prelude::*;
use frost::profile::{
    AdaptiveOrderedProfile, FrozenMapEngine, FrozenSetEngine, Inline, MapProfile,
};

type Key<E> = <E as FrozenMapEngine>::Key;
type Value<E> = <E as FrozenMapEngine>::Value;

/// Generic heterogeneous-value join over any frozen map engine. The right map
/// shares the key type and profile of `E` and has value type `V2`; no bound
/// names the profile.
fn join<'a, E, V2>(
    left: &'a E,
    right: &'a FrozenMap<Key<E>, V2, E::Profile>,
) -> Vec<(&'a Key<E>, &'a Value<E>, &'a V2)>
where
    E: FrozenMapEngine + Entries<Key = Key<E>, Value = Value<E>>,
    FrozenMap<Key<E>, V2, E::Profile>: LookupRef<Key<E>, Value = V2>,
{
    left.entries()
        .filter_map(|(k, v)| right.get(k).map(|w| (k, v, w)))
        .collect()
}

/// The sibling map type is nameable from the engine alone.
type Sibling<E, V2> =
    <<E as FrozenMapEngine>::Profile as MapProfile<<E as FrozenMapEngine>::Key>>::Frozen<V2>;

#[test]
fn stored_gat_heterogeneous_map_join() {
    let names: FrozenMap<u32, &str> = [(1, "one"), (2, "two"), (3, "three")].into_iter().collect();
    let weights: FrozenMap<u32, f64> = [(2, 0.5), (3, 1.5), (4, 9.0)].into_iter().collect();

    let joined = join(&names, &weights);
    assert_eq!(joined, [(&2, &"two", &0.5), (&3, &"three", &1.5)]);

    let empty = FrozenMap::<u32, f64>::default();
    assert_eq!(join(&names, &empty).len(), 0);

    assert_eq!(
        TypeId::of::<Sibling<FrozenMap<u32, &'static str>, f64>>(),
        TypeId::of::<FrozenOrderedMap<u32, f64>>()
    );
}

#[cfg(feature = "std")]
#[test]
fn hashed_gat_heterogeneous_map_join() {
    use frost::profile::Hashed;

    let names: FrozenMap<u32, &str, Hashed> = [(1, "one"), (2, "two")].into_iter().collect();
    let weights: FrozenMap<u32, f64, Hashed> = [(2, 0.5), (5, 1.0)].into_iter().collect();
    assert_eq!(join(&names, &weights), [(&2, &"two", &0.5)]);
}

// --- Lifetime covariance across concrete profiles ---------------------------

fn shorten_set<'a>(s: FrozenSet<&'static str>) -> FrozenSet<&'a str> {
    s
}
fn shorten_map<'a>(m: FrozenMap<&'static str, &'static str>) -> FrozenMap<&'a str, &'a str> {
    m
}
fn shorten_list<'a>(l: FrozenList<&'static str>) -> FrozenList<&'a str> {
    l
}
fn shorten_multimap<'a>(
    m: FrozenMultimap<&'static str, &'static str>,
) -> FrozenMultimap<&'a str, &'a str> {
    m
}
fn shorten_bimap<'a>(b: FrozenBimap<&'static str, &'static str>) -> FrozenBimap<&'a str, &'a str> {
    b
}
#[cfg(feature = "std")]
fn shorten_hashed_bimap<'a>(
    b: FrozenBimap<&'static str, &'static str, frost::profile::Hashed, frost::profile::Hashed>,
) -> FrozenBimap<&'a str, &'a str, frost::profile::Hashed, frost::profile::Hashed> {
    b
}
fn shorten_inline_list<'a>(
    l: FrozenList<&'static str, Inline<2>>,
) -> FrozenList<&'a str, Inline<2>> {
    l
}
#[cfg(feature = "std")]
fn shorten_hashed_set<'a>(
    s: FrozenSet<&'static str, frost::profile::Hashed>,
) -> FrozenSet<&'a str, frost::profile::Hashed> {
    s
}
#[cfg(feature = "std")]
fn shorten_hashed_map<'a>(
    m: FrozenMap<&'static str, &'static str, frost::profile::Hashed>,
) -> FrozenMap<&'a str, &'a str, frost::profile::Hashed> {
    m
}

#[test]
fn concrete_profiles_are_covariant() {
    let local = String::from("b");
    let set = shorten_set(["a"].into_iter().collect());
    assert!(!set.contains(local.as_str()) && set.contains("a"));
    let map = shorten_map([("a", "x")].into_iter().collect());
    assert_eq!(map.get(local.as_str()), None);
    assert_eq!(map.get("a"), Some(&"x"));
    let list = shorten_list(FrozenVec::from(vec!["a"]));
    assert_eq!(&*list, ["a"]);
    let inline = shorten_inline_list(vec!["a"].freeze_with(Inline::<2>));
    assert_eq!(inline.as_slice(), ["a"]);
    let multimap = shorten_multimap([("a", "x"), ("a", "y")].into_iter().collect());
    assert_eq!(multimap.get_values(local.as_str()), [] as [&str; 0]);
    assert_eq!(multimap.get_values("a"), ["x", "y"]);
    let bimap = shorten_bimap(BimapEngine::try_from_pairs(vec![("a", "x")]).unwrap());
    assert_eq!(bimap.get_by_left(local.as_str()), None);
    assert_eq!(bimap.get_by_right("x"), Some(&"a"));
    #[cfg(feature = "std")]
    {
        let b = shorten_hashed_bimap(BimapEngine::try_from_pairs(vec![("a", "x")]).unwrap());
        assert_eq!(b.get_by_left("a"), Some(&"x"));
        let s = shorten_hashed_set(["a"].into_iter().collect());
        assert!(s.contains("a"));
        let m = shorten_hashed_map([("a", "x")].into_iter().collect());
        assert_eq!(m.get("a"), Some(&"x"));
    }
}

// --- CR-DEP-1: unbounded holders, inference, and alias identity -------------

/// Holders need no bound on their parameters.
struct Holder<K>(FrozenSet<K>);
struct MapHolder<K, V>(FrozenMap<K, V>);
struct ListHolder<T>(FrozenList<T>);
#[cfg(feature = "std")]
struct HashHolder<K, S>(FrozenSet<K, frost::profile::Hashed<S>>);

/// Every frozen family alias under `Stored` and `Hashed<S>`: ten fields, and
/// no bound on `K`, `V`, or `S`.
#[cfg(feature = "std")]
struct FamilyHolder<K, V, S> {
    set: FrozenSet<K>,
    map: FrozenMap<K, V>,
    bag: FrozenBag<K>,
    multimap: FrozenMultimap<K, V>,
    relation: FrozenSetMultimap<K, V>,
    bimap: FrozenBimap<K, V>,
    hashed_set: FrozenSet<K, frost::profile::Hashed<S>>,
    hashed_map: FrozenMap<K, V, frost::profile::Hashed<S>>,
    hashed_bag: FrozenBag<K, frost::profile::Hashed<S>>,
    hashed_bimap: FrozenBimap<K, V, frost::profile::Hashed<S>, frost::profile::Hashed<S>>,
}

/// The multimap aliases under `Hashed<S>`, also unbounded.
#[cfg(feature = "std")]
struct HashedRelationHolder<K, V, S> {
    multimap: FrozenMultimap<K, V, frost::profile::Hashed<S>>,
    relation: FrozenSetMultimap<K, V, frost::profile::Hashed<S>>,
}

fn least<K: Ord>(s: &FrozenSet<K>) -> Option<&K> {
    s.iter().next()
}

fn value_of<'m, K: Ord, V>(m: &'m FrozenMap<K, V>, k: &K) -> Option<&'m V> {
    m.get(k)
}

fn set_profile_of<E: FrozenSetEngine>(_: &E) -> TypeId
where
    E::Profile: 'static,
{
    TypeId::of::<E::Profile>()
}

fn map_profile_of<E: FrozenMapEngine>(_: &E) -> TypeId
where
    E::Profile: 'static,
{
    TypeId::of::<E::Profile>()
}

#[test]
fn stored_aliases_resolve_to_concrete_engines() {
    assert_eq!(
        TypeId::of::<FrozenSet<u32>>(),
        TypeId::of::<FrozenOrderedSet<u32>>()
    );
    assert_eq!(
        TypeId::of::<FrozenSet<u32, Stored>>(),
        TypeId::of::<FrozenOrderedSet<u32>>()
    );
    assert_eq!(
        TypeId::of::<FrozenMap<String, u32>>(),
        TypeId::of::<FrozenOrderedMap<String, u32>>()
    );
    assert_eq!(
        TypeId::of::<FrozenMap<String, u32, AdaptiveOrderedProfile>>(),
        TypeId::of::<FrozenMap<String, u32>>()
    );
    assert_eq!(
        TypeId::of::<MutableMap<String, u32>>(),
        TypeId::of::<MutableOrderedMap<String, u32>>()
    );
    assert_eq!(
        TypeId::of::<MutableMap<String, u32, AdaptiveOrderedProfile>>(),
        TypeId::of::<frost::adaptive::AdaptiveOrderedMap<String, u32>>()
    );
    assert_eq!(
        TypeId::of::<FrozenList<u8>>(),
        TypeId::of::<FrozenVec<u8>>()
    );
    assert_eq!(
        TypeId::of::<MutableList<u8>>(),
        TypeId::of::<MutableVec<u8>>()
    );
    assert_eq!(
        TypeId::of::<FrozenList<u8, Inline<4>>>(),
        TypeId::of::<frost::adaptive::InlineFrozenVec<u8, 4>>()
    );
    assert_eq!(
        TypeId::of::<MutableList<u8, Inline<4>>>(),
        TypeId::of::<frost::adaptive::InlineVec<u8, 4>>()
    );
}

#[test]
fn inference_freeze_thaw_and_canonical_profile() {
    // Constructed through `collect`, `From`, and `freeze`; inferred without
    // naming `K` or `V` at the call sites.
    let small: FrozenSet<u32> = [3, 1, 2, 1].into_iter().collect();
    assert_eq!(least(&small), Some(&1));
    let held = Holder(small);
    assert_eq!(held.0.len(), 3);

    let mut source = MutableMap::<String, u32>::new();
    source.insert("a".to_owned(), 1);
    let frozen: FrozenMap<String, u32> = source.freeze();
    assert_eq!(value_of(&frozen, &"a".to_owned()), Some(&1));
    let thawed: MutableMap<String, u32> = frozen.thaw();
    let holder = MapHolder(thawed.freeze());
    assert_eq!(holder.0.len(), 1);

    let mut seq = MutableList::<u8>::new();
    seq.push(7);
    let list = ListHolder(seq.freeze());
    assert_eq!(&*list.0, [7]);

    let ms = MutableSet::<u32>::new();
    let fs: FrozenSet<u32> = ms.freeze();
    assert!(fs.is_empty());

    assert_eq!(set_profile_of(&fs), TypeId::of::<Stored>());
    assert_eq!(map_profile_of(&holder.0), TypeId::of::<Stored>());
    // The adaptive ordered profile freezes to the `Stored` engine, whose
    // canonical profile stays `Stored`.
    let adaptive: FrozenMap<u32, u32, AdaptiveOrderedProfile> = [(1, 1)].into_iter().collect();
    assert_eq!(map_profile_of(&adaptive), TypeId::of::<Stored>());
}

#[cfg(feature = "std")]
#[test]
fn hashed_aliases_and_holders() {
    use frost::family::{FrozenHashMap, FrozenHashSet};
    use frost::profile::{AdaptiveHashProfile, Hashed};
    use std::hash::RandomState;

    assert_eq!(
        TypeId::of::<FrozenSet<u32, Hashed>>(),
        TypeId::of::<FrozenHashSet<u32>>()
    );
    assert_eq!(
        TypeId::of::<FrozenMap<u32, u8, Hashed>>(),
        TypeId::of::<FrozenHashMap<u32, u8>>()
    );
    assert_eq!(
        TypeId::of::<FrozenMap<u32, u8, AdaptiveHashProfile>>(),
        TypeId::of::<frost::adaptive::AdaptiveFrozenHashMap<u32, u8>>()
    );
    let s: FrozenSet<u32, Hashed> = [1, 2].into_iter().collect();
    assert_eq!(set_profile_of(&s), TypeId::of::<Hashed<RandomState>>());
    let holder: HashHolder<u32, RandomState> = HashHolder(s);
    assert_eq!(holder.0.len(), 2);
    assert_eq!(Hashed::<RandomState>::new(), Hashed::default());
}

#[test]
fn stored_collection_aliases_resolve_to_concrete_engines() {
    assert_eq!(
        TypeId::of::<FrozenBag<u32>>(),
        TypeId::of::<FrozenOrderedBag<u32>>()
    );
    assert_eq!(
        TypeId::of::<MutableBag<u32>>(),
        TypeId::of::<MutableOrderedBag<u32>>()
    );
    assert_eq!(
        TypeId::of::<FrozenMultimap<u32, u8>>(),
        TypeId::of::<FrozenOrderedMultimap<u32, u8>>()
    );
    assert_eq!(
        TypeId::of::<MutableMultimap<u32, u8>>(),
        TypeId::of::<MutableOrderedMultimap<u32, u8>>()
    );
    assert_eq!(
        TypeId::of::<FrozenSetMultimap<u32, u8>>(),
        TypeId::of::<FrozenOrderedSetMultimap<u32, u8>>()
    );
    assert_eq!(
        TypeId::of::<MutableSetMultimap<u32, u8>>(),
        TypeId::of::<MutableOrderedSetMultimap<u32, u8>>()
    );
    assert_eq!(
        TypeId::of::<FrozenBimap<u32, u8>>(),
        TypeId::of::<BimapEngine<OrderedBimapSide<u32>, OrderedBimapSide<u8>>>()
    );

    let bag: MutableBag<u8> = [1, 1, 2].into_iter().collect();
    let bag: FrozenBag<u8> = bag.freeze();
    assert_eq!((bag.count(&1), bag.count(&3)), (2, 0));
    let seq: MutableMultimap<u8, char> = [(1, 'b'), (1, 'a'), (1, 'b')].into_iter().collect();
    let seq: FrozenMultimap<u8, char> = seq.freeze();
    assert_eq!(seq.get_values(&1), ['b', 'a', 'b']);
    let set: MutableSetMultimap<u8, char> = [(1, 'b'), (1, 'a'), (1, 'b')].into_iter().collect();
    let set: FrozenSetMultimap<u8, char> = set.freeze();
    assert_eq!(set.get_values(&1), ['a', 'b']);
    let bimap = FrozenBimap::<u8, char>::try_from_pairs(vec![(1, 'a')]).unwrap();
    let thawed = frost::family::MutableOrderedBimap::from(bimap.clone());
    assert_eq!(thawed.freeze(), bimap);
}

#[cfg(feature = "std")]
#[test]
fn every_frozen_family_alias_fits_an_unbounded_holder() {
    use frost::family::{
        FrozenHashBag, FrozenHashMultimap, FrozenHashSetMultimap, HashedBimapSide,
    };
    use frost::profile::Hashed;
    use std::hash::RandomState;

    assert_eq!(
        TypeId::of::<FrozenBag<u8, Hashed>>(),
        TypeId::of::<FrozenHashBag<u8>>()
    );
    assert_eq!(
        TypeId::of::<FrozenMultimap<u8, u8, Hashed>>(),
        TypeId::of::<FrozenHashMultimap<u8, u8>>()
    );
    assert_eq!(
        TypeId::of::<FrozenSetMultimap<u8, u8, Hashed>>(),
        TypeId::of::<FrozenHashSetMultimap<u8, u8>>()
    );
    assert_eq!(
        TypeId::of::<FrozenBimap<u8, u8, Hashed, Stored>>(),
        TypeId::of::<BimapEngine<HashedBimapSide<u8>, OrderedBimapSide<u8>>>()
    );

    let pairs = [(1_u8, 10_u8), (2, 20)];
    let holder: FamilyHolder<u8, u8, RandomState> = FamilyHolder {
        set: pairs.iter().map(|p| p.0).collect(),
        map: pairs.into_iter().collect(),
        bag: [1, 1].into_iter().collect(),
        multimap: pairs.into_iter().collect(),
        relation: pairs.into_iter().collect(),
        bimap: BimapEngine::try_from_pairs(pairs.to_vec()).unwrap(),
        hashed_set: pairs.iter().map(|p| p.0).collect(),
        hashed_map: pairs.into_iter().collect(),
        hashed_bag: [1, 1].into_iter().collect(),
        hashed_bimap: BimapEngine::try_from_pairs(pairs.to_vec()).unwrap(),
    };
    assert_eq!((holder.set.len(), holder.map.len()), (2, 2));
    assert_eq!((holder.bag.count(&1), holder.hashed_bag.count(&1)), (2, 2));
    assert_eq!(holder.multimap.get_values(&2), [20]);
    assert_eq!(holder.relation.get_values(&1), [10]);
    assert_eq!(holder.bimap, holder.hashed_bimap);
    assert!(holder.hashed_set.contains(&2));
    assert_eq!(holder.hashed_map.get(&1), Some(&10));

    let relations: HashedRelationHolder<u8, u8, RandomState> = HashedRelationHolder {
        multimap: pairs.into_iter().collect(),
        relation: pairs.into_iter().collect(),
    };
    assert_eq!(relations.multimap.get_values(&1), [10]);
    assert_eq!(relations.relation.get_values(&2), [20]);
}

#[cfg(feature = "int-set")]
#[test]
fn encoded_set_alias_resolves_to_int_set() {
    use frost::integer::FrozenIntSet;
    use frost::profile::Encoded;

    assert_eq!(
        TypeId::of::<FrozenSet<u32, Encoded>>(),
        TypeId::of::<FrozenIntSet<u32>>()
    );
    let s: FrozenSet<u32, Encoded> = [5_u32, 1].into_iter().collect();
    assert_eq!(set_profile_of(&s), TypeId::of::<Encoded>());
}
