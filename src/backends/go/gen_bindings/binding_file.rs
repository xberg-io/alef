use super::constructors::gen_go_opaque_constructor;
use super::functions::{
    gen_adapter_wrapper, gen_capsule_function_wrapper, gen_convert_with_visitor_wrapper, gen_function_wrapper,
};
use super::methods::{StreamingWrapperCtx, gen_method_wrapper, gen_streaming_method_wrapper, split_bytes_inputs};
use super::types::{
    gen_adjacent_tagged_marshal_helper_with_aliases, gen_c_string_bytes_helper, gen_config_options,
    gen_duration_millis_helper, gen_enum_type, gen_last_error_helper, gen_last_error_wrap_helper, gen_opaque_type,
    gen_opaque_type_free_only, gen_ptr_helper, gen_struct_type, gen_unmarshal_bytes_helper, go_struct_field_names,
    primary_go_error,
};
use crate::codegen::naming::{field_uses_duration_map_wire, go_type_name, to_go_name};
use crate::core::config::{AdapterPattern, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::{ApiSurface, TypeRef};
use std::collections::HashSet;

/// Strip trailing whitespace from every line and ensure the file ends with a single newline.
pub(super) fn strip_trailing_whitespace(content: &str) -> String {
    let mut result: String = content
        .lines()
        .map(|line| line.trim_end())
        .collect::<Vec<_>>()
        .join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// Sort key for a rendered Go import line (`"path"` or `alias "path"`): the text between the
/// first pair of double quotes, matching gofmt's own import-sort rule of ordering by import
/// path and ignoring any alias prefix. Falls back to the whole line for a malformed line (no
/// quotes) so a bad input degrades to a stable, if unhelpful, sort rather than panicking.
pub(super) fn go_import_sort_key(line: &str) -> &str {
    let after_open = line.find('"').map(|i| &line[i + 1..]).unwrap_or(line);
    after_open.find('"').map(|i| &after_open[..i]).unwrap_or(after_open)
}

fn body_uses_qualified_name(body: &str, qualified_name: &str) -> bool {
    body.lines().any(|line| {
        line.split("//")
            .next()
            .is_some_and(|code| code.contains(qualified_name))
    })
}

/// Run `gofmt -s` on generated Go code. Falls back to the original if gofmt is unavailable.
pub(super) fn format_go_code(code: &str) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let child = Command::new("gofmt")
        .arg("-s")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    match child {
        Ok(mut c) => {
            if let Some(ref mut stdin) = c.stdin.take() {
                let _ = stdin.write_all(code.as_bytes());
            }
            match c.wait_with_output() {
                Ok(output) if output.status.success() => {
                    String::from_utf8(output.stdout).unwrap_or_else(|_| code.to_string())
                }
                _ => code.to_string(),
            }
        }
        Err(_) => code.to_string(),
    }
}

/// Returns true if a `TypeRef::Named` type comes from `api.enums` (either unit or data enum)
/// and therefore does not have `_from_json`/`_to_json`/`_free` FFI helpers.
///
/// Only types in `api.types` (non-opaque struct types) have these helpers in the C header.
pub(super) fn is_ffi_enum_type(name: &str, ffi_enum_names: &HashSet<String>) -> bool {
    ffi_enum_names.contains(name)
}

/// Returns true if a function references an enum for which the FFI header lacks
/// `_from_json`/`_to_json`/`_free` helpers, as a parameter or return type.
///
/// Unit-variant enums (in `ffi_param_enum_names`) cross as i32, and a serde data enum crosses as a
/// handle built from JSON. Any other enum cannot be generated and is skipped.
fn uses_ffi_enum_type(
    func_params: &[crate::core::ir::ParamDef],
    return_type: &TypeRef,
    ffi_enum_names: &HashSet<String>,
    ffi_param_enum_names: &HashSet<String>,
    opaque_names: &std::collections::HashSet<&str>,
) -> bool {
    let named_is_problem =
        |n: &str| is_ffi_enum_type(n, ffi_enum_names) && !ffi_param_enum_names.contains(n) && !opaque_names.contains(n);
    let return_uses = match return_type {
        TypeRef::Named(n) => named_is_problem(n),
        TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Named(n) if named_is_problem(n)),
        _ => false,
    };
    if return_uses {
        return true;
    }
    func_params.iter().any(|p| match &p.ty {
        TypeRef::Named(n) => named_is_problem(n),
        TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Named(n) if named_is_problem(n)),
        _ => false,
    })
}

