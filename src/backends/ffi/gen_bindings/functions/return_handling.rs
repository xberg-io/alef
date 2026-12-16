use crate::core::ir::TypeRef;
use ahash::AHashSet;

use super::super::helpers::gen_owned_value_to_c;

/// Returns true when the return type requires JSON serialization of a Named type that is NOT
/// in `serde_names` (i.e. does not derive `serde::Serialize`).
///
/// FFI returns `Vec<T>` and `Map<K, V>` by serializing to JSON, which requires all
/// contained Named types to implement `serde::Serialize`. When a Named type lacks that
/// derive, generating the JSON path would produce a compile error in the output crate.
/// Such functions are stubbed out (emit unimplemented) instead.
pub(super) fn return_type_needs_non_serde_named(ty: &TypeRef, serde_names: &AHashSet<String>) -> bool {
    match ty {
        TypeRef::Vec(inner) => {
            if let TypeRef::Named(n) = inner.as_ref() {
                return !serde_names.contains(n.as_str());
            }
            false
        }
        TypeRef::Map(k, v) => {
            let k_bad = matches!(k.as_ref(), TypeRef::Named(n) if !serde_names.contains(n.as_str()));
            let v_bad = matches!(v.as_ref(), TypeRef::Named(n) if !serde_names.contains(n.as_str()));
            k_bad || v_bad
        }
        TypeRef::Optional(inner) => return_type_needs_non_serde_named(inner, serde_names),
        _ => false,
    }
}

/// Returns true when a TypeRef maps to `*mut c_char` in return position — meaning the
/// FFI consumer must NUL-scan to find the byte length. A `_len()` companion is emitted
/// for every free function whose return type satisfies this predicate.
pub(in crate::backends::ffi::gen_bindings) fn returns_c_char(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json => true,
        TypeRef::Vec(_) | TypeRef::Map(_, _) => true,
        TypeRef::Optional(inner) => matches!(
            inner.as_ref(),
            TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _)
        ),
        _ => false,
    }
}

/// Returns true when a return type crosses the C boundary through the byte-buffer
/// out-param convention — `(uint8_t **out_ptr, uintptr_t *out_len, uintptr_t *out_cap)`
/// trailing parameters plus an `int32_t` status return — rather than as a direct
/// return value.
///
/// `Optional<Bytes>` shares one C signature with bare `Bytes` and encodes `None` as
/// `*out_ptr == NULL` with `*out_len == *out_cap == 0`. Absence rides on the pointer
/// (the same null-means-`None` idiom `Optional<String>` already uses) rather than on a
/// sentinel length or a status code, so `status == -1` stays the sole error signal a C
/// caller has to test. `Some(&[])` is still distinguishable from `None`: `Box::into_raw`
/// of an empty boxed slice is a non-null dangling-but-aligned pointer, so
/// `*out_ptr != NULL && *out_len == 0` is unambiguously an empty present value.
///
/// `Bytes` has no `_len()` companion (see `returns_c_char`) because it carries no NUL
/// terminator — the length arrives in `*out_len`, which is why the `Char` treatment
/// does not transfer here. ~keep
pub(in crate::backends::ffi::gen_bindings) fn returns_bytes_out_params(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Bytes => true,
        TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Bytes),
        _ => false,
    }
}

fn nul_return_error_arm(indent: &str, return_len_key: &str) -> String {
    format!(
        "{indent}Err(error) => {{\n\
         {indent}    set_last_error(\n\
         {indent}        ALEF_FFI_CONVERSION_ERROR,\n\
         {indent}        &format!(\n\
         {indent}            \"{return_len_key}: return value contains an interior NUL byte at position {{}}\",\n\
         {indent}            error.nul_position(),\n\
         {indent}        ),\n\
         {indent}    );\n\
         {indent}    set_last_return_len(\"{return_len_key}\", 0);\n\
         {indent}    std::ptr::null_mut()\n\
         {indent}}}"
    )
}

