//! Kotlin/Native binding generator — Phase 3.
//!
//! Emits Kotlin/Native source that calls into the cbindgen-produced C FFI library
//! via `kotlinx.cinterop.*`. The consumer pattern mirrors the Go and Zig backends:
//! use `config.ffi_prefix()`, `config.ffi_header_name()`, and `config.ffi_lib_name()`
//! as the single source of truth for symbol names and linking directives.

pub(crate) mod cinterop_def;
mod codec;
mod error_properties;
mod marshal;
mod methods;
pub(crate) mod native_build_gradle;
pub(crate) mod native_types;
mod result_presence;

pub(crate) use codec::Records;
pub(crate) use marshal::{ReturnKind, classify_return, enum_variants, peel};

use crate::codegen::c_consumer;
use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, EnumDef, FunctionDef, ParamDef, TypeDef, TypeRef};
use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::backends::kotlin::gen_bindings::{to_lower_camel, to_pascal_case};

/// Emit all Kotlin/Native files for the given API surface.
///
/// Returns three generated files:
/// 1. `packages/kotlin-native/src/nativeMain/kotlin/<package>/<Module>.kt`
/// 2. `packages/kotlin-native/<crate>.def`
/// 3. `packages/kotlin-native/build.gradle.kts`
pub fn emit(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    let kt = emit_kotlin_source(api, config)?;
    let def = cinterop_def::emit_def_file(config);
    let gradle = native_build_gradle::emit_gradle_build(config);

    let package = config.kotlin_package();
    let package_path = package.replace('.', "/");
    let module_name = to_pascal_case(&config.name);
    let crate_name = &config.name;

    let native_root = "packages/kotlin-native".to_string();

    let kt_path = PathBuf::from(&native_root)
        .join("src/nativeMain/kotlin")
        .join(&package_path)
        .join(format!("{module_name}.kt"));

    let def_path = PathBuf::from(&native_root).join(format!("{crate_name}.def"));
    let gradle_path = PathBuf::from(&native_root).join("build.gradle.kts");

    Ok(vec![
        GeneratedFile {
            path: kt_path,
            content: kt,
            generated_header: false,
        },
        GeneratedFile {
            path: def_path,
            content: def,
            generated_header: false,
        },
        GeneratedFile {
            path: gradle_path,
            content: gradle,
            generated_header: false,
        },
    ])
}

