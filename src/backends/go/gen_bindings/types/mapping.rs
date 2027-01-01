use crate::backends::go::c_symbols;
use crate::backends::go::type_map::go_type;
use crate::codegen::naming::go_type_name;
use crate::core::ir::TypeRef;

pub(in crate::backends::go::gen_bindings) fn cgo_type_for_primitive(
    prim: &crate::core::ir::PrimitiveType,
) -> &'static str {
    use crate::core::ir::PrimitiveType;
    match prim {
        PrimitiveType::U8 => "C.uint8_t",
        PrimitiveType::U16 => "C.uint16_t",
        PrimitiveType::U32 => "C.uint32_t",
        PrimitiveType::U64 => "C.uint64_t",
        PrimitiveType::Usize => "C.size_t",
        PrimitiveType::I8 => "C.int8_t",
        PrimitiveType::I16 => "C.int16_t",
        PrimitiveType::I32 => "C.int32_t",
        PrimitiveType::I64 => "C.int64_t",
        PrimitiveType::Isize => "C.ptrdiff_t",
        PrimitiveType::F32 => "C.float",
        PrimitiveType::F64 => "C.double",
        PrimitiveType::Bool => "C.int32_t",
    }
}

/// Return the Go expression for the maximum value of a primitive type, used as a sentinel
/// to signal "None" to FFI functions that use max-value (floats: `NaN`) sentinels for optional
/// primitives.
pub(in crate::backends::go::gen_bindings) fn primitive_max_sentinel(
    prim: &crate::core::ir::PrimitiveType,
) -> &'static str {
    use crate::core::ir::PrimitiveType;
    match prim {
        PrimitiveType::U8 => "^uint8(0)",
        PrimitiveType::U16 => "^uint16(0)",
        PrimitiveType::U32 => "^uint32(0)",
        PrimitiveType::U64 => "^uint64(0)",
        PrimitiveType::Usize => "^uint(0)",
        PrimitiveType::I8 => "int8(127)",
        PrimitiveType::I16 => "int16(32767)",
        PrimitiveType::I32 => "int32(2147483647)",
        PrimitiveType::I64 => "int64(9223372036854775807)",
        PrimitiveType::Isize => "int(^uint(0) >> 1)",
        PrimitiveType::F32 => "float32(math.NaN())",
        PrimitiveType::F64 => "math.NaN()",
        PrimitiveType::Bool => "false",
    }
}

/// Get a type name suitable for a function suffix (e.g., unmarshalFoo).
pub(in crate::backends::go::gen_bindings) fn type_name(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Named(n) => n.clone(),
        TypeRef::String | TypeRef::Char => "String".to_string(),
        TypeRef::Bytes => "Bytes".to_string(),
        TypeRef::Optional(inner) => type_name(inner),
        TypeRef::Vec(inner) => format!("List{}", type_name(inner)),
        TypeRef::Map(_, v) => format!("Map{}", type_name(v)),
        TypeRef::Json => "JSON".to_string(),
        TypeRef::Path => "Path".to_string(),
        TypeRef::Unit => "Void".to_string(),
        TypeRef::Duration => "U64".to_string(),
        TypeRef::Primitive(p) => match p {
            crate::core::ir::PrimitiveType::Bool => "Bool".to_string(),
            crate::core::ir::PrimitiveType::U8 => "U8".to_string(),
            crate::core::ir::PrimitiveType::U16 => "U16".to_string(),
            crate::core::ir::PrimitiveType::U32 => "U32".to_string(),
            crate::core::ir::PrimitiveType::U64 => "U64".to_string(),
            crate::core::ir::PrimitiveType::I8 => "I8".to_string(),
            crate::core::ir::PrimitiveType::I16 => "I16".to_string(),
            crate::core::ir::PrimitiveType::I32 => "I32".to_string(),
            crate::core::ir::PrimitiveType::I64 => "I64".to_string(),
            crate::core::ir::PrimitiveType::F32 => "F32".to_string(),
            crate::core::ir::PrimitiveType::F64 => "F64".to_string(),
            crate::core::ir::PrimitiveType::Usize => "Usize".to_string(),
            crate::core::ir::PrimitiveType::Isize => "Isize".to_string(),
        },
    }
}

