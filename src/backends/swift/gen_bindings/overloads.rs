use crate::backends::swift::gen_rust_crate::shims::BridgeabilityFilter;
use crate::backends::swift::naming::swift_rust_shim_ident as swift_ident;
use crate::backends::swift::type_map::SwiftMapper;
use crate::core::ir::{ApiSurface, EnumDef, FunctionDef, PrimitiveType, TypeRef};
use heck::ToLowerCamelCase;

pub(super) fn emit_json_string_overloads(
    api: &ApiSurface,
    exclude_types: &std::collections::HashSet<String>,
    bridgeability: &BridgeabilityFilter<'_>,
    out: &mut String,
) {
    use heck::AsSnakeCase;

    let json_overload_candidates: Vec<(&FunctionDef, usize, &str)> = api
        .functions
        .iter()
        .flat_map(|func| {
            if !func.is_async
                && func.name.ends_with("_sync")
                && api
                    .functions
                    .iter()
                    .any(|f| f.is_async && f.name == format!("{}_async", &func.name[..func.name.len() - 5]))
            {
                return vec![];
            }

            // The overload delegates to the typed free-function forwarder, so skip exactly the
            // functions the Rust shim did not bridge (or config excluded) instead of calling a
            // wrapper that was never emitted.
            if func.binding_excluded || !bridgeability.is_bridgeable(func) {
                return vec![];
            }

            if super::forwarders::function_references_excluded_type(func, exclude_types) {
                return vec![];
            }

            func.params
                .iter()
                .enumerate()
                .filter_map(move |(idx, param)| {
                    if let TypeRef::Named(type_name) = &param.ty
                        && let Some(typ) = api.types.iter().find(|t| &t.name == type_name)
                        && typ.has_serde
                        && !typ.is_opaque
                    {
                        return Some((func, idx, type_name.as_str()));
                    }
                    None
                })
                .collect::<Vec<_>>()
        })
        .collect();

    if json_overload_candidates.is_empty() {
        return;
    }

    // A `&mut T` DTO writeback function's IR `return_type` still records the original
    // `Unit` -- extraction is unchanged -- but the free-function forwarder this overload
    // delegates to now returns `T` (see `forwarders::writeback`). The JSON-string overload
    // must declare the same return type or it would claim `Void` while its body's `return`
    // statement hands back a value. ~keep
    let opaque_types: ahash::AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();

    out.push_str("// MARK: - JSON-String Convenience Overloads\n");
    out.push_str("// These overloads accept JSON-encoded config parameters and decode them automatically.\n");
    out.push_str("// Enables e2e tests to pass JSON strings directly without typed config construction.\n\n");

    emit_load_bytes_from_path_or_utf8(out);

    let mut emitted_funcs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut func_to_configs: std::collections::HashMap<String, Vec<(usize, &str)>> = std::collections::HashMap::new();

    for (func, config_param_idx, config_type_name) in &json_overload_candidates {
        func_to_configs
            .entry(func.name.clone())
            .or_default()
            .push((*config_param_idx, *config_type_name));
    }

    for (func, _config_param_idx, _config_type_name) in json_overload_candidates {
        if !emitted_funcs.insert(func.name.clone()) {
            continue;
        }

        if !func.is_async {
            let sync_name = func.name.clone();
            let has_async = api
                .functions
                .iter()
                .any(|f| f.is_async && f.name == format!("{}_async", sync_name));
            if has_async {
                continue;
            }
        }

        let mut config_params = func_to_configs.get(&func.name).cloned().unwrap_or_default();
        config_params.sort_by_key(|(idx, _)| *idx);

        let swift_func_name = swift_ident(&func.name.to_lower_camel_case());

        let mut param_strs: Vec<String> = Vec::new();
        let mut json_local_names: std::collections::HashMap<usize, (String, String)> = std::collections::HashMap::new();

        for (i, param) in func.params.iter().enumerate() {
            let param_name = param.name.to_lower_camel_case();
            let config_json_name = config_params.iter().find(|(idx, _)| *idx == i).map(|(_, ty_name)| {
                let type_snake = AsSnakeCase(ty_name).to_string();
                format!("{type_snake}_from_json").to_lower_camel_case()
            });

            if let Some(json_fn_name) = config_json_name.clone() {
                if config_params.iter().any(|(idx, _)| *idx == i) {
                    let type_var_name = param_name.clone();
                    param_strs.push(format!("_ {type_var_name}Json: String"));
                    json_local_names.insert(i, (json_fn_name, type_var_name));
                }
            } else {
                let ty_str = if param.optional {
                    format!("{}?", swift_type_name(&param.ty))
                } else {
                    swift_type_name(&param.ty)
                };
                param_strs.push(format!("_ {param_name}: {ty_str}"));
            }
        }

        let params_sig = param_strs.join(", ");
        let effective_return_type =
            crate::codegen::mut_writeback::effective_return_type(&func.params, &func.return_type, &opaque_types)
                .unwrap_or_else(|| func.return_type.clone());
        let return_ty = swift_return_type(&effective_return_type);
        let async_clause = if func.is_async { " async" } else { "" };
        let throws_clause = " throws";
        let return_suffix = "";

        let mut call_args: Vec<String> = Vec::new();
        for (i, param) in func.params.iter().enumerate() {
            let param_name = param.name.to_lower_camel_case();
            let is_positional = param.name.starts_with('_');

            if is_positional {
                if let Some((_, type_var_name)) = json_local_names.get(&i) {
                    call_args.push(type_var_name.clone());
                } else {
                    call_args.push(param_name.clone());
                }
            } else {
                if let Some((_, type_var_name)) = json_local_names.get(&i) {
                    call_args.push(format!("{param_name}: {type_var_name}"));
                } else {
                    call_args.push(format!("{param_name}: {param_name}"));
                }
            }
        }
        let call_args_str = call_args.join(", ");

        let mut decode_lines = String::new();
        let mut sorted_positions: Vec<_> = json_local_names.keys().copied().collect();
        sorted_positions.sort();
        for pos in sorted_positions {
            if let Some((json_fn_name, type_var_name)) = json_local_names.get(&pos) {
                decode_lines.push_str(&crate::backends::swift::template_env::render(
                    "swift_json_decode_line.swift.jinja",
                    crate::alef_context! {
                        json_fn_name => json_fn_name,
                        type_var_name => type_var_name,
                    },
                ));
            }
        }
        let await_kw = if func.is_async { "await " } else { "" };
        out.push_str(&crate::backends::swift::template_env::render(
            "swift_json_string_overload.swift.jinja",
            crate::alef_context! {
                function_name => &swift_func_name,
                params => &params_sig,
                async_clause => async_clause,
                throws_clause => throws_clause,
                return_type => &return_ty,
                decode_lines => decode_lines,
                await_kw => await_kw,
                call_args => &call_args_str,
                return_suffix => &return_suffix,
            },
        ));
    }
}

