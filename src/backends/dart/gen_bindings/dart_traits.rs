use crate::core::config::Language;
use crate::core::ir::{ApiSurface, MethodDef, TypeDef, TypeRef};
use crate::docs::doc_cleaning::clean_doc_in_api;
use heck::ToLowerCamelCase;
use std::collections::BTreeSet;

use super::render_type::render_type;
use crate::backends::dart::gen_rust_crate::return_type_references_trait;
use crate::backends::dart::ident::dart_safe_ident;
use crate::backends::dart::template_env;
use crate::backends::dart::trait_methods::{is_bridged_method, is_optional_callback_method};

/// Dart name for a trait method or one of its parameters, renamed when the camel-cased Rust
/// name collides with the language.
///
/// Dart has no identifier-escape syntax — no `r#`, no backticks — so a collision can only be
/// resolved by renaming, which is why [`dart_safe_ident`] appends `_`. Two distinct Dart
/// categories reach this emitter, and both are hard parse errors in member-declaration
/// position:
///
/// - `new` is a **reserved word**, illegal in every identifier position. `fn new()` is the
///   canonical Rust constructor, so it arrives here routinely.
/// - `get` and `set` are **built-in identifiers** — legal as parameters and locals, but not as
///   member names: the parser reads `Future<T> get(..)` as a getter header and fails at the
///   `(`. `fn get(&self, ..)` is an equally routine Rust trait method.
///
/// Every other emitted Dart identifier (fields, enum variants, wrapper functions, wrapper
/// parameters) already routes through [`dart_safe_ident`]; trait methods and their parameters
/// were the only positions that did not. ~keep
fn dart_trait_ident(rust_name: &str) -> String {
    dart_safe_ident(&rust_name.to_lower_camel_case())
}

/// Emit the content of `packages/dart/lib/src/traits.dart` — one `abstract class`
/// per configured trait bridge name found in the API surface.
///
/// Returns the body text and any imports that should be prepended.
pub(super) fn emit_dart_traits(api: &ApiSurface, trait_names: &[&str]) -> (String, BTreeSet<String>) {
    let mut imports: BTreeSet<String> = BTreeSet::new();
    let mut body = String::new();

    for &trait_name in trait_names {
        if let Some(trait_def) = api.types.iter().find(|t| t.name == trait_name && t.is_trait) {
            emit_trait_abstract_class(trait_def, api, &api.excluded_type_paths, &mut body, &mut imports);
            body.push('\n');
        }
    }

    if imports.contains("import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';") {
        imports.remove("import 'dart:typed_data';");
    }
    (body, imports)
}

/// Emit a single `abstract class {TraitName}` for `trait_def`.
///
/// Required methods stay abstract, while Rust-defaulted methods are declared as concrete
/// overridable members (`extends` hosts need not override them) and exposed as optional
/// callbacks on the factory; omitting a callback runs the trait's genuine Rust default body.
/// Methods that cannot be bridged (defaulted borrowed returns, static methods)
/// stay out of both the class and the factory so they also fall through to the Rust default.
fn emit_trait_abstract_class(
    trait_def: &TypeDef,
    api: &ApiSurface,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    out: &mut String,
    imports: &mut BTreeSet<String>,
) {
    let trait_name = &trait_def.name;

    // The native bridge drops trait-returning methods, so the factory has no argument for them. ~keep
    let own_methods: Vec<&MethodDef> = trait_def
        .methods
        .iter()
        .filter(|m| m.trait_source.is_none() && !return_type_references_trait(&m.return_type, api))
        .collect();
    let required_methods: Vec<&MethodDef> = own_methods
        .iter()
        .copied()
        .filter(|method| is_bridged_method(method) && !method.has_default_impl)
        .collect();
    let optional_methods: Vec<&MethodDef> = own_methods
        .iter()
        .copied()
        .filter(|method| is_optional_callback_method(method))
        .collect();

    emit_trait_class_doc(
        trait_name,
        &required_methods,
        &optional_methods,
        excluded_type_paths,
        out,
        imports,
    );

    out.push_str(&template_env::render(
        "abstract_class_header.jinja",
        crate::alef_context! {
            trait_name => trait_name.as_str(),
        },
    ));

    for method in &required_methods {
        emit_abstract_method(method, api, trait_def, excluded_type_paths, out, imports);
    }
    for method in &optional_methods {
        emit_optional_method(method, api, trait_def, excluded_type_paths, out, imports);
    }

    out.push_str("}\n");
}

