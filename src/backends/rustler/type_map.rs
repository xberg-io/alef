use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::TypeRef;
use std::borrow::Cow;

/// TypeMapper for Rustler/Elixir NIFs — default Rust types with String for Json and Map.
pub struct RustlerMapper;

impl RustlerMapper {
    /// Return type of a NIF generated from a core call: a fallible NIF returns `AlefNifError`,
    /// which Elixir receives as an exception struct for a typed core error.
    pub fn wrap_nif_return(&self, base: &str, has_error: bool) -> String {
        if has_error {
            format!("Result<{base}, AlefNifError>")
        } else {
            base.to_string()
        }
    }
}

impl TypeMapper for RustlerMapper {
    /// `Vec<u8>`'s Encoder is the generic sequence encoder, so a byte payload would reach Elixir
    /// as a list of integers. [`AlefBytes`] encodes as an Erlang binary and decodes from one
    /// (or from a legacy integer list). Non-byte `Vec<u8>` stays the numeric sequence it is.
    fn bytes(&self) -> Cow<'static, str> {
        Cow::Borrowed("AlefBytes")
    }

    fn json(&self) -> Cow<'static, str> {
        Cow::Borrowed("String")
    }

    fn error_wrapper(&self) -> &str {
        "Result"
    }

    /// Rustler wraps errors as `Result<T, String>`.
    fn wrap_return(&self, base: &str, has_error: bool) -> String {
        if has_error {
            format!("Result<{base}, String>")
        } else {
            base.to_string()
        }
    }

    fn map_type(&self, ty: &TypeRef) -> String {
        if let TypeRef::Map(_, _) = ty {}
        match ty {
            TypeRef::Primitive(p) => self.primitive(p).into_owned(),
            TypeRef::String | TypeRef::Char => self.string().into_owned(),
            TypeRef::Bytes => self.bytes().into_owned(),
            TypeRef::Path => self.path().into_owned(),
            TypeRef::Json => self.json().into_owned(),
            TypeRef::Unit => self.unit().into_owned(),
            TypeRef::Optional(inner) => self.optional(&self.map_type(inner)),
            TypeRef::Vec(inner) => self.vec(&self.map_type(inner)),
            TypeRef::Map(k, v) => self.map(&self.map_type(k), &self.map_type(v)),
            TypeRef::Named(name) => self.named(name).into_owned(),
            TypeRef::Duration => self.duration().into_owned(),
        }
    }
}
