//! Parameterized contract conformance suite for `frost-adapters`.
//!
//! Exercises `Adapter<T>` / `AdapterRef<'a, T>` wrapper invariants, all ten
//! optional third-party backend adapters (`arrayvec-0_7`, `phf-0_14`,
//! `hashbrown-0_17`, `indexmap-2`, `smallvec-1`, `fixedbitset-0_5`,
//! `slotmap-1`, `imbl-7`, `roaring-0_12`, `fst-0_4`), and all five optional
//! framework forwardings (`serde-1`, `borsh-1`, `schemars-1`, `rayon-1`,
//! `arbitrary-1`) via `frost_test_support::contracts` macros.

use core::mem::{align_of, size_of};

use frost_adapters::{Adapter, AdapterRef};
use frost_test_support::contracts::{BOUNDARY_SIZES, ContractScope};
use frost_test_support::{assert_frost_iter, assert_frost_value};

#[test]
fn adapter_and_adapter_ref_core_wrapper_contracts() {
    assert_eq!(size_of::<Adapter<Vec<u32>>>(), size_of::<Vec<u32>>());
    assert_eq!(align_of::<Adapter<Vec<u32>>>(), align_of::<Vec<u32>>());
    assert_eq!(
        size_of::<AdapterRef<'_, Vec<u32>>>(),
        size_of::<&Vec<u32>>()
    );

    let empty = Adapter::<Vec<u32>>::default();
    assert_eq!(empty.inner().as_slice(), &[] as &[u32]);

    let mut owned: Adapter<Vec<u32>> = [1_u32, 2, 3].into_iter().collect();
    owned.inner_mut().push(4);
    assert_eq!(owned.inner().as_slice(), &[1, 2, 3, 4]);

    let via_from = Adapter::from(vec![1_u32, 2, 3, 4]);
    let diff = Adapter::new(vec![1_u32, 2, 3, 5]);
    let asc = [
        Adapter::new(vec![]),
        Adapter::new(vec![1_u32]),
        owned.clone(),
        diff.clone(),
    ];

    assert_frost_value!(
        scope: ContractScope::new("adapter_core", "default"),
        a: &owned,
        equal: &via_from,
        different: &diff,
        ascending: &asc,
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: ContractScope::new("adapter_core", "default"),
        original: &owned,
        observe: |a: &Adapter<Vec<u32>>| a.inner().clone(),
        mutate_clone: Some(|a: &mut Adapter<Vec<u32>>| a.inner_mut().push(99)),
        flags: [clone],
    );
    assert_frost_value!(
        scope: ContractScope::new("adapter_core", "default"),
        empty: Some(&empty),
        nonempty: &owned,
        check_debug: |_is_empty, compact, pretty| {
            assert!(compact.contains("Adapter"));
            assert!(pretty.contains("Adapter"));
        },
        flags: [debug],
    );

    // Borrowed & owned IntoIterator on Adapter<T> and AdapterRef<T>.
    let raw = vec![10_u32, 20, 30, 40];
    let borrowed = Adapter::borrow(&raw);
    let borrowed_from = AdapterRef::from(&raw);
    let borrowed_copy = borrowed;
    #[allow(clippy::clone_on_copy)]
    let borrowed_clone = borrowed.clone();
    assert_eq!(borrowed, borrowed_from);
    assert_eq!(borrowed_copy.inner().as_slice(), &[10, 20, 30, 40]);
    assert_eq!(borrowed_clone.inner().as_slice(), &[10, 20, 30, 40]);

    let raw_diff = vec![10_u32, 20, 30, 41];
    let ref_diff = AdapterRef::new(&raw_diff);
    assert_frost_value!(
        scope: ContractScope::new("adapter_ref_core", "default"),
        a: &borrowed,
        equal: &borrowed_from,
        different: &ref_diff,
        ascending: &[borrowed, ref_diff],
        flags: [eq, hash, ord],
    );
    assert_frost_value!(
        scope: ContractScope::new("adapter_ref_core", "default"),
        empty: Option::<&AdapterRef<'_, Vec<u32>>>::None,
        nonempty: &borrowed,
        check_debug: |_is_empty, compact, pretty| {
            assert!(compact.contains("AdapterRef"));
            assert!(pretty.contains("AdapterRef"));
        },
        flags: [debug],
    );

    assert_frost_iter!(
        scope: ContractScope::new("adapter_borrowed_iter", "default"),
        step: "ref_adapter_into_iter",
        model: &[1_u32, 2, 3, 4],
        make_iter: || (&owned).into_iter().copied(),
        flags: [back, exact, fused],
    );
    assert_frost_iter!(
        scope: ContractScope::new("adapter_ref_iter", "default"),
        step: "adapter_ref_into_iter",
        model: &[10_u32, 20, 30, 40],
        make_iter: || borrowed.into_iter().copied(),
        flags: [back, exact, fused],
    );
    assert_frost_iter!(
        scope: ContractScope::new("adapter_owned_iter", "default"),
        step: "owned_adapter_into_iter",
        model: &[1_u32, 2, 3, 4],
        make_iter: || owned.clone().into_iter(),
        flags: [back, exact, fused],
    );
    assert_eq!(owned.into_inner(), vec![1, 2, 3, 4]);
    let _ = BOUNDARY_SIZES;
}

// ============================================================================
// Framework forwarding contracts (`framework.rs`)
// ============================================================================

#[cfg(feature = "serde-1")]
mod serde_framework_contracts {
    use core::fmt;
    use serde::de::{self, SeqAccess, Visitor};
    use serde::ser::{self, SerializeSeq};
    use serde::{Deserialize, Serialize};

    use frost_adapters::Adapter;
    use frost_test_support::assert_frost_adapter;
    use frost_test_support::contracts::ContractScope;

    #[derive(Debug, PartialEq, Eq)]
    struct WireErr(String);