pub(super) fn emit_load_bytes_from_path_or_utf8(out: &mut String) {
    out.push_str("/// Resolves a string argument as either a file path or literal UTF-8 content.\n");
    out.push_str("/// Searches: current working directory, ALEF_TEST_DOCUMENTS_DIR env var,\n");
    out.push_str("/// and ancestor `test_documents/` or `fixtures/` directories (up to 16 levels).\n");
    out.push_str("/// If no file is found, treats the string as UTF-8 content and returns its bytes.\n");
    out.push_str("private func _loadBytesFromPathOrUtf8(_ pathOrContent: String) throws -> [UInt8] {\n");
    out.push_str("    let fm = FileManager.default\n");
    out.push_str("    var roots: [String] = [fm.currentDirectoryPath]\n");
    out.push_str("    if let envRoot = ProcessInfo.processInfo.environment[\"ALEF_TEST_DOCUMENTS_DIR\"] {\n");
    out.push_str("        roots.append(envRoot)\n");
    out.push_str("    }\n");
    out.push_str("    var walker = URL(fileURLWithPath: fm.currentDirectoryPath)\n");
    out.push_str("    for _ in 0..<16 {\n");
    out.push_str("        roots.append(walker.appendingPathComponent(\"test_documents\").path)\n");
    out.push_str("        roots.append(walker.appendingPathComponent(\"fixtures\").path)\n");
    out.push_str("        let parent = walker.deletingLastPathComponent()\n");
    out.push_str("        if parent.path == walker.path { break }\n");
    out.push_str("        walker = parent\n");
    out.push_str("    }\n");
    out.push_str(
        "    let candidates = [pathOrContent] + roots.map { ($0 as NSString).appendingPathComponent(pathOrContent) }\n",
    );
    out.push_str("    for path in candidates {\n");
    out.push_str(
        "        if fm.fileExists(atPath: path), let data = try? Data(contentsOf: URL(fileURLWithPath: path)) {\n",
    );
    out.push_str("            return [UInt8](data)\n");
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("    return [UInt8](pathOrContent.utf8)\n");
    out.push_str("}\n\n");
}

