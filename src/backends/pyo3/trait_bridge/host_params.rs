//! Recursive host-facing construction of pyo3 trait-bridge struct parameters.
//!
//! [`crate::codegen::conversions::host_param`] removes serde-skipped bulk byte payloads (for
//! example Tesseract `traineddata`, 4-15 MB per language) from the values handed to a host. It
//! only rewrites the struct that is itself a callback parameter, though, so an outer config whose
//! payload lives in a nested config still cloned that payload on every callback. A post-processor
//! receives `ExtractionConfig`, whose `tessdata_bytes` sits inside `ocr: Option<OcrConfig>`, and
//! `should_process` therefore still deep-cloned the whole language payload per document (#1050,
//! #1052 item 3).
//!
//! This module composes the shared per-type helpers into a recursive one: the outer config is
//! rebuilt field by field, and a field whose type has its own helper is passed through that helper
//! instead of being cloned. Only the helpers the bridge actually needs are emitted, and only for
//! types that can be rebuilt field by field (no private fields, no lifetime parameters).

use crate::codegen::conversions::host_param::{self, HostParamHelpers};
use crate::core::ir::{ApiSurface, TypeDef, TypeRef};
use std::collections::{HashMap, HashSet};

/// Helpers for one bridge, extending the shared direct-only set with recursively nested types.
pub(super) fn for_bridge(
    trait_type: &TypeDef,
    api: &ApiSurface,
    wrapper_name: &str,
    struct_param_types: &HashSet<String>,
) -> HostParamHelpers {
    let mut helpers = host_param::for_bridge(trait_type, api, wrapper_name, struct_param_types);

    let requested: Vec<&str> = trait_type
        .methods
        .iter()
        .flat_map(|method| method.params.iter())
        .filter(|param| !param.is_mut && !param.optional)
        .filter_map(|param| match &param.ty {
            TypeRef::Named(name) if struct_param_types.contains(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();

    let mut generated: HashMap<String, String> = helpers.by_type.clone();
    let mut visited: HashSet<String> = HashSet::new();
    let mut extra_code = String::new();
    for name in &requested {
        collect(name, api, wrapper_name, &mut generated, &mut visited, &mut extra_code);
    }

    for name in requested {
        if let Some(helper) = generated.get(name) {
            helpers
                .by_type
                .entry(name.to_string())
                .or_insert_with(|| helper.clone());
        }
    }
    helpers.code.push_str(&extra_code);
    helpers
}

/// Generate a helper for `name` (after its nested dependencies) when it either has a direct
/// serde-skipped byte field or has a field whose type already has a helper.
fn collect(
    name: &str,
    api: &ApiSurface,
    wrapper_name: &str,
    generated: &mut HashMap<String, String>,
    visited: &mut HashSet<String>,
    code: &mut String,
) {
    if generated.contains_key(name) || !visited.insert(name.to_string()) {
        return;
    }
    let Some(typ) = api.types.iter().find(|typ| typ.name == name) else {
        return;
    };
    for field in &typ.fields {
        for nested in nested_named_types(&field.ty) {
            collect(nested, api, wrapper_name, generated, visited, code);
        }
    }
    let Some(helper_code) = gen_helper(typ, wrapper_name, generated) else {
        return;
    };
    let helper = host_param::helper_name(wrapper_name, name);
    generated.insert(name.to_string(), helper);
    code.push_str(&helper_code);
}

/// Build the helper for `typ`, returning `None` when nothing would be saved.
fn gen_helper(typ: &TypeDef, wrapper_name: &str, generated: &HashMap<String, String>) -> Option<String> {
    if typ.has_private_fields || typ.has_lifetime_params || typ.rust_path.is_empty() {
        return None;
    }
    let skipped = host_param::heavy_skipped_field_names(typ);
    let mut improved = !skipped.is_empty();
    let mut inits: Vec<String> = Vec::new();
    for field in &typ.fields {
        let init = if skipped.contains(&field.name) {
            format!("{}: Default::default()", field.name)
        } else if let Some(nested) = nested_field_init(field, generated) {
            improved = true;
            nested
        } else {
            format!("{}: value.{}.clone()", field.name, field.name)
        };
        match field.cfg.as_deref().filter(|gate| !gate.is_empty()) {
            Some(gate) => inits.push(format!("#[cfg({gate})]\n        {init},")),
            None => inits.push(format!("{init},")),
        }
    }
    if !improved {
        return None;
    }
    let core_path = typ.rust_path.replace('-', "_");
    let helper = host_param::helper_name(wrapper_name, &typ.name);
    // Only a cfg-gated field this build strips needs the trailer; listing every field and then
    // spreading `Default` is `clippy::needless_update` in a `-D warnings` consumer.
    let trailer = if typ.has_stripped_cfg_fields {
        "        ..Default::default()\n"
    } else {
        ""
    };
    // The trailer is required exactly when the consumer's features strip a cfg field, so the
    // spread is `clippy::needless_update` in the other build; allow it as the lossy conversions do.
    let allow = if trailer.is_empty() {
        ""
    } else {
        "#[allow(clippy::needless_update)]\n"
    };
    let skipped_doc = if skipped.is_empty() {
        "nested payload".to_string()
    } else {
        skipped.join(", ")
    };
    Some(format!(
        "/// Build the `{core_path}` a host callback receives without copying payload the host\n\
         /// cannot use ({skipped_doc}).\n\
         {allow}fn {helper}(value: &{core_path}) -> {core_path} {{\n    \
         {core_path} {{\n        {fields}\n{trailer}    }}\n}}\n",
        fields = inits.join("\n        "),
    ))
}

/// The core field initializer for a field whose type has a generated helper.
fn nested_field_init(field: &crate::core::ir::FieldDef, generated: &HashMap<String, String>) -> Option<String> {
    let name = &field.name;
    // The IR carries a field's optionality on `FieldDef::optional` for most shapes and as a
    // `TypeRef::Optional` for a genuinely nested option. Read the effective type the same way the
    // rest of the code generator does, or an `optional: true` named field emits `helper(&value.x)`
    // against `Option<T>` (#1050).
    let ty = if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
        TypeRef::Optional(Box::new(field.ty.clone()))
    } else {
        field.ty.clone()
    };
    match &ty {
        TypeRef::Named(nested) if generated.contains_key(nested) => {
            Some(format!("{name}: {}(&value.{name})", generated[nested]))
        }
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(nested) if generated.contains_key(nested) => Some(format!(
                "{name}: value.{name}.as_ref().map(|v| {}(v))",
                generated[nested]
            )),
            TypeRef::Vec(element) => match element.as_ref() {
                TypeRef::Named(nested) if generated.contains_key(nested) => Some(format!(
                    "{name}: value.{name}.as_ref().map(|v| v.iter().map(|e| {}(e)).collect())",
                    generated[nested]
                )),
                _ => None,
            },
            _ => None,
        },
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(nested) if generated.contains_key(nested) => Some(format!(
                "{name}: value.{name}.iter().map(|v| {}(v)).collect()",
                generated[nested]
            )),
            _ => None,
        },
        _ => None,
    }
}

