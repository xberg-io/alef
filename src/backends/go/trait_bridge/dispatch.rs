use super::helpers::{
    DecodeFailure, c_callback_return_type, callback_has_error_out, capitalize, direct_c_type, gen_param_conversion,
    rust_to_c_type, trampoline_assertion_type,
};
use crate::core::ir::{MethodDef, TypeRef};
use heck::ToPascalCase;

/// Emit a deferred `recover()` guard at the top of an exported cgo callback.
///
/// A Go panic must not unwind across the cgo boundary into the Rust caller —
/// that aborts the whole process. The trampoline signatures use a named return
/// value (`ret`) so the deferred closure can substitute a result: fallible
/// slots surface the panic through `outError` (status 1), infallible slots log
/// to stderr and return the zero value.
fn gen_panic_recovery(out: &mut String, trait_pascal: &str, method_pascal: &str, fallible: bool, returns_void: bool) {
    out.push_str("\tdefer func() {\n");
    out.push_str("\t\tif r := recover(); r != nil {\n");
    if fallible {
        out.push_str(&format!(
            "\t\t\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host '{method_pascal}' panicked:\", r)\n"
        ));
        out.push_str("\t\t\t*outError = C.CString(fmt.Sprint(r))\n");
        out.push_str("\t\t\tret = 1\n");
    } else {
        out.push_str(&format!(
            "\t\t\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host '{method_pascal}' panicked; returning default:\", r)\n"
        ));
        if !returns_void {
            out.push_str("\t\t\tret = 0\n");
        }
    }
    out.push_str("\t\t}\n");
    out.push_str("\t}()\n");
    out.push('\n');
}