pub(super) fn emit_from_json_forwarders(
    api: &ApiSurface,
    exclude_types: &std::collections::HashSet<String>,
    mapper: &SwiftMapper,
    exclude_fields: &std::collections::HashSet<String>,
    return_types: super::client::ClientReturnTypes<'_>,
    rust_validated: &std::collections::HashSet<String>,
    out: &mut String,
) {
    use heck::AsSnakeCase;
    let known_dto_names = return_types.dto_names;

    let visible_types: Vec<_> = api.types.iter().filter(|t| !exclude_types.contains(&t.name)).collect();
    let visible_functions: Vec<_> = api.functions.iter().collect();
    let struct_candidates: Vec<&str> = visible_types
        .iter()
        .copied()
        .filter(|t| !t.is_trait && t.has_serde)
        .filter(|t| {
            !t.is_opaque
                || crate::backends::swift::signatures_reference_named(
                    visible_types.iter().copied(),
                    visible_functions.iter().copied(),
                    &t.name,
                )
        })
        .map(|t| t.name.as_str())
        .collect();

    let enum_candidates: Vec<&str> = api
        .enums
        .iter()
        .filter(|e| e.has_serde && !exclude_types.contains(&e.name))
        .map(|e| e.name.as_str())
        .collect();

    if struct_candidates.is_empty() && enum_candidates.is_empty() {
        return;
    }

    out.push_str("// MARK: - From-JSON Helpers\n");
    out.push_str("// Public helpers that decode JSON into first-class Swift types.\n");
    out.push_str("// First-class struct types (Codable) use JSONDecoder directly.\n");
    out.push_str("// Opaque RustBridge types forward to RustBridge.\n\n");

    let recursion = super::dto::InlineRecursion::new(api.types.iter().filter(|t| !exclude_types.contains(&t.name)));
    let classifier = super::dto::FirstClassClassifier::classify(&api.types, &api.enums, exclude_types);
    let first_class_set: std::collections::HashSet<&str> = api
        .types
        .iter()
        .filter(|t| {
            !t.is_trait && super::dto::can_emit_first_class_struct(t, mapper, exclude_fields, &classifier, &recursion)
        })
        .map(|t| t.name.as_str())
        .collect();

    for type_name in struct_candidates {
        let type_snake = AsSnakeCase(type_name).to_string();
        let swift_name = format!("{type_snake}_from_json").to_lower_camel_case();
        if first_class_set.contains(type_name) {
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_from_json_decode.swift.jinja",
                crate::alef_context! {
                    function_name => &swift_name,
                    type_name => type_name,
                    validated => rust_validated.contains(type_name),
                },
            ));
        } else {
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_from_json_bridge.swift.jinja",
                crate::alef_context! {
                    function_name => &swift_name,
                    type_name => type_name,
                    wrapped => return_types.class_names.contains(type_name),
                },
            ));
        }
    }

    let codable_enum_set: std::collections::HashSet<&str> = api
        .enums
        .iter()
        .filter(|e| e.has_serde && enum_emits_codable(e, known_dto_names))
        .map(|e| e.name.as_str())
        .collect();
    for enum_name in enum_candidates {
        let enum_snake = AsSnakeCase(enum_name).to_string();
        let swift_name = format!("{enum_snake}_from_json").to_lower_camel_case();
        if codable_enum_set.contains(enum_name) {
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_from_json_decode.swift.jinja",
                crate::alef_context! {
                    function_name => &swift_name,
                    type_name => enum_name,
                    validated => rust_validated.contains(enum_name),
                },
            ));
        } else {
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_from_json_bridge.swift.jinja",
                crate::alef_context! {
                    function_name => &swift_name,
                    type_name => enum_name,
                },
            ));
        }
    }
}

