use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ApiSurface, ParamDef, PrimitiveType, TypeRef};
use std::borrow::Cow;

/// TypeMapper for Magnus (Ruby) bindings — default Rust types with String for Json.
pub struct MagnusMapper;

/// Rust type a wrapper parameter accepts so a Ruby `String` decodes as a byte payload instead of
/// requiring an `Array` of integers. `Optional` is normally applied by `shared::function_params`
/// around the inner type; a `TypeRef::Optional` still reaching here is mapped explicitly.
pub fn param_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Bytes => "magnus::RString".to_string(),
        // magnus cannot decode `Vec<RString>` (a Ruby object on the Rust heap is not GC-visible),
        // so each element is copied out by the generated `AlefRubyBytes` newtype. ~keep
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes) => "Vec<AlefRubyBytes>".to_string(),
        TypeRef::Optional(inner) => format!("Option<{}>", param_type(inner)),
        _ => MagnusMapper.map_type(ty),
    }
}

/// True when some function or method parameter is a byte list (`Vec<Vec<u8>>`, optionally
/// wrapped in `Option`), i.e. when the generated crate must define the `AlefRubyBytes` newtype
/// [`param_type`] names.
pub fn api_has_byte_list_param(api: &ApiSurface) -> bool {
    fn is_byte_list(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Vec(inner) => matches!(inner.as_ref(), TypeRef::Bytes),
            TypeRef::Optional(inner) => is_byte_list(inner),
            _ => false,
        }
    }
    let function_params = api.functions.iter().flat_map(|f| f.params.iter());
    let method_params = api
        .types
        .iter()
        .flat_map(|t| t.methods.iter())
        .flat_map(|m| m.params.iter());
    function_params.chain(method_params).any(|p| is_byte_list(&p.ty))
}

/// A let-binding that converts the Ruby-facing byte parameter(s) back into the `Vec<u8>` shape the
/// core call expects. Shadowing the parameter keeps the existing shared call-argument builder
/// working: it already emits the bare parameter name for `TypeRef::Bytes`.
pub fn bytes_param_binding(name: &str, ty: &TypeRef, optional: bool) -> Option<String> {
    match ty {
        TypeRef::Bytes if optional => Some(format!(
            "let {name} = {name}.map(|value| unsafe {{ value.as_slice() }}.to_vec());"
        )),
        TypeRef::Bytes => Some(format!("let {name} = unsafe {{ {name}.as_slice() }}.to_vec();")),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes) => Some(if optional {
            format!(
                "let {name} = {name}.map(|items| items.into_iter().map(|value| value.0).collect::<Vec<Vec<u8>>>());"
            )
        } else {
            format!("let {name} = {name}.into_iter().map(|value| value.0).collect::<Vec<Vec<u8>>>();")
        }),
        TypeRef::Optional(inner) => bytes_param_binding(name, inner, true),
        _ => None,
    }
}

/// All byte-parameter conversions for a signature. A non-opaque method only converts the
/// mirrored receiver's fields and otherwise passes parameters straight through, so its `Bytes`
/// parameters need these bindings; the opaque path builds them in `build_method_preamble`.
pub fn bytes_params_preamble(params: &[ParamDef]) -> String {
    params
        .iter()
        .filter(|p| !p.sanitized)
        .filter_map(|p| bytes_param_binding(&p.name, &p.ty, p.optional))
        .map(|binding| format!("{binding} "))
        .collect()
}

impl TypeMapper for MagnusMapper {
    fn json(&self) -> Cow<'static, str> {
        Cow::Borrowed("String")
    }

    fn error_wrapper(&self) -> &str {
        "Result"
    }

    /// Magnus wraps errors as `Result<T, Error>`.
    fn wrap_return(&self, base: &str, has_error: bool) -> String {
        if has_error {
            format!("Result<{base}, Error>")
        } else {
            base.to_string()
        }
    }
}

/// Maps a TypeRef to the Ruby type a generated accessor actually hands back.
///
/// ~keep Differs from [`rbs_type`] on `Json` alone, and only because the two describe different
/// things: `rbs_type`'s `json_value` is the shape of the *parsed* document, while the binding
/// returns whatever [`MagnusMapper`] rendered, and `MagnusMapper::json` is `String` — the value
/// has already been serialized by the time Ruby sees it. Declaring `json_value` on an accessor
/// therefore tells steep that `page.extracted_data["key"]` type-checks, when at runtime it is a
/// `String` and raises. The substitution has to recurse, or `Array[json_value]` keeps the same
/// lie one level down. Every other case delegates, so the two stay in step by construction.
pub fn rbs_marshalled_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Json => "String".to_string(),
        TypeRef::Optional(inner) => format!("{}?", rbs_marshalled_type(inner)),
        TypeRef::Vec(inner) => format!("Array[{}]", rbs_marshalled_type(inner)),
        TypeRef::Map(key, value) => {
            format!("Hash[{}, {}]", rbs_marshalled_type(key), rbs_marshalled_type(value))
        }
        other => rbs_type(other),
    }
}