    impl fmt::Display for WireErr {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.0)
        }
    }

    impl std::error::Error for WireErr {}
    impl ser::Error for WireErr {
        fn custom<T: fmt::Display>(msg: T) -> Self {
            Self(msg.to_string())
        }
    }
    impl de::Error for WireErr {
        fn custom<T: fmt::Display>(msg: T) -> Self {
            Self(msg.to_string())
        }
    }

    /// Minimal self-contained `serde` wire format for `Vec<u32>` encoding
    /// `[len_u32_le, elem0_le, elem1_le, ...]` with strict truncation checks.
    struct U32VecSer(Vec<u8>);

    impl ser::Serializer for &mut U32VecSer {
        type Ok = ();
        type Error = WireErr;
        type SerializeSeq = Self;
        type SerializeTuple = ser::Impossible<(), WireErr>;
        type SerializeTupleStruct = ser::Impossible<(), WireErr>;
        type SerializeTupleVariant = ser::Impossible<(), WireErr>;
        type SerializeMap = ser::Impossible<(), WireErr>;
        type SerializeStruct = ser::Impossible<(), WireErr>;
        type SerializeStructVariant = ser::Impossible<(), WireErr>;

        fn serialize_u32(self, v: u32) -> Result<(), WireErr> {
            self.0.extend_from_slice(&v.to_le_bytes());
            Ok(())
        }
        fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, WireErr> {
            let n = u32::try_from(len.ok_or_else(|| WireErr("missing len".into()))?)
                .map_err(|_| WireErr("len overflow".into()))?;
            self.0.extend_from_slice(&n.to_le_bytes());
            Ok(self)
        }
        fn serialize_bool(self, _: bool) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_i8(self, _: i8) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_i16(self, _: i16) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_i32(self, _: i32) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_i64(self, _: i64) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_u8(self, _: u8) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_u16(self, _: u16) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_u64(self, _: u64) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_f32(self, _: f32) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_f64(self, _: f64) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_char(self, _: char) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_str(self, _: &str) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_bytes(self, _: &[u8]) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_none(self) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_unit(self) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_unit_struct(self, _: &'static str) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_unit_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
        ) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: &T,
        ) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: &T,
        ) -> Result<(), WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_tuple_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleStruct, WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleVariant, WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStruct, WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStructVariant, WireErr> {
            Err(WireErr("unsupported".into()))
        }
    }

    impl SerializeSeq for &mut U32VecSer {
        type Ok = ();
        type Error = WireErr;

        fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WireErr> {
            value.serialize(&mut **self)
        }
        fn end(self) -> Result<(), WireErr> {
            Ok(())
        }
    }

    struct U32VecDe<'a> {
        bytes: &'a [u8],
    }

    impl U32VecDe<'_> {
        fn read_u32(&mut self) -> Result<u32, WireErr> {
            if self.bytes.len() < 4 {
                return Err(WireErr("truncated".into()));
            }
            let (head, rest) = self.bytes.split_at(4);
            self.bytes = rest;
            Ok(u32::from_le_bytes([head[0], head[1], head[2], head[3]]))
        }
    }

    struct U32SeqAccess<'a, 'b> {
        de: &'b mut U32VecDe<'a>,
        remaining: u32,
    }

    impl<'de> SeqAccess<'de> for U32SeqAccess<'de, '_> {
        type Error = WireErr;

        fn next_element_seed<T: de::DeserializeSeed<'de>>(
            &mut self,
            seed: T,
        ) -> Result<Option<T::Value>, WireErr> {
            if self.remaining == 0 {
                return Ok(None);
            }
            self.remaining -= 1;
            seed.deserialize(&mut *self.de).map(Some)
        }
    }

    impl<'de> de::Deserializer<'de> for &mut U32VecDe<'de> {
        type Error = WireErr;

        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, WireErr> {
            Err(WireErr("unsupported".into()))
        }
        fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireErr> {
            visitor.visit_u32(self.read_u32()?)
        }
        fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireErr> {
            let remaining = self.read_u32()?;
            visitor.visit_seq(U32SeqAccess {
                de: self,
                remaining,
            })
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 u8 u16 u64 f32 f64 char str string bytes byte_buf
            option unit unit_struct newtype_struct tuple tuple_struct map struct
            enum identifier ignored_any
        }
    }

    fn encode<T: Serialize>(value: &T) -> Vec<u8> {
        let mut ser = U32VecSer(Vec::new());
        value.serialize(&mut ser).expect("serialize u32 vec");
        ser.0
    }

    fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, WireErr> {
        let mut de = U32VecDe { bytes };
        let val = T::deserialize(&mut de)?;
        if !de.bytes.is_empty() {
            return Err(WireErr("trailing bytes".into()));
        }
        Ok(val)
    }

    #[test]
    fn adapter_serde_forwarding_matches_native_wire_format() {
        let valid: Vec<(&str, Vec<u32>)> = vec![
            ("empty", vec![]),
            ("singleton", vec![42]),
            ("n17", (0_u32..17).map(|i| i * 3 + 1).collect()),
        ];
        let malformed: Vec<(&str, Vec<u8>)> = vec![
            ("empty_stream", vec![]),
            ("truncated_len", vec![1, 0]),
            ("missing_element", 2_u32.to_le_bytes().to_vec()),
            ("trailing_garbage", {
                let mut b = encode(&vec![7_u32]);
                b.push(0xFF);
                b
            }),
        ];

        assert_frost_adapter!(
            scope: ContractScope::new("adapter_serde", "serde-1"),
            step: "serde_wire_parity",
            valid_fixtures: &valid,
            malformed_inputs: &malformed,
            adapt: |xs| Adapter::new(xs.clone()),
            operation: |adapted| {
                let bytes = encode(adapted);
                let round_tripped: Adapter<Vec<u32>> =
                    decode(&bytes).expect("adapted round-trip decode");
                (bytes, round_tripped.into_inner())
            },
            model: |xs| {
                let bytes = encode(xs);
                let round_tripped: Vec<u32> = decode(&bytes).expect("native round-trip decode");
                (bytes, round_tripped)
            },
            decode_malformed: |bad| decode::<Adapter<Vec<u32>>>(bad),
        );
    }
}

#[cfg(feature = "borsh-1")]
#[test]
fn adapter_borsh_forwarding_matches_native_bytes_and_rejects_truncation() {
    use frost_test_support::assert_frost_adapter;

    let valid: Vec<(&str, Vec<u32>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![9]),
        ("n17", (0_u32..17).map(|i| i * 5).collect()),
    ];
    let malformed: Vec<(&str, Vec<u8>)> = vec![
        ("empty_stream", vec![]),
        ("short_len", vec![2, 0]),
        ("truncated_payload", 3_u32.to_le_bytes().to_vec()),
    ];

    assert_frost_adapter!(
        scope: ContractScope::new("adapter_borsh", "borsh-1"),
        step: "borsh_wire_parity",
        valid_fixtures: &valid,
        malformed_inputs: &malformed,
        adapt: |xs| Adapter::new(xs.clone()),
        operation: |adapted| {
            let bytes = borsh::to_vec(adapted).expect("borsh serialize adapter");
            let decoded: Adapter<Vec<u32>> =
                borsh::from_slice(&bytes).expect("borsh deserialize adapter");
            (bytes, decoded.into_inner())
        },
        model: |xs| {
            let bytes = borsh::to_vec(xs).expect("borsh serialize native");
            let decoded: Vec<u32> = borsh::from_slice(&bytes).expect("borsh deserialize native");
            (bytes, decoded)
        },
        decode_malformed: |bad| borsh::from_slice::<Adapter<Vec<u32>>>(bad),
    );
}

#[cfg(feature = "schemars-1")]
#[test]
fn adapter_schemars_forwarding_matches_native_schema_identity() {
    use schemars::{JsonSchema, SchemaGenerator};
    use std::collections::BTreeMap;

    assert_eq!(
        <Adapter<Vec<u32>> as JsonSchema>::inline_schema(),
        <Vec<u32> as JsonSchema>::inline_schema()
    );
    assert_eq!(
        <Adapter<Vec<u32>> as JsonSchema>::schema_name(),
        <Vec<u32> as JsonSchema>::schema_name()
    );
    assert_eq!(
        <Adapter<Vec<u32>> as JsonSchema>::schema_id(),
        <Vec<u32> as JsonSchema>::schema_id()
    );
    let mut gen_a = SchemaGenerator::default();
    let mut gen_n = SchemaGenerator::default();
    assert_eq!(
        <Adapter<Vec<u32>> as JsonSchema>::json_schema(&mut gen_a),
        <Vec<u32> as JsonSchema>::json_schema(&mut gen_n)
    );

    assert_eq!(
        <Adapter<BTreeMap<String, u32>> as JsonSchema>::schema_name(),
        <BTreeMap<String, u32> as JsonSchema>::schema_name()
    );
    assert_eq!(
        <Adapter<BTreeMap<String, u32>> as JsonSchema>::schema_id(),
        <BTreeMap<String, u32> as JsonSchema>::schema_id()
    );
}

#[cfg(feature = "rayon-1")]
#[test]
fn adapter_rayon_forwarding_matches_serial_vec_oracle() {
    use frost_test_support::assert_frost_adapter;
    use rayon::prelude::*;

    let valid: Vec<(&str, Vec<u32>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![7]),
        ("n17", (0_u32..17).collect()),
    ];
    let malformed: Vec<(&str, ())> = vec![];

    assert_frost_adapter!(
        scope: ContractScope::new("adapter_rayon", "rayon-1"),
        step: "rayon_par_iter_parity",
        valid_fixtures: &valid,
        malformed_inputs: &malformed,
        adapt: |xs| xs.par_iter().copied().collect::<Adapter<Vec<u32>>>(),
        operation: |adapted| {
            let borrowed_out: Vec<u32> = adapted.par_iter().map(|x| x * 2).collect();
            let owned_out: Vec<u32> = adapted.clone().into_par_iter().map(|x| x + 1).collect();
            (borrowed_out, owned_out)
        },
        model: |xs| {
            let borrowed_out: Vec<u32> = xs.iter().map(|x| x * 2).collect();
            let owned_out: Vec<u32> = xs.iter().map(|x| x + 1).collect();
            (borrowed_out, owned_out)
        },
        decode_malformed: |()| Err::<(), ()>(()),
    );
}

