use crate::backends::java::type_map::{java_boxed_type, java_return_type, java_type};
use crate::codegen::naming::to_java_name;
use crate::core::ir::{FunctionDef, TypeRef};
use ahash::AHashSet;
use heck::ToSnakeCase;
use std::collections::HashSet;

use super::super::cancellation;
use super::super::helpers::{is_bridge_param_java, render_nullable_type};
use super::super::marshal::{SplitBytesTypes, ffi_param_args, marshal_param_to_ffi, opaque_lease_resource};
use super::params_returns::return_type_name;
use super::visitor_bridge::VisitorFunctionBridge;

/// The three lookup sets used together to classify and marshal a visitor method's non-bridge
/// parameters. Threaded as a unit through the visitor-method emission helpers below. `pub(super)`
/// because `gen_convert_with_visitor_internal_method`'s call site in the parent module
/// (`ffi_class.rs`) also constructs one, to keep that function's own parameter count under the
/// lint limit.
pub(super) struct BridgeParamContext<'a> {
    pub(super) opaque_types: &'a AHashSet<String>,
    pub(super) bridge_param_names: &'a HashSet<String>,
    pub(super) bridge_type_aliases: &'a HashSet<String>,
    /// Split-bytes records, so a visitor method's own input parameter uses the same byte-aware
    /// entry point as the sync wrapper instead of serialising the payload as a JSON int array. ~keep
    pub(super) split_bytes: &'a SplitBytesTypes,
    pub(super) scalar_enums: &'a AHashSet<String>,
}

fn effective_param_type(param: &crate::core::ir::ParamDef) -> TypeRef {
    if param.optional && !matches!(param.ty, TypeRef::Optional(_)) {
        TypeRef::Optional(Box::new(param.ty.clone()))
    } else {
        param.ty.clone()
    }
}

