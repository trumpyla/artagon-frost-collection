//! A heterogeneous inner join preserves the input profile when the value type changes.

use frost::integer::FrozenIntMap;
use frost::profile::{Encoded, FrozenMap, FrozenMapEngine, MapProfile, Stored};
use frost::read::ValueRef;

fn join<P: MapProfile<K>, K, V1: Clone, V2: Clone>(
    left: &P::Frozen<V1>,
    right: &P::Frozen<V2>,
    keys: impl IntoIterator<Item = K>,
    build: impl FnOnce(Vec<(K, (V1, V2))>) -> P::Frozen<(V1, V2)>,
) -> P::Frozen<(V1, V2)>
where
    P::Frozen<V1>: FrozenMapEngine<Key = K, Value = V1, Profile = P> + ValueRef<K, Value = V1>,
    P::Frozen<V2>: ValueRef<K, Value = V2>,
{
    build(
        keys.into_iter()
            .filter_map(|key| {
                let pair = (left.get_ref(&key)?.clone(), right.get_ref(&key)?.clone());
                Some((key, pair))
            })
            .collect(),
    )
}

#[test]
fn heterogeneous_join_preserves_encoded_and_stored_profiles() {
    let names = [(7_u32, "seven"), (3, "three"), (1, "one")];
    let weights = [(3_u32, 30_i16), (4, 40), (7, 70)];
    let expected = [(3, ("three", 30)), (7, ("seven", 70))];

    let left = FrozenIntMap::try_from_entries(names.to_vec()).unwrap();
    let right = FrozenIntMap::try_from_entries(weights.to_vec()).unwrap();
    let result: FrozenMap<_, _, Encoded> =
        join::<Encoded, _, _, _>(&left, &right, left.keys(), |entries| {
            FrozenIntMap::try_from_entries(entries).unwrap()
        });
    assert!(result.iter().map(|(key, pair)| (key, *pair)).eq(expected));

    let result = join::<Stored, _, _, _>(
        &names.into_iter().collect(),
        &weights.into_iter().collect(),
        names.map(|(key, _)| key),
        |entries| entries.into_iter().collect(),
    );
    assert!(result.iter().map(|(&key, &pair)| (key, pair)).eq(expected));
}

#[cfg(feature = "interval")]
#[test]
fn same_join_accepts_intervals() {
    use frost::interval::FrozenIntervalMap;
    use frost::profile::Intervals;
    let names = FrozenIntervalMap::from_entries([(1_u32..4, "low")]);
    let weights = FrozenIntervalMap::from_entries([(3_u32..6, 12_i16)]);
    let joined = join::<Intervals, _, _, _>(&names, &weights, 0..6, |entries| {
        FrozenIntervalMap::from_entries(entries.into_iter().map(|(key, pair)| (key..=key, pair)))
    });
    assert_eq!(joined.get(&3), Some(&("low", 12)));
    assert_eq!(joined.get(&2), None);
    assert_eq!(joined.get(&4), None);
}