fn emit_kotlin_source(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<String> {
    let package = config.kotlin_package();
    let exclude_functions: std::collections::HashSet<&str> = config
        .kotlin
        .as_ref()
        .map(|c| c.exclude_functions.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let exclude_types: std::collections::HashSet<&str> = config
        .kotlin
        .as_ref()
        .map(|c| c.exclude_types.iter().map(String::as_str).collect())
        .unwrap_or_default();

    let mut imports: BTreeSet<String> = BTreeSet::new();
    imports.insert("import kotlinx.cinterop.*".to_string());
    imports.insert(format!("import {}.*", cinterop_def::package_name(config)));

    let enums = visible_enums(api, config);
    let exports = crate::backends::ffi::gen_bindings::exported_symbols(api, config)?;
    let excluded: Vec<String> = exclude_types.iter().map(|name| (*name).to_owned()).collect();
    let prefix = config.ffi_prefix();
    let records = Records::new(api, &enums, &excluded, &prefix, &exports);
    let taxonomy = api.error_taxonomy();
    let target = Crate {
        prefix: &prefix,
        errors: &api.errors,
        taxonomy: &taxonomy,
        enums: &enums,
        records: &records,
    };
    let methods = methods::emit(api, &excluded, &config.adapters, target);

    let mut body = String::new();

    for ty in api.types.iter().filter(|t| !exclude_types.contains(t.name.as_str())) {
        emit_class(ty, &records, methods.statics.contains(&ty.name), &mut body);
        body.push('\n');
    }

    for en in api.enums.iter().filter(|e| !exclude_types.contains(e.name.as_str())) {
        native_types::emit_native_enum(en, &package, &mut body);
        body.push('\n');
    }

    let captured = crate::codegen::error_gen::last_error_fields(&api.errors);
    for error in &api.errors {
        native_types::emit_native_error(error, &captured, &mut body);
        body.push('\n');
    }

    let visible_functions: Vec<&crate::core::ir::FunctionDef> = api
        .functions
        .iter()
        .filter(|f| !exclude_functions.contains(f.name.as_str()))
        .collect();

    body.push_str(&emit_native_object(
        "object_declaration.jinja",
        "",
        &visible_functions,
        &methods,
        target,
        config,
    ));

    let mut content = String::new();
    content.push_str(crate::core::hash::SELF_MARKING_HEADER_LINE);
    content.push_str("\n\n");
    content.push_str(FILE_OPT_IN);
    content.push_str(&crate::backends::kotlin::template_env::render(
        "package_declaration.jinja",
        crate::alef_context! {
            package => package,
        },
    ));
    content.push_str("\n\n");
    for import in &imports {
        content.push_str(import);
        content.push('\n');
    }
    content.push('\n');
    content.push_str(&body);
    Ok(content)
}

/// The opt-ins every file that calls cinterop needs.
pub(crate) const FILE_OPT_IN: &str =
    "@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class, ExperimentalUnsignedTypes::class)\n\n";

/// The structs and data enums `functions` pass or return.
fn used_records(functions: &[&FunctionDef], records: &Records<'_>) -> std::collections::BTreeSet<String> {
    functions
        .iter()
        .flat_map(|f| f.params.iter().map(|p| &p.ty).chain([&f.return_type]))
        .filter_map(|ty| match marshal::peel(ty).0 {
            TypeRef::Named(name) if records.get(name).is_some() => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// The enums a function may pass or return: those `[crates.kotlin]` does not exclude.
pub(crate) fn visible_enums(api: &ApiSurface, config: &ResolvedCrateConfig) -> Vec<EnumDef> {
    let excluded = config.kotlin.as_ref().map_or(&[][..], |kotlin| &kotlin.exclude_types);
    api.enums
        .iter()
        .filter(|en| !excluded.contains(&en.name))
        .cloned()
        .collect()
}

/// The `name: Type` list and return type of a wrapper, or why it cannot be written.
///
/// The Multiplatform `expect`, native `actual` and JVM `actual` declarations must be identical, so
/// all three take them from here. ~keep
pub(crate) fn wrapper_signature(f: &FunctionDef, enums: &[EnumDef]) -> Result<(Vec<String>, String), String> {
    // The Multiplatform layout carries no structs or data enums: its JVM side has no conversion.
    let records = Records::default();
    for p in &f.params {
        marshal::c_args(p, enums, &records)?;
    }
    let ret = marshal::classify_return(&f.return_type, enums, &records)?;
    Ok((f.params.iter().map(format_native_param).collect(), ret.kotlin_type))
}

/// A handle class for an opaque type, else the data class.
fn emit_class(ty: &TypeDef, records: &Records<'_>, has_statics: bool, out: &mut String) {
    if records.is_opaque(&ty.name) {
        let companion = if has_statics { "    companion object {}\n\n" } else { "" };
        out.push_str(&format!(
            "class {name} internal constructor(internal val handle: ULong) : AutoCloseable {{\n{companion}    \
             override fun close() {{\n        {free}(handle)\n    }}\n}}\n",
            name = ty.name,
            free = records.symbol(&ty.name, "free"),
        ));
        return;
    }
    if records.get(&ty.name).is_none() {
        native_types::emit_native_type(ty, out);
        return;
    }
    // Its methods are generated as extensions, so the class names none as missing.
    let data = TypeDef {
        methods: Vec::new(),
        ..ty.clone()
    };
    native_types::emit_native_type(&data, out);
    if has_statics {
        let end = out.trim_end().trim_end_matches(" {}").len();
        out.truncate(end);
        out.push_str(" {\n    companion object\n}\n");
    }
}

/// Emit the object holding the wrapper functions, the extension functions of `methods`, and the
/// converters all of them call.
///
/// A function with a shape that has no C conversion is omitted and named in a comment.
fn emit_native_object(
    declaration_template: &str,
    modifier: &str,
    functions: &[&FunctionDef],
    methods: &methods::Methods,
    target: Crate<'_>,
    config: &ResolvedCrateConfig,
) -> String {
    if functions.is_empty() && methods.code.is_empty() {
        return String::new();
    }
    let ffi_excluded: &[String] = config.ffi.as_ref().map_or(&[], |ffi| &ffi.exclude_functions);
    let mut out = String::new();
    let mut emitted = Vec::new();
    if !functions.is_empty() {
        out = crate::backends::kotlin::template_env::render(
            declaration_template,
            crate::alef_context! {
                name => to_pascal_case(&config.name),
            },
        );
    }
    for &f in functions {
        let result = if ffi_excluded.contains(&f.name) {
            Err("the FFI crate excludes it".to_owned())
        } else {
            emit_native_function(f, modifier, target, &mut out)
        };
        match result {
            Ok(()) => emitted.push(f),
            Err(reason) => {
                tracing::warn!(function = %f.name, %reason, "function omitted from the Kotlin/Native bindings");
                out.push_str(&format!("    // `{}` is not generated: {reason}.\n", f.name));
            }
        }
        out.push('\n');
    }
    if !functions.is_empty() {
        out.push_str("}\n\n");
    }
    out.push_str(&methods.code);
    let all: Vec<&FunctionDef> = emitted.into_iter().chain(&methods.signatures).collect();
    out.push_str(&marshal::enum_helpers(all.iter().copied(), target.enums, target.prefix));
    let mut used = used_records(&all, target.records);
    used.extend(methods.receivers.iter().cloned());
    out.push_str(&target.records.emit(&used));
    out
}

/// Emit the Multiplatform `actual object`, whose functions take no structs, data enums or handles.
pub(crate) fn emit_actual_object(
    functions: &[&FunctionDef],
    enums: &[EnumDef],
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> String {
    let prefix = config.ffi_prefix();
    let taxonomy = api.error_taxonomy();
    let records = Records::default();
    let target = Crate {
        prefix: &prefix,
        errors: &api.errors,
        taxonomy: &taxonomy,
        enums,
        records: &records,
    };
    let methods = methods::Methods::default();
    emit_native_object(
        "actual_object_declaration.jinja",
        "actual",
        functions,
        &methods,
        target,
        config,
    )
}

/// What every wrapper of one crate is emitted against.
#[derive(Clone, Copy)]
struct Crate<'a> {
    prefix: &'a str,
    errors: &'a [crate::core::ir::ErrorDef],
    taxonomy: &'a [crate::core::ir::ErrorTaxonomy],
    enums: &'a [EnumDef],
    records: &'a Records<'a>,
}

/// `modifier` precedes `fun`: empty, or `actual` with `suspend` where the function is async.
fn emit_native_function(f: &FunctionDef, modifier: &str, target: Crate<'_>, out: &mut String) -> Result<(), String> {
    let modifiers = if modifier.is_empty() {
        String::new()
    } else if f.is_async {
        format!("{modifier} suspend ")
    } else {
        format!("{modifier} ")
    };
    let callable = Callable {
        f,
        modifiers,
        name: to_lower_camel(&f.name),
        c_fn: c_consumer::free_function_symbol(target.prefix, &f.name),
        receiver: None,
        presence: true,
    };
    emit_wrapper(callable, target, out)
}

/// The receiver of an instance method: its C argument, and for a struct the statements building
/// and freeing its handle.
struct Receiver {
    arg: String,
    handle: Option<(String, String)>,
}

/// One C function and the Kotlin declaration that calls it.
struct Callable<'a> {
    f: &'a FunctionDef,
    modifiers: String,
    name: String,
    c_fn: String,
    receiver: Option<Receiver>,
    /// Whether the FFI crate may export a presence companion for it.
    presence: bool,
}

fn emit_wrapper(callable: Callable<'_>, target: Crate<'_>, out: &mut String) -> Result<(), String> {
    let Crate {
        prefix,
        errors,
        taxonomy,
        enums,
        records,
    } = target;
    let Callable {
        f,
        modifiers,
        name,
        c_fn,
        receiver,
        presence,
    } = callable;
    let has_receiver = receiver.is_some();
    let mut c_args: Vec<String> = receiver.iter().map(|r| r.arg.clone()).collect();
    for p in &f.params {
        c_args.extend(marshal::c_args(p, enums, records)?);
    }
    let ret = marshal::classify_return(&f.return_type, enums, records)?;
    let handles: Vec<(String, String)> = receiver
        .into_iter()
        .filter_map(|r| r.handle)
        .chain(f.params.iter().filter_map(|p| marshal::handle_setup(p, enums, records)))
        .collect();

    emit_function_doc(f, out);
    let params: Vec<String> = f.params.iter().map(format_native_param).collect();
    out.push_str(&crate::backends::kotlin::template_env::render(
        "native_function_header.jinja",
        crate::alef_context! {
            modifiers => modifiers,
            name => name,
            params => params.join(", "),
            return_type => &ret.kotlin_type,
        },
    ));
    // Inside `memScoped`, `this` is the scope.
    if has_receiver {
        out.push_str("        val _self = this\n");
    }
    out.push_str("        return memScoped {\n");
    for (setup, _) in &handles {
        out.push_str(&format!("            {setup}\n            try {{\n"));
    }

    let presence = result_presence::presence_capture(&f.return_type, &c_fn, &c_args).filter(|_| presence);
    if let Some(capture) = &presence {
        out.push_str(capture);
    }
    if matches!(ret.kind, marshal::ReturnKind::Bytes) {
        out.push_str(
            "            val _outPtr = alloc<CPointerVar<UByteVar>>()\n            \
             val _outLen = alloc<ULongVar>()\n            val _outCap = alloc<ULongVar>()\n",
        );
        c_args.extend(["_outPtr.ptr", "_outLen.ptr", "_outCap.ptr"].map(str::to_owned));
    }

    let call = format!("{c_fn}({})", c_args.join(", "));
    let unit = matches!(ret.kind, marshal::ReturnKind::Unit);
    // A unit call has no result, and a byte call's result is only a status.
    let template = if unit || matches!(ret.kind, marshal::ReturnKind::Bytes) {
        "native_call_only.jinja"
    } else {
        "native_result_assign.jinja"
    };
    out.push_str(&crate::backends::kotlin::template_env::render(
        template,
        crate::alef_context! {
            call => call,
        },
    ));
    if f.error_type.is_some() {
        emit_native_error_handling(f, prefix, errors, taxonomy, out);
    }
    let expr = marshal::return_expr(&ret, prefix, records);
    let expr = if presence.is_some() {
        result_presence::presence_conditional(&expr)
    } else {
        expr
    };
    out.push_str(&crate::backends::kotlin::template_env::render(
        "native_return_expr.jinja",
        crate::alef_context! {
            expr => expr,
        },
    ));
    for (_, free) in handles.iter().rev() {
        out.push_str(&format!(
            "            }} finally {{\n                {free}\n            }}\n"
        ));
    }
    out.push_str("        }\n");
    out.push_str("    }\n");
    Ok(())
}

fn emit_native_error_handling(
    f: &FunctionDef,
    prefix: &str,
    errors: &[crate::core::ir::ErrorDef],
    taxonomy: &[crate::core::ir::ErrorTaxonomy],
    out: &mut String,
) {
    let error_code_sym = c_consumer::last_error_code_symbol(prefix);
    let error_context_sym = c_consumer::last_error_context_symbol(prefix);
    out.push_str(&crate::backends::kotlin::template_env::render(
        "native_error_code_check.jinja",
        crate::alef_context! {
            error_code_sym => error_code_sym,
        },
    ));
    out.push_str("            if (_code != 0) {\n");
    out.push_str(&crate::backends::kotlin::template_env::render(
        "native_error_message.jinja",
        crate::alef_context! {
            error_context_sym => error_context_sym,
        },
    ));
    if let Some(error_type) = f.error_type.as_deref()
        && let Some(error) = errors
            .iter()
            .find(|error| error.name == error_type.rsplit("::").next().unwrap_or(error_type))
    {
        let captured = crate::codegen::error_gen::last_error_fields(errors);
        let assignments: Vec<String> = error_properties::properties(error, &captured)
            .iter()
            .map(|property| error_properties::assignment(property, prefix))
            .collect();
        for variant in error.variants.iter().filter(|variant| variant.is_unit) {
            let Some(metadata) = taxonomy
                .iter()
                .find(|entry| entry.error_type == error.rust_path && entry.variant == variant.name)
            else {
                continue;
            };
            if assignments.is_empty() {
                out.push_str(&format!(
                    "                if (_code == {}) throw {}.{}\n",
                    metadata.code, error.name, variant.name
                ));
            } else {
                out.push_str(&format!(
                    "                if (_code == {}) throw {}.{}().also {{\n",
                    metadata.code, error.name, variant.name
                ));
                for assignment in &assignments {
                    out.push_str(&format!("                    {assignment}\n"));
                }
                out.push_str("                }\n");
            }
        }
    }
    out.push_str(&format!(
        "                if (_code == {}) throw kotlin.coroutines.cancellation.CancellationException(_msg)\n",
        crate::core::ir::ApiSurface::FFI_ERROR_CODE_CANCELLED
    ));
    out.push_str("                throw RuntimeException(\"[${_code}] ${_msg}\")\n");
    out.push_str("            }\n");
}

fn emit_function_doc(f: &FunctionDef, out: &mut String) {
    if !f.doc.is_empty() {
        let doc_lines: Vec<String> = f.doc.lines().map(ToString::to_string).collect();
        out.push_str(&crate::backends::kotlin::template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "    ",
                lines => doc_lines,
            },
        ));
    }
}

fn format_native_param(p: &ParamDef) -> String {
    let ty_str = native_param_type_str(&p.ty, p.optional);
    format!("{}: {}", to_lower_camel(&p.name), ty_str)
}

/// The Kotlin/Native type used at the wrapper boundary for a function parameter.
///
/// `String`, `Path`, `Bytes`, `Vec`, `Map` → `String` (caller supplies value;
/// String/Path are converted to `cstr`, Bytes/Vec/Map are passed as JSON strings).
fn native_param_type_str(ty: &TypeRef, optional: bool) -> String {
    let inner = match ty {
        TypeRef::String | TypeRef::Path | TypeRef::Char | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) => {
            "String".to_string()
        }
        TypeRef::Bytes => "ByteArray".to_string(),
        TypeRef::Optional(inner) => return format!("{}?", native_param_type_str(inner, false)),
        other => native_type_str(other, false),
    };
    if optional { format!("{inner}?") } else { inner }
}

/// Kotlin/Native type for struct fields (same as JVM type; cinterop types are
/// used only inside function bodies, not in data class declarations).
pub(crate) fn native_type_str(ty: &TypeRef, optional: bool) -> String {
    use crate::core::ir::PrimitiveType;
    let inner = match ty {
        TypeRef::Primitive(p) => match p {
            PrimitiveType::Bool => "Boolean".to_string(),
            PrimitiveType::U8 | PrimitiveType::I8 => "Byte".to_string(),
            PrimitiveType::U16 | PrimitiveType::I16 => "Short".to_string(),
            PrimitiveType::U32 | PrimitiveType::I32 => "Int".to_string(),
            PrimitiveType::U64 | PrimitiveType::I64 | PrimitiveType::Usize | PrimitiveType::Isize => "Long".to_string(),
            PrimitiveType::F32 => "Float".to_string(),
            PrimitiveType::F64 => "Double".to_string(),
        },
        TypeRef::String | TypeRef::Json => "String".to_string(),
        TypeRef::Path => "String".to_string(),
        TypeRef::Char => "Char".to_string(),
        TypeRef::Bytes => "ByteArray".to_string(),
        TypeRef::Unit => "Unit".to_string(),
        TypeRef::Duration => "Long".to_string(),
        TypeRef::Named(name) => name.clone(),
        TypeRef::Optional(inner) => return format!("{}?", native_type_str(inner, false)),
        TypeRef::Vec(inner) => format!("List<{}>", native_type_str(inner, false)),
        TypeRef::Map(k, v) => format!("Map<{}, {}>", native_type_str(k, false), native_type_str(v, false)),
    };
    if optional { format!("{inner}?") } else { inner }
}

#[cfg(test)]
mod typed_error_tests {
    use super::*;
    use crate::core::ir::PrimitiveType;

    #[test]
    fn native_function_maps_taxonomy_code_to_unit_variant() {
        let error = crate::core::ir::ErrorDef {
            exception_base: None,
            name: "RequestError".to_string(),
            rust_path: "sample::RequestError".to_string(),
            variants: vec![crate::core::ir::ErrorVariant {
                error_code: Some(100),
                name: "InvalidInput".to_string(),
                is_unit: true,
                ..Default::default()
            }],
            original_rust_path: String::new(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        };
        let function = FunctionDef {
            name: "execute".to_string(),
            rust_path: "sample::execute".to_string(),
            return_type: TypeRef::Unit,
            error_type: Some("RequestError".to_string()),
            ..Default::default()
        };
        let taxonomy = error.variants[0]
            .taxonomy(&error.rust_path)
            .expect("explicit test error code");
        let mut output = String::new();

        emit_native_function(
            &function,
            "",
            Crate {
                prefix: "sample",
                errors: std::slice::from_ref(&error),
                taxonomy: std::slice::from_ref(&taxonomy),
                enums: &[],
                records: &Default::default(),
            },
            &mut output,
        )
        .expect("supported shape");

        assert!(output.contains(&format!(
            "if (_code == {}) throw RequestError.InvalidInput",
            taxonomy.code
        )));
        assert!(output.contains("throw RuntimeException(\"[${_code}] ${_msg}\")"));
    }

    #[test]
    fn a_thrown_native_error_carries_the_values_of_its_methods() {
        let method = |name: &str, return_type| crate::core::ir::MethodDef {
            name: name.to_string(),
            return_type,
            ..Default::default()
        };
        let error = crate::core::ir::ErrorDef {
            exception_base: None,
            name: "RequestError".to_string(),
            rust_path: "sample::RequestError".to_string(),
            variants: vec![crate::core::ir::ErrorVariant {
                name: "InvalidInput".to_string(),
                is_unit: true,
                error_code: Some(1500),
                ..Default::default()
            }],
            original_rust_path: String::new(),
            doc: String::new(),
            methods: vec![
                method("status_code", TypeRef::Primitive(PrimitiveType::U16)),
                method("error_type", TypeRef::String),
                method("retry_after", TypeRef::Optional(Box::new(TypeRef::Duration))),
            ],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        };
        let function = FunctionDef {
            name: "execute".to_string(),
            rust_path: "sample::execute".to_string(),
            return_type: TypeRef::Unit,
            error_type: Some("RequestError".to_string()),
            ..Default::default()
        };
        let taxonomy = error.variants[0]
            .taxonomy(&error.rust_path)
            .expect("explicit test error code");
        let mut output = String::new();

        emit_native_function(
            &function,
            "",
            Crate {
                prefix: "sample",
                errors: std::slice::from_ref(&error),
                taxonomy: std::slice::from_ref(&taxonomy),
                enums: &[],
                records: &Default::default(),
            },
            &mut output,
        )
        .expect("supported shape");

        assert!(output.contains("throw RequestError.InvalidInput().also {"), "{output}");
        for read in [
            "it.statusCode = sample_last_error_status_code().toInt()",
            "it.errorType = sample_last_error_error_type()?.toKString() ?: \"\"",
            "it.retryAfter = sample_last_error_retry_after()",
        ] {
            assert!(output.contains(read), "{read} is missing:\n{output}");
        }
    }

    #[test]
    fn native_function_uses_generic_fallback_for_unnumbered_variant() {
        let error = crate::core::ir::ErrorDef {
            exception_base: None,
            name: "RequestError".to_string(),
            rust_path: "sample::RequestError".to_string(),
            variants: vec![crate::core::ir::ErrorVariant {
                name: "InvalidInput".to_string(),
                is_unit: true,
                ..Default::default()
            }],
            original_rust_path: String::new(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        };
        let function = FunctionDef {
            name: "execute".to_string(),
            rust_path: "sample::execute".to_string(),
            return_type: TypeRef::Unit,
            error_type: Some("RequestError".to_string()),
            ..Default::default()
        };
        let mut output = String::new();

        emit_native_function(
            &function,
            "",
            Crate {
                prefix: "sample",
                errors: std::slice::from_ref(&error),
                taxonomy: &[],
                enums: &[],
                records: &Default::default(),
            },
            &mut output,
        )
        .expect("supported shape");

        assert!(!output.contains("throw RequestError.InvalidInput"));
        assert!(output.contains("throw RuntimeException(\"[${_code}] ${_msg}\")"));
        assert!(
            output.contains("if (_code == 5) throw kotlin.coroutines.cancellation.CancellationException(_msg)"),
            "FFI cancellation must not surface as the generic RuntimeException:\n{output}"
        );
    }
}

#[cfg(test)]
mod duration_argument_tests {
    use super::marshal::c_args;
    use crate::core::ir::{ParamDef, TypeRef};

    fn duration(optional: bool) -> ParamDef {
        ParamDef {
            name: "retry_after".to_owned(),
            ty: TypeRef::Duration,
            optional,
            ..ParamDef::default()
        }
    }

    #[test]
    fn should_send_the_maximum_when_an_optional_duration_is_absent() {
        assert_eq!(
            c_args(&duration(true), &[], &Default::default()).expect("supported"),
            ["retryAfter?.toULong() ?: ULong.MAX_VALUE"]
        );
    }

    #[test]
    fn should_convert_a_required_duration_to_the_unsigned_c_type() {
        assert_eq!(
            c_args(&duration(false), &[], &Default::default()).expect("supported"),
            ["retryAfter.toULong()"]
        );
    }
}