#[cfg(feature = "arbitrary-1")]
#[test]
fn adapter_arbitrary_forwarding_matches_native_streams_and_rejects_short() {
    use arbitrary::{Arbitrary, Unstructured};
    use frost_test_support::assert_frost_adapter;

    #[derive(Debug, PartialEq, Eq)]
    struct StrictFourBytes([u8; 4]);

    impl<'a> Arbitrary<'a> for StrictFourBytes {
        fn arbitrary(u: &mut Unstructured<'a>) -> arbitrary::Result<Self> {
            let slice = u.bytes(4)?;
            Ok(Self([slice[0], slice[1], slice[2], slice[3]]))
        }
    }

    for depth in [0_usize, 1, 2] {
        assert_eq!(
            <Adapter<Vec<u8>> as Arbitrary>::size_hint(depth),
            <Vec<u8> as Arbitrary>::size_hint(depth)
        );
        assert_eq!(
            <Adapter<u64> as Arbitrary>::size_hint(depth),
            <u64 as Arbitrary>::size_hint(depth)
        );
    }

    let valid: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("four_bytes", vec![1, 2, 3, 4]),
        ("seventeen_bytes", (0_u8..17).collect()),
    ];
    let malformed: Vec<(&str, Vec<u8>)> = vec![
        ("empty_for_strict4", vec![]),
        ("three_bytes_for_strict4", vec![1, 2, 3]),
    ];

    assert_frost_adapter!(
        scope: ContractScope::new("adapter_arbitrary", "arbitrary-1"),
        step: "arbitrary_stream_parity",
        valid_fixtures: &valid,
        malformed_inputs: &malformed,
        adapt: Clone::clone,
        operation: |bytes| {
            let mut u1 = Unstructured::new(bytes);
            let a1 = Adapter::<Vec<u8>>::arbitrary(&mut u1)
                .expect("arbitrary adapter")
                .into_inner();
            let a2 = Adapter::<Vec<u8>>::arbitrary_take_rest(Unstructured::new(bytes))
                .expect("arbitrary_take_rest adapter")
                .into_inner();
            (a1, a2)
        },
        model: |bytes| {
            let mut u1 = Unstructured::new(bytes);
            let n1 = Vec::<u8>::arbitrary(&mut u1).expect("arbitrary native");
            let n2 = Vec::<u8>::arbitrary_take_rest(Unstructured::new(bytes))
                .expect("arbitrary_take_rest native");
            (n1, n2)
        },
        decode_malformed: |bad| {
            let mut u = Unstructured::new(bad);
            Adapter::<StrictFourBytes>::arbitrary(&mut u)
        },
    );
}

// ============================================================================
// Persistent (`imbl-7`) adapter contracts (`persistent.rs`)
// ============================================================================

#[cfg(feature = "imbl-7")]
mod imbl_contracts {
    use std::collections::{BTreeMap, BTreeSet};

    use frost_adapters::backend::imbl;
    use frost_adapters::read::{
        DequeRead, Elements, Entries, Len, LookupRef, OrderedElements, OrderedEntries, SetContains,
        SetGet, ValueRef,
    };
    use frost_adapters::write::{MapInsert, MapRemove, Push, SetInsert, SetRemove};
    use frost_adapters::{
        Adapter, FreezeWith, ImblMap, ImblOrdMap, ImblOrdSet, ImblSet, ImblVector, Retain,
    };
    use frost_test_support::contracts::{ContractScope, TaggedKey};
    use frost_test_support::{assert_frost_read, assert_frost_reclaim, assert_frost_rep};

    #[test]
    fn imbl_maps_adapter_and_ref_contracts() {
        let fixtures: Vec<(&str, Vec<(String, i32)>)> = vec![
            ("empty", vec![]),
            ("singleton", vec![("k0".into(), 10)]),
            (
                "triple",
                vec![("c".into(), 3), ("a".into(), 1), ("b".into(), 2)],
            ),
            (
                "n17",
                (0..17).map(|i| (format!("k{i:02}"), i * 5)).collect(),
            ),
        ];

        assert_frost_read!(
            scope: ContractScope::new("imbl_hashmap", "imbl-7"),
            fixtures: &fixtures,
            build: |xs| {
                let mut m = ImblMap::new(imbl::HashMap::new());
                for (k, v) in xs {
                    let _ = MapInsert::insert(&mut m, k.clone(), *v);
                }
                m
            },
            oracle: |xs| {
                let mut map = BTreeMap::new();
                for (k, v) in xs {
                    map.insert(k.clone(), *v);
                }
                map.into_iter().collect()
            },
            len: |m| m.inner().len(),
            trait_len: <ImblMap<String, i32> as Len>::len,
            is_empty: |m| m.inner().is_empty(),
            trait_is_empty: <ImblMap<String, i32> as Len>::is_empty,
            observe: |m| {
                let borrowed = Adapter::borrow(m.inner());
                assert_eq!(Len::len(&borrowed), Len::len(m));
                for (k, v) in Entries::entries(&borrowed) {
                    assert_eq!(LookupRef::get_key_value(&borrowed, k.as_str()), Some((k, v)));
                    assert_eq!(LookupRef::get_key_value(m, k.as_str()), Some((k, v)));
                }
                assert_eq!(LookupRef::get_key_value(&borrowed, "absent"), None);
                Entries::entries(m).map(|(k, v)| (k.clone(), *v)).collect()
            },
            normalize: |mut v| {
                v.sort();
                v
            },
        );

        assert_frost_read!(
            scope: ContractScope::new("imbl_ordmap", "imbl-7"),
            fixtures: &fixtures,
            build: |xs| {
                let mut m = ImblOrdMap::new(imbl::OrdMap::new());
                for (k, v) in xs {
                    let _ = MapInsert::insert(&mut m, k.clone(), *v);
                }
                m
            },
            oracle: |xs| {
                let mut map = BTreeMap::new();
                for (k, v) in xs {
                    map.insert(k.clone(), *v);
                }
                map.into_iter().collect()
            },
            len: |m| m.inner().len(),
            trait_len: <ImblOrdMap<String, i32> as Len>::len,
            is_empty: |m| m.inner().is_empty(),
            trait_is_empty: <ImblOrdMap<String, i32> as Len>::is_empty,
            observe: |m| {
                let borrowed = Adapter::borrow(m.inner());
                assert_eq!(Len::len(&borrowed), Len::len(m));
                assert_eq!(
                    OrderedEntries::first_key_value(&borrowed),
                    OrderedEntries::first_key_value(m)
                );
                assert_eq!(
                    OrderedEntries::last_key_value(&borrowed),
                    OrderedEntries::last_key_value(m)
                );
                let ref_entries: Vec<(String, i32)> =
                    Entries::entries(&borrowed).map(|(k, v)| (k.clone(), *v)).collect();
                let own_entries: Vec<(String, i32)> =
                    Entries::entries(m).map(|(k, v)| (k.clone(), *v)).collect();
                assert_eq!(ref_entries, own_entries);
                for (k, v) in &own_entries {
                    assert_eq!(LookupRef::get_key_value(&borrowed, k.as_str()), Some((k, v)));
                }
                own_entries
            },
            normalize: |v| v,
        );

        // Representative retention & persistent clone isolation on MapInsert/MapRemove.
    }