/// Named types a field can carry through a nested config helper.
fn nested_named_types(ty: &TypeRef) -> Vec<&str> {
    match ty {
        TypeRef::Named(name) => vec![name.as_str()],
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => nested_named_types(inner),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{FieldDef, MethodDef, ParamDef, ReceiverKind};

    fn field(name: &str, ty: TypeRef) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            ..Default::default()
        }
    }

    fn config_type(name: &str, fields: Vec<FieldDef>) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            rust_path: format!("my_lib::{name}"),
            has_default: true,
            fields,
            ..Default::default()
        }
    }

    fn should_process_fixture() -> (ApiSurface, TypeDef) {
        let mut tessdata = field(
            "tessdata_bytes",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Bytes)),
        );
        tessdata.serde_skip = true;
        let ocr = config_type(
            "OcrConfig",
            vec![field("languages", TypeRef::Vec(Box::new(TypeRef::String))), tessdata],
        );
        let extraction = config_type(
            "ExtractionConfig",
            vec![
                field("force_ocr", TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)),
                field(
                    "ocr",
                    TypeRef::Optional(Box::new(TypeRef::Named("OcrConfig".to_string()))),
                ),
            ],
        );
        let trait_def = TypeDef {
            name: "PostProcessor".to_string(),
            rust_path: "my_lib::PostProcessor".to_string(),
            is_trait: true,
            methods: vec![MethodDef {
                name: "should_process".to_string(),
                params: vec![ParamDef {
                    name: "config".to_string(),
                    ty: TypeRef::Named("ExtractionConfig".to_string()),
                    is_ref: true,
                    ..Default::default()
                }],
                return_type: TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
                receiver: Some(ReceiverKind::Ref),
                ..Default::default()
            }],
            ..Default::default()
        };
        let api = ApiSurface {
            types: vec![ocr, extraction],
            ..Default::default()
        };
        (api, trait_def)
    }

    /// The outer config has no direct skipped field, but its nested `OcrConfig` does. Its helper
    /// must route the nested field through the nested helper rather than cloning it.
    #[test]
    fn nested_config_is_rebuilt_without_its_bulk_bytes() {
        let (api, trait_def) = should_process_fixture();
        let struct_param_types: HashSet<String> = ["ExtractionConfig".to_string()].into_iter().collect();
        let helpers = for_bridge(&trait_def, &api, "PyPostProcessorBridge", &struct_param_types);

        assert!(
            helpers.by_type.contains_key("ExtractionConfig"),
            "the requested outer config must get a helper: {:?}",
            helpers.by_type
        );
        assert!(
            helpers
                .code
                .contains("fn __alef_py_post_processor_bridge_extraction_config_host_param"),
            "the outer helper must be emitted:\n{}",
            helpers.code
        );
        assert!(
            helpers
                .code
                .contains("ocr: value.ocr.as_ref().map(|v| __alef_py_post_processor_bridge_ocr_config_host_param(v))"),
            "the nested config must go through its own helper:\n{}",
            helpers.code
        );
        assert!(
            helpers.code.contains("tessdata_bytes: Default::default(),"),
            "the nested helper must default the bulk field:\n{}",
            helpers.code
        );
        assert!(
            !helpers.code.contains("ocr: value.ocr.clone()"),
            "the nested payload must not be cloned:\n{}",
            helpers.code
        );
    }

    /// The same optional field spelled the other way the IR uses: `optional = true` with a bare
    /// `Named` type. xberg's `ExtractionConfig.ocr` is that shape, and the helper must still map
    /// over the `Option` instead of passing `&Option<T>` to a `fn(&T)` helper.
    #[test]
    fn optional_flag_named_field_routes_through_the_nested_helper() {
        let (mut api, trait_def) = should_process_fixture();
        let extraction = api
            .types
            .iter_mut()
            .find(|typ| typ.name == "ExtractionConfig")
            .expect("fixture has the outer config");
        let ocr = extraction
            .fields
            .iter_mut()
            .find(|field| field.name == "ocr")
            .expect("fixture has the nested field");
        ocr.ty = TypeRef::Named("OcrConfig".to_string());
        ocr.optional = true;

        let struct_param_types: HashSet<String> = ["ExtractionConfig".to_string()].into_iter().collect();
        let helpers = for_bridge(&trait_def, &api, "PyPostProcessorBridge", &struct_param_types);

        assert!(
            helpers
                .code
                .contains("ocr: value.ocr.as_ref().map(|v| __alef_py_post_processor_bridge_ocr_config_host_param(v))"),
            "an `optional = true` named field must map over the Option:\n{}",
            helpers.code
        );
        assert!(
            !helpers
                .code
                .contains("ocr: __alef_py_post_processor_bridge_ocr_config_host_param(&value.ocr)"),
            "passing `&Option<T>` to the helper does not compile:\n{}",
            helpers.code
        );
    }
}
