//! Transparent optional framework trait forwarding for [`Adapter<T>`].

use crate::Adapter;

#[cfg(feature = "serde-1")]
mod serde_impl {
    use super::Adapter;
    use ::serde::{Deserialize, Deserializer, Serialize, Serializer};

    impl<T: Serialize> Serialize for Adapter<T> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            self.0.serialize(serializer)
        }
    }

    impl<'de, T: Deserialize<'de>> Deserialize<'de> for Adapter<T> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            T::deserialize(deserializer).map(Adapter)
        }
    }
}

#[cfg(feature = "borsh-1")]
mod borsh_impl {
    use super::Adapter;
    use ::borsh::io::{Read, Result, Write};
    use ::borsh::{BorshDeserialize, BorshSerialize};

    impl<T: BorshSerialize> BorshSerialize for Adapter<T> {
        fn serialize<W: Write>(&self, writer: &mut W) -> Result<()> {
            self.0.serialize(writer)
        }
    }

    impl<T: BorshDeserialize> BorshDeserialize for Adapter<T> {
        fn deserialize_reader<R: Read>(reader: &mut R) -> Result<Self> {
            T::deserialize_reader(reader).map(Adapter)
        }
    }
}

#[cfg(feature = "schemars-1")]
mod schemars_impl {
    use super::Adapter;
    use ::schemars::{JsonSchema, Schema, SchemaGenerator};
    use alloc::borrow::Cow;

    impl<T: JsonSchema> JsonSchema for Adapter<T> {
        fn inline_schema() -> bool {
            <T as JsonSchema>::inline_schema()
        }

        fn schema_name() -> Cow<'static, str> {
            <T as JsonSchema>::schema_name()
        }

        fn schema_id() -> Cow<'static, str> {
            <T as JsonSchema>::schema_id()
        }

        fn json_schema(generator: &mut SchemaGenerator) -> Schema {
            <T as JsonSchema>::json_schema(generator)
        }
    }
}

#[cfg(feature = "rayon-1")]
mod rayon_impl {
    use super::Adapter;
    use ::rayon::iter::{FromParallelIterator, IntoParallelIterator};

    impl<'a, T> IntoParallelIterator for &'a Adapter<T>
    where
        &'a T: IntoParallelIterator,
    {
        type Iter = <&'a T as IntoParallelIterator>::Iter;
        type Item = <&'a T as IntoParallelIterator>::Item;

        fn into_par_iter(self) -> Self::Iter {
            self.0.into_par_iter()
        }
    }

    impl<T: IntoParallelIterator> IntoParallelIterator for Adapter<T> {
        type Iter = T::Iter;
        type Item = T::Item;

        fn into_par_iter(self) -> Self::Iter {
            self.0.into_par_iter()
        }
    }

    impl<T, A> FromParallelIterator<A> for Adapter<T>
    where
        T: FromParallelIterator<A>,
        A: Send,
    {
        fn from_par_iter<I: IntoParallelIterator<Item = A>>(par_iter: I) -> Self {
            Self(T::from_par_iter(par_iter))
        }
    }
}

#[cfg(feature = "arbitrary-1")]
mod arbitrary_impl {
    use super::Adapter;
    use ::arbitrary::{Arbitrary, Result, Unstructured};

    impl<'a, T: Arbitrary<'a>> Arbitrary<'a> for Adapter<T> {
        fn arbitrary(u: &mut Unstructured<'a>) -> Result<Self> {
            T::arbitrary(u).map(Adapter)
        }

        fn arbitrary_take_rest(u: Unstructured<'a>) -> Result<Self> {
            T::arbitrary_take_rest(u).map(Adapter)
        }

        fn size_hint(depth: usize) -> (usize, Option<usize>) {
            T::size_hint(depth)
        }
    }
}