    #[test]
    fn imbl_map_representative_retention_and_removal_contract() {
        type TaggedEntry = (i32, (&'static str, usize), i32);
        let cases: Vec<(&str, Vec<TaggedEntry>)> = vec![(
            "overwrite_keeps_first_key",
            vec![
                (1, ("first", 0), 10),
                (2, ("first", 1), 20),
                (1, ("second", 2), 100),
            ],
        )];
        assert_frost_rep!(
            scope: ContractScope::new("imbl_ordmap_rep", "imbl-7"),
            step: "first_key_last_value",
            cases: &cases,
            unique_classes: true,
            build: |entries| {
                let mut m = ImblOrdMap::new(imbl::OrdMap::new());
                for &(k, tag, v) in entries {
                    let _ = MapInsert::insert(&mut m, TaggedKey::new(k, tag), v);
                }
                let mut clone = m.clone();
                assert!(MapRemove::remove_entry(&mut clone, &TaggedKey::new(2, ("probe", 0))).is_some());
                assert_eq!(Len::len(&m), 2);
                m
            },
            project_tags: |m| {
                Entries::entries(m)
                    .map(|(k, v)| (*k.key(), (*k.tag(), *v)))
                    .collect()
            },
            expected_tags: |_| vec![(1, (("first", 0), 100)), (2, (("first", 1), 20))],
            probe: |m, class| {
                LookupRef::get_key_value(m, &TaggedKey::new(*class, ("q", 0)))
                    .map(|(k, v)| (*k.tag(), *v))
            },
        );

        let mut hm = ImblMap::new(imbl::HashMap::new());
        assert_eq!(MapInsert::insert(&mut hm, String::from("a"), 1), None);
        assert_eq!(MapInsert::insert(&mut hm, String::from("a"), 2), Some(1));
        assert_eq!(
            MapRemove::remove_entry(&mut hm, "a"),
            Some((String::from("a"), 2))
        );
        assert_eq!(MapRemove::remove_entry(&mut hm, "a"), None);
    }

    #[test]
    fn imbl_sets_and_vector_adapter_and_ref_contracts() {
        let fixtures: Vec<(&str, Vec<String>)> = vec![
            ("empty", vec![]),
            ("singleton", vec!["x".into()]),
            ("triple", vec!["c".into(), "a".into(), "b".into()]),
            ("n17", (0..17).map(|i| format!("s{i:02}")).collect()),
        ];

        assert_frost_read!(
            scope: ContractScope::new("imbl_hashset", "imbl-7"),
            fixtures: &fixtures,
            build: |xs| {
                let mut s = ImblSet::new(imbl::HashSet::new());
                for x in xs {
                    let _ = SetInsert::insert(&mut s, x.clone());
                }
                s
            },
            oracle: |xs| xs.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect(),
            len: |s| s.inner().len(),
            trait_len: <ImblSet<String> as Len>::len,
            is_empty: |s| s.inner().is_empty(),
            trait_is_empty: <ImblSet<String> as Len>::is_empty,
            observe: |s| {
                let borrowed = Adapter::borrow(s.inner());
                assert_eq!(Len::len(&borrowed), Len::len(s));
                let mut from_ref: Vec<String> = Elements::elements(&borrowed).cloned().collect();
                from_ref.sort();
                for x in &from_ref {
                    assert!(SetContains::contains(&borrowed, x.as_str()));
                    assert!(SetContains::contains(s, x.as_str()));
                }
                assert!(!SetContains::contains(&borrowed, "missing"));
                Elements::elements(s).cloned().collect()
            },
            normalize: |mut v| {
                v.sort();
                v
            },
        );

        assert_frost_read!(
            scope: ContractScope::new("imbl_ordset", "imbl-7"),
            fixtures: &fixtures,
            build: |xs| {
                let mut s = ImblOrdSet::new(imbl::OrdSet::new());
                for x in xs {
                    let _ = SetInsert::insert(&mut s, x.clone());
                }
                s
            },
            oracle: |xs| xs.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect(),
            len: |s| s.inner().len(),
            trait_len: <ImblOrdSet<String> as Len>::len,
            is_empty: |s| s.inner().is_empty(),
            trait_is_empty: <ImblOrdSet<String> as Len>::is_empty,
            observe: |s| {
                let borrowed = Adapter::borrow(s.inner());
                assert_eq!(Len::len(&borrowed), Len::len(s));
                assert_eq!(
                    OrderedElements::first_element(&borrowed),
                    OrderedElements::first_element(s)
                );
                assert_eq!(
                    OrderedElements::last_element(&borrowed),
                    OrderedElements::last_element(s)
                );
                let ref_elems: Vec<String> = Elements::elements(&borrowed).cloned().collect();
                let own_elems: Vec<String> = Elements::elements(s).cloned().collect();
                assert_eq!(ref_elems, own_elems);
                for x in &own_elems {
                    assert!(SetContains::contains(&borrowed, x.as_str()));
                    assert_eq!(SetGet::get(&borrowed, x.as_str()), Some(x));
                    assert_eq!(SetGet::get(s, x.as_str()), Some(x));
                }
                assert!(!SetContains::contains(&borrowed, "missing"));
                assert_eq!(SetGet::get(&borrowed, "missing"), None);
                own_elems
            },
            normalize: |v| v,
        );

        // SetInsert duplicate rejection + SetRemove.
        let mut hs = ImblSet::new(imbl::HashSet::new());
        assert!(SetInsert::insert(&mut hs, String::from("a")));
        assert!(!SetInsert::insert(&mut hs, String::from("a")));
        assert!(SetRemove::remove(&mut hs, "a"));
        assert!(!SetRemove::remove(&mut hs, "a"));

        let mut os = ImblOrdSet::new(imbl::OrdSet::new());
        assert!(SetInsert::insert(&mut os, String::from("a")));
        assert!(!SetInsert::insert(&mut os, String::from("a")));
        assert!(SetRemove::remove(&mut os, "a"));
    }

    #[test]
    fn imbl_vector_adapter_ref_and_reclaim_contract() {
        // ImblVector + AdapterRef + Retain/Reclaim.
        let mut vec_adp = ImblVector::new(imbl::Vector::new());
        for i in 0..5_u32 {
            Push::push(&mut vec_adp, i * 10);
        }
        let vec_ref = Adapter::borrow(vec_adp.inner());
        assert_eq!(Len::len(&vec_ref), 5);
        assert_eq!(DequeRead::front(&vec_ref), Some(&0));
        assert_eq!(DequeRead::back(&vec_ref), Some(&40));
        assert_eq!(ValueRef::get_ref(&vec_ref, &2), Some(&20));
        assert_eq!(ValueRef::get_ref(&vec_ref, &9), None);
        assert_eq!(
            Elements::elements(&vec_ref).copied().collect::<Vec<_>>(),
            vec![0, 10, 20, 30, 40]
        );

        assert_frost_reclaim!(
            scope: ContractScope::new("imbl_vector", "imbl-7"),
            fresh: |tracker| {
                let mut v = imbl::Vector::new();
                for i in 0..4_usize {
                    v.push_back(std::sync::Arc::new(tracker.track(i)));
                }
                ImblVector::new(v)
            },
            seal: |v| v.freeze_with(Retain),
            reclaim: frost_adapters::Frozen::into_inner,
            observe_raw: |v| Elements::elements(v).map(|t| *t.value()).collect::<Vec<_>>(),
            observe_sealed: |f| Elements::elements(f).map(|t| *t.value()).collect::<Vec<_>>(),
            identity_raw: |_| None,
            identity_sealed: |_| None,
            expected_drops: 4,
        );
    }
}

// ============================================================================
// PHF (`phf-0_14`) adapter contracts (`phf.rs`)
// ============================================================================

#[cfg(feature = "phf-0_14")]
#[test]
fn phf_maps_and_sets_adapter_and_ref_contracts() {
    use frost_adapters::backend::phf;
    use frost_adapters::read::{
        Elements, Entries, IndexOf, IndexedEntries, Len, LookupRef, SetContains, SetGet,
    };
    use frost_adapters::{FreezeWith, PhfMap, PhfOrderedMap, PhfOrderedSet, PhfSet, Retain};

    static MAP: phf::Map<&'static str, u32> = phf::phf_map! {
        "alpha" => 1,
        "beta" => 2,
        "gamma" => 3,
    };
    static ORD_MAP: phf::OrderedMap<&'static str, u32> = phf::phf_ordered_map! {
        "gamma" => 3,
        "alpha" => 1,
        "beta" => 2,
    };
    static SET: phf::Set<&'static str> = phf::phf_set! { "alpha", "beta", "gamma" };
    static ORD_SET: phf::OrderedSet<&'static str> =
        phf::phf_ordered_set! { "gamma", "alpha", "beta" };

    // AdapterRef paths (all 4 PHF types).
    let map_ref = Adapter::borrow(&MAP);
    assert_eq!(Len::len(&map_ref), 3);
    assert_eq!(
        LookupRef::get_key_value(&map_ref, "beta"),
        Some((&"beta", &2))
    );
    assert_eq!(LookupRef::get_key_value(&map_ref, "missing"), None);
    let mut map_ref_entries: Vec<(&str, u32)> =
        Entries::entries(&map_ref).map(|(k, v)| (*k, *v)).collect();
    map_ref_entries.sort_unstable();
    assert_eq!(
        map_ref_entries,
        vec![("alpha", 1), ("beta", 2), ("gamma", 3)]
    );

    let ord_map_ref = Adapter::borrow(&ORD_MAP);
    assert_eq!(Len::len(&ord_map_ref), 3);
    assert_eq!(
        LookupRef::get_key_value(&ord_map_ref, "gamma"),
        Some((&"gamma", &3))
    );
    assert_eq!(
        IndexedEntries::get_index(&ord_map_ref, 0),
        Some((&"gamma", &3))
    );
    assert_eq!(IndexedEntries::get_index(&ord_map_ref, 3), None);
    assert_eq!(IndexOf::get_index_of(&ord_map_ref, "alpha"), Some(1));
    assert_eq!(IndexOf::get_index_of(&ord_map_ref, "missing"), None);
    assert_eq!(
        Entries::entries(&ord_map_ref)
            .map(|(k, v)| (*k, *v))
            .collect::<Vec<_>>(),
        vec![("gamma", 3), ("alpha", 1), ("beta", 2)]
    );

