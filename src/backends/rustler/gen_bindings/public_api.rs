use crate::backends::rustler::elixir_escape::escape_elixir_string_literal;
use crate::backends::rustler::gen_bindings::helpers::{
    collect_types_for_nif_derives, elixir_enum_return_pipe, elixir_enum_return_spec, elixir_return_typespec,
    elixir_safe_param_name, elixir_typespec, emit_elixir_doc_attr, tagged_return_enum_names,
};
use crate::backends::rustler::gen_bindings::public_api_args::{
    emit_tagged_enum_encoder, function_deserialization_introduces_result, json_encode_param_indices, keyword_nif_arg,
    nif_arg, tagged_enum_param_map,
};
use crate::backends::rustler::gen_bindings::public_api_delegates::append_trait_bridge_delegates;
use crate::backends::rustler::gen_bindings::public_api_opaque_methods::{
    TopLevelOpaqueMethodsContext, append_top_level_opaque_methods,
};
use crate::backends::rustler::gen_bindings::public_api_render::render_public_nif_call;
use crate::backends::rustler::gen_bindings::public_files::{self, PublicFileContext};
use crate::backends::rustler::template_env;
use crate::core::backend::GeneratedFile;
use crate::core::config::{BridgeBinding, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use ahash::{AHashMap, AHashSet};
use heck::{ToPascalCase, ToSnakeCase};
use std::path::PathBuf;

/// Emit the `@doc` attribute for a public function, plus `@deprecated` when the
/// IR marks it deprecated.
///
/// Deprecated functions get a heredoc `@doc` carrying the full summary and the
/// deprecation note (the source note often sits below the summary paragraph, so
/// the summary-only line used for everything else would drop it).
fn emit_function_doc(out: &mut String, doc: &str, version: &crate::core::ir::VersionAnnotation, fallback: &str) {
    let summary = if doc.is_empty() {
        fallback.to_string()
    } else {
        crate::codegen::doc_emission::doc_first_paragraph_joined(doc)
    };
    match &version.deprecated {
        Some(dep) => {
            let message = crate::codegen::doc_emission::deprecation_message(dep);
            let escaped = escape_elixir_string_literal(&message);
            out.push_str(&format!("  @deprecated \"{escaped}\"\n"));
            let body = format!("{summary}\n\nDeprecated: {message}");
            emit_elixir_doc_attr(out, "doc", &body, "  ");
        }
        None => out.push_str(&template_env::render(
            "elixir_doc_line.jinja",
            crate::alef_context! { doc_line => escape_elixir_string_literal(&summary) },
        )),
    }
}

/// The `bridge`-typed parameter's index, when a function takes a trait bridge directly.
fn visitor_bridge_param_index(params: &[crate::core::ir::ParamDef], config: &ResolvedCrateConfig) -> Option<usize> {
    params.iter().position(|p| {
        config
            .trait_bridges_for(crate::core::config::Language::Elixir)
            .any(|b| {
                b.param_name.as_deref() == Some(p.name.as_str())
                    || named_param_type(&p.ty).is_some_and(|n| b.type_alias.as_deref() == Some(n))
            })
    })
}

/// The options parameter carrying a trait bridge in one of its fields, and that field's name.
fn options_field_bridge(params: &[crate::core::ir::ParamDef], config: &ResolvedCrateConfig) -> Option<(usize, String)> {
    params.iter().enumerate().find_map(|(idx, p)| {
        let type_name = named_param_type(&p.ty)?;
        config
            .trait_bridges_for(crate::core::config::Language::Elixir)
            .find(|b| b.bind_via == BridgeBinding::OptionsField && b.options_type.as_deref() == Some(type_name))
            .map(|b| (idx, b.resolved_options_field().unwrap_or("visitor").to_string()))
    })
}

fn named_param_type(ty: &crate::core::ir::TypeRef) -> Option<&str> {
    use crate::core::ir::TypeRef;
    match ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the facade carries a trait bridge through one of `params`, which keeps the function
/// positional instead of folding trailing optionals into keyword `opts`.
pub(crate) fn elixir_has_bridged_param(params: &[crate::core::ir::ParamDef], config: &ResolvedCrateConfig) -> bool {
    visitor_bridge_param_index(params, config).is_some() || options_field_bridge(params, config).is_some()
}

/// Docs/backend shared view of how the Elixir public facade shapes a function's parameters.
#[derive(Debug, Clone)]
pub(crate) struct ElixirParamShape {
    /// Emitted safe parameter names, in declaration order.
    pub names: Vec<String>,
    /// Whether each parameter is optional in the lowered host API.
    pub optional: Vec<bool>,
    /// Number of leading positional parameters (the rest are folded into keyword `opts`).
    pub required_count: usize,
    /// Whether trailing parameters are exposed through a single `opts \\ []` keyword list.
    pub use_keyword_opts: bool,
}

/// Compute the Elixir facade's parameter lowering for `params` against `api`.
pub(crate) fn elixir_param_shape(
    params: &[crate::core::ir::ParamDef],
    api: &ApiSurface,
    bridged: bool,
) -> ElixirParamShape {
    let opaque_types: AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    let default_types: AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.has_default && !t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    let param_types: Vec<String> = params
        .iter()
        .map(|p| {
            let base = elixir_typespec(&p.ty, &opaque_types, &default_types);
            if p.optional && !base.ends_with("| nil") {
                format!("{base} | nil")
            } else {
                base
            }
        })
        .collect();
    let trailing_optional_count = params
        .iter()
        .rev()
        .zip(param_types.iter().rev())
        .take_while(|(p, type_str)| p.optional || type_str.contains("| nil"))
        .count();
    let names: Vec<String> = params.iter().map(|p| elixir_safe_param_name(&p.name)).collect();
    let required_count = params.len() - trailing_optional_count;
    let use_keyword_opts = !bridged && trailing_optional_count >= 2;
    let optional = params
        .iter()
        .enumerate()
        .map(|(idx, p)| p.optional || (trailing_optional_count > 0 && idx >= required_count))
        .collect();
    ElixirParamShape {
        names,
        optional,
        required_count,
        use_keyword_opts,
    }
}

pub(super) fn generate_public_api(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<Vec<GeneratedFile>> {
    let deduped_api = api.with_deduped_functions();
    let api = &deduped_api;

    let app_name = config.elixir_app_name();
    let app_module = app_name.to_pascal_case();
    let native_mod = format!("{app_module}.Native");
    let crate_name = config.name.replace('-', "_");
    let elixir_lang = crate::core::config::Language::Elixir;
    let enabled_features = crate::codegen::cfg::enabled_features_for_language(config, elixir_lang);

    let elixir_config = config.elixir.as_ref();
    let exclude_functions: AHashSet<String> = elixir_config
        .map(|c| c.exclude_functions.iter().cloned().collect())
        .unwrap_or_default();

    let binding_excluded_names: Vec<String> = api
        .types
        .iter()
        .filter(|t| t.binding_excluded)
        .map(|t| t.name.clone())
        .collect();
    let mut exclude_types: AHashSet<&str> = elixir_config
        .map(|c| c.exclude_types.iter().map(String::as_str).collect())
        .unwrap_or_default();
    exclude_types.extend(binding_excluded_names.iter().map(String::as_str));
    let public_types = public_files::known_public_types(api, &exclude_types);

    let opaque_types: AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();

    let default_types: AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.has_default && !t.is_opaque)
        .map(|t| t.name.clone())
        .collect();

    // The exact set the native generator term-decodes, so the facade and the NIF agree on which
    // DTO/`Vec<DTO>` parameters must not be `Jason.encode!`d (alef#1048). ~keep
    let term_decoded_types = super::native::term_decoded_type_names(
        api,
        &exclude_types,
        &collect_types_for_nif_derives(api, &exclude_types),
    );

    // Index serde-tagged enums (`#[serde(tag = "...")]`) by name. The wrapper layer
    let enum_lookup: AHashMap<String, &crate::core::ir::EnumDef> =
        api.enums.iter().map(|e| (e.name.clone(), e)).collect();

    let mut tagged_enums_used: AHashSet<String> = AHashSet::new();
    let return_enums = tagged_return_enum_names(api);

    let (output_dir, mut files) = public_files::generated_module_files(
        api,
        config,
        PublicFileContext {
            app_name: &app_name,
            app_module: &app_module,
            crate_name: &crate_name,
            exclude_functions: &exclude_functions,
            exclude_types: &exclude_types,
            opaque_types: &opaque_types,
            configured_features: &enabled_features,
        },
    );

    let mut content = crate::core::hash::header(crate::core::hash::CommentStyle::Hash);
    content.push_str(&template_env::render(
        "elixir_module_header.jinja",
        crate::alef_context! {
            app_module => &app_module,
            moduledoc => &format!("High-level API for {app_name}"),
        },
    ));

    for func in api
        .functions
        .iter()
        .filter(|f| !exclude_functions.contains(f.name.as_str()))
    {
        let public_fn_name = func.name.to_snake_case();
        let nif_fn_name = if func.is_async {
            let s = public_fn_name.clone();
            if s.ends_with("_async") { s } else { format!("{s}_async") }
        } else {
            public_fn_name.clone()
        };
        let param_types: Vec<String> = func
            .params
            .iter()
            .map(|p| {
                let base = elixir_typespec(&p.ty, &opaque_types, &default_types);
                if p.optional && !base.ends_with("| nil") {
                    format!("{base} | nil")
                } else {
                    base
                }
            })
            .collect();
        let return_spec = elixir_return_typespec(
            &func.return_type,
            func.error_type.is_some(),
            &opaque_types,
            &app_module,
            &public_types,
        );
        let all_params: Vec<String> = func.params.iter().map(|p| elixir_safe_param_name(&p.name)).collect();

        let trailing_optional_count = func
            .params
            .iter()
            .rev()
            .zip(param_types.iter().rev())
            .take_while(|(p, type_str)| p.optional || type_str.contains("| nil"))
            .count();

        let json_encode_params =
            json_encode_param_indices(&func.params, &opaque_types, &default_types, false, &term_decoded_types);
        let unwrap_deserialization_result =
            function_deserialization_introduces_result(func, &opaque_types, &default_types);
        let return_pipe = elixir_enum_return_pipe(
            &func.return_type,
            !unwrap_deserialization_result && (func.is_async || func.error_type.is_some()),
            &app_module,
            &return_enums,
        );
        let return_spec = elixir_enum_return_spec(&return_spec, &app_module, &return_enums);
        let tagged_enum_params = tagged_enum_param_map(&func.params, &enum_lookup);
        tagged_enums_used.extend(tagged_enum_params.values().map(|param| param.enum_name.clone()));

        let visitor_bridge_param_idx = visitor_bridge_param_index(&func.params, config);
        let options_field_bridge = options_field_bridge(&func.params, config);

        let visitor_bridge_idx =
            visitor_bridge_param_idx.or_else(|| options_field_bridge.as_ref().map(|(idx, _)| *idx));
        let trailing_keyword_count = if visitor_bridge_idx.is_some() {
            0
        } else {
            trailing_optional_count
        };
        let use_keyword_opts = trailing_keyword_count >= 2;

        let arity_variants: Vec<usize> = if !use_keyword_opts && trailing_optional_count > 0 {
            ((all_params.len() - trailing_optional_count)..=all_params.len()).collect()
        } else if use_keyword_opts {
            vec![]
        } else {
            vec![all_params.len()]
        };

        if use_keyword_opts {
            let required_count = all_params.len() - trailing_keyword_count;
            let required_params = &all_params[..required_count];
            let required_types = &param_types[..required_count];
            let optional_ir_params = &func.params[required_count..];

            if !content.is_empty() && !content.ends_with("\n\n") {
                content.push('\n');
            }
            emit_function_doc(&mut content, &func.doc, &func.version, "Function");

            let mut spec_types: Vec<String> = required_types.to_vec();
            spec_types.push("keyword()".to_string());
            let spec_inline = format!("  @spec {public_fn_name}({}) :: {return_spec}", spec_types.join(", "));
            if spec_inline.len() > 98 {
                let spec_broken = format!(
                    "  @spec {public_fn_name}({}) ::\n          {return_spec}",
                    spec_types.join(", ")
                );
                if spec_broken.lines().all(|l| l.len() <= 98) {
                    content.push_str(&spec_broken);
                    content.push('\n');
                } else {
                    content.push_str(&template_env::render(
                        "elixir_spec_multiline.jinja",
                        crate::alef_context! {
                            func_name => &public_fn_name,
                            param_types => &spec_types,
                            return_spec => &return_spec,
                        },
                    ));
                }
            } else {
                content.push_str(&spec_inline);
                content.push('\n');
            }

            let mut def_parts: Vec<String> = required_params.to_vec();
            def_parts.push("opts \\\\ []".to_string());
            let def_params = def_parts.join(", ");

            let mut nif_call_parts: Vec<String> = required_params
                .iter()
                .enumerate()
                .map(|(idx, req_param)| nif_arg(idx, req_param, &json_encode_params, &tagged_enum_params))
                .collect();
            nif_call_parts.extend(optional_ir_params.iter().enumerate().map(|(param_offset, opt_p)| {
                let opt_idx = required_count + param_offset;
                let safe_name = elixir_safe_param_name(&opt_p.name);
                keyword_nif_arg(opt_idx, &safe_name, &json_encode_params, &tagged_enum_params)
            }));
            let nif_call_str = nif_call_parts.join(",\n      ");
            content.push_str(&template_env::render(
                "elixir_def_simple.jinja",
                crate::alef_context! {
                    func_name => &public_fn_name,
                    params => &def_params,
                },
            ));
            content.push_str(&render_public_nif_call(
                &native_mod,
                &nif_fn_name,
                &nif_call_str,
                unwrap_deserialization_result,
                true,
                "    ",
                return_pipe.as_deref(),
            ));
            content.push_str("  end\n\n");
        } else if arity_variants.is_empty() && trailing_optional_count == 0 && !all_params.is_empty() {
            let param_with_defaults: Vec<String> = param_types
                .iter()
                .zip(&all_params)
                .map(|(type_str, param_name)| {
                    if type_str.contains("| nil") {
                        format!("{param_name} \\\\ nil")
                    } else {
                        param_name.clone()
                    }
                })
                .collect();

            if !content.is_empty() && !content.ends_with("\n\n") {
                content.push('\n');
            }
            emit_function_doc(&mut content, &func.doc, &func.version, "Function");
            let spec_inline = format!("  @spec {public_fn_name}({}) :: {return_spec}", param_types.join(", "));
            if spec_inline.len() > 98 {
                let spec_broken = format!(
                    "  @spec {public_fn_name}({}) ::\n          {return_spec}",
                    param_types.join(", ")
                );
                if spec_broken.lines().all(|l| l.len() <= 98) {
                    content.push_str(&spec_broken);
                    content.push('\n');
                } else {
                    content.push_str(&template_env::render(
                        "elixir_spec_multiline.jinja",
                        crate::alef_context! {
                            func_name => &public_fn_name,
                            param_types => &param_types,
                            return_spec => &return_spec,
                        },
                    ));
                }
            } else {
                content.push_str(&spec_inline);
                content.push('\n');
            }

            content.push_str(&template_env::render(
                "elixir_def_simple.jinja",
                crate::alef_context! {
                    func_name => &public_fn_name,
                    params => &param_with_defaults.join(", "),
                },
            ));
            let single_arity_nif_args: Vec<String> = all_params
                .iter()
                .enumerate()
                .map(|(i, p)| nif_arg(i, p, &json_encode_params, &tagged_enum_params))
                .collect();
            content.push_str(&render_public_nif_call(
                &native_mod,
                &nif_fn_name,
                &single_arity_nif_args.join(", "),
                unwrap_deserialization_result,
                false,
                "    ",
                return_pipe.as_deref(),
            ));
            content.push_str("  end\n\n");
        }

        for arity in &arity_variants {
            let arity_params_slice = &all_params[..*arity];
            let arity_types = &param_types[..*arity];

            let required_count = all_params.len() - trailing_optional_count;
            let single_clause = arity_variants.len() == 1;
            let arity_params: Vec<String> = arity_params_slice
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let has_nil_option = param_types.get(i).map(|t| t.contains("| nil")).unwrap_or(false);
                    if single_clause && ((i >= required_count && i < *arity) || has_nil_option) {
                        format!("{p} \\\\ nil")
                    } else {
                        p.clone()
                    }
                })
                .collect();

            if !content.is_empty() && !content.ends_with("\n\n") {
                content.push('\n');
            }
            emit_function_doc(&mut content, &func.doc, &func.version, "Function");
            let spec_inline = format!("  @spec {public_fn_name}({}) :: {return_spec}", arity_types.join(", "));
            if spec_inline.len() > 98 {
                let spec_broken = format!(
                    "  @spec {public_fn_name}({}) ::\n          {return_spec}",
                    arity_types.join(", ")
                );
                if spec_broken.lines().all(|l| l.len() <= 98) {
                    content.push_str(&spec_broken);
                    content.push('\n');
                } else {
                    content.push_str(&template_env::render(
                        "elixir_spec_multiline.jinja",
                        crate::alef_context! {
                            func_name => &public_fn_name,
                            param_types => &arity_types,
                            return_spec => &return_spec,
                        },
                    ));
                }
            } else {
                content.push_str(&spec_inline);
                content.push('\n');
            }

            let nif_call_args: Vec<String> = all_params
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    if i < *arity {
                        nif_arg(i, p, &json_encode_params, &tagged_enum_params)
                    } else {
                        "nil".to_string()
                    }
                })
                .collect();

            if let Some((opts_idx, ref field_name)) = options_field_bridge
                && *arity > opts_idx
            {
                let opts_param = &all_params[opts_idx];
                content.push_str(&template_env::render(
                    "elixir_def_with_guard.jinja",
                    crate::alef_context! {
                        func_name => &public_fn_name,
                        params => &arity_params.join(", "),
                        guard_param => opts_param,
                    },
                ));
                content.push_str(&template_env::render(
                    "elixir_map_pop_unpack.jinja",
                    crate::alef_context! {
                        opts_param => opts_param,
                        field_name => field_name,
                    },
                ));
                content.push('\n');
                content.push_str("    if is_map(visitor) do\n");
                let mut with_visitor_args: Vec<String> = nif_call_args
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        if i == opts_idx {
                            "if(map_size(clean_opts) == 0, do: nil, else: Jason.encode!(clean_opts))".to_string()
                        } else {
                            a.clone()
                        }
                    })
                    .collect();
                with_visitor_args.push("visitor".to_string());
                let with_visitor_args_str = with_visitor_args.join(", ");
                let single_line =
                    format!("      {{:ok, _}} = {native_mod}.{nif_fn_name}_with_visitor({with_visitor_args_str})\n");
                if single_line.len() > 98 {
                    content.push_str(&template_env::render(
                        "elixir_visitor_call_multiline.ex.jinja",
                        crate::alef_context! {
                            native_mod => &native_mod,
                            func_name => &nif_fn_name,
                            args => &with_visitor_args,
                        },
                    ));
                } else {
                    content.push_str(&single_line);
                }
                content.push('\n');
                content.push_str(&template_env::render(
                    "elixir_visitor_receive.jinja",
                    crate::alef_context! {
                        visitor_param => "visitor",
                    },
                ));
                content.push_str("    else\n");
                let plain_args: Vec<String> = nif_call_args
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        if i == opts_idx {
                            "if(map_size(clean_opts) == 0, do: nil, else: Jason.encode!(clean_opts))".to_string()
                        } else {
                            a.clone()
                        }
                    })
                    .collect();
                let plain_args_str = plain_args.join(", ");
                content.push_str(&render_public_nif_call(
                    &native_mod,
                    &nif_fn_name,
                    &plain_args_str,
                    unwrap_deserialization_result,
                    false,
                    "      ",
                    return_pipe.as_deref(),
                ));
                content.push_str("    end\n");
                content.push_str("  end\n\n");

                let nil_clause_params: Vec<String> = arity_params
                    .iter()
                    .enumerate()
                    .map(|(i, p)| if i == opts_idx { "nil".to_string() } else { p.clone() })
                    .collect();
                let nil_nif_args: Vec<String> = nif_call_args
                    .iter()
                    .enumerate()
                    .map(|(i, a)| if i == opts_idx { "nil".to_string() } else { a.clone() })
                    .collect();
                content.push_str(&template_env::render(
                    "elixir_def_simple.jinja",
                    crate::alef_context! {
                        func_name => &public_fn_name,
                        params => &nil_clause_params.join(", "),
                    },
                ));
                content.push_str(&render_public_nif_call(
                    &native_mod,
                    &nif_fn_name,
                    &nil_nif_args.join(", "),
                    unwrap_deserialization_result,
                    false,
                    "    ",
                    return_pipe.as_deref(),
                ));
                content.push_str("  end\n\n");
                continue;
            }

            if let Some(vis_idx) = visitor_bridge_param_idx
                && *arity > vis_idx
            {
                let vis_param = &all_params[vis_idx];
                content.push_str(&template_env::render(
                    "elixir_def_with_guard.jinja",
                    crate::alef_context! {
                        func_name => &public_fn_name,
                        params => &arity_params.join(", "),
                        guard_param => vis_param,
                    },
                ));
                let with_visitor_args = nif_call_args.join(", ");
                content.push_str(&template_env::render(
                    "elixir_visitor_call.jinja",
                    crate::alef_context! {
                        native_mod => &native_mod,
                        func_name => &nif_fn_name,
                        args => &with_visitor_args,
                    },
                ));
                content.push_str(&template_env::render(
                    "elixir_visitor_receive.jinja",
                    crate::alef_context! {
                        visitor_param => vis_param,
                    },
                ));
                content.push_str("  end\n\n");
                emit_function_doc(&mut content, &func.doc, &func.version, "Function");
                let spec_inline = format!("  @spec {public_fn_name}({}) :: {return_spec}", arity_types.join(", "));
                if spec_inline.len() > 98 {
                    let spec_broken = format!(
                        "  @spec {public_fn_name}({}) ::\n          {return_spec}",
                        arity_types.join(", ")
                    );
                    if spec_broken.lines().all(|l| l.len() <= 98) {
                        content.push_str(&spec_broken);
                    } else {
                        content.push_str(&template_env::render(
                            "elixir_spec_multiline.jinja",
                            crate::alef_context! {
                                func_name => &public_fn_name,
                                param_types => &arity_types,
                                return_spec => &return_spec,
                            },
                        ));
                    }
                } else {
                    content.push_str(&spec_inline);
                }
                content.push('\n');
                content.push_str(&template_env::render(
                    "elixir_def_simple.jinja",
                    crate::alef_context! {
                        func_name => &public_fn_name,
                        params => &arity_params.join(", "),
                    },
                ));
                content.push_str(&render_public_nif_call(
                    &native_mod,
                    &nif_fn_name,
                    &nif_call_args.join(", "),
                    unwrap_deserialization_result,
                    false,
                    "    ",
                    return_pipe.as_deref(),
                ));
                content.push_str("  end\n\n");
                continue;
            }

            if arity_params.is_empty() {
                content.push_str(&template_env::render(
                    "elixir_def_zero_arity.jinja",
                    crate::alef_context! {
                        func_name => &public_fn_name,
                    },
                ));
                content.push_str(&render_public_nif_call(
                    &native_mod,
                    &nif_fn_name,
                    &nif_call_args.join(", "),
                    unwrap_deserialization_result,
                    false,
                    "    ",
                    return_pipe.as_deref(),
                ));
            } else {
                content.push_str(&template_env::render(
                    "elixir_def_simple.jinja",
                    crate::alef_context! {
                        func_name => &public_fn_name,
                        params => &arity_params.join(", "),
                    },
                ));
                content.push_str(&render_public_nif_call(
                    &native_mod,
                    &nif_fn_name,
                    &nif_call_args.join(", "),
                    unwrap_deserialization_result,
                    false,
                    "    ",
                    return_pipe.as_deref(),
                ));
            }
            content.push_str("  end\n\n");
        }
    }

    crate::backends::rustler::gen_bindings::public_api_delegates::append_visitor_receive_loop(
        &mut content,
        api,
        config,
        &native_mod,
    );

    for error in &api.errors {
        for method in error.methods.iter().filter(|m| !m.sanitized) {
            let nif_fn_name = format!("{}_{}", error.name.to_lowercase(), method.name);
            let return_spec =
                elixir_return_typespec(&method.return_type, false, &opaque_types, &app_module, &public_types);
            let fallback = format!("Returns the `{}` value for the given error message.", method.name);
            emit_function_doc(&mut content, &method.doc, &method.version, &fallback);
            content.push_str(&template_env::render(
                "elixir_error_spec.ex.jinja",
                crate::alef_context! {
                    func_name => &nif_fn_name,
                    return_spec => &return_spec,
                },
            ));
            content.push_str(&template_env::render(
                "elixir_def_simple.jinja",
                crate::alef_context! {
                    func_name => &nif_fn_name,
                    params => "msg",
                },
            ));
            content.push_str(&template_env::render(
                "elixir_def_nif_call.jinja",
                crate::alef_context! {
                    native_mod => &native_mod,
                    func_name => &nif_fn_name,
                    args => "msg",
                },
            ));
            content.push_str("  end\n\n");
        }
    }

    let streaming_adapters: Vec<_> = config
        .adapters
        .iter()
        .filter(|a| matches!(a.pattern, crate::core::config::AdapterPattern::Streaming))
        .collect();

    for adapter in streaming_adapters {
        let Some(owner) = adapter.owner_type.as_deref() else {
            continue;
        };
        let owner_lc = owner.to_lowercase();
        let start_fn = format!("{owner_lc}_{}_start", adapter.name);
        let next_fn = format!("{owner_lc}_{}_next", adapter.name);
        let stream_fn = adapter.name.to_snake_case();

        let mut start_param_names: Vec<String> = vec!["client".to_string()];
        for p in &adapter.params {
            start_param_names.push(elixir_safe_param_name(&p.name));
        }
        let start_call_args = start_param_names.join(", ");

        content.push_str(&template_env::render(
            "elixir_streaming_start_wrapper.jinja",
            crate::alef_context! {
                core_path => &adapter.core_path,
                start_fn => &start_fn,
                start_call_args => &start_call_args,
                native_mod => &native_mod,
            },
        ));
        content.push('\n');

        content.push_str(&template_env::render(
            "elixir_streaming_next_wrapper.jinja",
            crate::alef_context! {
                next_fn => &next_fn,
                native_mod => &native_mod,
            },
        ));
        content.push('\n');

        let req_param = adapter
            .params
            .first()
            .map(|p| elixir_safe_param_name(&p.name))
            .unwrap_or_else(|| "request".to_string());
        let exception_module = format!("{app_module}.StreamError");
        content.push_str(&template_env::render(
            "elixir_streaming_unfold_wrapper.jinja",
            crate::alef_context! {
                core_path => &adapter.core_path,
                stream_fn => &stream_fn,
                req_param => &req_param,
                native_mod => &native_mod,
                start_fn => &start_fn,
                next_fn => &next_fn,
                exception_module => &exception_module,
            },
        ));
        content.push('\n');
    }

    append_top_level_opaque_methods(
        &mut content,
        api,
        config,
        &exclude_functions,
        &TopLevelOpaqueMethodsContext {
            exclude_types: &exclude_types,
            opaque_types: &opaque_types,
            default_types: &default_types,
            term_decoded_types: &term_decoded_types,
            native_mod: &native_mod,
            app_module: &app_module,
            return_enums: &return_enums,
        },
    );

    let api_fn_names: AHashSet<String> = api.functions.iter().map(|f| f.name.clone()).collect();
    append_trait_bridge_delegates(
        &mut content,
        config,
        &crate::backends::rustler::gen_bindings::public_api_delegates::TraitDelegateCtx {
            api,
            app_module: &app_module,
            opaque_types: &opaque_types,
            default_types: &default_types,
            api_fn_names: &api_fn_names,
            native_mod: &native_mod,
        },
    );

    if !config.components.is_empty() {
        content.push_str(&format!(
            "  @spec component_load(String.t()) :: {{:ok, nil}} | {{:error, String.t()}}\n  def component_load(component), do: {native_mod}.component_load(component)\n\n  @spec component_prefetch([String.t()] | nil) :: {{:ok, [String.t()]}} | {{:error, String.t()}}\n  def component_prefetch(components \\\\ nil), do: {native_mod}.component_prefetch(components)\n\n  @spec component_status(String.t()) :: {{:ok, String.t()}} | {{:error, String.t()}}\n  def component_status(component), do: {native_mod}.component_status(component)\n\n  @spec component_cache_path(String.t()) :: {{:ok, String.t()}} | {{:error, String.t()}}\n  def component_cache_path(component), do: {native_mod}.component_cache_path(component)\n\n"
        ));
    }

    if !tagged_enums_used.is_empty() {
        let mut sorted: Vec<&String> = tagged_enums_used.iter().collect();
        sorted.sort();
        for enum_name in sorted {
            if let Some(enum_def) = enum_lookup.get(enum_name) {
                if !content.ends_with("\n\n") {
                    content.push('\n');
                }
                content.push_str(&emit_tagged_enum_encoder(enum_def));
            }
        }
    }

    let trimmed = content.trim_end_matches('\n');
    content = format!("{trimmed}\nend\n");

    public_files::append_error_exceptions(&mut content, api, &app_module);
    public_files::append_stream_error_exception(&mut content, config, &app_module);

    content = content.replace(
        "do nil -> nil; v -> Jason.encode!(v) end",
        "do nil -> nil; v when is_binary(v) -> v; v -> Jason.encode!(v) end",
    );

    files.push(GeneratedFile {
        path: PathBuf::from(&output_dir).join(format!("{}.ex", app_name.to_snake_case())),
        content,
        generated_header: false,
    });

    Ok(files)
}