/// Rewrite every decode into a sealed-interface result to its `Unmarshal{Type}` function:
/// `encoding/json` cannot fill a non-empty interface.
fn decode_sum_types(body: &mut String, sum_types: &std::collections::HashSet<&str>) {
    for name in sum_types {
        let go_name = crate::codegen::naming::go_type_name(name);
        let declaration = format!("var result {go_name}\n");
        let mut from = 0;
        while let Some(start) = body[from..].find(&declaration).map(|at| at + from) {
            let next = start + declaration.len();
            let line_end = body[next..].find('\n').map_or(body.len(), |at| next + at);
            let line = &body[next..line_end];
            from = next;
            let Some((source, on_error)) = line
                .trim_start()
                .strip_prefix("if err := json.Unmarshal(")
                .and_then(|rest| rest.split_once(", &result); err != nil {"))
            else {
                continue;
            };
            // A fallible return opens a block; an infallible one closes it on the same line. ~keep
            let replacement = format!("result, err := Unmarshal{go_name}({source})\n\tif err != nil {{{on_error}");
            body.replace_range(start..line_end, &replacement);
        }
    }
}

/// True if any non-opaque type in `api` has a `Duration`-typed struct field that is actually
/// emitted as `DurationMillis`.
///
/// Decides whether the generated file needs the package-level `DurationMillis` wire
/// helper (see [`gen_duration_millis_helper`]) and, in turn, the `encoding/json` import
/// it depends on.
///
/// Consults the same predicate as `type_map::go_field_type`
/// (`crate::codegen::naming::field_uses_duration_map_wire`): a field with a hand-written codec
/// keeps the bare `uint64`, so counting it here would emit a `DurationMillis` no field
/// references — and with it an `encoding/json` import Go rejects as unused. ~keep
fn api_has_duration_field(api: &ApiSurface) -> bool {
    let in_struct = api
        .types
        .iter()
        .filter(|typ| !typ.is_opaque)
        .any(|typ| crate::codegen::shared::binding_fields(&typ.fields).any(field_uses_duration_map_wire));
    in_struct
        || api.errors.iter().any(|error| {
            crate::codegen::error_gen::go_error_method_fields(error)
                .iter()
                .any(|field| field.go_type.ends_with("DurationMillis"))
        })
}

/// Returns true if a type reference mentions any excluded type.
fn references_excluded_type(ty: &TypeRef, exclude_types: &HashSet<String>) -> bool {
    exclude_types.iter().any(|name| ty.references_named(name))
}

/// Returns true if any parameter or return type mentions an excluded type.
fn signature_references_excluded_type(
    params: &[crate::core::ir::ParamDef],
    return_type: &TypeRef,
    exclude_types: &HashSet<String>,
) -> bool {
    references_excluded_type(return_type, exclude_types)
        || params
            .iter()
            .any(|param| references_excluded_type(&param.ty, exclude_types))
}

pub(super) fn find_options_bridge_function<'a>(
    api: &'a ApiSurface,
    bridge_cfg: &TraitBridgeConfig,
) -> Option<&'a crate::core::ir::FunctionDef> {
    api.functions
        .iter()
        .find(|func| options_bridge_function_matches(func, bridge_cfg))
}

fn options_bridge_function_matches(func: &crate::core::ir::FunctionDef, bridge_cfg: &TraitBridgeConfig) -> bool {
    let Some(options_type) = bridge_cfg.options_type.as_deref() else {
        return false;
    };
    crate::backends::go::gen_visitor::supports_options_visitor_function(func, options_type)
}

/// Returns the host capsule config when `func` returns a configured capsule type by value
/// (bare `Named`). Optional capsule returns fall through to the standard opaque path.
fn go_capsule_return_config<'a>(
    func: &crate::core::ir::FunctionDef,
    capsule_types: &'a std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
) -> Option<&'a crate::core::config::HostCapsuleTypeConfig> {
    if let crate::core::ir::TypeRef::Named(name) = &func.return_type {
        capsule_types.get(name.as_str())
    } else {
        None
    }
}

/// Derive the Go package qualifier used in the body from a capsule `host_type`.
///
/// `host_type` looks like `*tree_sitter.Language` or `tree_sitter.Language`; the
/// qualifier is the identifier the generated body references (`tree_sitter`). This is
/// the alias the import must declare explicitly: when the import path's last element
/// (`go-tree-sitter`) differs from the package name (`tree_sitter`), an unaliased
/// import is stripped by `goimports` in cgo files (it cannot resolve the package name
/// from the path), breaking the build. An explicit alias is matched syntactically and
/// survives. Returns `None` when no qualifier can be derived (no alias needed).
fn go_capsule_import_alias(host_type: &str) -> Option<&str> {
    let bare = host_type.trim_start_matches(['*', '&', '[', ']', ' ']);
    bare.split_once('.').map(|(qualifier, _)| qualifier)
}