/// Generate a Go expression that converts a C return value (`ptr`) to the correct Go type.
///
/// For primitives like Bool, this produces inline conversion (e.g., `func() *bool { v := ptr != 0; return &v }()`).
/// For Named types (opaque handles), this uses `_to_json` to serialize then `json.Unmarshal` in Go.
/// For strings, this calls `C.GoString`.
/// The `ffi_prefix` is used to construct C type names for Named types.
pub(in crate::backends::go::gen_bindings) fn go_return_expr(
    ty: &TypeRef,
    var_name: &str,
    ffi_prefix: &str,
    opaque_names: &std::collections::HashSet<&str>,
    value_only_types: &std::collections::HashSet<String>,
) -> String {
    go_return_expr_inner(ty, var_name, ffi_prefix, opaque_names, value_only_types)
}

/// Go `return` operands for a response of type `ty` from an error-returning function.
///
/// Shapes decoded from JSON yield a closure returning `(value, error)` so a decode failure
/// reaches the caller instead of being flattened into `nil, nil`; every other shape is the plain
/// value expression followed by `, nil`.
///
/// ~keep A NULL pointer from a non-optional response is an error (the FFI call reported
/// success yet produced nothing). For `Option<T>` NULL is the legitimate `None`, so it stays
/// `nil, nil` there and only a malformed payload errors.
pub(in crate::backends::go::gen_bindings) fn go_return_values_with_error(
    ty: &TypeRef,
    var_name: &str,
    ffi_prefix: &str,
    opaque_names: &std::collections::HashSet<&str>,
    value_only_types: &std::collections::HashSet<String>,
    large_types: &std::collections::HashSet<String>,
) -> String {
    match fallible_json_return(ty, var_name, ffi_prefix, opaque_names, large_types) {
        Some(expr) => expr,
        None => format!(
            "{}, nil",
            go_return_expr(ty, var_name, ffi_prefix, opaque_names, value_only_types)
        ),
    }
}

fn fallible_json_return(
    ty: &TypeRef,
    var_name: &str,
    ffi_prefix: &str,
    opaque_names: &std::collections::HashSet<&str>,
    large_types: &std::collections::HashSet<String>,
) -> Option<String> {
    let (inner, null_is_error) = match ty {
        TypeRef::Optional(inner) => (inner.as_ref(), false),
        other => (other, true),
    };
    let free_string_fn = c_symbols::free_string_symbol(ffi_prefix);
    let (result_ty, label, prelude, json_src, ret_operand) = match inner {
        TypeRef::Named(name) if !opaque_names.contains(name.as_str()) => {
            let type_snake = c_symbols::type_component(name);
            let go_ty = go_type_name(name);
            if large_types.contains(name.as_str()) {
                // The type carries a large byte field: build it through the field accessors so
                // the payload never crosses as a decimal JSON array. The caller already
                // registered the matching `_free` for `var_name`.
                let decode = format!("{type_snake}FromHandle({var_name})");
                let expr = if null_is_error {
                    decode
                } else {
                    format!(
                        "func() (*{go_ty}, error) {{\n\
                         \tif {var_name} == 0 {{ return nil, nil }}\n\
                         \treturn {decode}\n\
                         }}()"
                    )
                };
                return Some(expr);
            }
            (
                format!("*{go_ty}"),
                go_ty,
                format!("\tjsonPtr := C.{ffi_prefix}_{type_snake}_to_json({var_name})\n"),
                "jsonPtr".to_string(),
                "&result",
            )
        }
        TypeRef::Vec(elem) => {
            let result_ty = format!("[]{}", go_type(elem));
            (
                result_ty.clone(),
                result_ty,
                String::new(),
                var_name.to_string(),
                "result",
            )
        }
        TypeRef::Map(k, v) => {
            let result_ty = format!("map[{}]{}", go_type(k), go_type(v));
            (
                result_ty.clone(),
                result_ty,
                String::new(),
                var_name.to_string(),
                "result",
            )
        }
        _ => return None,
    };
    let var_decl = result_ty.strip_prefix('*').unwrap_or(&result_ty);
    let null_branch = fallible_null_branch(null_is_error, &label);
    Some(format!(
        "func() ({result_ty}, error) {{\n\
         {prelude}\
         \tif {json_src} == nil {{\n\
         {null_branch}\
         \t}}\n\
         \tdefer C.{free_string_fn}({json_src})\n\
         \tvar result {var_decl}\n\
         \tif err := json.Unmarshal(cStringBytes({json_src}), &result); err != nil {{\n\
         \t\treturn nil, fmt.Errorf(\"failed to serialise {label} response: %w\", err)\n\
         \t}}\n\
         \treturn {ret_operand}, nil\n\
         }}()"
    ))
}

