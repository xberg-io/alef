mod constructors;
#[cfg(test)]
mod creation_tests;
mod instance_methods;
mod params;
mod returns;
mod static_methods;
mod streaming;

use crate::core::config::workspace::ClientConstructorConfig;
use crate::core::ir::{MethodDef, ParamDef, TypeDef, TypeRef};
use heck::AsSnakeCase;
use std::collections::{HashMap, HashSet};

use self::constructors::emit_opaque_constructor as emit_constructor_impl;
use self::instance_methods::{emit_opaque_free, emit_opaque_method};
use self::static_methods::emit_opaque_static_method;
use self::streaming::{StreamingContext, emit_streaming_struct, stream_struct_name};
use super::helpers::emit_cleaned_zig_doc;

fn render(template_name: &str, ctx: minijinja::Value) -> String {
    crate::backends::zig::template_env::render(template_name, ctx)
}

/// Preserve the native context and cancellation even when the factory declares no Rust
/// error type. ~keep
fn null_handle_return(zig_error_type: Option<&str>) -> String {
    let error_type = zig_error_type.unwrap_or(super::errors::UNMATCHED_ERROR_SET);
    format!("_error_with_message({error_type})")
}

/// The lookup context `emit_opaque_handle` needs beyond the type/prefix pair, grouped to keep its
/// own parameter count under the lint limit. `pub(crate)` (matching `emit_opaque_handle` itself)
/// because its call sites in `gen_bindings/mod.rs` and `gen_bindings/result_presence/tests.rs`
/// also construct one.
pub(crate) struct OpaqueHandleContext<'a> {
    pub(crate) declared_errors: &'a [String],
    pub(crate) struct_names: &'a HashSet<String>,
    pub(crate) streaming_item_types: &'a HashMap<String, String>,
    pub(crate) enum_names: &'a HashSet<String>,
    pub(crate) opaque_names: &'a HashSet<String>,
    /// Module-level declarations a parameter must not shadow.
    pub(crate) top_level_names: &'a HashSet<String>,
}

/// Emit a top-level `pub fn create_<type_snake>(allocator, params...) !TypeName`
/// constructor that wraps the `c.{prefix}_{type_snake}_new(...)` FFI symbol.
pub(crate) fn emit_opaque_constructor(
    ty: &TypeDef,
    prefix: &str,
    ctor: &ClientConstructorConfig,
    top_level_names: &HashSet<String>,
    declared_errors: &[String],
    out: &mut String,
) {
    emit_constructor_impl(ty, prefix, ctor, top_level_names, declared_errors, out);
}

/// Emit a Zig struct wrapper for an opaque handle type (one with `is_opaque = true`
/// or `has_serde = false`) that has instance methods.
///
/// The emitted struct stores a `*anyopaque` handle obtained from the C FFI and
/// exposes each non-static, non-excluded method as a Zig function that dispatches
/// via `c.{prefix}_{snake_type}_{snake_method}(self._handle, ...)`.
///
/// Static methods are emitted as top-level Zig functions that call the FFI constructor,
/// e.g., `pub fn init(method: Method, path: []const u8) {TypeName}`.
pub(crate) fn emit_opaque_handle(ty: &TypeDef, prefix: &str, context: &OpaqueHandleContext<'_>, out: &mut String) {
    let declared_errors = context.declared_errors;
    let streaming_item_types = context.streaming_item_types;
    let type_snake = AsSnakeCase(&ty.name).to_string();
    emit_streaming_structs(ty, prefix, declared_errors, streaming_item_types, &type_snake, out);
    emit_static_methods(ty, prefix, &type_snake, context, out);

    emit_cleaned_zig_doc(out, &ty.doc, "");
    out.push_str(&render(
        "opaque_handle_header.jinja",
        crate::alef_context! {
            type_name => &ty.name,
        },
    ));
    out.push('\n');

    for method in ty.methods.iter().filter(|m| !m.is_static) {
        emit_opaque_method(method, ty, prefix, &type_snake, context, out);
        out.push('\n');
    }

    emit_opaque_free(ty, prefix, &type_snake, out);
    out.push_str("};\n");
}

fn emit_streaming_structs(
    ty: &TypeDef,
    prefix: &str,
    declared_errors: &[String],
    streaming_item_types: &HashMap<String, String>,
    type_snake: &str,
    out: &mut String,
) {
    let mut emitted_stream_structs: HashSet<String> = HashSet::new();
    for method in ty.methods.iter().filter(|m| !m.is_static) {
        if let Some(item_type) = streaming_item_types.get(&method.name) {
            let method_snake = AsSnakeCase(&method.name).to_string();
            let struct_name = stream_struct_name(ty, &method_snake, item_type, streaming_item_types);
            if !emitted_stream_structs.contains(&struct_name) {
                emit_streaming_struct(
                    method,
                    &StreamingContext {
                        ty,
                        prefix,
                        type_snake,
                        item_type,
                        declared_errors,
                        streaming_item_types,
                    },
                    out,
                );
                out.push('\n');
                emitted_stream_structs.insert(struct_name);
            }
        }
    }
}