/// Select a Go package identifier and rendered import line for a helper standard-library import
/// (`path`) that does not collide with any identifier in `reserved` (such as configured capsule
/// import aliases). Preserves the unaliased import when `default_name` is available.
fn select_helper_import_alias(default_name: &str, path: &str, reserved: &mut HashSet<String>) -> (String, String) {
    if !reserved.contains(default_name) {
        reserved.insert(default_name.to_string());
        return (default_name.to_string(), format!("\"{path}\""));
    }
    let base = format!("alef{}", to_go_name(default_name));
    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while reserved.contains(&candidate) {
        candidate = format!("{base}{suffix}");
        suffix += 1;
    }
    reserved.insert(candidate.clone());
    (candidate.clone(), format!("{candidate} \"{path}\""))
}

/// Generate the complete Go binding file wrapping the C FFI layer.
#[allow(clippy::too_many_arguments)]
pub(super) fn gen_go_file(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    ffi_prefix: &str,
    pkg_name: &str,
    ffi_lib_name: &str,
    ffi_header: &str,
    ffi_crate_dir: &str,
    go_output_dir: &str,
    bridge_param_names: &HashSet<String>,
    bridge_type_aliases: &HashSet<String>,
    streaming_methods: &std::collections::HashMap<(String, String), String>,
    ffi_exclude_functions: &HashSet<String>,
    exclude_types: &HashSet<String>,
    value_only_types: &HashSet<String>,
    visitor_bridge_cfg: Option<&TraitBridgeConfig>,
    feature_cflags: &str,
) -> anyhow::Result<String> {
    let active_trait_bridges: Vec<_> = config
        .trait_bridges_for(crate::core::config::Language::Go)
        .cloned()
        .collect();
    let mut header = String::with_capacity(2048);

    header.push_str(&hash::header(CommentStyle::DoubleSlash));
    header.push('\n');

    let depth = go_output_dir.trim_end_matches('/').matches('/').count() + 1;
    let to_root = "../".repeat(depth);

    header.push_str(&crate::backends::go::template_env::render(
        "package_doc_and_declaration.jinja",
        crate::alef_context! {
            pkg_name => pkg_name,
            crate_name => &config.name,
        },
    ));
    let link_flag_lines = crate::backends::go::cgo_link_flags::cgo_link_flag_lines(config)?;
    header.push_str(&crate::backends::go::template_env::render(
        "cgo_preamble_binding.jinja",
        crate::alef_context! {
            to_root => &to_root,
            ffi_crate_dir => ffi_crate_dir,
            ffi_lib_name => ffi_lib_name,
            ffi_header => ffi_header,
            feature_cflags => feature_cflags,
            link_flag_lines => link_flag_lines,
        },
    ));
    header.push('\n');

    let mut body = String::with_capacity(8192);

    let primary_error = primary_go_error(api, &config.error_type_name());
    body.push_str(&gen_last_error_helper(api, ffi_prefix, pkg_name, primary_error));
    body.push_str("\n\n");
    let context_helper_at = body.len();

    body.push_str(&gen_unmarshal_bytes_helper());
    body.push_str("\n\n");

    body.push_str(&gen_c_string_bytes_helper());
    body.push_str("\n\n");

    body.push_str(&gen_ptr_helper());
    body.push_str("\n\n");

    let needs_duration_helper = api_has_duration_field(api);
    if needs_duration_helper {
        body.push_str(&gen_duration_millis_helper());
        body.push_str("\n\n");
    }

    if !api.errors.is_empty() {
        body.push_str(&crate::codegen::error_gen::gen_go_sentinel_errors(&api.errors));
        body.push_str("\n\n");
        for error in &api.errors {
            let carries_sentinel = primary_error.is_some_and(|primary| std::ptr::eq(primary, error));
            body.push_str(&crate::codegen::error_gen::gen_go_error_struct(
                error,
                pkg_name,
                carries_sentinel,
            ));
            body.push_str("\n\n");
        }
    }

    let visitor_types = if visitor_bridge_cfg.is_some() || !bridge_param_names.is_empty() {
        config.bridge_associated_types_for(crate::core::config::Language::Go)
    } else {
        std::collections::HashSet::new()
    };
    let emission = crate::backends::go::emission_facts::GoEmissionFacts::new(
        &api.types,
        &api.enums,
        exclude_types.clone(),
        visitor_types,
    );
    let native_plan = super::native_decode::plan(api);

    // Go type identifiers the loop below emits; disambiguates collisions via `go_free_function_name`. ~keep
    let reserved_type_names: HashSet<String> = emission
        .structs
        .iter()
        .chain(emission.opaque.iter())
        .chain(emission.enums.iter())
        .map(|name| go_type_name(name))
        .collect();

    let unit_enum_names = &emission.unit_enums;
    let passthrough_enum_names = &emission.passthrough_enums;
    let text_types = &config.untagged_union_text_types;
    for enum_def in api
        .enums
        .iter()
        .filter(|definition| emission.enums.contains(definition.name.as_str()))
    {
        body.push_str(&gen_enum_type(enum_def, text_types));
        body.push_str("\n\n");
    }

    let error_names: std::collections::HashSet<&str> = api.errors.iter().map(|e| e.name.as_str()).collect();

    let opaque_names = &emission.opaque;

    let opaque_names_ahash: ahash::AHashSet<String> = opaque_names.iter().map(|s| s.to_string()).collect();

    let ffi_enum_names: HashSet<String> = api.enums.iter().map(|e| e.name.clone()).collect();

    // The FFI exports no `_from_json` for an enum serde cannot decode. ~keep
    let unsupported_enum_names: HashSet<String> = api
        .enums
        .iter()
        .filter(|e| !e.has_serde)
        .map(|e| e.name.clone())
        .collect();

    let split_bytes = split_bytes_inputs(api);

    let ffi_param_enum_names: HashSet<String> = api
        .enums
        .iter()
        .filter(|e| e.variants.iter().all(|v| v.fields.is_empty() && !v.is_tuple))
        .map(|e| e.name.clone())
        .collect();

    let data_enum_names = &emission.data_enums;
    let struct_names = &emission.structs;

    let mut emitted_struct_fields: std::collections::HashMap<&str, HashSet<String>> = std::collections::HashMap::new();

    for typ in api
        .types
        .iter()
        .filter(|definition| emission.emits_type(&definition.name))
    {
        if typ.is_opaque {
            if error_names.contains(typ.name.as_str()) {
                body.push_str(&gen_opaque_type_free_only(typ, ffi_prefix));
                body.push_str("\n\n");
            } else {
                body.push_str(&gen_opaque_type(typ, ffi_prefix));
                body.push_str("\n\n");
            }
            if let Some(ctor) = config.client_constructors.get(&typ.name) {
                body.push_str(&gen_go_opaque_constructor(typ, ffi_prefix, ctor));
                body.push_str("\n\n");
            }
        } else {
            emitted_struct_fields.insert(typ.name.as_str(), go_struct_field_names(typ));
            body.push_str(&gen_struct_type(
                typ,
                unit_enum_names,
                passthrough_enum_names,
                data_enum_names,
                (struct_names, &api.types, &api.enums),
                &active_trait_bridges,
            ));
            body.push_str("\n\n");
            let empty_functional_options = vec![];
            let functional_options = config
                .go
                .as_ref()
                .map(|g| &g.functional_options)
                .unwrap_or(&empty_functional_options);
            if !typ.name.ends_with("Update") && functional_options.contains(&typ.name) {
                body.push_str(&gen_config_options(
                    typ,
                    unit_enum_names,
                    passthrough_enum_names,
                    data_enum_names,
                    struct_names,
                    &active_trait_bridges,
                ));
                body.push_str("\n\n");
            }
        }
    }

    body.push_str(&super::native_decode::gen_decoders(
        api,
        &native_plan,
        ffi_prefix,
        struct_names,
    ));
    body.push_str("\n\n");

    let go_capsule_types: std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig> =
        config.go.as_ref().map(|c| c.capsule_types.clone()).unwrap_or_default();

    for func in api.functions.iter().filter(|f| {
        !ffi_exclude_functions.contains(&f.name)
            && !signature_references_excluded_type(&f.params, &f.return_type, exclude_types)
            && !uses_ffi_enum_type(
                &f.params,
                &f.return_type,
                &unsupported_enum_names,
                &ffi_param_enum_names,
                opaque_names,
            )
            && !config.trait_bridge_manages_function(&f.name)
    }) {
        crate::codegen::mut_writeback::reject_unsupported_writeback(
            &func.name,
            &func.params,
            &func.return_type,
            &opaque_names_ahash,
        )?;
        if let Some(capsule_cfg) = go_capsule_return_config(func, &go_capsule_types) {
            body.push_str(&gen_capsule_function_wrapper(
                func,
                ffi_prefix,
                opaque_names,
                &ffi_param_enum_names,
                capsule_cfg,
                &reserved_type_names,
            ));
            body.push_str("\n\n");
            continue;
        }
        if visitor_bridge_cfg.is_some_and(|bridge_cfg| options_bridge_function_matches(func, bridge_cfg)) {
            body.push_str(&gen_convert_with_visitor_wrapper(
                func,
                ffi_prefix,
                opaque_names,
                value_only_types,
                visitor_bridge_cfg.expect("checked above"),
                &reserved_type_names,
            ));
            body.push_str("\n\n");
        } else {
            body.push_str(&gen_function_wrapper(
                func,
                ffi_prefix,
                opaque_names,
                bridge_param_names,
                bridge_type_aliases,
                value_only_types,
                &ffi_enum_names,
                &ffi_param_enum_names,
                &split_bytes,
                &reserved_type_names,
                &native_plan.types,
            ));
            body.push_str("\n\n");
        }
    }

    for adapter in &config.adapters {
        if !matches!(adapter.pattern, AdapterPattern::Streaming) {
            continue;
        }
        if adapter.owner_type.is_none() || adapter.item_type.is_none() {
            continue;
        }
        body.push_str(&gen_adapter_wrapper(adapter, pkg_name, &api.types));
        body.push_str("\n\n");
    }

    for typ in api
        .types
        .iter()
        .filter(|definition| emission.emits_type(&definition.name))
    {
        if typ.is_opaque && error_names.contains(typ.name.as_str()) {
            continue;
        }
        if !typ.is_opaque && !typ.has_serde {
            continue;
        }
        for method in &typ.methods {
            if method.name == "default" {
                continue;
            }
            // A field and an inherent method sharing a name both map to the same exported Go
            // identifier, and Go rejects `field and method with the same name` at compile time.
            // The struct field is emitted first and wins; the instance-method wrapper is dropped.
            // Static methods mint a free `func TypeMethod(...)`, so they never collide. ~keep
            if !method.is_static
                && emitted_struct_fields
                    .get(typ.name.as_str())
                    .is_some_and(|fields| fields.contains(&to_go_name(&method.name)))
            {
                continue;
            }
            if let Some(item_type) = streaming_methods.get(&(typ.name.clone(), method.name.clone())) {
                body.push_str(&gen_streaming_method_wrapper(
                    typ,
                    method,
                    &StreamingWrapperCtx {
                        ffi_prefix,
                        item_type,
                        data_enum_names,
                        opaque_names,
                        ffi_param_enum_names: &ffi_param_enum_names,
                        enum_names: &ffi_enum_names,
                    },
                ));
                body.push_str("\n\n");
                continue;
            }
            if ffi_exclude_functions.contains(&method.name) {
                continue;
            }
            if signature_references_excluded_type(&method.params, &method.return_type, exclude_types) {
                continue;
            }
            if uses_ffi_enum_type(
                &method.params,
                &method.return_type,
                &unsupported_enum_names,
                &ffi_param_enum_names,
                opaque_names,
            ) {
                continue;
            }
            body.push_str(&gen_method_wrapper(
                typ,
                method,
                ffi_prefix,
                opaque_names,
                value_only_types,
                &ffi_enum_names,
                &ffi_param_enum_names,
                &split_bytes,
            ));
            body.push_str("\n\n");
        }
    }

    decode_sum_types(&mut body, data_enum_names);

    // Emitted only when a `WithContext` body (or a stream) calls it, so a package without one does
    // not gain an unused helper or a `context` import.
    if body.contains("lastErrorContext(ctx)") {
        body.insert_str(
            context_helper_at,
            &format!("{}\n\n", super::cancellation::gen_last_error_context_helper(ffi_prefix)),
        );
    }

    if body.contains("wrapLastError(") {
        body.insert_str(context_helper_at, &format!("{}\n\n", gen_last_error_wrap_helper()));
    }

    let capsule_emitted = go_capsule_types.values().any(|c| !c.package.is_empty())
        && api
            .functions
            .iter()
            .any(|f| go_capsule_return_config(f, &go_capsule_types).is_some());
    let mut capsule_imports: Vec<(Option<&str>, &str)> = Vec::new();
    if capsule_emitted {
        for cfg in go_capsule_types.values().filter(|c| !c.package.is_empty()) {
            let path = cfg.package.as_str();
            if capsule_imports.iter().any(|(_, p)| *p == path) {
                continue;
            }
            capsule_imports.push((go_capsule_import_alias(&cfg.host_type), path));
        }
    }

    let needs_adjacent_tagged_helper = body.contains("alefMarshalAdjacentTagged(");
    let mut helper_import_lines: Vec<String> = Vec::new();
    if needs_adjacent_tagged_helper {
        let mut reserved_import_names: HashSet<String> =
            ["fmt", "json", "bytes", "runtime", "context", "unsafe", "errors"]
                .into_iter()
                .map(str::to_string)
                .collect();
        for (alias, path) in &capsule_imports {
            if let Some(alias) = alias {
                reserved_import_names.insert((*alias).to_string());
            } else if let Some(segment) = path.rsplit('/').next() {
                reserved_import_names.insert(segment.to_string());
            }
        }
        let (encoding_alias, encoding_import) =
            select_helper_import_alias("encoding", "encoding", &mut reserved_import_names);
        let (reflect_alias, reflect_import) =
            select_helper_import_alias("reflect", "reflect", &mut reserved_import_names);
        let (sync_alias, sync_import) = select_helper_import_alias("sync", "sync", &mut reserved_import_names);
        helper_import_lines.push(encoding_import);
        helper_import_lines.push(reflect_import);
        helper_import_lines.push(sync_import);
        body.insert_str(
            context_helper_at,
            &format!(
                "{}\n\n",
                gen_adjacent_tagged_marshal_helper_with_aliases(&encoding_alias, &reflect_alias, &sync_alias)
            ),
        );
    }

    let has_opaque_types = !emission.opaque.is_empty();
    // `gen_duration_millis_helper` (pushed into `body` above, when `needs_duration_helper`) emits
    // its `MarshalJSON`/`UnmarshalJSON` methods with literal `json.Marshal`/`json.Unmarshal` calls,
    // so `body_uses_qualified_name` already observes that usage; a separate disjunct here would
    // just restate it. Testing `body` directly instead of proxying through "does this package have
    // any sync function / non-static method" avoids importing `encoding/json` into a package whose
    // sync functions and methods are all primitive-only and never emit a `json.` call. ~keep
    let needs_json = body_uses_qualified_name(&body, "json.");

    let mut imports = vec!["fmt"];
    if needs_json {
        imports.push("encoding/json");
    }
    if body_uses_qualified_name(&body, "bytes.") {
        imports.push("bytes");
    }
    if body_uses_qualified_name(&body, "runtime.") {
        imports.push("runtime");
    }
    // Issue #448: every streaming start method and module-level streaming adapter wrapper now
    // takes a `ctx context.Context` first parameter, so a package with at least one streaming
    // method always needs this import. A `ctx context.Context` parameter line matches
    // `body_uses_qualified_name(&body, "context.")` the same way any other qualified call does. ~keep
    if body_uses_qualified_name(&body, "context.") {
        imports.push("context");
    }
    if needs_json || has_opaque_types || capsule_emitted || body_uses_qualified_name(&body, "unsafe.") {
        imports.push("unsafe");
    }
    if !api.errors.is_empty() {
        imports.push("errors");
    }
    let mut import_lines: Vec<String> = imports.iter().map(|p| format!("\"{p}\"")).collect();
    for line in helper_import_lines {
        if !import_lines.contains(&line) {
            import_lines.push(line);
        }
    }
    for (alias, path) in &capsule_imports {
        let line = match alias {
            Some(alias) => format!("{alias} \"{path}\""),
            None => format!("\"{path}\""),
        };
        if !import_lines.contains(&line) {
            import_lines.push(line);
        }
    }
    // gofmt sorts a single (non-blank-line-separated) import block alphabetically by
    // import PATH, ignoring any alias prefix a line carries. Building `import_lines` by
    // successive conditional pushes does not guarantee that order (e.g. `errors` landing
    // after `fmt` when `encoding/json` is absent), so sort explicitly rather than relying
    // on push order to already be canonical. ~keep
    import_lines.sort_by(|a, b| go_import_sort_key(a).cmp(go_import_sort_key(b)));
    let imports_str = crate::backends::go::template_env::render(
        "imports_basic.jinja",
        crate::alef_context! {
            imports => import_lines,
        },
    );

    let mut out = String::with_capacity(header.len() + imports_str.len() + body.len());
    out.push_str(&header);
    out.push_str(&imports_str);
    out.push_str(&body);

    Ok(out)
}