/// Generate one trampoline function (implementation without //export).
/// The //export declaration is in binding.go to avoid duplicate definitions.
pub(super) fn gen_trampoline(
    out: &mut String,
    trait_name: &str,
    trait_pascal: &str,
    method: &MethodDef,
    writeback: Option<&str>,
    forwardable_defaulted: bool,
    sum_types: &std::collections::HashSet<String>,
) {
    let method_pascal = method.name.to_pascal_case();
    let export_name = format!("go{}{}", trait_pascal, method_pascal);

    let mut params = vec!["userData C.uintptr_t".to_string()];
    for p in &method.params {
        let c_type = rust_to_c_type(&p.ty);
        params.push(format!("{} {}", p.name, c_type));
        if matches!(p.ty, TypeRef::Bytes) {
            params.push(format!("{}Len C.size_t", p.name));
        }
        if writeback == Some(p.name.as_str()) {
            params.push(format!("out{} **C.char", capitalize(&p.name)));
        }
    }

    let direct_type = direct_c_type(method);
    let is_direct = direct_type.is_some();
    let has_error_out = callback_has_error_out(method);
    let go_return_type = c_callback_return_type(method);
    let returns_void = go_return_type == "void";
    if crate::backends::ffi::trait_bridge::returns_byte_buffer(&method.return_type) {
        params.push("outResult **C.uint8_t".to_string());
        params.push("outResultLen *C.size_t".to_string());
    } else if !is_direct && !matches!(method.return_type, TypeRef::Unit) {
        params.push("outResult **C.char".to_string());
    }
    if has_error_out {
        params.push("outError **C.char".to_string());
    }

    out.push_str(&crate::backends::go::template_env::render(
        "trampoline_signature.jinja",
        crate::alef_context! {
            name => export_name,
            params => params,
            return_type => go_return_type,
        },
    ));
    out.push('\n');

    let fallible = method.error_type.is_some();
    gen_panic_recovery(out, trait_pascal, &method_pascal, fallible, returns_void);

    out.push_str("\thandle := cgo.Handle(userData)\n");
    let assertion_type = trampoline_assertion_type(trait_name, trait_pascal, method, forwardable_defaulted);
    out.push_str(&crate::backends::go::template_env::render(
        "handle_type_assertion.jinja",
        crate::alef_context! {
            type_name => &assertion_type,
        },
    ));
    out.push('\n');
    out.push_str("\tif !ok {\n");
    if fallible {
        out.push_str(&format!(
            "\t\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host '{method_pascal}' called with an invalid handle\")\n"
        ));
        out.push_str("\t\t*outError = C.CString(\"invalid handle\")\n");
        out.push_str("\t\treturn 1\n");
    } else {
        out.push_str(&format!(
            "\t\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host '{method_pascal}' called with an invalid handle; returning default\")\n"
        ));
        out.push_str(if returns_void { "\t\treturn\n" } else { "\t\treturn 0\n" });
    }
    out.push_str("\t}\n");
    out.push('\n');

    for p in &method.params {
        gen_param_conversion(
            out,
            p,
            &DecodeFailure {
                trait_pascal,
                method: &method_pascal,
                direct: !has_error_out,
                returns_void,
                sum_types,
            },
        );
    }

    let mut call_args = Vec::new();
    for p in &method.params {
        if writeback == Some(p.name.as_str()) {
            // The generated interface method takes the write-back DTO by pointer so the host can
            // mutate the trampoline's local copy in place; marshal it afterwards.
            call_args.push(format!("&go{}", capitalize(&p.name)));
        } else {
            call_args.push(format!("go{}", capitalize(&p.name)));
        }
    }

    out.push_str("\t// Call the method\n");
    if method.error_type.is_some() {
        match &method.return_type {
            TypeRef::Unit => {
                out.push_str(&crate::backends::go::template_env::render(
                    "impl_method_call_err.jinja",
                    crate::alef_context! {
                        method => method.name.to_pascal_case(),
                        args => call_args.join(", "),
                    },
                ));
                out.push('\n');
            }
            _ => {
                out.push_str(&crate::backends::go::template_env::render(
                    "impl_method_call_result_err.jinja",
                    crate::alef_context! {
                        method => method.name.to_pascal_case(),
                        args => call_args.join(", "),
                    },
                ));
                out.push('\n');
            }
        }
        out.push_str("\tif err != nil {\n");
        out.push_str("\t\tcErr := C.CString(err.Error())\n");
        out.push_str("\t\t*outError = cErr\n");
        out.push_str("\t\treturn 1\n");
        out.push_str("\t}\n");

        if !matches!(&method.return_type, TypeRef::Unit) {
            gen_result_conversion(out, method, trait_pascal, direct_type.as_deref());
        }
    } else if matches!(method.return_type, TypeRef::Unit) {
        // Unit methods have no result to bind, including when a write-back is requested.
        out.push_str(&format!(
            "\t\timpl.{}({})\n",
            method.name.to_pascal_case(),
            call_args.join(", ")
        ));
    } else {
        out.push_str(&crate::backends::go::template_env::render(
            "impl_method_call_result.jinja",
            crate::alef_context! {
                method => method.name.to_pascal_case(),
                args => call_args.join(", "),
            },
        ));
        out.push('\n');

        if !matches!(&method.return_type, TypeRef::Unit) {
            gen_result_conversion(out, method, trait_pascal, direct_type.as_deref());
        }
    }

    if let Some(name) = writeback {
        let local = format!("go{}", capitalize(name));
        let out_name = format!("out{}", capitalize(name));
        out.push_str(&format!("\tif {out_name} != nil {{\n"));
        out.push_str(&format!("\t\tjsonBytes, alefMarshalErr := json.Marshal({local})\n"));
        let what = format!("write-back '{name}'");
        gen_marshal_failure(
            out,
            "\t\t",
            trait_pascal,
            &method_pascal,
            &what,
            fallible,
            has_error_out,
        );
        out.push_str(&format!("\t\t*{out_name} = C.CString(string(jsonBytes))\n"));
        out.push_str("\t}\n");
    }

    if !is_direct && !returns_void {
        out.push_str("\treturn 0  // success\n");
    }
    out.push_str("}\n");
    out.push('\n');
}