fn fallible_null_branch(null_is_error: bool, label: &str) -> String {
    if null_is_error {
        format!(
            "\t\tif err := lastError(); err != nil {{ return nil, err }}\n\
             \t\treturn nil, fmt.Errorf(\"failed to serialise {label} response: native returned null JSON\")\n"
        )
    } else {
        "\t\treturn nil, nil\n".to_string()
    }
}

fn named_return_expr(
    name: &str,
    var_name: &str,
    ffi_prefix: &str,
    opaque_names: &std::collections::HashSet<&str>,
) -> String {
    let free_string_fn = c_symbols::free_string_symbol(ffi_prefix);
    if opaque_names.contains(name) {
        format!("&{go_type}{{ptr: {var_name}}}", go_type = go_type_name(name))
    } else {
        let type_snake = c_symbols::type_component(name);
        let go_type = go_type_name(name);
        format!(
            "func() *{go_type} {{\n\
             \tjsonPtr := C.{ffi_prefix}_{type_snake}_to_json({var_name})\n\
             \tif jsonPtr == nil {{ return nil }}\n\
             \tdefer C.{free_string_fn}(jsonPtr)\n\
             \tvar result {go_type}\n\
             \tif err := json.Unmarshal(cStringBytes(jsonPtr), &result); err != nil {{ return nil }}\n\
             \treturn &result\n\
             }}()",
            go_type = go_type,
            ffi_prefix = ffi_prefix,
            type_snake = type_snake,
            var_name = var_name,
            free_string_fn = free_string_fn,
        )
    }
}

fn optional_return_expr(
    inner: &TypeRef,
    var_name: &str,
    ffi_prefix: &str,
    opaque_names: &std::collections::HashSet<&str>,
    value_only_types: &std::collections::HashSet<String>,
) -> String {
    let free_string_fn = c_symbols::free_string_symbol(ffi_prefix);
    match inner {
        TypeRef::Named(name) if opaque_names.contains(name.as_str()) => {
            let go_type = go_type_name(name);
            format!(
                "func() *{go_type} {{ if {var_name} == 0 {{ return nil }}; return &{go_type}{{ptr: {var_name}}} }}()"
            )
        }
        TypeRef::Bytes => {
            format!(
                "func() *[]byte {{\n\
             \tif {var_name} == nil {{ return nil }}\n\
             \tb := unmarshalBytes({var_name})\n\
             \treturn &b\n\
             }}()",
                var_name = var_name,
            )
        }
        TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => {
            format!("func() *bool {{ v := {var_name} != 0; return &v }}()")
        }
        // `Option<Duration>` crosses the ABI exactly like `Option<primitive>` — a bare
        // scalar, per `backends::ffi::type_map::optional_return_crosses_as_scalar` — so it
        // takes the same pointer-wrapping conversion. ~keep
        TypeRef::Primitive(_) | TypeRef::Duration => {
            let go_ty = go_type(inner);
            format!("func() *{go_ty} {{ v := {go_ty}({var_name}); return &v }}()")
        }
        TypeRef::String | TypeRef::Char | TypeRef::Path => {
            format!(
                "func() *string {{\n\
             \tif {var_name} == nil {{ return nil }}\n\
             \tdefer C.{free_string_fn}({var_name})\n\
             \ts := C.GoString({var_name})\n\
             \treturn &s\n\
             }}()",
                var_name = var_name,
                free_string_fn = free_string_fn,
            )
        }
        _ => go_return_expr_inner(inner, var_name, ffi_prefix, opaque_names, value_only_types),
    }
}