#[cfg(test)]
mod import_order_tests {
    use super::go_import_sort_key;

    #[test]
    fn sort_key_extracts_path_ignoring_alias() {
        assert_eq!(go_import_sort_key("\"errors\""), "errors");
        assert_eq!(go_import_sort_key("alias \"zzz/aaa\""), "zzz/aaa");
    }

    /// Reproduces the concrete drift this fix closes: a crate with declared errors but no
    /// sync functions or non-static methods (`needs_json == false`) used to render
    /// `["fmt", "errors"]` verbatim (`imports.insert(1.min(imports.len()), "errors")` pushed
    /// `errors` onto the end of a single-element list). `gofmt` reorders that to
    /// `["errors", "fmt"]`, which is exactly the byte-level drift a consumer's own `gofmt -w`
    /// hook would introduce after generation, permanently stranding the file. Confirmed
    /// against a real `gofmt` invocation in the scratch verification for this change; this
    /// test pins the sort key alef now applies at generation time so no formatter has to run
    /// after the fact for this class of drift. ~keep
    #[test]
    fn import_lines_sort_matches_gofmt_path_order() {
        let mut import_lines: Vec<String> = vec!["\"fmt\"".to_string(), "\"errors\"".to_string()];
        import_lines.sort_by(|a, b| go_import_sort_key(a).cmp(go_import_sort_key(b)));
        assert_eq!(import_lines, vec!["\"errors\"".to_string(), "\"fmt\"".to_string()]);
    }