/// Marshal a Go callback result into the C out-result slot, or return it directly.
///
/// For simple primitives (bool, i32, etc.), return the value directly as a C type.
/// For complex types (String, Path, Vec, struct, etc.), marshal into the out_result slot.
///
/// The Rust FFI side decodes String/Path/Char callback returns as raw UTF-8 C strings,
/// while Json/Named/Vec/Map returns are parsed as JSON payloads. Keep those contracts
/// separate so string-like returns are not accidentally JSON-quoted and raw JSON payloads
/// are not double-encoded.
fn gen_result_conversion(out: &mut String, method: &MethodDef, trait_pascal: &str, direct_type: Option<&str>) {
    let return_type = &method.return_type;
    if let Some(direct_type) = direct_type {
        match return_type {
            TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => {
                out.push_str("\tif callbackResult {\n");
                out.push_str("\t\treturn 1\n");
                out.push_str("\t}\n");
                out.push_str("\treturn 0\n");
            }
            _ => out.push_str(&format!("\treturn C.{direct_type}(callbackResult)\n")),
        }
    } else if crate::backends::ffi::trait_bridge::returns_byte_buffer(return_type) {
        // `C.CBytes` allocates even for an empty slice: a null pointer means "no value". ~keep
        let optional = matches!(return_type, TypeRef::Optional(_));
        let value = if optional { "*callbackResult" } else { "callbackResult" };
        if optional {
            out.push_str(
                "\tif callbackResult == nil {\n\t\t*outResult = nil\n\t\t*outResultLen = 0\n\t\treturn 0\n\t}\n",
            );
        }
        out.push_str(&format!("\t*outResult = (*C.uint8_t)(C.CBytes({value}))\n"));
        out.push_str(&format!("\t*outResultLen = C.size_t(len({value}))\n"));
    } else {
        match return_type {
            TypeRef::String | TypeRef::Char | TypeRef::Path => {
                out.push_str("\tcResult := C.CString(callbackResult)\n");
                out.push_str("\t*outResult = cResult\n");
            }
            TypeRef::Json => {
                out.push_str("\tcResult := C.CString(string(callbackResult))\n");
                out.push_str("\t*outResult = cResult\n");
            }
            _ => {
                out.push_str("\tjsonBytes, alefMarshalErr := json.Marshal(callbackResult)\n");
                let method_pascal = method.name.to_pascal_case();
                let fallible = method.error_type.is_some();
                gen_marshal_failure(out, "\t", trait_pascal, &method_pascal, "result", fallible, true);
                out.push_str("\tcResult := C.CString(string(jsonBytes))\n");
                out.push_str("\t*outResult = cResult\n");
            }
        }
    }
}

/// Fail the callback when `json.Marshal` failed, rather than hand Rust an empty string.
///
/// Rust discards the status of an infallible method and returns its default, so the Go side logs it.
/// A slot without `outError` is an infallible unit one, which returns nothing: the reply slot stays
/// null and Rust keeps the original value.
fn gen_marshal_failure(
    out: &mut String,
    indent: &str,
    trait_pascal: &str,
    method_pascal: &str,
    what: &str,
    fallible: bool,
    has_out_error: bool,
) {
    out.push_str(&format!("{indent}if alefMarshalErr != nil {{\n"));
    if !fallible {
        out.push_str(&format!(
            "{indent}\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host '{method_pascal}' failed to marshal {what}:\", alefMarshalErr)\n"
        ));
    }
    if has_out_error {
        out.push_str(&format!(
            "{indent}\tif outError != nil {{\n{indent}\t\t*outError = C.CString(alefMarshalErr.Error())\n{indent}\t}}\n"
        ));
        out.push_str(&format!("{indent}\treturn 1\n{indent}}}\n"));
    } else {
        out.push_str(&format!("{indent}\treturn\n{indent}}}\n"));
    }
}

