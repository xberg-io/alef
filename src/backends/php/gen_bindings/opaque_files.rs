use crate::backends::php::gen_bindings::php_types::{enum_aware_php_phpdoc_type, enum_aware_php_type};
use crate::codegen::doc_emission::{DocTarget, sanitize_rust_idioms};
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::TypeRef;
use ahash::AHashSet;
use heck::ToLowerCamelCase;

/// Inputs shared by every method stub of an opaque class file.
pub(super) struct PhpOpaqueClassEnv<'a> {
    pub(super) streaming_adapters: &'a [&'a crate::core::config::AdapterConfig],
    pub(super) streaming_method_names: &'a AHashSet<String>,
    pub(super) trait_bridges: &'a [crate::core::config::TraitBridgeConfig],
    pub(super) handler_contract_map: &'a ahash::AHashMap<(String, String, String), String>,
    pub(super) enum_names: &'a AHashSet<String>,
}

pub(super) fn gen_php_opaque_class_file(
    typ: &crate::core::ir::TypeDef,
    namespace: &str,
    env: &PhpOpaqueClassEnv<'_>,
) -> String {
    let PhpOpaqueClassEnv {
        streaming_adapters,
        streaming_method_names,
        trait_bridges,
        enum_names,
        ..
    } = *env;
    let mut content = php_opaque_class_header(typ, namespace);

    let mut method_order: Vec<&crate::core::ir::MethodDef> = Vec::new();
    method_order.extend(
        typ.methods
            .iter()
            .filter(|m| m.receiver.is_some() && !streaming_method_names.contains(&m.name)),
    );
    method_order.extend(
        typ.methods
            .iter()
            .filter(|m| m.receiver.is_none() && !streaming_method_names.contains(&m.name)),
    );

    for method in method_order {
        push_opaque_method_stub(&mut content, typ, method, env);
    }

    for adapter in streaming_adapters {
        let item_type = adapter.item_type.as_deref().unwrap_or("array");
        content.push_str(&gen_php_streaming_method_wrapper(adapter, item_type, enum_names));
        content.push('\n');
    }

    for bridge in trait_bridges
        .iter()
        .filter(|bridge| crate::backends::php::trait_bridge::targets_php(bridge))
    {
        if let Some(ref type_alias) = bridge.type_alias
            && type_alias == &typ.name
        {
            content.push_str("    /**\n");
            content.push_str("     * Wrap a PHP object implementing the visitor interface as a shareable handle.\n");
            content.push_str("     */\n");
            content.push_str("    public static function from_php_object(object $visitor): self\n");
            content.push_str("    {\n");
            content.push_str(
                "        throw new \\RuntimeException('Not implemented — provided by the native extension.');\n",
            );
            content.push_str("    }\n");
        }
    }

    content.push_str("}\n");
    content
}

/// Emit one method stub (docblock plus signature and body) of an opaque class.
/// File preamble, class docblock and class opening of an opaque class stub.
fn php_opaque_class_header(typ: &crate::core::ir::TypeDef, namespace: &str) -> String {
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
    content.push_str(&crate::backends::php::template_env::render(
        "php_namespace.jinja",
        crate::alef_context! { namespace => namespace },
    ));
    content.push('\n');

    if !typ.doc.is_empty() {
        content.push_str("/**\n");
        let sanitized = sanitize_rust_idioms(&typ.doc, DocTarget::PhpDoc);
        content.push_str(&crate::backends::php::template_env::render(
            "php_phpdoc_lines.jinja",
            crate::alef_context! {
                doc_lines => sanitized.lines().collect::<Vec<_>>(),
                indent => "",
            },
        ));
        content.push_str(" */\n");
    }

    content.push_str(&crate::backends::php::template_env::render(
        "php_final_class_stub_start.jinja",
        crate::alef_context! { class_name => &typ.name },
    ));
    content
}

/// Rendered parameter list of an opaque-class method stub.
fn opaque_method_params(
    typ: &crate::core::ir::TypeDef,
    method: &crate::core::ir::MethodDef,
    method_name: &str,
    env: &PhpOpaqueClassEnv<'_>,
) -> Vec<String> {
    let PhpOpaqueClassEnv {
        handler_contract_map,
        enum_names,
        ..
    } = *env;
    let first_optional_idx = method.params.iter().position(|p| p.optional);
    method
        .params
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let ptype =
                if handler_contract_map.contains_key(&(typ.name.clone(), method_name.to_string(), p.name.clone())) {
                    "callable".to_owned()
                } else {
                    enum_aware_php_type(&p.ty, enum_names)
                };
            if p.optional || first_optional_idx.is_some_and(|first| idx >= first) {
                let nullable = if ptype.starts_with('?') { "" } else { "?" };
                format!("{nullable}{ptype} ${} = null", p.name)
            } else {
                format!("{} ${}", ptype, p.name)
            }
        })
        .collect()
}