    /// Negative control: an already-canonical import list must not be reordered.
    #[test]
    fn import_lines_sort_is_a_no_op_when_already_canonical() {
        let mut import_lines: Vec<String> = vec![
            "\"encoding/json\"".to_string(),
            "\"errors\"".to_string(),
            "\"fmt\"".to_string(),
        ];
        let before = import_lines.clone();
        import_lines.sort_by(|a, b| go_import_sort_key(a).cmp(go_import_sort_key(b)));
        assert_eq!(import_lines, before);
    }

    /// Renders the actual `imports_basic.jinja` template for the fixed drift case and, when
    /// `gofmt` is on `PATH`, asserts the rendered file is byte-identical to `gofmt`'s own
    /// output — the same self-skipping shape as `e2e::codegen::go::snippet`'s
    /// `snippet_matches_gofmt_when_available`. Skips (rather than failing) when `gofmt` is
    /// unavailable, so this test still runs the structural sort-key assertions above on every
    /// machine and only exercises the real formatter where it can. ~keep
    #[test]
    fn rendered_import_block_matches_gofmt_when_available() {
        use std::io::Write as _;

        let import_lines = vec!["\"errors\"".to_string(), "\"fmt\"".to_string()];
        let rendered = crate::backends::go::template_env::render(
            "imports_basic.jinja",
            crate::alef_context! { imports => import_lines },
        );
        let code = format!("package pkg\n\n{rendered}\nvar _ = fmt.Sprintf\nvar _ = errors.New\n");

        let Ok(mut child) = std::process::Command::new("gofmt")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
        else {
            return;
        };
        child
            .stdin
            .take()
            .expect("gofmt stdin")
            .write_all(code.as_bytes())
            .expect("write Go source");
        let output = child.wait_with_output().expect("wait for gofmt");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).expect("gofmt output is UTF-8"), code);
    }

    #[test]
    fn select_helper_import_alias_avoids_collisions() {
        use super::select_helper_import_alias;
        use std::collections::HashSet;

        let mut reserved: HashSet<String> = ["reflect", "alefReflect"].into_iter().map(str::to_string).collect();
        let (enc_alias, enc_line) = select_helper_import_alias("encoding", "encoding", &mut reserved);
        assert_eq!(enc_alias, "encoding");
        assert_eq!(enc_line, "\"encoding\"");

        let (ref_alias, ref_line) = select_helper_import_alias("reflect", "reflect", &mut reserved);
        assert_eq!(ref_alias, "alefReflect2");
        assert_eq!(ref_line, "alefReflect2 \"reflect\"");
    }

    #[test]
    fn capsule_import_aliases_do_not_collide_with_adjacent_tagged_helper_imports() {
        use crate::backends::go::GoBackend;
        use crate::core::Backend;
        use crate::core::config::NewAlefConfig;
        use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, TypeDef, TypeRef};
        use crate::test_support::toolchain;

        let cfg: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["ffi", "go"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.ffi]