fn visitor_method_params(
    func: &FunctionDef,
    bridge_param_names: &HashSet<String>,
    bridge_type_aliases: &HashSet<String>,
) -> String {
    func.params
        .iter()
        .filter(|param| !is_bridge_param_java(param, bridge_param_names, bridge_type_aliases))
        .map(|param| {
            let param_type = if param.optional {
                java_boxed_type(&param.ty)
            } else {
                java_type(&param.ty)
            };
            format!(
                "final {} {}",
                render_nullable_type(&param_type, param.optional),
                to_java_name(&param.name)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn emit_visitor_resources(
    out: &mut String,
    func: &FunctionDef,
    opaque_types: &AHashSet<String>,
    bridge_param_names: &HashSet<String>,
    bridge_type_aliases: &HashSet<String>,
) {
    for param in &func.params {
        if is_bridge_param_java(param, bridge_param_names, bridge_type_aliases) {
            continue;
        }
        if let Some(resource) =
            opaque_lease_resource(&to_java_name(&param.name), &effective_param_type(param), opaque_types)
        {
            out.push_str(&resource);
            out.push_str(";\n");
        }
    }
}

fn emit_visitor_param_marshalling(out: &mut String, func: &FunctionDef, prefix: &str, params: &BridgeParamContext<'_>) {
    for param in &func.params {
        if is_bridge_param_java(param, params.bridge_param_names, params.bridge_type_aliases) {
            continue;
        }
        marshal_param_to_ffi(
            out,
            &to_java_name(&param.name),
            &effective_param_type(param),
            params.opaque_types,
            prefix,
            "nativeResources",
            params.split_bytes,
            params.scalar_enums,
        );
    }
}

fn visitor_call_args(
    func: &FunctionDef,
    opaque_types: &AHashSet<String>,
    bridge_param_names: &HashSet<String>,
    bridge_type_aliases: &HashSet<String>,
) -> String {
    func.params
        .iter()
        .flat_map(|param| {
            if is_bridge_param_java(param, bridge_param_names, bridge_type_aliases) {
                vec!["MemorySegment.NULL".to_owned()]
            } else {
                ffi_param_args(&to_java_name(&param.name), &effective_param_type(param), opaque_types)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn emit_visitor_json_return(out: &mut String, func: &FunctionDef) {
    if let Some(type_name) = return_type_name(&func.return_type) {
        if matches!(func.return_type, TypeRef::Optional(_)) {
            out.push_str("                return Optional.ofNullable(MAPPER.readValue(readCStringBytes(jsonPtr), ");
        } else {
            out.push_str("                return MAPPER.readValue(readCStringBytes(jsonPtr), ");
        }
        out.push_str(type_name);
        out.push_str(if matches!(func.return_type, TypeRef::Optional(_)) {
            ".class));\n"
        } else {
            ".class);\n"
        });
    } else {
        out.push_str("                return MAPPER.readValue(readCStringBytes(jsonPtr), Object.class);\n");
    }
}

fn emit_visitor_handle_setup(
    out: &mut String,
    prefix_upper: &str,
    exception_class: &str,
    bridge: &VisitorFunctionBridge,
) {
    out.push_str(&crate::backends::java::template_env::render(
        "ffi_visitor_create.jinja",
        crate::alef_context! { pu => prefix_upper },
    ));
    out.push_str("            if (visitorHandle.equals(MemorySegment.NULL)) {\n                if (!");
    out.push_str(&bridge.options_param_c);
    out.push_str(".equals(MemorySegment.NULL)) {\n");
    out.push_str(&crate::backends::java::template_env::render(
        "ffi_options_free.jinja",
        crate::alef_context! { pu => prefix_upper, options_ptr => &bridge.options_param_c, options_type_handle => &bridge.options_type_handle },
    ));
    out.push_str("                }\n");
    out.push_str(&crate::backends::java::template_env::render(
        "ffi_throw_on_null.jinja",
        crate::alef_context! { exception_class },
    ));
    out.push_str("            }\n\n");
}

fn emit_visitor_result_conversion(out: &mut String, func: &FunctionDef, prefix_upper: &str) {
    out.push_str("                if (resultPtr.equals(MemorySegment.NULL)) {\n");
    out.push_str("                    checkLastError();\n                    return null;\n                }\n");
    if func.return_type == TypeRef::String {
        out.push_str("                nativeResources.register(resultPtr, handle -> NativeLib.");
        out.push_str(prefix_upper);
        out.push_str("_FREE_STRING.invoke(handle));\n");
        out.push_str(
            "                return new String(readCStringBytes(resultPtr), java.nio.charset.StandardCharsets.UTF_8);\n",
        );
        return;
    }
    let result_type_handle = return_type_name(&func.return_type)
        .map(|name| name.to_snake_case().to_uppercase())
        .unwrap_or_else(|| "OBJECT".to_owned());
    out.push_str("                nativeResources.register(resultPtr, handle -> NativeLib.");
    out.push_str(prefix_upper);
    out.push('_');
    out.push_str(&result_type_handle);
    out.push_str("_FREE.invoke(handle));\n");
    out.push_str(&crate::backends::java::template_env::render(
        "ffi_result_to_json.jinja",
        crate::alef_context! { pu => prefix_upper, result_type_handle },
    ));
    out.push_str("                // CPD-OFF\n");
    out.push_str("                if (jsonPtr.equals(MemorySegment.NULL)) {\n");
    out.push_str("                    checkLastError();\n                    return null;\n                }\n");
    out.push_str("                nativeResources.register(jsonPtr, handle -> NativeLib.");
    out.push_str(prefix_upper);
    out.push_str("_FREE_STRING.invoke(handle));\n");
    emit_visitor_json_return(out, func);
    out.push_str("                // CPD-ON\n");
}

fn emit_visitor_cleanup(out: &mut String, prefix_upper: &str, exception_class: &str) {
    super::error_catch::emit_visitor_operation_catch_chain(out, exception_class);
    out.push_str(&crate::backends::java::template_env::render(
        "ffi_visitor_cleanup.jinja",
        crate::alef_context! { pu => prefix_upper },
    ));
    super::error_catch::emit_method_catch_chain(out, exception_class);
    out.push_str("    }\n");
}

fn emit_visitor_method_open(
    out: &mut String,
    func: &FunctionDef,
    prefix: &str,
    exception_class: &str,
    params: &BridgeParamContext<'_>,
    bridge: &VisitorFunctionBridge,
    cancellable: bool,
) {
    let mut signature = visitor_method_params(func, params.bridge_param_names, params.bridge_type_aliases);
    if cancellable {
        signature.push_str(", ");
        signature.push_str(cancellation::PARAMETER);
    }
    out.push_str(&crate::backends::java::template_env::render(
        "convert_with_visitor_signature.jinja",
        crate::alef_context! {
            return_type => java_return_type(&func.return_type),
            method_name => &bridge.internal_method_name,
            params => signature,
            exception_class,
        },
    ));
    out.push_str("        try (var arena = Arena.ofShared();\n");
    out.push_str("             var nativeResources = new NativeResources();\n");
    emit_visitor_resources(
        out,
        func,
        params.opaque_types,
        params.bridge_param_names,
        params.bridge_type_aliases,
    );
    out.push_str("             var bridge = new VisitorBridge(");
    out.push_str(&bridge.options_param_java);
    out.push('.');
    out.push_str(&bridge.options_field_java);
    out.push_str("())) {\n");
    emit_visitor_param_marshalling(out, func, prefix, params);
}

fn emit_visitor_operation(
    out: &mut String,
    func: &FunctionDef,
    prefix_upper: &str,
    options_set_handle: &str,
    params: &BridgeParamContext<'_>,
    bridge: &VisitorFunctionBridge,
    cancellable: bool,
) {
    out.push_str(&crate::backends::java::template_env::render(
        "ffi_options_set_visitor.jinja",
        crate::alef_context! { handle_name => options_set_handle, options_ptr => &bridge.options_param_c },
    ));
    let mut ffi_handle = format!("NativeLib.{}_{}", prefix_upper, func.name.to_uppercase());
    let mut args = visitor_call_args(
        func,
        params.opaque_types,
        params.bridge_param_names,
        params.bridge_type_aliases,
    );
    if cancellable {
        ffi_handle.push_str(cancellation::HANDLE_SUFFIX);
        args.push_str(", ");
        args.push_str(cancellation::ARGUMENT);
    }
    out.push_str(&crate::backends::java::template_env::render(
        "ffi_result_ptr_call.jinja",
        crate::alef_context! {
            ffi_handle,
            args,
        },
    ));
    // Freeing the options clears the last error, so a failed call is reported first. ~keep
    out.push_str("                if (resultPtr.equals(MemorySegment.NULL)) {\n                    checkLastError();\n                }\n");
    out.push_str(&crate::backends::java::template_env::render(
        "ffi_options_free_conditional.jinja",
        crate::alef_context! { pu => prefix_upper, options_ptr => &bridge.options_param_c, options_type_handle => &bridge.options_type_handle },
    ));
    emit_visitor_result_conversion(out, func, prefix_upper);
}

pub(super) fn gen_convert_with_visitor_internal_method(
    func: &FunctionDef,
    class_name: &str,
    prefix: &str,
    params: &BridgeParamContext<'_>,
    visitor_bridge: &VisitorFunctionBridge,
    cancellable: bool,
) -> String {
    let mut out = String::with_capacity(2048);
    let pu = prefix.to_uppercase();
    let options_set_handle = format!(
        "{}_OPTIONS_SET_{}",
        pu,
        visitor_bridge.options_field_native.to_uppercase()
    );
    let exc = format!("{class_name}Exception");
    emit_visitor_method_open(&mut out, func, prefix, &exc, params, visitor_bridge, cancellable);
    out.push('\n');
    emit_visitor_handle_setup(&mut out, &pu, &exc, visitor_bridge);
    super::error_catch::emit_visitor_operation_open(&mut out, &exc);
    emit_visitor_operation(
        &mut out,
        func,
        &pu,
        &options_set_handle,
        params,
        visitor_bridge,
        cancellable,
    );
    emit_visitor_cleanup(&mut out, &pu, &exc);

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visitor_cleanup_preserves_primary_and_attempts_every_release() {
        let func = FunctionDef {
            name: "convert".into(),
            return_type: TypeRef::Named("ResultRecord".into()),
            ..Default::default()
        };
        let bridge = VisitorFunctionBridge {
            options_param_java: "options".into(),
            options_param_c: "cOptions".into(),
            options_type_handle: "OPTIONS".into(),
            options_field_java: "visitor".into(),
            options_field_native: "visitor".into(),
            internal_method_name: "convertWithVisitorInternal".into(),
        };
        let params = BridgeParamContext {
            opaque_types: &AHashSet::new(),
            bridge_param_names: &HashSet::new(),
            bridge_type_aliases: &HashSet::new(),
            split_bytes: &SplitBytesTypes::default(),
            scalar_enums: &AHashSet::new(),
        };
        let generated = gen_convert_with_visitor_internal_method(&func, "SampleRs", "sample", &params, &bridge, false);

        let visitor_free = generated.find("SAMPLE_VISITOR_FREE.invoke").unwrap();
        let bridge_error = generated.find("bridge.rethrowVisitorError()").unwrap();
        assert!(visitor_free < bridge_error, "{generated}");
        assert!(
            generated.contains("operationFailure.addSuppressed(aggregate)"),
            "{generated}"
        );
    }

    /// Regression test for alef#1039: a visitor-backed method marshalled its input parameters with
    /// an empty split-bytes map, so a record whose byte field travels separately in the sync
    /// wrapper fell back to Jackson's integer array here. The two paths must agree. ~keep
    #[test]
    fn visitor_method_passes_a_split_bytes_record_through_the_byte_aware_entry_point() {
        use crate::backends::java::gen_bindings::marshal::{SplitBytesType, SplitBytesTypes};
        use crate::core::ir::ParamDef;

        let func = FunctionDef {
            name: "extract".into(),
            params: vec![ParamDef {
                name: "input".into(),
                ty: TypeRef::Named("Input".into()),
                ..Default::default()
            }],
            return_type: TypeRef::Named("ResultRecord".into()),
            ..Default::default()
        };
        let bridge = VisitorFunctionBridge {
            options_param_java: "options".into(),
            options_param_c: "cOptions".into(),
            options_type_handle: "OPTIONS".into(),
            options_field_java: "visitor".into(),
            options_field_native: "visitor".into(),
            internal_method_name: "extractWithVisitorInternal".into(),
        };
        let mut split_bytes = SplitBytesTypes::default();
        split_bytes.insert(
            "Input".into(),
            SplitBytesType {
                bytes_accessor: "bytes".into(),
                uri_accessor: None,
            },
        );
        let params = BridgeParamContext {
            opaque_types: &AHashSet::new(),
            bridge_param_names: &HashSet::new(),
            bridge_type_aliases: &HashSet::new(),
            split_bytes: &split_bytes,
            scalar_enums: &AHashSet::new(),
        };
        let generated = gen_convert_with_visitor_internal_method(&func, "SampleRs", "sample", &params, &bridge, false);

        assert!(
            generated.contains(
                "NativeLib.SAMPLE_INPUT_FROM_JSON_WITH_BYTES.invoke(cinputBytesSeg, (long) cinputBytes.length, cinputMetaSeg)"
            ),
            "a visitor method must use the byte-aware entry point for a split-bytes record:\n{generated}"
        );
        assert!(
            generated.contains("input.withoutBytes()"),
            "the metadata JSON must omit the byte payload:\n{generated}"
        );
        assert!(
            generated.contains("MAPPER.writeValueAsString(input.withoutBytes())"),
            "only the metadata JSON should remain for the byte-aware path:\n{generated}"
        );
    }
}