/// Static methods are top-level functions. One that returns its own type builds a handle; any other
/// returns its declared type, like a method without a receiver.
fn emit_static_methods(
    ty: &TypeDef,
    prefix: &str,
    type_snake: &str,
    context: &OpaqueHandleContext<'_>,
    out: &mut String,
) {
    for method in ty
        .methods
        .iter()
        .filter(|m| m.is_static && !m.returns_ref_to_owner(&ty.name))
    {
        if matches!(&method.return_type, TypeRef::Named(name) if name == &ty.name) {
            emit_opaque_static_method(method, ty, prefix, context, out);
        } else {
            emit_opaque_method(method, ty, prefix, type_snake, context, out);
        }
        out.push('\n');
    }
}

/// Suffix `_arg` onto every parameter that would shadow a declaration or a local of the wrapper.
fn unshadowed_params(method: &MethodDef, ty: &TypeDef, top_level_names: &HashSet<String>) -> Vec<ParamDef> {
    const LOCALS: [&str; 7] = ["c", "handle", "owned", "self", "slice", "std", "value"];
    method
        .params
        .iter()
        .map(|p| {
            let mut param = p.clone();
            let is_method = !method.is_static && ty.methods.iter().any(|m| m.name == p.name);
            if is_method || LOCALS.contains(&p.name.as_str()) || top_level_names.contains(&p.name) {
                param.name = format!("{}_arg", p.name);
            }
            param
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{MethodDef, TypeRef};

    #[test]
    fn instance_method_borrows_an_opaque_handle_argument() {
        use crate::core::ir::ParamDef;

        let ty = TypeDef {
            name: "Parser".into(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "parse_incremental".into(),
                params: vec![
                    ParamDef {
                        name: "source".into(),
                        ty: TypeRef::String,
                        ..Default::default()
                    },
                    ParamDef {
                        name: "old_tree".into(),
                        ty: TypeRef::Named("Tree".into()),
                        is_ref: true,
                        ..Default::default()
                    },
                ],
                return_type: TypeRef::Optional(Box::new(TypeRef::Named("Tree".into()))),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut output = String::new();
        emit_opaque_handle(
            &ty,
            "sample",
            &OpaqueHandleContext {
                declared_errors: &[],
                struct_names: &HashSet::new(),
                streaming_item_types: &HashMap::new(),
                enum_names: &HashSet::new(),
                opaque_names: &HashSet::from(["Tree".into()]),
                top_level_names: &std::collections::HashSet::new(),
            },
            &mut output,
        );

        assert!(output.contains("old_tree: Tree"), "{output}");
        assert!(
            output.contains("if (old_tree_handle == 0) return error.HandleClosed;"),
            "{output}"
        );
        assert!(
            output.contains("c.sample_parser_parse_incremental(handle, source_z, old_tree_handle)"),
            "{output}"
        );
    }

    #[test]
    fn opaque_handle_rejects_calls_after_idempotent_free() {
        let ty = TypeDef {
            name: "ClientHandle".to_owned(),
            rust_path: "sample::ClientHandle".to_owned(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "status".to_owned(),
                is_static: false,
                return_type: TypeRef::String,
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        };
        let mut output = String::new();

        emit_opaque_handle(
            &ty,
            "sample",
            &OpaqueHandleContext {
                declared_errors: &[],
                struct_names: &HashSet::new(),
                streaming_item_types: &HashMap::new(),
                enum_names: &HashSet::new(),
                opaque_names: &HashSet::new(),
                top_level_names: &std::collections::HashSet::new(),
            },
            &mut output,
        );

        assert!(output.contains("_handle: u64"));
        assert!(output.contains("if (handle == 0) return error.HandleClosed;"));
        assert!(output.contains("error{OutOfMemory,HandleClosed}!"));
        assert!(output.contains("if (handle == 0) return;"));
        assert!(output.contains("self._handle = 0;"));
        assert!(!output.contains("@ptrCast(handle)"));
    }

    #[test]
    fn opaque_handle_converts_c_integer_booleans() {
        let ty = TypeDef {
            name: "NodeHandle".to_owned(),
            rust_path: "sample::NodeHandle".to_owned(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "is_named".to_owned(),
                is_static: false,
                return_type: TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        };
        let mut output = String::new();

        emit_opaque_handle(
            &ty,
            "sample",
            &OpaqueHandleContext {
                declared_errors: &[],
                struct_names: &HashSet::new(),
                streaming_item_types: &HashMap::new(),
                enum_names: &HashSet::new(),
                opaque_names: &HashSet::new(),
                top_level_names: &std::collections::HashSet::new(),
            },
            &mut output,
        );

        assert!(output.contains("return _result != 0;"), "{output}");
    }

    #[test]
    fn fallible_handle_returns_use_error_codes_and_zero_tokens() {
        let ty = TypeDef {
            name: "ClientHandle".to_owned(),
            rust_path: "sample::ClientHandle".to_owned(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "child".to_owned(),
                is_static: false,
                return_type: TypeRef::Named("ChildHandle".to_owned()),
                error_type: Some("RequestError".to_owned()),
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        };
        let mut output = String::new();

        emit_opaque_handle(
            &ty,
            "sample",
            &OpaqueHandleContext {
                declared_errors: &["RequestError".to_owned()],
                struct_names: &HashSet::new(),
                streaming_item_types: &HashMap::new(),
                enum_names: &HashSet::new(),
                opaque_names: &HashSet::new(),
                top_level_names: &std::collections::HashSet::new(),
            },
            &mut output,
        );

        assert!(output.contains("sample_last_error_code() != 0"), "{output}");
        assert!(
            output.contains("if (_result == 0) return error.OutOfMemory"),
            "{output}"
        );
        assert!(!output.contains("_result == null"), "{output}");
    }

    /// Regression test for the emitter shape reported against `Parser.parse` /
    /// `Node.parent` / `Node.child`: a method declared to return `Optional<Named>`
    /// (e.g. `?Tree`, `?Node`) must wrap the raw handle into the struct instead of
    /// returning the raw FFI value bare, which does not type-check in Zig.
    #[test]
    fn optional_handle_returns_wrap_into_struct_instead_of_bare_raw_value() {
        let ty = TypeDef {
            name: "NodeHandle".to_owned(),
            rust_path: "sample::NodeHandle".to_owned(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "parent".to_owned(),
                is_static: false,
                return_type: TypeRef::Optional(Box::new(TypeRef::Named("NodeHandle".to_owned()))),
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        };
        let mut output = String::new();

        emit_opaque_handle(
            &ty,
            "sample",
            &OpaqueHandleContext {
                declared_errors: &[],
                struct_names: &HashSet::new(),
                streaming_item_types: &HashMap::new(),
                enum_names: &HashSet::new(),
                opaque_names: &HashSet::new(),
                top_level_names: &std::collections::HashSet::new(),
            },
            &mut output,
        );

        assert!(output.contains("!?NodeHandle"), "{output}");
        assert!(
            output.contains("return if (_result == 0) null else NodeHandle{ ._handle = _result };"),
            "{output}"
        );
        assert!(!output.contains("return _result;"), "{output}");

        // Positive control: `free()` legitimately returns nothing (`void`) and must still
        // emit a bare `return;` on the handle-already-closed path. If this assertion ever
        // fails, the fix above is over-wrapping and the negative assertion is vacuous.
        assert!(output.contains("if (handle == 0) return;"), "{output}");
    }

    /// Regression test for the reported defect: a method with no declared Rust error type,
    /// returning a bare opaque handle (`Tree.root_node() -> Node`, `TreeCursor.node() -> Node`,
    /// `Node.walk() -> TreeCursor`, `Tree.walk() -> TreeCursor`), must declare `OutOfMemory`
    /// alongside `HandleClosed` -- the body unconditionally emits
    /// `if (_result == 0) return error.OutOfMemory;` for this shape (see
    /// `opaque_handles::returns::method_unwrap_return_expr`'s bare-`Named` arm) regardless of
    /// whether a Rust error type was declared. This must fail against the pre-fix emitter, which
    /// declared only `error{HandleClosed}!NodeHandle` -- a set the body's own
    /// `error.OutOfMemory` cannot type-check against. ~keep
    #[test]
    fn infallible_handle_return_declares_out_of_memory_alongside_handle_closed() {
        let ty = TypeDef {
            name: "TreeHandle".to_owned(),
            rust_path: "sample::TreeHandle".to_owned(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "root_node".to_owned(),
                is_static: false,
                return_type: TypeRef::Named("NodeHandle".to_owned()),
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        };
        let mut output = String::new();

        emit_opaque_handle(
            &ty,
            "sample",
            &OpaqueHandleContext {
                declared_errors: &[],
                struct_names: &HashSet::new(),
                streaming_item_types: &HashMap::new(),
                enum_names: &HashSet::new(),
                opaque_names: &HashSet::new(),
                top_level_names: &std::collections::HashSet::new(),
            },
            &mut output,
        );

        assert!(
            output.contains("error{OutOfMemory,HandleClosed}!NodeHandle"),
            "a handle-returning method with no declared Rust error must still declare \
             OutOfMemory alongside HandleClosed, matching its body's unconditional \
             `error.OutOfMemory`. Got:\n{output}"
        );
        assert!(
            output.contains("if (_result == 0) return error.OutOfMemory;"),
            "Got:\n{output}"
        );
        assert!(
            !output.contains("error{HandleClosed}!NodeHandle"),
            "must not regress to the pre-fix HandleClosed-only declared set. Got:\n{output}"
        );
    }
}