prefix = "test"
[crates.go]
module = "github.com/test/test-lib"
[crates.go.capsule_types.ReflectLang]
host_type = "*reflect.Language"
package = "example.com/customreflect"
construct_expr = "reflect.NewLanguage({ptr})"
pointer_ownership = "borrowed_static"
abi_compatible = true
host_destructor = "none"
[crates.go.capsule_types.EncodingCodec]
host_type = "*encoding.Codec"
package = "example.com/customencoding"
construct_expr = "encoding.NewCodec({ptr})"
pointer_ownership = "borrowed_static"
abi_compatible = true
host_destructor = "none"
[crates.go.capsule_types.SyncPool]
host_type = "*sync.Pool"
package = "example.com/customsync"
construct_expr = "sync.NewPool({ptr})"
pointer_ownership = "borrowed_static"
abi_compatible = true
host_destructor = "none"
"#,
        )
        .unwrap();
        let config = cfg.resolve().unwrap().remove(0);

        let api = ApiSurface {
            crate_name: "test-lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![
                TypeDef {
                    name: "ReflectLang".to_string(),
                    is_opaque: true,
                    ..TypeDef::default()
                },
                TypeDef {
                    name: "EncodingCodec".to_string(),
                    is_opaque: true,
                    ..TypeDef::default()
                },
                TypeDef {
                    name: "SyncPool".to_string(),
                    is_opaque: true,
                    ..TypeDef::default()
                },
            ],
            enums: vec![EnumDef {
                name: "DiffLine".to_string(),
                serde_tag: Some("kind".to_string()),
                serde_content: Some("text".to_string()),
                serde_rename_all: Some("snake_case".to_string()),
                variants: vec![
                    EnumVariant {
                        name: "Added".to_string(),
                        is_tuple: true,
                        fields: vec![FieldDef {
                            name: "_0".to_string(),
                            ty: TypeRef::String,
                            ..FieldDef::default()
                        }],
                        ..EnumVariant::default()
                    },
                    EnumVariant {
                        name: "HunkBreak".to_string(),
                        ..EnumVariant::default()
                    },
                ],
                ..EnumDef::default()
            }],
            functions: vec![
                FunctionDef {
                    name: "get_lang".to_string(),
                    return_type: TypeRef::Named("ReflectLang".to_string()),
                    ..FunctionDef::default()
                },
                FunctionDef {
                    name: "get_codec".to_string(),
                    return_type: TypeRef::Named("EncodingCodec".to_string()),
                    ..FunctionDef::default()
                },
                FunctionDef {
                    name: "get_pool".to_string(),
                    return_type: TypeRef::Named("SyncPool".to_string()),
                    ..FunctionDef::default()
                },
            ],
            ..Default::default()
        };

        let files = GoBackend.generate_bindings(&api, &config).unwrap();
        let binding = files
            .iter()
            .find(|f| f.path.to_string_lossy().ends_with("binding.go"))
            .expect("binding.go present");

        // Capsule import aliases must be preserved verbatim.
        assert!(
            binding.content.contains("reflect \"example.com/customreflect\"")
                && binding.content.contains("encoding \"example.com/customencoding\"")
                && binding.content.contains("sync \"example.com/customsync\""),
            "capsule import aliases must be preserved:\n{}",
            binding.content
        );
        // Helper stdlib imports must use collision-free aliases.
        assert!(
            binding.content.contains("alefEncoding \"encoding\"")
                && binding.content.contains("alefReflect \"reflect\"")
                && binding.content.contains("alefSync \"sync\""),
            "helper stdlib imports must be aliased away from capsule collisions:\n{}",
            binding.content
        );
        // Helper code must reference the selected aliases, not the colliding capsule aliases.
        assert!(
            binding.content.contains("alefReflect.TypeOf")
                && binding.content.contains("alefEncoding.TextMarshaler")
                && binding.content.contains("alefSync.Map"),
            "helper body must reference collision-free aliases:\n{}",
            binding.content
        );

        let Some(go) = toolchain::GO.open() else {
            return;
        };

        // Live Go compile + test verifying the aliased helper and capsule imports coexist.
        let dir = tempfile::tempdir().expect("create Go capsule collision fixture");
        std::fs::create_dir_all(dir.path().join("customreflect")).unwrap();
        std::fs::create_dir_all(dir.path().join("customencoding")).unwrap();
        std::fs::create_dir_all(dir.path().join("customsync")).unwrap();
        std::fs::write(
            dir.path().join("go.mod"),
            "module example.com/collisiontest\n\ngo 1.24\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("customreflect/reflect.go"),
            "package reflect\ntype Language struct{}\nfunc NewLanguage() *Language { return &Language{} }\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("customencoding/encoding.go"),
            "package encoding\ntype Codec struct{}\nfunc NewCodec() *Codec { return &Codec{} }\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("customsync/sync.go"),
            "package sync\ntype Pool struct{}\nfunc NewPool() *Pool { return &Pool{} }\n",
        )
        .unwrap();

        let helper = crate::backends::go::gen_bindings::types::gen_adjacent_tagged_marshal_helper_with_aliases(
            "alefEncoding",
            "alefReflect",
            "alefSync",
        );
        let enum_code = crate::backends::go::gen_bindings::types::gen_enum_type(&api.enums[0], &[]);
        std::fs::write(
            dir.path().join("collision.go"),
            format!(
                r#"package collisiontest

import (
	alefEncoding "encoding"
	"encoding/json"
	encoding "example.com/collisiontest/customencoding"
	reflect "example.com/collisiontest/customreflect"
	sync "example.com/collisiontest/customsync"
	"fmt"
	alefReflect "reflect"
	alefSync "sync"
)

func UseCapsules() (*reflect.Language, *encoding.Codec, *sync.Pool) {{
	return reflect.NewLanguage(), encoding.NewCodec(), sync.NewPool()
}}

{helper}
{enum_code}
"#
            ),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("collision_test.go"),
            r#"package collisiontest

import (
	"encoding/json"
	"testing"
)

func TestAliasedHelperCompilesAndMarshalsAlongsideCapsuleImports(t *testing.T) {
	lang, codec, pool := UseCapsules()
	if lang == nil || codec == nil || pool == nil {
		t.Fatal("expected capsule constructors to work")
	}
	encoded, err := json.Marshal(NewDiffLineAdded("ok"))
	if err != nil {
		t.Fatalf("marshal failed: %v", err)
	}
	if string(encoded) != `{"kind":"added","text":"ok"}` {
		t.Fatalf("unexpected JSON: %s", encoded)
	}
}
"#,
        )
        .unwrap();

        let output = std::process::Command::new(go)
            .args(["test", "-v", "-count=1", "./..."])
            .current_dir(dir.path())
            .env("GOPROXY", "off")
            .env("GOSUMDB", "off")
            .env("GOTOOLCHAIN", "local")
            .env("GOWORK", "off")
            .output()
            .expect("run Go collision test");
        assert!(
            output.status.success(),
            "Go collision test failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