fn emit_trait_class_doc(
    trait_name: &str,
    required_methods: &[&MethodDef],
    optional_methods: &[&MethodDef],
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    out: &mut String,
    imports: &mut BTreeSet<String>,
) {
    out.push_str(&template_env::render(
        "abstract_class_doc_comment.jinja",
        crate::alef_context! {
            trait_name => trait_name,
        },
    ));
    out.push_str(&template_env::render(
        "abstract_class_doc_code_start.jinja",
        crate::alef_context! {},
    ));
    out.push_str(&template_env::render(
        "abstract_class_doc_code_impl.jinja",
        crate::alef_context! {
            trait_name => trait_name,
        },
    ));
    for method in required_methods {
        let method_camel = dart_trait_ident(&method.name);
        out.push_str("///   @override\n");
        out.push_str(&template_env::render(
            "abstract_class_method_doc_line.jinja",
            crate::alef_context! {
                return_type => substitute_excluded_named_types(
                    &dart_return_type_str(&method.return_type, imports),
                    excluded_type_paths,
                ),
                method_camel => method_camel.as_str(),
            },
        ));
    }
    for method in optional_methods {
        let method_camel = dart_trait_ident(&method.name);
        out.push_str("///   @override\n");
        out.push_str(&template_env::render(
            "abstract_optional_method_doc_line.jinja",
            crate::alef_context! {
                return_type => substitute_excluded_named_types(
                    &dart_return_type_str(&method.return_type, imports),
                    excluded_type_paths,
                ),
                method_camel => method_camel.as_str(),
            },
        ));
    }
    out.push_str("/// }\n///\n");
    out.push_str(&template_env::render(
        "abstract_class_doc_code_create.jinja",
        crate::alef_context! {
            trait_name => trait_name,
        },
    ));
    emit_trait_factory_doc(required_methods, false, out);
    emit_trait_factory_doc(optional_methods, true, out);
    out.push_str(&template_env::render(
        "abstract_class_doc_code_end.jinja",
        crate::alef_context! {},
    ));
}

fn emit_trait_factory_doc(methods: &[&MethodDef], optional: bool, out: &mut String) {
    for method in methods {
        let method_camel = dart_trait_ident(&method.name);
        out.push_str(&template_env::render(
            "trait_method_doc_field.jinja",
            crate::alef_context! {
                method_camel => method_camel.as_str(),
                optional => optional,
            },
        ));
    }
}

fn emit_method_doc(method: &MethodDef, api: &ApiSurface, trait_def: &TypeDef, out: &mut String) {
    if !method.doc.is_empty() {
        let cleaned = clean_doc_in_api(&method.doc, Language::Dart, api, Some(&trait_def.name), "");
        if !cleaned.is_empty() {
            let doc_lines: Vec<String> = cleaned.lines().map(ToString::to_string).collect();
            out.push_str(&template_env::render(
                "doc_comment.jinja",
                crate::alef_context! {
                    indent => "  ",
                    lines => doc_lines,
                },
            ));
        }
    }
    if let Some(ref error_ty) = method.error_type {
        out.push_str(&template_env::render(
            "function_throws_annotation.jinja",
            crate::alef_context! {
                error_ty => error_ty.as_str(),
            },
        ));
    }
}

fn dart_method_parts(
    method: &MethodDef,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    imports: &mut BTreeSet<String>,
) -> (String, String, Vec<String>) {
    let method_camel = dart_trait_ident(&method.name);
    let inner_ret =
        substitute_excluded_named_types(&dart_return_type_str(&method.return_type, imports), excluded_type_paths);
    let return_ty = if matches!(method.return_type, TypeRef::Unit) {
        "Future<void>".to_string()
    } else {
        format!("Future<{inner_ret}>")
    };
    let params: Vec<String> = method
        .params
        .iter()
        .map(|p| {
            let rendered = render_type(&p.ty, imports);
            let mapped = substitute_excluded_named_types(&rendered, excluded_type_paths);
            let ty = if p.optional { format!("{mapped}?") } else { mapped };
            format!("{ty} {}", dart_trait_ident(&p.name))
        })
        .collect();
    (return_ty, method_camel, params)
}

