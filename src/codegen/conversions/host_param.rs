//! Host-facing construction of a trait-bridge callback's struct parameters.
//!
//! A callback parameter that is handed to a host is built from the core value via
//! `From<core::T>`, which clones every field. Some core fields carry bulk payload the host
//! cannot use: `#[serde(skip)]` byte maps such as Tesseract `traineddata` (4-15 MB per
//! language) are injected at runtime and are not part of the config a host acts on, yet they
//! were cloned into the host's object once per callback — per OCR page, per post-processor
//! document. The helpers generated here build the same core value field by field with those
//! fields defaulted, so the payload is neither copied nor transported.

use crate::core::ir::{ApiSurface, TypeDef, TypeRef};
use std::collections::HashSet;

/// Whether `ty` is, or contains, a byte payload whose size makes a per-callback copy expensive.
fn carries_bytes(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Bytes => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => carries_bytes(inner),
        TypeRef::Map(key, value) => carries_bytes(key) || carries_bytes(value),
        _ => false,
    }
}

/// The fields a host does not need: `#[serde(skip)]` bulk byte payloads.
///
/// `serde(skip)` is the signal that the field is not part of the value's serialized contract --
/// e.g. `OcrConfig::tessdata_bytes`, documented as runtime-injected and skipped to keep config
/// files small. A host receiving the typed object has no use for it, and copying it into a
/// per-callback object dominated the callback cost.
pub fn heavy_skipped_field_names(typ: &TypeDef) -> Vec<String> {
    typ.fields
        .iter()
        .filter(|field| field.serde_skip && carries_bytes(&field.ty))
        .map(|field| field.name.clone())
        .collect()
}

/// Name of the per-bridge helper that builds the host-facing core value for `type_name`.
///
/// Per-bridge because every bridge's helpers land in the same generated module: a document and a
/// config handed to two bridges would collide on a per-type name.
pub fn helper_name(wrapper_name: &str, type_name: &str) -> String {
    let wrapper = crate::codegen::naming::pascal_to_snake(wrapper_name);
    let ty = crate::codegen::naming::pascal_to_snake(type_name);
    crate::codegen::naming::internal_rust_identifier(&format!("__alef_{wrapper}_{ty}_host_param"))
}

/// Render the helper for `typ`, or `None` when it has no field worth keeping out of the host's
/// object (the caller then keeps the plain `From<core::T>` conversion).
pub fn gen_host_param_helper(typ: &TypeDef, core_path: &str, helper: &str) -> Option<String> {
    let skipped: HashSet<String> = heavy_skipped_field_names(typ).into_iter().collect();
    if skipped.is_empty() {
        // A struct with private fields cannot be rebuilt field by field; keep the plain clone.
        return None;
    }
    if typ.has_private_fields || typ.has_lifetime_params {
        return None;
    }
    let fields: Vec<String> = typ
        .fields
        .iter()
        .map(|field| {
            let init = if skipped.contains(&field.name) {
                format!("{}: Default::default()", field.name)
            } else {
                format!("{}: value.{}.clone()", field.name, field.name)
            };
            match field.cfg.as_deref().filter(|gate| !gate.is_empty()) {
                Some(gate) => format!("#[cfg({gate})]\n        {init},"),
                None => format!("{init},"),
            }
        })
        .collect();
    // A cfg-gated field this crate's own feature set leaves out still exists on the core type
    // when the core crate enables that feature; the trailer fills those from the core default
    // exactly like the generated `From<Binding>` conversions do. ~keep
    // A trailer is only needed when a cfg-gated field this build leaves out still exists on the
    // core type. When every field is listed, `..Default::default()` is a no-op and a consumer
    // compiling generated code with `-D warnings` fails `clippy::needless_update`.
    let trailer = if typ.has_stripped_cfg_fields {
        "        ..Default::default()\n"
    } else {
        ""
    };
    // Whether the trailer is a no-op depends on the consumer's feature set: with the gate on,
    // every field is listed and clippy rejects the spread. Keep the trailer and allow the lint,
    // as the generated lossy conversions do.
    let allow = if trailer.is_empty() {
        ""
    } else {
        "#[allow(clippy::needless_update)]\n"
    };
    Some(format!(
        "/// Build the `{core_path}` a host callback receives without copying payload the host\n\
         /// cannot use ({skipped}).\n\
         {allow}fn {helper}(value: &{core_path}) -> {core_path} {{\n    \
         {core_path} {{\n        {fields}\n{trailer}    }}\n}}\n",
        skipped = heavy_skipped_field_names(typ).join(", "),
        fields = fields.join("\n        "),
    ))
}