/// The Rust type a generated accessor or method return exposes for `ty`.
///
/// A byte payload must be a Ruby `String`, not `Vec<u8>` (magnus encodes a `Vec` as a Ruby
/// `Array` of integers). This differs from [`MagnusMapper::map_type`], which stays `Vec<u8>` for
/// the binding's own mirror-struct fields: those are serde-decoded from Ruby data and must keep
/// the numeric storage type.
pub fn exposed_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Bytes => "magnus::RString".to_string(),
        TypeRef::Optional(inner) if is_byte_payload(inner) => format!("Option<{}>", exposed_type(inner)),
        // `Vec<RString>` is not `IntoValue` in magnus (its elements would live on the Rust heap,
        // invisible to the GC), so a list of byte payloads is built as a Ruby `Array`. ~keep
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes) => "magnus::RArray".to_string(),
        _ => MagnusMapper.map_type(ty),
    }
}

fn is_byte_payload(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Bytes => true,
        TypeRef::Vec(inner) => matches!(inner.as_ref(), TypeRef::Bytes),
        TypeRef::Optional(inner) => is_byte_payload(inner),
        _ => false,
    }
}

/// Call prefix that turns a `&[u8]` argument into a `magnus::RString`; see [`bytes_to_ruby`].
const STR_FROM_SLICE: &str = "magnus::Ruby::str_from_slice(&unsafe { magnus::Ruby::get_unchecked() }, ";

/// Call prefix that collects an iterator of `RString`s into a Ruby `Array`; see [`exposed_type`].
const ARY_FROM_ITER: &str = "magnus::Ruby::ary_from_iter(&unsafe { magnus::Ruby::get_unchecked() }, ";

/// Convert a byte payload expression into the Ruby-facing representation of [`exposed_type`].
///
/// Emits `Ruby::str_from_slice` rather than `RString::from_slice`, which magnus 0.9 deprecates
/// and which fails a consumer's `clippy -D warnings`. Getters only run on a Ruby thread, so
/// `get_unchecked` holds the same invariant the rest of the generated crate relies on. The call
/// is spelled through the path (UFCS) because a getter body opens with this expression, and
/// `unsafe { .. }.method()` at statement start does not parse. ~keep
///
/// `borrowed` must be true when `expr` is a place expression (`self.field`) rather than an owned
/// value, or the generated iterator would move out of a borrow. `optional` mirrors the field's
/// optional flag for a `TypeRef::Bytes` (a `TypeRef::Optional` is handled recursively).
pub fn bytes_to_ruby(expr: &str, ty: &TypeRef, optional: bool, borrowed: bool) -> Option<String> {
    match ty {
        TypeRef::Bytes if optional => Some(if borrowed {
            format!("{expr}.as_ref().map(|value| {STR_FROM_SLICE}value))")
        } else {
            format!("{expr}.map(|value| {STR_FROM_SLICE}&value))")
        }),
        TypeRef::Bytes => Some(format!("{STR_FROM_SLICE}&{expr})")),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes) => Some(if optional {
            if borrowed {
                format!("{expr}.as_ref().map(|items| {ARY_FROM_ITER}items.iter().map(|value| {STR_FROM_SLICE}value))))")
            } else {
                format!("{expr}.map(|items| {ARY_FROM_ITER}items.into_iter().map(|value| {STR_FROM_SLICE}&value))))")
            }
        } else if borrowed {
            format!("{ARY_FROM_ITER}{expr}.iter().map(|value| {STR_FROM_SLICE}value)))")
        } else {
            format!("{ARY_FROM_ITER}{expr}.into_iter().map(|value| {STR_FROM_SLICE}&value)))")
        }),
        TypeRef::Optional(inner) => bytes_to_ruby(expr, inner, true, borrowed),
        _ => None,
    }
}

/// Maps a TypeRef to its Ruby representation for .rbs stubs.
pub fn rbs_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Primitive(prim) => match prim {
            PrimitiveType::Bool => "bool".to_string(),
            PrimitiveType::U8
            | PrimitiveType::U16
            | PrimitiveType::U32
            | PrimitiveType::U64
            | PrimitiveType::I8
            | PrimitiveType::I16
            | PrimitiveType::I32
            | PrimitiveType::I64
            | PrimitiveType::Usize
            | PrimitiveType::Isize => "Integer".to_string(),
            PrimitiveType::F32 | PrimitiveType::F64 => "Float".to_string(),
        },
        TypeRef::String | TypeRef::Char => "String".to_string(),
        TypeRef::Bytes => "String".to_string(),
        TypeRef::Optional(inner) => format!("{}?", rbs_type(inner)),
        TypeRef::Vec(inner) => format!("Array[{}]", rbs_type(inner)),
        TypeRef::Map(k, v) => {
            format!("Hash[{}, {}]", rbs_type(k), rbs_type(v))
        }
        TypeRef::Named(name) => name.clone(),
        TypeRef::Path => "String".to_string(),
        TypeRef::Json => "json_value".to_string(),
        TypeRef::Unit => "void".to_string(),
        TypeRef::Duration => "Integer".to_string(),
    }
}