    let set_ref = Adapter::borrow(&SET);
    assert_eq!(Len::len(&set_ref), 3);
    assert!(SetContains::contains(&set_ref, "alpha"));
    assert!(!SetContains::contains(&set_ref, "delta"));
    assert_eq!(SetGet::get(&set_ref, "gamma"), Some(&"gamma"));
    assert_eq!(SetGet::get(&set_ref, "delta"), None);
    let mut set_ref_elems: Vec<&str> = Elements::elements(&set_ref).copied().collect();
    set_ref_elems.sort_unstable();
    assert_eq!(set_ref_elems, vec!["alpha", "beta", "gamma"]);

    let ord_set_ref = Adapter::borrow(&ORD_SET);
    assert_eq!(Len::len(&ord_set_ref), 3);
    assert!(SetContains::contains(&ord_set_ref, "beta"));
    assert_eq!(SetGet::get(&ord_set_ref, "beta"), Some(&"beta"));
    assert_eq!(
        Elements::elements(&ord_set_ref)
            .copied()
            .collect::<Vec<_>>(),
        vec!["gamma", "alpha", "beta"]
    );

    // Owned Adapter + FreezeWith<Retain> + Frozen::into_inner.
    let owned_map = PhfMap::new(phf::phf_map! { "k1" => 10_u32, "k2" => 20 }).freeze_with(Retain);
    assert_eq!(Len::len(&owned_map), 2);
    assert_eq!(
        LookupRef::get_key_value(&owned_map, "k1"),
        Some((&"k1", &10))
    );
    assert_eq!(Entries::entries(&owned_map).count(), 2);
    assert_eq!(Len::len(&owned_map.into_inner()), 2);

    let owned_ord_map = PhfOrderedMap::new(phf::phf_ordered_map! { "k2" => 20_u32, "k1" => 10 })
        .freeze_with(Retain);
    assert_eq!(
        IndexedEntries::get_index(&owned_ord_map, 0),
        Some((&"k2", &20))
    );
    assert_eq!(IndexOf::get_index_of(&owned_ord_map, "k1"), Some(1));
    assert_eq!(Len::len(&owned_ord_map.into_inner()), 2);

    let owned_set = PhfSet::new(phf::phf_set! { "a", "b" }).freeze_with(Retain);
    assert_eq!(SetGet::get(&owned_set, "a"), Some(&"a"));
    assert_eq!(Elements::elements(&owned_set).count(), 2);
    assert_eq!(Len::len(&owned_set.into_inner()), 2);

    let owned_ord_set = PhfOrderedSet::new(phf::phf_ordered_set! { "b", "a" }).freeze_with(Retain);
    assert_eq!(SetGet::get(&owned_ord_set, "b"), Some(&"b"));
    assert_eq!(
        Elements::elements(&owned_ord_set)
            .copied()
            .collect::<Vec<_>>(),
        vec!["b", "a"]
    );
    assert_eq!(Len::len(&owned_ord_set.into_inner()), 2);
}

// ============================================================================
// Hashbrown (`hashbrown-0_17`) & IndexMap (`indexmap-2`) adapter contracts
// ============================================================================

#[cfg(feature = "hashbrown-0_17")]
#[test]
fn hashbrown_map_and_set_adapter_ref_and_shrink_contracts() {
    use frost_adapters::backend::hashbrown::{HashMap, HashSet};
    use frost_adapters::read::{Elements, Entries, Len, LookupRef, SetContains, SetGet};
    use frost_adapters::write::{MapInsert, MapRemove, SetInsert, SetRemove};
    use frost_adapters::{FreezeWith, HashbrownMap, HashbrownSet, Retain, Shrink};
    use frost_test_support::contracts::DeterministicBuildHasher;
    use frost_test_support::{assert_frost_read, assert_frost_reclaim};

    let fixtures: Vec<(&str, Vec<(String, usize)>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![("a".into(), 1)]),
        (
            "n17",
            (0..17).map(|i| (format!("k{i:02}"), i * 3)).collect(),
        ),
    ];

    assert_frost_read!(
        scope: ContractScope::new("hashbrown_map", "hashbrown-0_17"),
        fixtures: &fixtures,
        build: |xs| {
            let mut m = HashbrownMap::new(HashMap::with_hasher(DeterministicBuildHasher::new(1)));
            for (k, v) in xs {
                let _ = MapInsert::insert(&mut m, k.clone(), *v);
            }
            m
        },
        oracle: Clone::clone,
        len: |m| m.inner().len(),
        trait_len: <HashbrownMap<String, usize, DeterministicBuildHasher> as Len>::len,
        is_empty: |m| m.inner().is_empty(),
        trait_is_empty: <HashbrownMap<String, usize, DeterministicBuildHasher> as Len>::is_empty,
        observe: |m| {
            let borrowed = Adapter::borrow(m.inner());
            assert_eq!(Len::len(&borrowed), Len::len(m));
            for (k, v) in Entries::entries(&borrowed) {
                assert_eq!(LookupRef::get(&borrowed, k.as_str()), Some(v));
                assert_eq!(LookupRef::get_key_value(&borrowed, k.as_str()), Some((k, v)));
                assert_eq!(LookupRef::get(m, k.as_str()), Some(v));
            }
            assert_eq!(LookupRef::get(&borrowed, "absent"), None);
            Entries::entries(m).map(|(k, v)| (k.clone(), *v)).collect()
        },
        normalize: |mut v| {
            v.sort();
            v
        },
    );

    // MapRemove + FreezeWith<Shrink> + HashbrownSet Adapter & AdapterRef + Shrink.
    let mut map = HashbrownMap::new(HashMap::with_capacity_and_hasher(
        64,
        DeterministicBuildHasher::new(2),
    ));
    let _ = MapInsert::insert(&mut map, String::from("x"), 10_usize);
    let _ = MapInsert::insert(&mut map, String::from("y"), 20_usize);
    assert_eq!(
        MapRemove::remove_entry(&mut map, "x"),
        Some((String::from("x"), 10))
    );
    let shrunk_map = map.freeze_with(Shrink);
    assert_eq!(LookupRef::get(&shrunk_map, "y"), Some(&20));

    let mut set = HashbrownSet::new(HashSet::with_capacity_and_hasher(
        64,
        DeterministicBuildHasher::new(3),
    ));
    assert!(SetInsert::insert(&mut set, String::from("a")));
    assert!(!SetInsert::insert(&mut set, String::from("a")));
    assert!(SetInsert::insert(&mut set, String::from("b")));
    let set_ref = Adapter::borrow(set.inner());
    assert_eq!(Len::len(&set_ref), 2);
    assert!(SetContains::contains(&set_ref, "a"));
    assert_eq!(SetGet::get(&set_ref, "b"), Some(&String::from("b")));
    assert_eq!(Elements::elements(&set_ref).count(), 2);
    assert!(SetRemove::remove(&mut set, "a"));
    assert!(!SetRemove::remove(&mut set, "a"));
    let shrunk_set = set.freeze_with(Shrink);
    assert!(SetContains::contains(&shrunk_set, "b"));
    assert_eq!(SetGet::get(&shrunk_set, "b"), Some(&String::from("b")));

    assert_frost_reclaim!(
        scope: ContractScope::new("hashbrown_set", "hashbrown-0_17"),
        fresh: |tracker| {
            let mut s = HashSet::with_hasher(DeterministicBuildHasher::new(4));
            for i in 0..4_usize {
                s.insert(tracker.track(i));
            }
            HashbrownSet::new(s)
        },
        seal: |s| s.freeze_with(Retain),
        reclaim: frost_adapters::Frozen::into_inner,
        observe_raw: |s| {
            let mut v: Vec<usize> = Elements::elements(s).map(|t| *t.value()).collect();
            v.sort_unstable();
            v
        },
        observe_sealed: |f| {
            let mut v: Vec<usize> = Elements::elements(f).map(|t| *t.value()).collect();
            v.sort_unstable();
            v
        },
        identity_raw: |_| None,
        identity_sealed: |_| None,
        expected_drops: 4,
    );
}

