use crate::backends::php::gen_bindings::opaque_files::{PhpOpaqueClassEnv, gen_php_opaque_class_file};
use crate::backends::php::gen_bindings::php_types::{
    enum_aware_php_phpdoc_type, enum_aware_php_type, json_text_return,
};
use crate::backends::php::gen_bindings::types::{is_tagged_data_enum, is_untagged_data_enum};
use crate::backends::php::layout::php_class_output_dir;
use crate::backends::php::naming::php_autoload_namespace;
use crate::codegen::doc_emission;
use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::{ApiSurface, TypeRef};
use ahash::AHashSet;
use heck::ToLowerCamelCase;
use std::path::PathBuf;

pub(super) fn generate_public_api(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<Vec<GeneratedFile>> {
    let deduped_api = api.with_deduped_functions();
    let api = &deduped_api;

    let extension_name = config.php_extension_name();
    let class_name = crate::backends::php::naming::php_public_class_name(&extension_name);

    let mut content = String::new();
    content.push_str(&crate::backends::php::template_env::render(
        "php_file_header.jinja",
        minijinja::Value::default(),
    ));
    content.push_str(&hash::header(CommentStyle::DoubleSlash));
    content.push_str(&crate::backends::php::template_env::render(
        "php_declare_strict_types.jinja",
        minijinja::Value::default(),
    ));
    content.push('\n');

    let namespace = php_autoload_namespace(config);

    content.push_str(&crate::backends::php::template_env::render(
        "php_namespace.jinja",
        crate::alef_context! { namespace => &namespace },
    ));
    content.push('\n');
    content.push_str(&crate::backends::php::template_env::render(
        "php_facade_class_declaration.jinja",
        crate::alef_context! { class_name => &class_name },
    ));

    let bridge_param_names_pub: ahash::AHashSet<&str> = crate::backends::php::trait_bridge::active_bridges(config)
        .filter_map(|b| b.param_name.as_deref())
        .collect();

    let php_exclude_functions: AHashSet<String> = config
        .php
        .as_ref()
        .map(|c| c.exclude_functions.iter().cloned().collect())
        .unwrap_or_default();

    // A struct with a serde default on any field is emitted with a `from_json`
    // constructor, not a no-arg `new`; default-constructing it in the facade calls a
    // constructor the extension does not expose. Its native parameter is `Option<&T>`,
    // so the facade passes null instead of an instance.
    let from_json_only_types: AHashSet<String> = api
        .types
        .iter()
        .filter(|t| !t.is_opaque)
        .filter(|t| {
            t.has_default
                || t.fields
                    .iter()
                    .any(|f| f.default.is_some() || f.typed_default.is_some())
        })
        .map(|t| t.name.clone())
        .collect();

    let no_arg_constructor_types: AHashSet<String> = api
        .types
        .iter()
        .filter(|t| !t.is_opaque && t.fields.iter().all(|f| f.optional))
        .filter(|t| !from_json_only_types.contains(&t.name))
        .map(|t| t.name.clone())
        .collect();

    // Same universe `type_stubs.rs` derives for the PHPStan stub: a unit-variant enum lowers to a
    // plain PHP `string` at runtime (`PhpMapper::named`), so this facade must type its params and
    // return values the same way — it calls straight into the native `...Api` class positionally,
    // so a bare enum-class type hint here isn't just misleading documentation, it makes the method
    // uncallable (the constants-only class `gen_enum_constants` emits has no instances a caller
    // could ever construct to satisfy the hint). ~keep
    let enum_names: AHashSet<String> = api
        .enums
        .iter()
        .filter(|e| !is_tagged_data_enum(e) && !is_untagged_data_enum(e))
        .map(|e| e.name.clone())
        .collect();

    let untagged_data_enum_names: AHashSet<String> = api
        .enums
        .iter()
        .filter(|e| is_untagged_data_enum(e))
        .map(|e| e.name.clone())
        .collect();

    for func in &api.functions {
        if config.trait_bridge_manages_function(&func.name) {
            continue;
        }
        if php_exclude_functions.contains(&func.name) {
            continue;
        }
        let method_name = func.name.to_lower_camel_case();
        let returned = json_text_return(&func.return_type, &untagged_data_enum_names);
        let return_php_type = enum_aware_php_type(&returned, &enum_names);

        let visible_params: Vec<_> = func
            .params
            .iter()
            .filter(|p| !bridge_param_names_pub.contains(p.name.as_str()))
            .collect();

        content.push_str(&crate::backends::php::template_env::render(
            "php_phpdoc_block_start.jinja",
            minijinja::Value::default(),
        ));
        if func.doc.is_empty() {
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_text_line.jinja",
                crate::alef_context! { text => &format!("{}.", method_name) },
            ));
        } else {
            let sections = doc_emission::parse_rustdoc_sections(&func.doc);
            for line in sections.summary.lines() {
                content.push_str("     * ");
                content.push_str(&doc_emission::escape_block_comment_close(line));
                content.push('\n');
            }
            // Skip Arguments, Returns, Errors, Example — they're emitted as @param/@return/@throws below.
        }
        content.push_str(&crate::backends::php::template_env::render(
            "php_phpdoc_empty_line.jinja",
            minijinja::Value::default(),
        ));
        for p in &visible_params {
            let ptype = enum_aware_php_phpdoc_type(&p.ty, &enum_names);
            let nullable_prefix = if p.optional && !ptype.starts_with('?') { "?" } else { "" };
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_param_line.jinja",
                crate::alef_context! {
                    nullable_prefix => nullable_prefix,
                    param_type => &ptype,
                    param_name => &p.name,
                },
            ));
        }
        let return_phpdoc = enum_aware_php_phpdoc_type(&returned, &enum_names);
        content.push_str(&crate::backends::php::template_env::render(
            "php_phpdoc_return_line.jinja",
            crate::alef_context! { return_type => &return_phpdoc },
        ));
        if func.error_type.is_some() {
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_throws_line.jinja",
                crate::alef_context! {
                    namespace => namespace.as_str(),
                    class_name => &class_name,
                },
            ));
        }
        content.push_str(&crate::backends::php::template_env::render(
            "php_phpdoc_block_end.jinja",
            minijinja::Value::default(),
        ));

        let is_optional_default_constructible_param = |p: &crate::core::ir::ParamDef| -> bool {
            if let TypeRef::Named(name) = &p.ty {
                no_arg_constructor_types.contains(name.as_str())
            } else {
                false
            }
        };
        let is_optional_from_json_param = |p: &crate::core::ir::ParamDef| -> bool {
            if let TypeRef::Named(name) = &p.ty {
                from_json_only_types.contains(name.as_str())
            } else {
                false
            }
        };
        let is_optional_param = |p: &crate::core::ir::ParamDef| -> bool {
            p.optional || is_optional_default_constructible_param(p) || is_optional_from_json_param(p)
        };

        let mut tail_optional = vec![true; visible_params.len()];
        let mut later_required = false;
        for (idx, p) in visible_params.iter().enumerate().rev() {
            if later_required {
                tail_optional[idx] = false;
            }
            let is_required = !is_optional_param(p);
            if is_required {
                later_required = true;
            }
        }
        let params: Vec<String> = visible_params
            .iter()
            .enumerate()
            .map(|(idx, p)| {
                let ptype = enum_aware_php_type(&p.ty, &enum_names);
                let type_is_nullable = ptype.starts_with('?');
                let is_optional_in_ir = p.optional;
                let can_be_optional = type_is_nullable || is_optional_in_ir || is_optional_param(p);

                let can_emit_default =
                    tail_optional[idx] && (type_is_nullable || is_optional_in_ir || is_optional_param(p));

                if can_be_optional && can_emit_default {
                    if ptype.starts_with('?') {
                        format!("{} ${} = null", ptype, p.name)
                    } else {
                        format!("?{} ${} = null", ptype, p.name)
                    }
                } else if can_be_optional {
                    if ptype.starts_with('?') {
                        format!("{} ${}", ptype, p.name)
                    } else {
                        format!("?{} ${}", ptype, p.name)
                    }
                } else {
                    format!("{} ${}", ptype, p.name)
                }
            })
            .collect();

        if params.is_empty() {
            content.push_str(&format!(
                "    public static function {}(): {} {{\n",
                method_name, return_php_type
            ));
        } else {
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_signature_start.jinja",
                crate::alef_context! { method_name => &method_name },
            ));
            content.push_str(&params.join(", "));
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_signature_end.jinja",
                crate::alef_context! { return_type => &return_php_type },
            ));
        }
        let ext_method_name = func.name.to_lower_camel_case();
        let is_void = matches!(&func.return_type, TypeRef::Unit);
        // in the original IR order (as registered via #[php_impl]).
        let call_params = visible_params
            .iter()
            .enumerate()
            .map(|(idx, p)| {
                if is_optional_from_json_param(p) && tail_optional[idx] {
                    return format!("${}", p.name);
                }
                if (p.optional || is_optional_default_constructible_param(p))
                    && is_optional_default_constructible_param(p)
                    && tail_optional[idx]
                    && let TypeRef::Named(type_name) = &p.ty
                {
                    return format!("${} ?? new {}()", p.name, type_name);
                }
                format!("${}", p.name)
            })
            .collect::<Vec<_>>()
            .join(", ");
        let call_expr = format!("\\{namespace}\\{class_name}Api::{ext_method_name}({call_params})");
        if is_void {
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_call_statement.jinja",
                crate::alef_context! { call_expr => &call_expr },
            ));
        } else {
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_call_return.jinja",
                crate::alef_context! { call_expr => &call_expr },
            ));
        }
        content.push_str(&crate::backends::php::template_env::render(
            "php_method_end.jinja",
            minijinja::Value::default(),
        ));
    }

    for bridge_cfg in config.trait_bridges_for(Language::Php) {
        if crate::backends::php::trait_bridge::active_bridge_trait(bridge_cfg, api).is_none() {
            continue;
        }
        if let Some(register_fn) = bridge_cfg.register_fn.as_deref() {
            let method_name = crate::backends::php::naming::php_bridge_method_name(register_fn);
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_block_start.jinja",
                minijinja::Value::default(),
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_text_line.jinja",
                crate::alef_context! { text => &format!("{}.", method_name) },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_empty_line.jinja",
                minijinja::Value::default(),
            ));
            let interface_name = &bridge_cfg.trait_name;
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_param_line.jinja",
                crate::alef_context! {
                    nullable_prefix => "",
                    param_type => interface_name,
                    param_name => "backend",
                },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_return_line.jinja",
                crate::alef_context! { return_type => "void" },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_block_end.jinja",
                minijinja::Value::default(),
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_signature_start.jinja",
                crate::alef_context! { method_name => &method_name },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_trait_bridge_api_method.jinja",
                crate::alef_context! { interface_name => interface_name },
            ));
            let call_expr = format!("\\{namespace}\\{class_name}Api::{method_name}($backend)");
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_call_statement.jinja",
                crate::alef_context! { call_expr => &call_expr },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_end.jinja",
                minijinja::Value::default(),
            ));
        }
        if let Some(unregister_fn) = bridge_cfg.unregister_fn.as_deref() {
            let method_name = crate::backends::php::naming::php_bridge_method_name(unregister_fn);
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_block_start.jinja",
                minijinja::Value::default(),
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_text_line.jinja",
                crate::alef_context! { text => &format!("{}.", method_name) },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_empty_line.jinja",
                minijinja::Value::default(),
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_param_line.jinja",
                crate::alef_context! {
                    nullable_prefix => "",
                    param_type => "string",
                    param_name => "name",
                },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_return_line.jinja",
                crate::alef_context! { return_type => "void" },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_block_end.jinja",
                minijinja::Value::default(),
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_signature_start.jinja",
                crate::alef_context! { method_name => &method_name },
            ));
            content.push_str("string $name) : void\n    {\n");
            let call_expr = format!("\\{namespace}\\{class_name}Api::{method_name}($name)");
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_call_statement.jinja",
                crate::alef_context! { call_expr => &call_expr },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_end.jinja",
                minijinja::Value::default(),
            ));
        }
        if let Some(clear_fn) = bridge_cfg.clear_fn.as_deref() {
            let method_name = crate::backends::php::naming::php_bridge_method_name(clear_fn);
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_block_start.jinja",
                minijinja::Value::default(),
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_text_line.jinja",
                crate::alef_context! { text => &format!("{}.", method_name) },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_empty_line.jinja",
                minijinja::Value::default(),
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_return_line.jinja",
                crate::alef_context! { return_type => "void" },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_phpdoc_block_end.jinja",
                minijinja::Value::default(),
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_signature_start.jinja",
                crate::alef_context! { method_name => &method_name },
            ));
            content.push_str(") : void\n    {\n");
            let call_expr = format!("\\{namespace}\\{class_name}Api::{method_name}()");
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_call_statement.jinja",
                crate::alef_context! { call_expr => &call_expr },
            ));
            content.push_str(&crate::backends::php::template_env::render(
                "php_method_end.jinja",
                minijinja::Value::default(),
            ));
        }
    }

    content.push_str(&crate::backends::php::template_env::render(
        "php_class_end.jinja",
        minijinja::Value::default(),
    ));

    let output_dir = php_class_output_dir(config);

    let mut files: Vec<GeneratedFile> = Vec::new();
    if config.php.as_ref().is_some_and(|php| php.wrapper_tests) && content.contains("public static function") {
        files.push(crate::backends::php::wrapper_tests::generate(
            std::path::Path::new(&output_dir),
            &namespace,
            &class_name,
        ));
    }
    files.push(GeneratedFile {
        path: PathBuf::from(&output_dir).join(format!("{}.php", class_name)),
        content,
        generated_header: false,
    });

    let mut handler_contract_map: ahash::AHashMap<(String, String, String), String> = ahash::AHashMap::new();
    for service in &api.services {
        for reg in &service.registrations {
            handler_contract_map.insert(
                (service.name.clone(), reg.method.clone(), reg.callback_param.clone()),
                reg.callback_contract.clone(),
            );
        }
    }

    for typ in api.types.iter().filter(|t| t.is_opaque && !t.is_trait) {
        let streaming_adapters: Vec<&crate::core::config::AdapterConfig> = config
            .adapters
            .iter()
            .filter(|a| {
                matches!(a.pattern, crate::core::config::AdapterPattern::Streaming)
                    && a.owner_type.as_deref() == Some(&typ.name)
                    && !a.skip_languages.iter().any(|l| l == "php")
            })
            .collect();
        let streaming_method_names: AHashSet<String> = streaming_adapters.iter().map(|a| a.name.clone()).collect();
        let opaque_file = gen_php_opaque_class_file(
            typ,
            &namespace,
            &PhpOpaqueClassEnv {
                streaming_adapters: &streaming_adapters,
                streaming_method_names: &streaming_method_names,
                trait_bridges: &config.trait_bridges_for_vec(Language::Php),
                handler_contract_map: &handler_contract_map,
                enum_names: &enum_names,
            },
        );
        files.push(GeneratedFile {
            path: PathBuf::from(&output_dir).join(format!("{}.php", typ.name)),
            content: opaque_file,
            generated_header: false,
        });
    }

    Ok(files)
}
