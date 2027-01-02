use crate::codegen::conversions::containers::holds_wide_map;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ApiSurface, PrimitiveType, TypeRef};
use ahash::AHashSet;
use std::borrow::Cow;

/// TypeMapper for ext-php-rs bindings.
/// PHP integers are signed, so U64/Usize/Isize map to i64.
/// JSON is handled as String.
/// Enum named types map to String (ext-php-rs does not support Rust enums as PHP
/// types; they are represented as string constants instead).
pub struct PhpMapper {
    /// Names of unit-variant enum types. These are mapped to `String`.
    pub enum_names: AHashSet<String>,
    /// Names of tagged data enums (struct-variant). These are mapped to their own
    /// flat PHP class (same name) instead of `String`.
    pub data_enum_names: AHashSet<String>,
    /// Names of untagged data enums (`#[serde(untagged)]` with at least one
    /// data variant — e.g. `Single(String) | Multiple(Vec<String>)`).  These
    /// cannot be lowered to `String` (the wire shape may be a string OR an
    /// array OR an object) so they are mapped to `serde_json::Value` in the
    /// PHP binding struct, with conversion to the typed core enum done in
    /// `From<BindingT> for CoreT` via `serde_json::from_value`.
    pub untagged_data_enum_names: AHashSet<String>,
    /// Names of externally-tagged data enums (within enum_names). These have
    /// at least one variant with fields, requiring serde_json serialization on return.
    pub json_string_enum_names: AHashSet<String>,
    /// Enums a function returning one directly formats with `Debug`: all but plain unit enums and
    /// data enums with serde, whose serde wire value needs no `Debug`.
    pub debug_enum_names: AHashSet<String>,
    /// Types whose conversion from the core can reject a value; see [`range_checked_types`].
    pub checked_return_names: AHashSet<String>,
}

/// The structs and data enums that hold, directly or through another, a map of wide integers. Their
/// `From<core>` impl range-checks each one and panics outside `i64`.
pub(crate) fn range_checked_types(api: &ApiSurface) -> AHashSet<String> {
    let fields: Vec<(&str, Vec<&TypeRef>)> = api
        .types
        .iter()
        .map(|typ| (typ.name.as_str(), typ.fields.iter().map(|field| &field.ty).collect()))
        .chain(api.enums.iter().map(|enum_def| {
            let fields = enum_def.variants.iter().flat_map(|variant| &variant.fields);
            (enum_def.name.as_str(), fields.map(|field| &field.ty).collect())
        }))
        .collect();
    let mut checked = AHashSet::new();
    loop {
        let before = checked.len();
        for (name, types) in &fields {
            if types.iter().any(|ty| holds_wide_map(ty) || names_any(ty, &checked)) {
                checked.insert((*name).to_string());
            }
        }
        if checked.len() == before {
            return checked;
        }
    }
}

fn names_any(ty: &TypeRef, names: &AHashSet<String>) -> bool {
    match ty {
        TypeRef::Named(name) => names.contains(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) | TypeRef::Map(_, inner) => names_any(inner, names),
        _ => false,
    }
}

impl PhpMapper {
    /// Whether converting a returned value of type `ty` can reject it, so the method must be guarded.
    pub(crate) fn returns_checked(&self, ty: &TypeRef) -> bool {
        names_any(ty, &self.checked_return_names)
    }

    /// The Rust type a function or method returns. `serde_json::Value`, which an untagged enum
    /// also maps to, has no `IntoZval`, so those cross as their JSON text.
    pub(crate) fn return_type(&self, ty: &TypeRef) -> String {
        match ty {
            TypeRef::Json => "String".to_string(),
            TypeRef::Map(key, value) if matches!(value.as_ref(), TypeRef::Json) => {
                self.map(&self.map_type(key), "String")
            }
            TypeRef::Named(name) if self.untagged_data_enum_names.contains(name) => "String".to_string(),
            TypeRef::Optional(inner) => format!("Option<{}>", self.return_type(inner)),
            TypeRef::Vec(inner) => format!("Vec<{}>", self.return_type(inner)),
            _ => self.map_type(ty),
        }
    }
}

impl TypeMapper for PhpMapper {
    fn primitive(&self, prim: &PrimitiveType) -> Cow<'static, str> {
        Cow::Borrowed(match prim {
            PrimitiveType::Bool => "bool",
            PrimitiveType::U8 => "u8",
            PrimitiveType::U16 => "u16",
            PrimitiveType::U32 => "u32",
            PrimitiveType::U64 => "i64",
            PrimitiveType::I8 => "i8",
            PrimitiveType::I16 => "i16",
            PrimitiveType::I32 => "i32",
            PrimitiveType::I64 => "i64",
            PrimitiveType::F32 => "f32",
            PrimitiveType::F64 => "f64",
            PrimitiveType::Usize => "i64",
            PrimitiveType::Isize => "i64",
        })
    }

    /// Map `serde_json::Value` to itself in the PHP binding.
    /// We previously lowered JSON to `String`, but `serde::Deserialize` on the binding
    /// struct then chokes on incoming JSON objects/arrays whose target field is `String`
    /// (e.g. a tool's `parameters` schema).  Keeping the field as `serde_json::Value`
    /// lets `from_json` accept any wire shape; PHP-side access goes through a
    /// JSON-string getter (see `gen_struct_methods_impl`).
    fn json(&self) -> Cow<'static, str> {
        Cow::Borrowed("serde_json::Value")
    }

    /// Map bytes type to Vec<u8> (PHP strings are binary-safe).
    /// ext-php-rs receives PHP binary strings and can work with them as Vec<u8>.
    /// From impls will convert core bytes::Bytes → binding Vec<u8> seamlessly.
    fn bytes(&self) -> Cow<'static, str> {
        Cow::Borrowed("Vec<u8>")
    }

    /// Map enum types to their PHP representation.
    /// - Unit-variant enums → `String` (paired with generated string constants).
    /// - Tagged data enums (struct variants) → their own flat PHP class name.
    /// - Struct (class) types pass through unchanged.
    fn named<'a>(&self, name: &'a str) -> Cow<'a, str> {
        if self.data_enum_names.contains(name) {
            Cow::Borrowed(name)
        } else if self.untagged_data_enum_names.contains(name) {
            Cow::Borrowed("serde_json::Value")
        } else if self.enum_names.contains(name) {
            Cow::Borrowed("String")
        } else {
            Cow::Borrowed(name)
        }
    }

    /// Duration maps to i64 in PHP (PHP integers are always signed).
    fn duration(&self) -> Cow<'static, str> {
        Cow::Borrowed("i64")
    }

    /// A PHP array key is an integer or a string, and ext-php-rs reads an integer one only as `i64`.
    fn map(&self, key: &str, value: &str) -> String {
        let key = match key {
            "u8" | "u16" | "u32" | "i8" | "i16" | "i32" => "i64",
            other => other,
        };
        format!("HashMap<{key}, {value}>")
    }

    fn error_wrapper(&self) -> &str {
        "PhpResult"
    }
}
