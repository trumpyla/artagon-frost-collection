//! `schemars` 1.x (feature `schemars-1`) for [`Frozen<B>`].

use alloc::borrow::Cow;

use ::schemars::{JsonSchema, Schema, SchemaGenerator};

use crate::{Eligible, Frozen};

impl<B: Eligible + JsonSchema> JsonSchema for Frozen<B> {
    fn inline_schema() -> bool {
        <B as JsonSchema>::inline_schema()
    }
    fn schema_name() -> Cow<'static, str> {
        <B as JsonSchema>::schema_name()
    }
    fn schema_id() -> Cow<'static, str> {
        <B as JsonSchema>::schema_id()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        <B as JsonSchema>::json_schema(generator)
    }
}