/// Generate trampolines for plugin methods: Name, Version, Initialize, Shutdown.
pub(super) fn gen_plugin_trampolines(out: &mut String, trait_name: &str, trait_pascal: &str, lifecycle: bool) {
    if lifecycle {
        gen_lifecycle_trampolines(out, trait_name, trait_pascal);
    }
    gen_release_trampolines(out, trait_pascal);
}

fn gen_lifecycle_trampolines(out: &mut String, trait_name: &str, trait_pascal: &str) {
    out.push_str(&crate::backends::go::template_env::render(
        "export_marker.jinja",
        crate::alef_context! {
            name => format!("go{trait_pascal}Name"),
        },
    ));
    out.push_str(&crate::backends::go::template_env::render(
        "plugin_method_trampoline_header.jinja",
        crate::alef_context! {
            pascal => &trait_pascal,
            method => "Name",
            params => "userData C.uintptr_t, outResult **C.char, outError **C.char",
        },
    ));
    out.push('\n');
    gen_panic_recovery(out, trait_pascal, "Name", true, false);
    out.push_str("\thandle := cgo.Handle(userData)\n");
    out.push_str(&crate::backends::go::template_env::render(
        "handle_type_assertion.jinja",
        crate::alef_context! {
            type_name => trait_name,
        },
    ));
    out.push('\n');
    out.push_str("\tif !ok {\n");
    out.push_str(&format!(
        "\t\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host 'Name' called with an invalid handle\")\n"
    ));
    out.push_str("\t\t*outError = C.CString(\"invalid handle\")\n");
    out.push_str("\t\treturn 1\n");
    out.push_str("\t}\n");
    out.push_str("\tname := impl.Name()\n");
    out.push_str("\tcName := C.CString(name)\n");
    out.push_str("\t*outResult = cName\n");
    out.push_str("\treturn 0\n");
    out.push_str("}\n");
    out.push('\n');

    out.push_str(&crate::backends::go::template_env::render(
        "export_marker.jinja",
        crate::alef_context! {
            name => format!("go{trait_pascal}Version"),
        },
    ));
    out.push_str(&crate::backends::go::template_env::render(
        "plugin_method_trampoline_header.jinja",
        crate::alef_context! {
            pascal => &trait_pascal,
            method => "Version",
            params => "userData C.uintptr_t, outResult **C.char, outError **C.char",
        },
    ));
    out.push('\n');
    gen_panic_recovery(out, trait_pascal, "Version", true, false);
    out.push_str("\thandle := cgo.Handle(userData)\n");
    out.push_str(&crate::backends::go::template_env::render(
        "handle_type_assertion.jinja",
        crate::alef_context! {
            type_name => trait_name,
        },
    ));
    out.push('\n');
    out.push_str("\tif !ok {\n");
    out.push_str(&format!(
        "\t\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host 'Version' called with an invalid handle\")\n"
    ));
    out.push_str("\t\t*outError = C.CString(\"invalid handle\")\n");
    out.push_str("\t\treturn 1\n");
    out.push_str("\t}\n");
    out.push_str("\tversion := impl.Version()\n");
    out.push_str("\tcVersion := C.CString(version)\n");
    out.push_str("\t*outResult = cVersion\n");
    out.push_str("\treturn 0\n");
    out.push_str("}\n");
    out.push('\n');

    out.push_str(&crate::backends::go::template_env::render(
        "export_marker.jinja",
        crate::alef_context! {
            name => format!("go{trait_pascal}Initialize"),
        },
    ));
    out.push_str(&crate::backends::go::template_env::render(
        "plugin_method_trampoline_header.jinja",
        crate::alef_context! {
            pascal => &trait_pascal,
            method => "Initialize",
            params => "userData C.uintptr_t, outError **C.char",
        },
    ));
    out.push('\n');
    gen_panic_recovery(out, trait_pascal, "Initialize", true, false);
    out.push_str("\thandle := cgo.Handle(userData)\n");
    out.push_str(&crate::backends::go::template_env::render(
        "handle_type_assertion.jinja",
        crate::alef_context! {
            type_name => trait_name,
        },
    ));
    out.push('\n');
    out.push_str("\tif !ok {\n");
    out.push_str(&format!(
        "\t\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host 'Initialize' called with an invalid handle\")\n"
    ));
    out.push_str("\t\t*outError = C.CString(\"invalid handle\")\n");
    out.push_str("\t\treturn 1\n");
    out.push_str("\t}\n");
    out.push_str("\terr := impl.Initialize()\n");
    out.push_str("\tif err != nil {\n");
    out.push_str("\t\tcErr := C.CString(err.Error())\n");
    out.push_str("\t\t*outError = cErr\n");
    out.push_str("\t\treturn 1\n");
    out.push_str("\t}\n");
    out.push_str("\treturn 0\n");
    out.push_str("}\n");
    out.push('\n');

    out.push_str(&crate::backends::go::template_env::render(
        "export_marker.jinja",
        crate::alef_context! {
            name => format!("go{trait_pascal}Shutdown"),
        },
    ));
    out.push_str(&crate::backends::go::template_env::render(
        "plugin_method_trampoline_header.jinja",
        crate::alef_context! {
            pascal => &trait_pascal,
            method => "Shutdown",
            params => "userData C.uintptr_t, outError **C.char",
        },
    ));
    out.push('\n');
    gen_panic_recovery(out, trait_pascal, "Shutdown", true, false);
    out.push_str("\thandle := cgo.Handle(userData)\n");
    out.push_str(&crate::backends::go::template_env::render(
        "handle_type_assertion.jinja",
        crate::alef_context! {
            type_name => trait_name,
        },
    ));
    out.push('\n');
    out.push_str("\tif !ok {\n");
    out.push_str(&format!(
        "\t\tfmt.Fprintln(os.Stderr, \"[{trait_pascal}Bridge] host 'Shutdown' called with an invalid handle\")\n"
    ));
    out.push_str("\t\t*outError = C.CString(\"invalid handle\")\n");
    out.push_str("\t\treturn 1\n");
    out.push_str("\t}\n");
    out.push_str("\terr := impl.Shutdown()\n");
    out.push_str("\tif err != nil {\n");
    out.push_str("\t\tcErr := C.CString(err.Error())\n");
    out.push_str("\t\t*outError = cErr\n");
    out.push_str("\t\treturn 1\n");
    out.push_str("\t}\n");
    out.push_str("\treturn 0\n");
    out.push_str("}\n");
    out.push('\n');
}

/// The destructors every vtable carries, with or without a `super_trait`.
fn gen_release_trampolines(out: &mut String, trait_pascal: &str) {
    out.push_str(&crate::backends::go::template_env::render(
        "export_marker.jinja",
        crate::alef_context! {
            name => format!("go{trait_pascal}FreeUserData"),
        },
    ));
    out.push_str(&crate::backends::go::template_env::render(
        "plugin_free_user_data_func.jinja",
        crate::alef_context! {
            pascal => &trait_pascal,
        },
    ));
    out.push('\n');
    out.push_str("\t// No-op to avoid cleanup-queue panics. Handles cleaned in Unregister().\n");
    out.push_str("}\n");
    out.push('\n');

    out.push_str(&crate::backends::go::template_env::render(
        "export_marker.jinja",
        crate::alef_context! {
            name => format!("go{trait_pascal}FreeString"),
        },
    ));
    out.push_str(&crate::backends::go::template_env::render(
        "trait_free_string_func.jinja",
        crate::alef_context! {
            trait_pascal => &trait_pascal,
        },
    ));
}