pub(super) fn enum_emits_codable(en: &EnumDef, known_dto_names: &std::collections::HashSet<String>) -> bool {
    if !en.has_serde {
        return false;
    }
    let all_unit = en.variants.iter().all(|v| v.fields.is_empty());
    if all_unit {
        return true;
    }
    super::enums::all_variants_codable_safe(en, known_dto_names)
}

pub(super) fn emit_bytes_overloads(func: &FunctionDef, _all_names: &std::collections::HashSet<&str>, out: &mut String) {
    let swift_inner = swift_ident(&func.name.to_lower_camel_case());
    let wrapper_name = if swift_inner.ends_with("Sync") {
        swift_inner[..swift_inner.len() - 4].to_string()
    } else {
        swift_inner.clone()
    };
    let inner_call = swift_inner.clone();

    let trailing_params: Vec<&crate::core::ir::ParamDef> = func.params.iter().skip(1).collect();

    let return_ty = swift_return_type(&func.return_type);
    let throws_clause = if func.error_type.is_some() { " throws" } else { "" };
    let return_suffix = swift_return_conversion_suffix(&func.return_type);

    let trailing_param_text = render_trailing_params(trailing_params.iter().copied());
    let trailing_args = render_trailing_args(trailing_params.iter().copied());

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_bytes_string_overload.jinja",
        crate::alef_context! {
            wrapper_name => &wrapper_name,
            trailing_params => &trailing_param_text,
            throws_clause => throws_clause,
            return_ty => &return_ty,
            inner_call => &inner_call,
            trailing_args => &trailing_args,
            return_suffix => &return_suffix,
        },
    ));

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_bytes_array_overload.jinja",
        crate::alef_context! {
            wrapper_name => &wrapper_name,
            trailing_params => &trailing_param_text,
            throws_clause => throws_clause,
            return_ty => &return_ty,
            inner_call => &inner_call,
            trailing_args => &trailing_args,
            return_suffix => &return_suffix,
        },
    ));
}

pub(super) fn emit_path_overload(func: &FunctionDef, _all_names: &std::collections::HashSet<&str>, out: &mut String) {
    let swift_inner = swift_ident(&func.name.to_lower_camel_case());
    let wrapper_name = if swift_inner.ends_with("Sync") {
        swift_inner[..swift_inner.len() - 4].to_string()
    } else {
        swift_inner.clone()
    };
    let inner_call = swift_inner.clone();

    let trailing_params: Vec<&crate::core::ir::ParamDef> = func.params.iter().skip(1).collect();
    let return_ty = swift_return_type(&func.return_type);
    let throws_clause = if func.error_type.is_some() { " throws" } else { "" };
    let return_suffix = swift_return_conversion_suffix(&func.return_type);

    let trailing_param_text = render_trailing_params_with_defaults(trailing_params.iter().copied());
    let trailing_args = render_trailing_args(trailing_params.iter().copied());

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_path_overload.jinja",
        crate::alef_context! {
            wrapper_name => &wrapper_name,
            trailing_params => &trailing_param_text,
            throws_clause => throws_clause,
            return_ty => &return_ty,
            inner_call => &inner_call,
            trailing_args => &trailing_args,
            return_suffix => &return_suffix,
        },
    ));
}

pub(super) fn render_trailing_params<'a>(params: impl Iterator<Item = &'a crate::core::ir::ParamDef>) -> String {
    let mut out = String::new();
    for p in params {
        let swift_name = p.name.to_lower_camel_case();
        let ty_str = if p.optional {
            format!("{}?", swift_type_name(&p.ty))
        } else {
            swift_type_name(&p.ty)
        };
        out.push_str(&crate::backends::swift::template_env::render(
            "swift_trailing_param.jinja",
            crate::alef_context! {
                swift_name => &swift_name,
                ty_str => &ty_str,
            },
        ));
    }
    out
}

pub(super) fn render_trailing_params_with_defaults<'a>(
    params: impl Iterator<Item = &'a crate::core::ir::ParamDef>,
) -> String {
    let mut out = String::new();
    for p in params {
        let swift_name = p.name.to_lower_camel_case();
        if p.optional {
            let ty_str = swift_type_name(&p.ty);
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_trailing_param_optional_default.jinja",
                crate::alef_context! {
                    swift_name => &swift_name,
                    ty_str => &ty_str,
                },
            ));
        } else {
            let ty_str = swift_type_name(&p.ty);
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_trailing_param.jinja",
                crate::alef_context! {
                    swift_name => &swift_name,
                    ty_str => &ty_str,
                },
            ));
        }
    }
    out
}

