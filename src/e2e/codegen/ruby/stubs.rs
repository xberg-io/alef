//! Ruby e2e test-backend stub emission.

use crate::e2e::codegen::TestBackendEmission;
use crate::e2e::escape::sanitize_ident;
use heck::ToSnakeCase;
use std::fmt::Write as FmtWrite;

/// Extract the canonical backend name from fixture input JSON.
///
/// Mirrors the lookup strategy used by the Python, PHP, and Rust e2e emitters.
/// Searches `input.name`, then any nested object's `name` field, then falls
/// back to `fixture_id`.
pub(super) fn extract_backend_name_from_input(input: &serde_json::Value, fallback: &str) -> String {
    if let Some(obj) = input.as_object() {
        if let Some(s) = obj.get("name").and_then(|v| v.as_str()) {
            return s.to_string();
        }
        for v in obj.values() {
            if let Some(inner) = v.as_object()
                && let Some(s) = inner.get("name").and_then(|v| v.as_str())
            {
                return s.to_string();
            }
        }
        for v in obj.values() {
            if let Some(s) = v.as_str() {
                return s.to_string();
            }
        }
    }
    fallback.to_string()
}

/// Emit a Ruby test backend stub.
///
/// Ruby is duck-typed: define an anonymous class that responds to each required method, and
/// any the fixture authors in `input.backend`. The Plugin super-trait `name` method returns
/// the backend name extracted from `fixture.input`. A method returns the authored value, else
/// a trivial default, else raises and names the value the fixture has to author.
///
/// The returned `setup_block` defines a local variable `stub_<id>` holding the
/// anonymous class instance. The `arg_expr` is the variable name; callers emit
/// `<Module>.<register_fn>(arg_expr, "<fixture_id>")`.
pub fn emit_test_backend(
    trait_bridge: &crate::core::config::TraitBridgeConfig,
    methods: &[&crate::core::ir::MethodDef],
    fixture: &crate::e2e::fixture::Fixture,
) -> TestBackendEmission {
    emit_typed_test_backend(trait_bridge, methods, fixture, &[])
}

/// [`emit_test_backend`] with the IR types a named return is shaped by.
pub(super) fn emit_typed_test_backend(
    trait_bridge: &crate::core::config::TraitBridgeConfig,
    methods: &[&crate::core::ir::MethodDef],
    fixture: &crate::e2e::fixture::Fixture,
    types: &[crate::core::ir::TypeDef],
) -> TestBackendEmission {
    use crate::codegen::defaults::language_defaults;
    use crate::core::ir::{PrimitiveType, TypeRef};

    let defaults = language_defaults("ruby");
    let safe_id = sanitize_ident(&fixture.id);
    let backend_name = extract_backend_name_from_input(&fixture.input, &fixture.id);
    let var_name = format!("stub_{safe_id}");

    let mut setup = String::new();
    let _ = writeln!(setup, "{var_name} = Class.new do");

    // Plugin super-trait: emit unconditional super-trait methods.
    // The Magnus bridge calls these on every registered plugin object regardless of
    // whether Rust has a default implementation, so stubs must define them.
    if trait_bridge.super_trait.is_some() {
        let _ = writeln!(setup, "  def name = '{backend_name}'");
        let _ = writeln!(setup, "  def initialize");
        let _ = writeln!(setup, "    nil");
        let _ = writeln!(setup, "  end");
        let _ = writeln!(setup, "  def shutdown");
        let _ = writeln!(setup, "    nil");
        let _ = writeln!(setup, "  end");
        let _ = writeln!(setup, "  def version = '1.0.0'");
    }

    // Emit stubs for all required methods, and any the fixture authors a value for.
    for method in methods {
        let authored = crate::e2e::codegen::stub_returns::authored(fixture, &method.name);
        if method.has_default_impl && authored.is_none() {
            continue;
        }
        let ruby_name = method.name.to_snake_case();
        // Build a parameter list: positional param names only (Ruby is duck-typed).
        let params: Vec<String> = method.params.iter().map(|p| sanitize_ident(&p.name)).collect();
        let param_str = params.join(", ");
        // For numeric types in test backends, use a nonzero integer default.
        let default_val = match (authored, &method.return_type) {
            (Some(value), ty) => authored_expression(value, ty, types),
            // Named types are not defined in the Ruby binding scope; the bridge reads JSON.
            (None, TypeRef::Named(_)) => {
                match crate::e2e::codegen::stub_returns::wire::value(fixture, method, types, &[]) {
                    Ok(value) => crate::e2e::escape::ruby_string_literal(&value.to_string()),
                    Err(reason) => format!("raise({})", crate::e2e::escape::ruby_string_literal(&reason)),
                }
            }
            (None, TypeRef::Primitive(PrimitiveType::Bool)) => "false".to_string(),
            (None, TypeRef::Primitive(_)) => "1".to_string(),
            (None, other) => defaults.emit_default(other),
        };
        if param_str.is_empty() {
            let _ = writeln!(setup, "  def {ruby_name} = {default_val}");
        } else {
            let _ = writeln!(setup, "  def {ruby_name}({param_str}) = {default_val}");
        }
    }

    let _ = writeln!(setup, "end.new");

    TestBackendEmission {
        setup_block: setup,
        arg_expr: var_name,
        type_imports: Vec::new(),
        teardown_block: String::new(),
    }
}

/// The authored `value` as the Magnus bridge reads it: a value holding a named type or raw JSON
/// is parsed from a returned string, so it is written as JSON text. ~keep
fn authored_expression(
    value: &serde_json::Value,
    ty: &crate::core::ir::TypeRef,
    types: &[crate::core::ir::TypeDef],
) -> String {
    use crate::core::ir::TypeRef;

    fn parsed(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Named(_) | TypeRef::Json => true,
            TypeRef::Vec(inner) | TypeRef::Optional(inner) => parsed(inner),
            TypeRef::Map(key, value) => parsed(key) || parsed(value),
            _ => false,
        }
    }
    // A string authored for a struct is its JSON text already.
    let json_text = matches!(ty, TypeRef::Named(name) if types.iter().any(|t| &t.name == name));
    match value {
        serde_json::Value::String(text) if json_text => crate::e2e::escape::ruby_string_literal(text),
        _ if parsed(ty) => crate::e2e::escape::ruby_string_literal(&value.to_string()),
        _ => super::values::json_to_ruby(value),
    }
}