#[cfg(feature = "indexmap-2")]
#[test]
fn indexmap_and_indexset_adapter_ref_and_shrink_contracts() {
    use frost_adapters::backend::indexmap::{IndexMap, IndexSet};
    use frost_adapters::read::{
        Elements, Entries, IndexOf, IndexedEntries, Len, LookupRef, SetContains, SetGet,
    };
    use frost_adapters::write::{MapInsert, SetInsert};
    use frost_adapters::{
        FreezeWith, IndexMapAdapter, IndexSetAdapter, IndexSetFrozenExt, Retain, Shrink,
    };
    use frost_test_support::assert_frost_read;
    use frost_test_support::contracts::DeterministicBuildHasher;

    let fixtures: Vec<(&str, Vec<(String, usize)>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![("z".into(), 9)]),
        (
            "ordered_insertion",
            vec![("c".into(), 3), ("a".into(), 1), ("b".into(), 2)],
        ),
    ];

    assert_frost_read!(
        scope: ContractScope::new("indexmap", "indexmap-2"),
        fixtures: &fixtures,
        build: |xs| {
            let mut m = IndexMapAdapter::new(IndexMap::with_hasher(DeterministicBuildHasher::new(5)));
            for (k, v) in xs {
                let _ = MapInsert::insert(&mut m, k.clone(), *v);
            }
            m
        },
        oracle: Clone::clone,
        len: |m| m.inner().len(),
        trait_len: <IndexMapAdapter<String, usize, DeterministicBuildHasher> as Len>::len,
        is_empty: |m| m.inner().is_empty(),
        trait_is_empty: <IndexMapAdapter<String, usize, DeterministicBuildHasher> as Len>::is_empty,
        observe: |m| {
            let borrowed = Adapter::borrow(m.inner());
            assert_eq!(Len::len(&borrowed), Len::len(m));
            for (idx, (k, v)) in Entries::entries(&borrowed).enumerate() {
                assert_eq!(LookupRef::get_key_value(&borrowed, k.as_str()), Some((k, v)));
                assert_eq!(IndexedEntries::get_index(&borrowed, idx), Some((k, v)));
                assert_eq!(IndexOf::get_index_of(&borrowed, k.as_str()), Some(idx));
            }
            assert_eq!(IndexedEntries::get_index(&borrowed, Len::len(&borrowed)), None);
            Entries::entries(m).map(|(k, v)| (k.clone(), *v)).collect()
        },
        normalize: |v| v,
    );

    let mut m = IndexMapAdapter::new(IndexMap::with_capacity_and_hasher(
        32,
        DeterministicBuildHasher::new(6),
    ));
    let _ = MapInsert::insert(&mut m, String::from("first"), 1_usize);
    let frozen_m = m.freeze_with(Shrink);
    assert_eq!(
        IndexedEntries::get_index(&frozen_m, 0),
        Some((&String::from("first"), &1))
    );

    let mut s = IndexSetAdapter::new(IndexSet::with_capacity_and_hasher(
        32,
        DeterministicBuildHasher::new(7),
    ));
    assert!(SetInsert::insert(&mut s, String::from("p")));
    assert!(!SetInsert::insert(&mut s, String::from("p")));
    assert!(SetInsert::insert(&mut s, String::from("q")));
    let s_ref = Adapter::borrow(s.inner());
    assert_eq!(Len::len(&s_ref), 2);
    assert!(SetContains::contains(&s_ref, "p"));
    assert_eq!(SetGet::get(&s_ref, "q"), Some(&String::from("q")));
    assert_eq!(
        Elements::elements(&s_ref).cloned().collect::<Vec<_>>(),
        vec![String::from("p"), String::from("q")]
    );
    let frozen_s = s.freeze_with(Shrink);
    assert_eq!(frozen_s.get_index(0), Some(&String::from("p")));
    assert_eq!(frozen_s.get_index(1), Some(&String::from("q")));
    assert_eq!(frozen_s.get_index(2), None);
    let reclaimed = frozen_s.into_inner().freeze_with(Retain);
    assert_eq!(Len::len(&reclaimed), 2);
}

// ============================================================================
// ArrayVec (`arrayvec-0_7`) & SmallVec (`smallvec-1`) adapter contracts
// ============================================================================

#[cfg(feature = "arrayvec-0_7")]
#[test]
fn arrayvec_and_arraystring_adapter_ref_exact_len_and_overflow_contracts() {
    use frost_adapters::backend::arrayvec::{ArrayString, ArrayVec};
    use frost_adapters::read::{ContiguousSlice, Elements, Len};
    use frost_adapters::write::TryPush;
    use frost_adapters::{
        ArrayStringAdapter, ArrayVecAdapter, ArrayVecFrozenExt, ExactLen, FreezeWith, Retain,
        TryFreezeWith,
    };
    use frost_test_support::{assert_frost_reclaim, assert_frost_rejected};

    let mut av = ArrayVecAdapter::new(ArrayVec::<u32, 3>::new());
    for i in [10_u32, 20, 30] {
        TryPush::try_push(&mut av, i).expect("within capacity");
    }
    let overflow = TryPush::try_push(&mut av, 40).expect_err("capacity 3 full");
    assert_eq!(overflow.value, 40);

    let av_ref = Adapter::borrow(av.inner());
    assert_eq!(Len::len(&av_ref), 3);
    assert_eq!(ContiguousSlice::as_slice(&av_ref), &[10, 20, 30]);
    assert_eq!(
        Elements::elements(&av_ref).copied().collect::<Vec<_>>(),
        vec![10, 20, 30]
    );
    assert_eq!(ContiguousSlice::as_slice(&av), &[10, 20, 30]);

    let frozen_av = av.freeze_with(Retain);
    assert_eq!(frozen_av.capacity(), 3);
    assert_eq!(&*frozen_av, &[10, 20, 30]);

    // ArrayStringAdapter + AdapterRef + ArrayVecFrozenExt::capacity.
    let mut astr = ArrayString::<8>::new();
    astr.push_str("frost");
    let astr_ref = Adapter::borrow(&astr);
    assert_eq!(Len::len(&astr_ref), 5);
    let astr_adp = ArrayStringAdapter::new(astr);
    assert_eq!(Len::len(&astr_adp), 5);
    let frozen_astr = astr_adp.freeze_with(Retain);
    assert_eq!(frozen_astr.capacity(), 8);
    assert_eq!(Len::len(&frozen_astr), 5);

    // Move-only ExactLen rejection + retry recovery.
    assert_frost_rejected!(
        scope: ContractScope::new("arrayvec_exact_len", "arrayvec-0_7"),
        step: "exact_len_mismatch",
        fresh: |tracker| {
            let mut v = ArrayVec::<_, 4>::new();
            v.push(tracker.track(1_usize));
            v.push(tracker.track(2_usize));
            (ArrayVecAdapter::new(v), vec![1, 2])
        },
        try_build: |v| v.try_freeze_with(ExactLen::<3>),
        split_error: |rej| {
            let (input, err) = rej.into_parts();
            (err, input)
        },
        expect_error: |err| {
            assert_eq!(err.expected, 3);
            assert_eq!(err.actual, 2);
        },
        identities: |v| Elements::elements(v).map(|t| *t.value()).collect(),
        retry: |recovered, _tracker| {
            let frozen = recovered
                .try_freeze_with(ExactLen::<2>)
                .expect("ExactLen<2> succeeds on recovered input");
            assert_eq!(frozen.len(), 2);
        },
    );

    assert_frost_reclaim!(
        scope: ContractScope::new("arrayvec_reclaim", "arrayvec-0_7"),
        fresh: |tracker| {
            let mut v = ArrayVec::<_, 4>::new();
            for i in 0..3_usize {
                v.push(tracker.track(i));
            }
            ArrayVecAdapter::new(v)
        },
        seal: |v| v.freeze_with(Retain),
        reclaim: frost_adapters::Frozen::into_inner,
        observe_raw: |v| Elements::elements(v).map(|t| *t.value()).collect::<Vec<_>>(),
        observe_sealed: |f| Elements::elements(f).map(|t| *t.value()).collect::<Vec<_>>(),
        identity_raw: |_| None,
        identity_sealed: |_| None,
        expected_drops: 3,
    );
}