pub(super) fn render_trailing_args<'a>(params: impl Iterator<Item = &'a crate::core::ir::ParamDef>) -> String {
    let mut out = String::new();
    for p in params {
        let swift_name = p.name.to_lower_camel_case();
        out.push_str(&crate::backends::swift::template_env::render(
            "swift_trailing_arg.jinja",
            crate::alef_context! {
                swift_name => &swift_name,
            },
        ));
    }
    out
}

pub(super) fn swift_type_name(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => "String".to_string(),
        TypeRef::Bytes => "[UInt8]".to_string(),
        TypeRef::Path => "String".to_string(),
        TypeRef::Named(name) => name.clone(),
        TypeRef::Optional(inner) => format!("{}?", swift_type_name(inner)),
        TypeRef::Vec(inner) => format!("[{}]", swift_type_name(inner)),
        TypeRef::Map(k, v) => format!("[{}: {}]", swift_type_name(k), swift_type_name(v)),
        TypeRef::Primitive(p) => match p {
            PrimitiveType::Bool => "Bool",
            PrimitiveType::U8 => "UInt8",
            PrimitiveType::U16 => "UInt16",
            PrimitiveType::U32 => "UInt32",
            PrimitiveType::U64 => "UInt64",
            PrimitiveType::I8 => "Int8",
            PrimitiveType::I16 => "Int16",
            PrimitiveType::I32 => "Int32",
            PrimitiveType::I64 => "Int64",
            PrimitiveType::Usize => "UInt",
            PrimitiveType::Isize => "Int",
            PrimitiveType::F32 => "Float",
            PrimitiveType::F64 => "Double",
        }
        .to_string(),
        TypeRef::Unit => "Void".to_string(),
        TypeRef::Json => "String".to_string(),
        TypeRef::Duration => "Duration".to_string(),
        TypeRef::Char => "Character".to_string(),
    }
}

pub(super) fn swift_return_type(ty: &TypeRef) -> String {
    swift_type_name(ty)
}

pub(super) fn swift_return_conversion_suffix(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => ".toString()".to_string(),
        TypeRef::Bytes => ".map { $0 }".to_string(),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Primitive(_)) => ".map { $0 }".to_string(),
        _ => String::new(),
    }
}