/// PHPDoc summary, `@param` and `@return` lines of an opaque-class method stub.
fn opaque_method_doc_lines(method: &crate::core::ir::MethodDef, enum_names: &AHashSet<String>) -> Vec<String> {
    let mut doc_lines: Vec<String> = vec![];
    let sanitized = sanitize_rust_idioms(&method.doc, DocTarget::PhpDoc);
    let doc_line = sanitized.lines().next().unwrap_or("").trim();
    if !doc_line.is_empty() {
        doc_lines.push(doc_line.to_string());
    }

    // Add @param PHPDoc for array parameters so PHPStan knows the element type
    let mut phpdoc_params: Vec<String> = vec![];
    for param in &method.params {
        if matches!(&param.ty, TypeRef::Vec(_) | TypeRef::Map(_, _)) {
            let phpdoc_type = enum_aware_php_phpdoc_type(&param.ty, enum_names);
            phpdoc_params.push(format!("@param {} ${}", phpdoc_type, param.name));
        }
    }
    doc_lines.extend(phpdoc_params);

    // Add @return PHPDoc for array types so PHPStan knows the element type
    let needs_return_phpdoc = matches!(&method.return_type, TypeRef::Vec(_) | TypeRef::Map(_, _));
    if needs_return_phpdoc {
        let phpdoc_type = enum_aware_php_phpdoc_type(&method.return_type, enum_names);
        doc_lines.push(format!("@return {phpdoc_type}"));
    }
    doc_lines
}

fn push_opaque_method_stub(
    content: &mut String,
    typ: &crate::core::ir::TypeDef,
    method: &crate::core::ir::MethodDef,
    env: &PhpOpaqueClassEnv<'_>,
) {
    let enum_names = env.enum_names;
    let method_name = method.name.to_lower_camel_case();
    let return_type = enum_aware_php_type(&method.return_type, enum_names);
    let is_void = matches!(&method.return_type, TypeRef::Unit);
    let is_static = method.receiver.is_none();

    let doc_lines = opaque_method_doc_lines(method, enum_names);

    if !doc_lines.is_empty() {
        content.push_str("    /**\n");
        for line in doc_lines {
            content.push_str(&crate::backends::php::template_env::render(
                "php_prefixed_phpdoc_line.jinja",
                crate::alef_context! {
                    indent => "    ",
                    line => &line,
                },
            ));
        }
        content.push_str("     */\n");
    }

    let static_kw = if is_static { "static " } else { "" };
    let params = opaque_method_params(typ, method, &method_name, env);
    content.push_str(&crate::backends::php::template_env::render(
        "php_stub_method_definition.jinja",
        crate::alef_context! {
            static_kw => static_kw,
            method_name => &method_name,
            params => &params.join(", "),
            return_type => &return_type,
            stub_body => "",
        },
    ));
    let body = if is_void {
        "    {\n    }\n"
    } else {
        "    {\n        throw new \\RuntimeException('Not implemented — provided by the native extension.');\n    }\n"
    };
    content.push_str(body);
}

/// Generate a PHP streaming method wrapper for an adapter.
///
/// For PHP, we generate a Generator method that calls the Rust streaming methods directly.
/// Since PHP can't easily pass opaque types as function parameters, we skip the _start/_next/_free
/// pattern and instead keep the streaming logic on the class.
fn gen_php_streaming_method_wrapper(
    adapter: &crate::core::config::AdapterConfig,
    _item_type: &str,
    enum_names: &AHashSet<String>,
) -> String {
    let method_name = adapter.name.to_lower_camel_case();

    let mut params_vec: Vec<String> = Vec::new();

    for p in &adapter.params {
        let ptype = enum_aware_php_type(&crate::core::ir::TypeRef::Named(p.ty.clone()), enum_names);
        let nullable = if p.optional { "?" } else { "" };
        let default = if p.optional { " = null" } else { "" };
        params_vec.push(format!("{nullable}{ptype} ${}{default}", p.name));
    }

    let params_sig = params_vec.join(", ");

    format!(
        "    /**\n     * Yields each chunk as JSON text while the reply arrives. A failure of the stream throws\n     * from the generator, after the chunks that came before it.\n     *\n     * @return \\Generator<int, string>\n     */\n    public function {method_name}({params_sig}): \\Generator\n    {{\n        \
         throw new \\RuntimeException('Not implemented — provided by the native extension.');\n    \
         }}\n",
        method_name = method_name,
    )
}