fn go_return_expr_inner(
    ty: &TypeRef,
    var_name: &str,
    ffi_prefix: &str,
    opaque_names: &std::collections::HashSet<&str>,
    _value_only_types: &std::collections::HashSet<String>,
) -> String {
    let free_string_fn = c_symbols::free_string_symbol(ffi_prefix);
    match ty {
        TypeRef::Primitive(prim) => match prim {
            crate::core::ir::PrimitiveType::Bool => format!("{var_name} != 0"),
            _ => {
                let go_ty = go_type(ty);
                format!("{go_ty}({var_name})")
            }
        },
        // `c_return_type` maps `Duration` to a bare `u64` of milliseconds, so the value arrives
        // as a scalar and converts like any other primitive. Falling through to the
        // `unmarshal{TypeName}` catch-all instead emitted `unmarshalU64(ptr)`, a helper the Go
        // package never declares. ~keep
        TypeRef::Duration => {
            let go_ty = go_type(ty);
            format!("{go_ty}({var_name})")
        }
        TypeRef::Named(name) => named_return_expr(name, var_name, ffi_prefix, opaque_names),
        TypeRef::String | TypeRef::Char | TypeRef::Path => {
            format!("C.GoString({})", var_name)
        }
        TypeRef::Json => {
            format!(
                "func() *json.RawMessage {{ if {var_name} == nil {{ return nil }}; v := json.RawMessage(cStringBytes({var_name})); return &v }}()"
            )
        }
        TypeRef::Bytes => {
            format!("unmarshalBytes({})", var_name)
        }
        TypeRef::Optional(inner) => optional_return_expr(inner, var_name, ffi_prefix, opaque_names, _value_only_types),
        TypeRef::Vec(inner) => {
            let go_elem = go_type(inner);
            format!(
                "func() []{go_elem} {{\n\
                 \tif {var_name} == nil {{ return nil }}\n\
                 \tdefer C.{free_string_fn}({var_name})\n\
                 \tvar result []{go_elem}\n\
                 \tif err := json.Unmarshal(cStringBytes({var_name}), &result); err != nil {{ return nil }}\n\
                 \treturn result\n\
                 }}()",
                go_elem = go_elem,
                var_name = var_name,
                free_string_fn = free_string_fn,
            )
        }
        TypeRef::Map(k, v) => {
            let go_k = go_type(k);
            let go_v = go_type(v);
            format!(
                "func() map[{go_k}]{go_v} {{\n\
                 \tif {var_name} == nil {{ return nil }}\n\
                 \tdefer C.{free_string_fn}({var_name})\n\
                 \tvar result map[{go_k}]{go_v}\n\
                 \tif err := json.Unmarshal(cStringBytes({var_name}), &result); err != nil {{ return nil }}\n\
                 \treturn result\n\
                 }}()",
                go_k = go_k,
                go_v = go_v,
                var_name = var_name,
                free_string_fn = free_string_fn,
            )
        }
        _ => format!("unmarshal{}({})", type_name(ty), var_name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_opaque_return_maps_to_nil() {
        let ty = TypeRef::Optional(Box::new(TypeRef::Named("Tree".into())));
        let result = go_return_expr(
            &ty,
            "ptr",
            "sample",
            &std::collections::HashSet::from(["Tree"]),
            &std::collections::HashSet::new(),
        );
        assert_eq!(
            result,
            "func() *Tree { if ptr == 0 { return nil }; return &Tree{ptr: ptr} }()"
        );
    }
}