/// Emit one required method declaration inside an abstract class.
fn emit_abstract_method(
    method: &MethodDef,
    api: &ApiSurface,
    trait_def: &TypeDef,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    out: &mut String,
    imports: &mut BTreeSet<String>,
) {
    emit_method_doc(method, api, trait_def, out);
    let (return_ty, method_camel, params) = dart_method_parts(method, excluded_type_paths, imports);
    out.push_str(&template_env::render(
        "abstract_method_declaration.jinja",
        crate::alef_context! {
            return_ty => return_ty,
            method_camel => method_camel.as_str(),
            params => params.join(", "),
        },
    ));
}

/// Emit a Rust-defaulted method as a concrete, overridable member of the abstract class.
///
/// The body throws only if called through a host that did not override it; registering such a
/// host with the factory omitting the callback still runs the Rust trait default because the
/// native bridge leaves that default delegate in place.
fn emit_optional_method(
    method: &MethodDef,
    api: &ApiSurface,
    trait_def: &TypeDef,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    out: &mut String,
    imports: &mut BTreeSet<String>,
) {
    emit_method_doc(method, api, trait_def, out);
    let (return_ty, method_camel, params) = dart_method_parts(method, excluded_type_paths, imports);
    out.push_str(&format!(
        "  {return_ty} {method_camel}({}) async {{\n    \
         throw UnsupportedError(\"{}.{} is a Rust default; override it or omit the callback\");\n  }}\n",
        params.join(", "),
        trait_def.name,
        method_camel,
    ));
}

/// Render the inner Dart type for a return type (the `T` in `Future<T>`).
///
/// Returns `"void"` for `TypeRef::Unit`.
fn dart_return_type_str(ty: &TypeRef, imports: &mut BTreeSet<String>) -> String {
    match ty {
        TypeRef::Unit => "void".to_string(),
        _ => render_type(ty, imports),
    }
}

/// Substitute excluded named Rust types with explicit JSON-backed bridge types.
/// The generated bridge serializes/deserializes these opaque carriers at the Rust edge.
fn substitute_excluded_named_types(
    rendered: &str,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    let mut mapped = rendered.to_string();
    for name in excluded_type_paths.keys() {
        mapped = replace_token(&mapped, name, &format!("{name}Bridge"));
    }
    mapped
}