#[cfg(feature = "smallvec-1")]
#[test]
fn smallvec_adapter_ref_spill_thresholds_and_shrink_contracts() {
    use frost_adapters::backend::smallvec::SmallVec;
    use frost_adapters::read::{ContiguousSlice, Elements, Len};
    use frost_adapters::write::{Push, TryPush};
    use frost_adapters::{FreezeWith, Retain, Shrink, SmallVecAdapter, SmallVecFrozenExt};

    // Exercise inline crossover thresholds N-1 (3), N (4), N+1 (5).
    for (n, expect_spilled) in [(0_usize, false), (3, false), (4, false), (5, true)] {
        let mut sv = SmallVecAdapter::new(SmallVec::<[u32; 4]>::new());
        for i in 0..n {
            let val = u32::try_from(i).expect("small index");
            if i % 2 == 0 {
                Push::push(&mut sv, val);
            } else {
                TryPush::try_push(&mut sv, val).expect("try_push succeeds");
            }
        }
        let sv_ref = Adapter::borrow(sv.inner());
        assert_eq!(Len::len(&sv_ref), n);
        assert_eq!(
            ContiguousSlice::as_slice(&sv_ref),
            ContiguousSlice::as_slice(&sv)
        );
        assert_eq!(
            Elements::elements(&sv_ref).copied().collect::<Vec<_>>(),
            Elements::elements(&sv).copied().collect::<Vec<_>>()
        );

        let frozen = sv.freeze_with(Retain);
        assert_eq!(frozen.spilled(), expect_spilled);
        assert!(frozen.capacity() >= n);
        let mut reclaimed = frozen.into_inner();
        reclaimed.inner_mut().reserve(32);
        let shrunk = reclaimed.freeze_with(Shrink);
        assert_eq!(Len::len(&shrunk), n);
        if !expect_spilled {
            assert!(!shrunk.spilled());
        }
    }
}

// ============================================================================
// FST (`fst-0_4`) & SlotMap (`slotmap-1`) adapter contracts
// ============================================================================

#[cfg(feature = "fst-0_4")]
#[test]
fn fst_map_and_set_adapter_and_ref_contracts() {
    use frost_adapters::backend::fst::{self, Streamer};
    use frost_adapters::read::{Len, LookupValue, SetContains};
    use frost_adapters::{FreezeWith, FstFrozenExt, FstMap, FstSet, Retain};

    let entries: Vec<(&[u8], u64)> = vec![(b"", 0), (b"a", 1), (b"a\0", 2), (b"a\xff", 3)];
    let raw_map = fst::Map::from_iter(entries.iter().copied()).expect("build fst map");
    let raw_set = fst::Set::from_iter(entries.iter().map(|(k, _)| *k)).expect("build fst set");

    let map_ref = Adapter::borrow(&raw_map);
    let set_ref = Adapter::borrow(&raw_set);
    assert_eq!(Len::len(&map_ref), 4);
    assert_eq!(Len::len(&set_ref), 4);
    for &(k, v) in &entries {
        assert_eq!(LookupValue::get_value(&map_ref, k), Some(v));
        assert!(SetContains::contains(&set_ref, k));
    }
    assert_eq!(LookupValue::get_value(&map_ref, b"absent"), None);
    assert!(!SetContains::contains(&set_ref, b"absent"));

    let frozen_map = FstMap::new(raw_map).freeze_with(Retain);
    let frozen_set = FstSet::new(raw_set).freeze_with(Retain);
    assert_eq!(Len::len(&frozen_map), 4);
    assert_eq!(Len::len(&frozen_set), 4);

    let mut m_stream = frozen_map.stream();
    let mut s_stream = frozen_set.stream();
    for &(k, v) in &entries {
        assert_eq!(m_stream.next(), Some((k, v)));
        assert_eq!(s_stream.next(), Some(k));
    }
    assert_eq!(m_stream.next(), None);
    assert_eq!(s_stream.next(), None);
}

#[cfg(feature = "slotmap-1")]
#[test]
fn slotmap_dense_and_secondary_adapter_and_ref_contracts() {
    use frost_adapters::backend::slotmap::{DefaultKey, DenseSlotMap, SecondaryMap, SlotMap};
    use frost_adapters::read::{Len, ValueRef};
    use frost_adapters::{
        DenseSlotMapAdapter, FreezeWith, Retain, SecondaryMapAdapter, SlotMapAdapter,
        SlotMapFrozenExt,
    };

    let mut primary: SlotMap<DefaultKey, u32> = SlotMap::new();
    let k1 = primary.insert(10);
    let k2 = primary.insert(20);
    let k_removed = primary.insert(30);
    let mut secondary: SecondaryMap<DefaultKey, &str> = SecondaryMap::new();
    secondary.insert(k1, "one");
    secondary.insert(k_removed, "kept_in_secondary");
    primary.remove(k_removed);

    let mut dense: DenseSlotMap<DefaultKey, u32> = DenseSlotMap::new();
    let dk1 = dense.insert(100);
    let dk2 = dense.insert(200);

    // AdapterRef paths for all 3 slotmap flavors.
    let p_ref = Adapter::borrow(&primary);
    let d_ref = Adapter::borrow(&dense);
    let s_ref = Adapter::borrow(&secondary);
    assert_eq!(
        (Len::len(&p_ref), Len::len(&d_ref), Len::len(&s_ref)),
        (2, 2, 2)
    );
    assert_eq!(ValueRef::get_ref(&p_ref, &k1), Some(&10));
    assert_eq!(ValueRef::get_ref(&p_ref, &k_removed), None);
    assert_eq!(ValueRef::get_ref(&d_ref, &dk2), Some(&200));
    assert_eq!(
        ValueRef::get_ref(&s_ref, &k_removed),
        Some(&"kept_in_secondary")
    );

    // Owned Adapter + FreezeWith<Retain> + SlotMapFrozenExt.
    let frozen_p = SlotMapAdapter::new(primary).freeze_with(Retain);
    let frozen_d = DenseSlotMapAdapter::new(dense).freeze_with(Retain);
    let frozen_s = SecondaryMapAdapter::new(secondary).freeze_with(Retain);

    assert_eq!(frozen_p.get(k2), Some(&20));
    assert!(frozen_p.contains_key(k1));
    assert!(!frozen_p.contains_key(k_removed));
    assert_eq!(frozen_p.iter().count(), 2);

    assert_eq!(frozen_d.get(dk1), Some(&100));
    assert!(frozen_d.contains_key(dk2));
    assert_eq!(frozen_d.iter().count(), 2);

    assert_eq!(frozen_s.get(k_removed), Some(&"kept_in_secondary"));
    assert!(frozen_s.contains_key(k1));
    assert_eq!(frozen_s.iter().count(), 2);
}

// ============================================================================
// Bitmap (`fixedbitset-0_5` & `roaring-0_12`) set-algebra & iterator contracts
// ============================================================================