/// The host-param helpers one bridge needs.
pub struct HostParamHelpers {
    /// Native-struct param type name → helper function name.
    pub by_type: std::collections::HashMap<String, String>,
    /// The rendered helper functions, in type-name order.
    pub code: String,
}

/// Collect the host-param helpers for one bridge's native-marshalled struct parameters.
///
/// Only *read-only* params qualify: a `&mut` writeback param is the caller's own value and every
/// field of it must survive the call, so its marshalling keeps the plain conversion.
pub fn for_bridge(
    trait_type: &TypeDef,
    api: &ApiSurface,
    wrapper_name: &str,
    struct_param_types: &HashSet<String>,
) -> HostParamHelpers {
    let mut used: Vec<&str> = trait_type
        .methods
        .iter()
        .flat_map(|method| method.params.iter())
        .filter(|param| !param.is_mut && !param.optional)
        .filter_map(|param| match &param.ty {
            TypeRef::Named(name) if struct_param_types.contains(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    used.sort_unstable();
    used.dedup();

    let mut by_type = std::collections::HashMap::new();
    let mut helpers = Vec::new();
    for name in used {
        let Some(typ) = api.types.iter().find(|typ| typ.name == name) else {
            continue;
        };
        let helper = helper_name(wrapper_name, name);
        let core_path = typ.rust_path.replace('-', "_");
        let Some(code) = gen_host_param_helper(typ, &core_path, &helper) else {
            continue;
        };
        by_type.insert(name.to_string(), helper);
        helpers.push(code);
    }
    HostParamHelpers {
        by_type,
        code: helpers.join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{FieldDef, TypeRef};

    fn field(name: &str, ty: TypeRef) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            ..Default::default()
        }
    }

    fn skipped_bytes() -> FieldDef {
        let mut field = field(
            "tessdata_bytes",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Bytes)),
        );
        field.serde_skip = true;
        field
    }

    fn ocr_config() -> TypeDef {
        TypeDef {
            name: "OcrConfig".to_string(),
            rust_path: "my_lib::OcrConfig".to_string(),
            has_default: true,
            fields: vec![field("language", TypeRef::String), skipped_bytes()],
            ..Default::default()
        }
    }

    /// Every field is listed, so a spread of `Default` is a no-op and fails
    /// `clippy::needless_update` in a consumer that compiles generated code with `-D warnings`.
    #[test]
    fn helper_without_stripped_cfg_fields_has_no_default_trailer() {
        let code = gen_host_param_helper(&ocr_config(), "my_lib::OcrConfig", "helper")
            .expect("a struct with a skipped byte payload gets a helper");
        assert!(
            code.contains("language: value.language.clone(),"),
            "every field must be listed:\n{code}"
        );
        assert!(
            !code.contains("..Default::default()"),
            "a helper that lists every field must not spread Default:\n{code}"
        );
    }

    /// The trailer is still required when a cfg-gated field this build strips exists on the core
    /// type, because that field is genuinely absent from the literal.
    #[test]
    fn helper_with_stripped_cfg_fields_keeps_the_default_trailer() {
        let mut typ = ocr_config();
        typ.has_stripped_cfg_fields = true;
        let code = gen_host_param_helper(&typ, "my_lib::OcrConfig", "helper").expect("helper");
        assert!(
            code.contains("..Default::default()"),
            "a stripped cfg field needs the trailer:\n{code}"
        );
        assert!(
            code.contains("#[allow(clippy::needless_update)]"),
            "the trailer is a needless update when the gate is enabled, so allow the lint:\n{code}"
        );
    }
}