pub(super) fn convenience_name_shadows_bridge(func: &FunctionDef) -> bool {
    let swift_inner = swift_ident(&func.name.to_lower_camel_case());
    let wrapper_name = if swift_inner.ends_with("Sync") {
        swift_inner[..swift_inner.len() - 4].to_string()
    } else {
        swift_inner.clone()
    };
    wrapper_name == swift_inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::ResolvedCrateConfig;
    use crate::core::ir::{ParamDef, TypeDef};

    fn emit_overloads(api: &ApiSurface, out: &mut String) {
        let exclude_functions: std::collections::HashSet<String> = std::collections::HashSet::new();
        let features: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let filter = BridgeabilityFilter::new(api, &std::collections::HashSet::new(), &exclude_functions, &features);
        emit_json_string_overloads(api, &std::collections::HashSet::new(), &filter, out);
    }

    /// A non-opaque serde DTO whose fields are not all first-class-supported (e.g. a
    /// `Map` field) is NOT a first-class Codable struct, so its `*FromJson` helper
    /// delegates to `RustBridge.{type}FromJson`. That bridge symbol only exists when
    /// the Rust bridge crate compiled the type for the active feature set. After
    /// `with_cfg_filtered` drops a cfg-gated type whose feature is off, the high-level
    /// `emit_from_json_forwarders` pass must NOT emit a dangling `RustBridge` reference
    /// for it — while a non-gated bridge type must still get its forwarder.
    #[test]
    fn from_json_forwarders_skip_cfg_filtered_bridge_types() {
        use crate::core::ir::FieldDef;

        fn bridge_serde_ty(name: &str, cfg: Option<&str>) -> TypeDef {
            TypeDef {
                name: name.to_string(),
                is_opaque: false,
                has_serde: true,
                cfg: cfg.map(str::to_string),
                // `Duration`, not `Map`: the helper's whole premise is a BRIDGE type, i.e. one that is
                // not first-class, and a `[String: String]` stopped meaning that once Swift
                // dictionaries became legal stored properties. `Duration` still has no idiomatic
                // stored-property spelling. ~keep
                fields: vec![FieldDef {
                    name: "table".to_string(),
                    ty: TypeRef::Duration,
                    ..FieldDef::default()
                }],
                ..TypeDef::default()
            }
        }

        let mut api = ApiSurface::default();
        api.types.push(bridge_serde_ty("PdfMetadata", None));
        api.types.push(bridge_serde_ty("Preset", Some("feature = \"presets\"")));

        let configured: std::collections::HashSet<&str> = ["pdf"].into_iter().collect();
        let filtered = api.with_cfg_filtered(&configured);

        let mapper = SwiftMapper;
        let exclude_types = std::collections::HashSet::new();
        let exclude_fields = std::collections::HashSet::new();
        let known_dto_names = std::collections::HashSet::new();
        let mut out = String::new();
        emit_from_json_forwarders(
            &filtered,
            &exclude_types,
            &mapper,
            &exclude_fields,
            super::super::client::ClientReturnTypes::new(&known_dto_names, &std::collections::HashSet::new()),
            &Default::default(),
            &mut out,
        );

        assert!(
            out.contains("RustBridge.pdfMetadataFromJson"),
            "satisfied opaque type must keep its bridge forwarder. Got:\n{out}"
        );
        assert!(
            !out.contains("presetFromJson") && !out.contains("RustBridge.Preset"),
            "cfg-filtered type must not emit a dangling RustBridge reference. Got:\n{out}"
        );
    }

    #[test]
    fn from_json_forwarders_cover_referenced_opaque_serde_types() {
        use crate::core::ir::FieldDef;

        let mut api = ApiSurface::default();
        api.types.push(TypeDef {
            name: "CredentialConfig".to_owned(),
            is_opaque: true,
            has_serde: true,
            ..TypeDef::default()
        });
        api.types.push(TypeDef {
            name: "UnusedConfig".to_owned(),
            is_opaque: true,
            has_serde: true,
            ..TypeDef::default()
        });
        api.types.push(TypeDef {
            name: "RequestOptions".to_owned(),
            fields: vec![FieldDef {
                name: "credential".to_owned(),
                ty: TypeRef::Named("CredentialConfig".to_owned()),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        });
        let mut out = String::new();

        emit_from_json_forwarders(
            &api,
            &std::collections::HashSet::new(),
            &SwiftMapper,
            &std::collections::HashSet::new(),
            super::super::client::ClientReturnTypes::new(
                &std::collections::HashSet::new(),
                &std::collections::HashSet::new(),
            ),
            &Default::default(),
            &mut out,
        );

        assert!(out.contains("credentialConfigFromJson"), "{out}");
        assert!(out.contains("RustBridge.credentialConfigFromJson"), "{out}");
        assert!(!out.contains("unusedConfigFromJson"), "{out}");
    }

    /// Regression test: a function with two JSON-decoded params used to decode BOTH via
    /// the FIRST param's type, and emitted duplicate `configJson` labels/local names. Each
    /// param must decode via its own type's `*FromJson` helper, keyed by param position, not
    /// by a single shared type. ~keep
    #[test]
    fn json_overload_dispatches_decode_by_param_type_not_position() {
        let mut api = ApiSurface::default();
        api.types.push(TypeDef {
            name: "ConfigA".to_string(),
            has_serde: true,
            is_opaque: false,
            ..TypeDef::default()
        });
        api.types.push(TypeDef {
            name: "ConfigB".to_string(),
            has_serde: true,
            is_opaque: false,
            ..TypeDef::default()
        });
        api.functions.push(FunctionDef {
            name: "process".to_string(),
            rust_path: "sample::process".to_string(),
            params: vec![
                ParamDef {
                    name: "configA".to_string(),
                    ty: TypeRef::Named("ConfigA".to_string()),
                    ..ParamDef::default()
                },
                ParamDef {
                    name: "configB".to_string(),
                    ty: TypeRef::Named("ConfigB".to_string()),
                    ..ParamDef::default()
                },
            ],
            return_type: TypeRef::Unit,
            ..FunctionDef::default()
        });

        let mut out = String::new();
        emit_overloads(&api, &mut out);

        assert!(
            out.contains("let configA = try configAFromJson(configAJson)"),
            "first param must decode via its own type's *FromJson helper. Got:\n{out}"
        );
        assert!(
            out.contains("let configB = try configBFromJson(configBJson)"),
            "second param must decode via its own type's *FromJson helper (regression: both \
             used to decode via the FIRST param's type). Got:\n{out}"
        );
        assert!(
            !out.contains("configAFromJson(configBJson)") && !out.contains("configBFromJson(configAJson)"),
            "a decode function must never be applied to the wrong param's JSON string. Got:\n{out}"
        );
        assert!(
            out.contains("_ configAJson: String") && out.contains("_ configBJson: String"),
            "both parameter labels must be distinct, not duplicated. Got:\n{out}"
        );
    }

    /// Regression test: the IR carries a `_sync` stub alongside a real `_async` twin (e.g.
    /// `download_model_sync` / `download_model_async`, where the sync variant is a stub). A
    /// JSON overload used to be emitted for the sync stub too, calling a typed wrapper that
    /// does not exist -- "no exact matches in call to global function". The sync stub must
    /// get no overload while the async twin still gets one. ~keep
    #[test]
    fn json_overload_skips_sync_stub_when_async_twin_exists() {
        let mut api = ApiSurface::default();
        api.types.push(TypeDef {
            name: "DownloadConfig".to_string(),
            has_serde: true,
            is_opaque: false,
            ..TypeDef::default()
        });
        let param = ParamDef {
            name: "config".to_string(),
            ty: TypeRef::Named("DownloadConfig".to_string()),
            ..ParamDef::default()
        };
        api.functions.push(FunctionDef {
            name: "download_model_sync".to_string(),
            rust_path: "sample::download_model_sync".to_string(),
            params: vec![param.clone()],
            return_type: TypeRef::Unit,
            ..FunctionDef::default()
        });
        api.functions.push(FunctionDef {
            name: "download_model_async".to_string(),
            rust_path: "sample::download_model_async".to_string(),
            params: vec![param],
            return_type: TypeRef::Unit,
            is_async: true,
            ..FunctionDef::default()
        });

        let mut out = String::new();
        emit_overloads(&api, &mut out);

        assert!(
            !out.contains("public func downloadModelSync("),
            "sync stub must not get a JSON overload when an async twin exists. Got:\n{out}"
        );
        assert!(
            out.contains("public func downloadModelAsync("),
            "async twin must still get its JSON overload. Got:\n{out}"
        );
    }

    /// Regression test: the typed wrapper already converts `RustString` -> `String`, but the
    /// JSON overload used to append a second `.toString()` -- "value of type 'String' has no
    /// member 'toString'". The overload's return statement must not append a conversion suffix. ~keep
    #[test]
    fn json_overload_for_string_return_does_not_double_convert() {
        let mut api = ApiSurface::default();
        api.types.push(TypeDef {
            name: "GreetConfig".to_string(),
            has_serde: true,
            is_opaque: false,
            ..TypeDef::default()
        });
        api.functions.push(FunctionDef {
            name: "greet".to_string(),
            rust_path: "sample::greet".to_string(),
            params: vec![ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("GreetConfig".to_string()),
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        });

        let mut out = String::new();
        emit_overloads(&api, &mut out);

        assert!(
            out.contains("public func greet(_ configJson: String) throws -> String {"),
            "expected a JSON overload to be emitted for greet. Got:\n{out}"
        );
        assert!(
            out.contains("return try greet(config: config)\n}"),
            "the overload must return the typed wrapper's result verbatim, with no conversion \
             suffix appended after the call. Got:\n{out}"
        );
        assert!(
            !out.contains(".toString()"),
            "JSON overload for a String-returning function must not double-convert with .toString(). Got:\n{out}"
        );
    }

    /// Regression test (#977): `append_polygon_annotation` returns `Vec<u8>` (`TypeRef::Bytes`),
    /// so `gen_rust_crate::shims::is_bridgeable_fn` skips its `extern "Rust"` declaration. The
    /// typed forwarder and the JSON-string overload used to be emitted regardless, producing a
    /// `RustBridge.appendPolygonAnnotation` reference the shim never declared. A function named
    /// in `[crates.swift] exclude_functions` had the matching problem: the forwarder was
    /// suppressed but the overload still called it. Both emitters must follow the shim
    /// predicate, while a bridgeable sibling is still emitted. ~keep
    #[test]
    fn forwarder_and_json_overload_follow_shim_bridgeability_and_exclusions() {
        use crate::backends::swift::gen_bindings::forwarders;

        let mut api = ApiSurface::default();
        for name in ["PolygonAnnotationInput", "SiblingConfig"] {
            api.types.push(TypeDef {
                name: name.to_string(),
                has_serde: true,
                ..TypeDef::default()
            });
        }
        api.functions.push(FunctionDef {
            name: "append_polygon_annotation".to_string(),
            rust_path: "sample::append_polygon_annotation".to_string(),
            params: vec![ParamDef {
                name: "annotation".to_string(),
                ty: TypeRef::Named("PolygonAnnotationInput".to_string()),
                ..ParamDef::default()
            }],
            return_type: TypeRef::Bytes,
            ..FunctionDef::default()
        });
        api.functions.push(FunctionDef {
            name: "excluded_bridgeable".to_string(),
            rust_path: "sample::excluded_bridgeable".to_string(),
            params: vec![ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("SiblingConfig".to_string()),
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        });
        api.functions.push(FunctionDef {
            name: "bridgeable_sibling".to_string(),
            rust_path: "sample::bridgeable_sibling".to_string(),
            params: vec![ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("SiblingConfig".to_string()),
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        });
        // A `*_sync` function with a `Bytes` first parameter gets convenience wrappers that
        // call the typed forwarder; those must follow the same predicate.
        api.functions.push(FunctionDef {
            name: "compress_sync".to_string(),
            rust_path: "sample::compress_sync".to_string(),
            params: vec![ParamDef {
                name: "data".to_string(),
                ty: TypeRef::Bytes,
                ..ParamDef::default()
            }],
            return_type: TypeRef::Bytes,
            ..FunctionDef::default()
        });

        let config = ResolvedCrateConfig {
            swift: Some(crate::core::config::SwiftConfig {
                exclude_functions: vec!["excluded_bridgeable".to_string()],
                ..Default::default()
            }),
            ..ResolvedCrateConfig::default()
        };
        let exclude_types = std::collections::HashSet::new();
        let exclude_functions = crate::backends::swift::gen_rust_crate::excluded_function_names(&api, &config);
        let features: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let filter = BridgeabilityFilter::new(&api, &exclude_types, &exclude_functions, &features);

        let mut out = String::new();
        forwarders::emit_free_function_forwarders(
            &api,
            &config,
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            "SampleError",
            &std::collections::HashSet::new(),
            &exclude_types,
            &filter,
            &mut out,
        );
        crate::backends::swift::gen_bindings::client::emit_convenience_wrappers(
            &api,
            &exclude_types,
            &exclude_functions,
            &filter,
            &mut out,
        );
        emit_json_string_overloads(&api, &exclude_types, &filter, &mut out);

        assert!(
            !out.contains("appendPolygonAnnotation"),
            "a Bytes-returning function the shim cannot bridge must get neither a typed \
             forwarder nor a JSON overload. Got:\n{out}"
        );
        assert!(
            !out.contains("excludedBridgeable"),
            "exclude_functions must suppress both the typed forwarder and the JSON overload, \
             which used to call the removed forwarder. Got:\n{out}"
        );
        assert!(
            !out.contains("compressSync") && !out.contains("func compress("),
            "a byte/path convenience wrapper must not be emitted for a function whose typed \
             forwarder the shim skipped. Got:\n{out}"
        );
        assert!(
            out.contains("func bridgeableSibling(") && out.contains("RustBridge.bridgeableSibling("),
            "a bridgeable, non-excluded sibling must still get its typed forwarder. Got:\n{out}"
        );
        assert!(
            out.contains("public func bridgeableSibling(_ configJson: String)"),
            "a bridgeable, non-excluded sibling must still get its JSON overload. Got:\n{out}"
        );
    }
}