#[cfg(feature = "fixedbitset-0_5")]
#[test]
fn fixedbitset_set_laws_adapter_ref_and_iterator_contracts() {
    use frost_adapters::backend::fixedbitset::FixedBitSet;
    use frost_adapters::read::{Cardinality, SetContains, ValueElements};
    use frost_adapters::{FixedBitSetAdapter, FixedBitSetOps, FreezeWith, Frozen, Retain};
    use frost_test_support::assert_frost_set_laws;

    let build_fbs = |xs: &[u64]| -> Frozen<FixedBitSetAdapter> {
        let cap = xs
            .iter()
            .copied()
            .max()
            .map_or(0, |m| usize::try_from(m).expect("small bit") + 5);
        let mut bs = FixedBitSet::with_capacity(cap);
        for &x in xs {
            bs.insert(usize::try_from(x).expect("small bit"));
        }
        FixedBitSetAdapter::new(bs).freeze_with(Retain)
    };

    assert_frost_set_laws!(
        scope: ContractScope::new("fixedbitset", "fixedbitset-0_5"),
        universe: &[0, 1, 2, 3],
        build: build_fbs,
        project: |s: &Frozen<FixedBitSetAdapter>| s.ones().map(|i| i as u64).collect(),
        union: FixedBitSetOps::union,
        intersection: FixedBitSetOps::intersection,
        difference: FixedBitSetOps::difference,
        symmetric_difference: FixedBitSetOps::symmetric_difference,
        union_count: FixedBitSetOps::union_len,
        intersection_count: FixedBitSetOps::intersection_len,
        difference_count: FixedBitSetOps::difference_len,
        symmetric_difference_count: FixedBitSetOps::symmetric_difference_len,
        is_subset: FixedBitSetOps::is_subset,
        is_superset: FixedBitSetOps::is_superset,
        is_disjoint: FixedBitSetOps::is_disjoint,
    );

    // Dirty padding beyond universe_len + AdapterRef + FixedBitSetValues iter/debug/clone.
    let raw = FixedBitSet::with_capacity_and_blocks(5, [usize::MAX]);
    let raw_ref = Adapter::borrow(&raw);
    assert_eq!(Cardinality::cardinality(&raw_ref), 5);
    assert!(SetContains::contains(&raw_ref, &4));
    assert!(!SetContains::contains(&raw_ref, &5));
    let expected = [0_usize, 1, 2, 3, 4];

    assert_frost_iter!(
        scope: ContractScope::new("fixedbitset_values", "fixedbitset-0_5"),
        step: "dirty_padding_masked",
        model: &expected,
        make_iter: || ValueElements::values(&raw_ref),
        flags: [back, fused],
    );

    let vals_iter = ValueElements::values(&raw_ref);
    assert_frost_value!(
        scope: ContractScope::new("fixedbitset_values", "fixedbitset-0_5"),
        empty: None,
        nonempty: &vals_iter,
        check_debug: |_is_empty, compact, pretty| {
            assert!(compact.contains("FixedBitSetValues"));
            assert!(pretty.contains("universe_len"));
        },
        flags: [debug],
    );
    let cloned_iter = vals_iter.clone();
    assert_eq!(cloned_iter.collect::<Vec<_>>(), expected);

    // Multi-word (> 2 * WORD_BITS) operations with unequal universes.
    let mut big_a = FixedBitSet::with_capacity(200);
    let mut big_b = FixedBitSet::with_capacity(135);
    for bit in [0, 63, 64, 127, 128, 199] {
        big_a.insert(bit);
    }
    for bit in [0, 64, 128, 134] {
        big_b.insert(bit);
    }
    let fa = FixedBitSetAdapter::new(big_a).freeze_with(Retain);
    let fb = FixedBitSetAdapter::new(big_b).freeze_with(Retain);
    assert_eq!(
        fa.union(&fb).ones().collect::<Vec<_>>(),
        vec![0, 63, 64, 127, 128, 134, 199]
    );
    assert_eq!(fa.union_len(&fb), 7);
    assert_eq!(fa.intersection_len(&fb), 3);
    assert_eq!(fa.difference_len(&fb), 3);
    assert_eq!(fb.difference_len(&fa), 1);
    assert_eq!(fa.symmetric_difference_len(&fb), 4);
    assert!(!fa.is_subset(&fb));
    assert!(!fa.is_superset(&fb));
    assert!(!fa.is_disjoint(&fb));
}

#[cfg(feature = "roaring-0_12")]
#[test]
fn roaring_bitmap_and_treemap_set_laws_and_adapter_ref_contracts() {
    use frost_adapters::backend::roaring::{RoaringBitmap, RoaringTreemap};
    use frost_adapters::read::{Cardinality, SetContains, ValueElements};
    use frost_adapters::write::{SetInsert, SetRemove};
    use frost_adapters::{
        FreezeWith, Frozen, Retain, RoaringBitmapAdapter, RoaringSetOps, RoaringTreemapAdapter,
    };
    use frost_test_support::assert_frost_set_laws;

    assert_frost_set_laws!(
        scope: ContractScope::new("roaring_bitmap", "roaring-0_12"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| -> Frozen<RoaringBitmapAdapter> {
            let mut bm = RoaringBitmapAdapter::new(RoaringBitmap::new());
            for &x in xs {
                let _ = SetInsert::insert(&mut bm, u32::try_from(x).expect("u32"));
            }
            bm.freeze_with(Retain)
        },
        project: |s: &Frozen<RoaringBitmapAdapter>| ValueElements::values(s).map(u64::from).collect(),
        union: RoaringSetOps::union,
        intersection: RoaringSetOps::intersection,
        difference: RoaringSetOps::difference,
        symmetric_difference: RoaringSetOps::symmetric_difference,
        union_count: |a: &Frozen<RoaringBitmapAdapter>, b: &Frozen<RoaringBitmapAdapter>| {
            usize::try_from(a.union_len(b)).expect("small count")
        },
        intersection_count: |a: &Frozen<RoaringBitmapAdapter>, b: &Frozen<RoaringBitmapAdapter>| {
            usize::try_from(a.intersection_len(b)).expect("small count")
        },
        difference_count: |a: &Frozen<RoaringBitmapAdapter>, b: &Frozen<RoaringBitmapAdapter>| {
            usize::try_from(a.difference_len(b)).expect("small count")
        },
        symmetric_difference_count: |a: &Frozen<RoaringBitmapAdapter>,
                                     b: &Frozen<RoaringBitmapAdapter>| {
            usize::try_from(a.symmetric_difference_len(b)).expect("small count")
        },
        is_subset: RoaringSetOps::is_subset,
        is_superset: RoaringSetOps::is_superset,
        is_disjoint: RoaringSetOps::is_disjoint,
    );

    assert_frost_set_laws!(
        scope: ContractScope::new("roaring_treemap", "roaring-0_12"),
        universe: &[0, 1, 2, 3],
        build: |xs: &[u64]| -> Frozen<RoaringTreemapAdapter> {
            let mut tm = RoaringTreemapAdapter::new(RoaringTreemap::new());
            for &x in xs {
                let _ = SetInsert::insert(&mut tm, x);
            }
            tm.freeze_with(Retain)
        },
        project: |s: &Frozen<RoaringTreemapAdapter>| ValueElements::values(s).collect(),
        union: RoaringSetOps::union,
        intersection: RoaringSetOps::intersection,
        difference: RoaringSetOps::difference,
        symmetric_difference: RoaringSetOps::symmetric_difference,
        union_count: |a: &Frozen<RoaringTreemapAdapter>, b: &Frozen<RoaringTreemapAdapter>| {
            usize::try_from(a.union_len(b)).expect("small count")
        },
        intersection_count: |a: &Frozen<RoaringTreemapAdapter>,
                             b: &Frozen<RoaringTreemapAdapter>| {
            usize::try_from(a.intersection_len(b)).expect("small count")
        },
        difference_count: |a: &Frozen<RoaringTreemapAdapter>,
                           b: &Frozen<RoaringTreemapAdapter>| {
            usize::try_from(a.difference_len(b)).expect("small count")
        },
        symmetric_difference_count: |a: &Frozen<RoaringTreemapAdapter>,
                                     b: &Frozen<RoaringTreemapAdapter>| {
            usize::try_from(a.symmetric_difference_len(b)).expect("small count")
        },
        is_subset: RoaringSetOps::is_subset,
        is_superset: RoaringSetOps::is_superset,
        is_disjoint: RoaringSetOps::is_disjoint,
    );

    // AdapterRef + SetRemove for both RoaringBitmap and RoaringTreemap.
    let mut bm = RoaringBitmapAdapter::new(RoaringBitmap::new());
    assert!(SetInsert::insert(&mut bm, 42));
    let bm_ref = Adapter::borrow(bm.inner());
    assert_eq!(Cardinality::cardinality(&bm_ref), 1);
    assert!(SetContains::contains(&bm_ref, &42));
    assert_eq!(ValueElements::values(&bm_ref).collect::<Vec<_>>(), vec![42]);
    assert!(SetRemove::remove(&mut bm, &42));
    assert!(!SetRemove::remove(&mut bm, &42));

    let mut tm = RoaringTreemapAdapter::new(RoaringTreemap::new());
    assert!(SetInsert::insert(&mut tm, u64::from(u32::MAX) + 7));
    let tm_ref = Adapter::borrow(tm.inner());
    assert_eq!(Cardinality::cardinality(&tm_ref), 1);
    assert!(SetContains::contains(&tm_ref, &(u64::from(u32::MAX) + 7)));
    assert_eq!(
        ValueElements::values(&tm_ref).collect::<Vec<_>>(),
        vec![u64::from(u32::MAX) + 7]
    );
    assert!(SetRemove::remove(&mut tm, &(u64::from(u32::MAX) + 7)));
}