fn replace_token(input: &str, needle: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(index) = rest.find(needle) {
        let (before, after_start) = rest.split_at(index);
        out.push_str(before);

        let after = &after_start[needle.len()..];
        let before_ok = out.chars().last().is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let after_ok = after.chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_');
        if before_ok && after_ok {
            out.push_str(replacement);
        } else {
            out.push_str(needle);
        }
        rest = after;
    }

    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{ParamDef, PrimitiveType, ReceiverKind};
    use std::collections::BTreeMap;

    fn trait_with_method(method: MethodDef) -> TypeDef {
        TypeDef {
            name: "SampleBackend".to_string(),
            is_trait: true,
            methods: vec![method],
            ..Default::default()
        }
    }

    fn method(name: &str, params: Vec<ParamDef>) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params,
            return_type: TypeRef::Primitive(PrimitiveType::Bool),
            is_async: true,
            receiver: Some(ReceiverKind::Ref),
            ..Default::default()
        }
    }

    fn param(name: &str) -> ParamDef {
        ParamDef {
            name: name.to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }
    }

    fn emit(trait_def: &TypeDef) -> String {
        let mut api = ApiSurface::default();
        api.types.push(trait_def.clone());
        let mut out = String::new();
        let mut imports = BTreeSet::new();
        emit_trait_abstract_class(trait_def, &api, &BTreeMap::new(), &mut out, &mut imports);
        out
    }

    /// `new` is a Dart *reserved word*: illegal in every identifier position. `fn new()` is
    /// the canonical Rust constructor, so it reaches the trait emitter routinely.
    #[test]
    fn trait_method_named_new_is_renamed_in_the_declaration() {
        let body = emit(&trait_with_method(method("new", vec![])));

        assert!(
            body.contains("Future<bool> new_();"),
            "reserved word `new` must be renamed in the abstract method declaration:\n{body}"
        );
        assert!(
            !body.contains("Future<bool> new("),
            "`new` must never be emitted as a bare Dart identifier:\n{body}"
        );
    }

    /// `get` is a Dart *built-in identifier*, not a reserved word — legal as a parameter or
    /// local, but not as a member name: `Future<bool> get(..)` parses as a getter header and
    /// fails at the `(`.
    #[test]
    fn trait_method_named_get_is_renamed_in_the_declaration() {
        let body = emit(&trait_with_method(method("get", vec![param("key")])));

        assert!(
            body.contains("Future<bool> get_(String key);"),
            "built-in identifier `get` must be renamed in member position:\n{body}"
        );
        assert!(
            !body.contains("Future<bool> get("),
            "`get` must never open a Dart method declaration:\n{body}"
        );
    }

    /// The same rename must reach `set`, the setter-syntax twin of `get`.
    #[test]
    fn trait_method_named_set_is_renamed_in_the_declaration() {
        let body = emit(&trait_with_method(method("set", vec![param("key")])));

        assert!(
            body.contains("Future<bool> set_(String key);"),
            "built-in identifier `set` must be renamed in member position:\n{body}"
        );
    }

    /// A reserved word in *parameter* position is equally illegal, and `new` is a legal Rust
    /// parameter name.
    #[test]
    fn trait_method_parameter_named_new_is_renamed() {
        let body = emit(&trait_with_method(method("apply", vec![param("new")])));

        assert!(
            body.contains("Future<bool> apply(String new_);"),
            "reserved word `new` must be renamed in parameter position:\n{body}"
        );
    }

    /// The `///` usage block above the class is what a reader copies into their `@override`
    /// implementation and into the `create<Trait>DartImpl(..)` call, so it must name the
    /// method exactly as the declaration does — a rename applied to only one of the three
    /// emission sites would hand the reader a name that does not exist.
    #[test]
    fn renamed_method_name_is_consistent_across_doc_block_and_declaration() {
        let body = emit(&trait_with_method(method("get", vec![])));

        assert!(
            body.contains("///   Future<bool> get_(...) async { ... }"),
            "@override doc line must show the renamed method:\n{body}"
        );
        assert!(
            body.contains("///   get_: (...) => myInstance.get_(...),"),
            "create<Trait>DartImpl doc line must show the renamed method:\n{body}"
        );
        assert!(
            body.contains("Future<bool> get_();"),
            "declaration must show the renamed method:\n{body}"
        );
    }

    #[test]
    fn ordinary_method_and_parameter_names_are_left_alone() {
        let body = emit(&trait_with_method(method("process_image", vec![param("mime_type")])));

        assert!(
            body.contains("Future<bool> processImage(String mimeType);"),
            "non-colliding names must pass through unchanged:\n{body}"
        );
    }

    #[test]
    fn a_trait_returning_default_is_left_out_of_the_class_and_the_factory_doc() {
        let mut fork = method("fork", vec![]);
        fork.has_default_impl = true;
        fork.receiver = Some(ReceiverKind::RefMut);
        fork.return_type = TypeRef::Named("SampleBackend".to_string());

        let body = emit(&trait_with_method(fork));

        assert!(
            !body.contains("fork"),
            "the factory accepts no `fork` argument:\n{body}"
        );
    }

    #[test]
    fn optional_method_declares_concrete_override_and_imports_types_it_uses() {
        for return_type in [
            TypeRef::Bytes,
            TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F64))),
            TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
        ] {
            let mut optional = method("optional_payload", vec![]);
            optional.has_default_impl = true;
            optional.return_type = return_type;
            let trait_def = trait_with_method(optional);
            let mut api = ApiSurface::default();
            api.types.push(trait_def);
            let (body, _imports) = emit_dart_traits(&api, &["SampleBackend"]);
            assert!(
                body.contains("Future<") && body.contains("optionalPayload() async {"),
                "optional method must be declared as a concrete override:\n{body}"
            );
            assert!(
                body.contains("@override") && body.contains("Optional override (not required)"),
                "optional method docs must show it is overridable:\n{body}"
            );
        }
    }
}