fn json_serialization_error_arm(indent: &str, return_len_key: &str) -> String {
    format!(
        "{indent}Err(error) => {{\n\
         {indent}    set_last_error(\n\
         {indent}        ALEF_FFI_CONVERSION_ERROR,\n\
         {indent}        &format!(\n\
         {indent}            \"{return_len_key}: failed to serialize return value as JSON: {{}}\",\n\
         {indent}            error,\n\
         {indent}        ),\n\
         {indent}    );\n\
         {indent}    set_last_return_len(\"{return_len_key}\", 0);\n\
         {indent}    std::ptr::null_mut()\n\
         {indent}}}"
    )
}

/// Generate a C-string return expression that records the byte length before
/// transferring ownership to the caller.
///
/// The matching `_len()` companion reads this function-specific thread-local length instead of
/// re-executing the wrapped Rust function.
pub(super) fn gen_owned_c_char_to_c_with_len(expr: &str, ty: &TypeRef, indent: &str, return_len_key: &str) -> String {
    match ty {
        TypeRef::String | TypeRef::Char => {
            let nul_error = nul_return_error_arm(&format!("{indent}        "), return_len_key);
            format!(
                "{indent}{{\n\
                 {indent}    let __alef_return = {expr}.to_string();\n\
                 {indent}    match CString::new(__alef_return) {{\n\
                 {indent}        Ok(cs) => {{\n\
                 {indent}            set_last_return_len(\"{return_len_key}\", cs.as_bytes().len());\n\
                 {indent}            cs.into_raw()\n\
                 {indent}        }}\n\
                 {nul_error}\n\
                 {indent}    }}\n\
                 {indent}}}"
            )
        }
        TypeRef::Path => {
            let nul_error = nul_return_error_arm(&format!("{indent}        "), return_len_key);
            format!(
                "{indent}{{\n\
                 {indent}    let __alef_return = {expr}.to_string_lossy().to_string();\n\
                 {indent}    match CString::new(__alef_return) {{\n\
                 {indent}        Ok(cs) => {{\n\
                 {indent}            set_last_return_len(\"{return_len_key}\", cs.as_bytes().len());\n\
                 {indent}            cs.into_raw()\n\
                 {indent}        }}\n\
                 {nul_error}\n\
                 {indent}    }}\n\
                 {indent}}}"
            )
        }
        TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) => {
            let nul_error = nul_return_error_arm(&format!("{indent}            "), return_len_key);
            let serialization_error = json_serialization_error_arm(&format!("{indent}        "), return_len_key);
            format!(
                "{indent}{{\n\
                 {indent}    match serde_json::to_string(&{expr}) {{\n\
                 {indent}        Ok(__alef_return) => match CString::new(__alef_return) {{\n\
                 {indent}            Ok(cs) => {{\n\
                 {indent}                set_last_return_len(\"{return_len_key}\", cs.as_bytes().len());\n\
                 {indent}                cs.into_raw()\n\
                 {indent}            }}\n\
                 {nul_error}\n\
                 {indent}        }},\n\
                 {serialization_error}\n\
                 {indent}    }}\n\
                 {indent}}}"
            )
        }
        TypeRef::Optional(inner) => {
            let inner_conversion =
                gen_owned_c_char_to_c_with_len("val", inner, &format!("{indent}        "), return_len_key);
            format!(
                "{indent}match {expr} {{\n\
                 {indent}    Some(val) => {{\n\
                 {inner_conversion}\n\
                 {indent}    }}\n\
                 {indent}    None => {{\n\
                 {indent}        set_last_return_len(\"{return_len_key}\", 0);\n\
                 {indent}        std::ptr::null_mut()\n\
                 {indent}    }}\n\
                 {indent}}}"
            )
        }
        _ => gen_owned_value_to_c(expr, ty, indent, &AHashSet::new(), return_len_key),
    }
}
