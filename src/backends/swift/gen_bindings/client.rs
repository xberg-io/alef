use crate::backends::swift::naming::swift_rust_shim_ident as swift_ident;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::{AdapterConfig, AdapterPattern, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, TypeRef};
use heck::ToLowerCamelCase;

use super::forwarders::{EnumParamTypes, ForwarderParamTypes, data_enum_from_bridge, enum_container_suffix};
use super::streaming::render_streaming_chunk_decode;
use crate::backends::swift::gen_rust_crate::type_bridge::{
    forces_fallible_argument_bridge, needs_json_bridge, needs_json_bridge_with_handles,
    result_ok_needs_json_bridge_with_handles,
};

pub(super) fn emit_doc_comment(doc: &str, indent: &str, out: &mut String) {
    if doc.is_empty() {
        return;
    }
    out.push_str(&crate::backends::swift::template_env::render(
        "doc_comment.jinja",
        crate::alef_context! {
            indent => indent,
            lines => doc.lines().collect::<Vec<_>>(),
        },
    ));
}

fn unwrap_optional(ty: &TypeRef) -> &TypeRef {
    match ty {
        TypeRef::Optional(inner) => inner,
        ty => ty,
    }
}

/// The statement that turns a `URL` parameter, or a list of them, into its path text.
fn path_text(param: &crate::core::ir::ParamDef) -> Option<String> {
    let name = swift_ident(&param.name.to_lower_camel_case());
    let optional = param.optional || matches!(param.ty, TypeRef::Optional(_));
    let chain = if optional { "?" } else { "" };
    let value = match unwrap_optional(&param.ty) {
        TypeRef::Path => format!("{name}{chain}.path"),
        TypeRef::Vec(item) if matches!(item.as_ref(), TypeRef::Path) => format!("{name}{chain}.map(\\.path)"),
        _ => return None,
    };
    Some(format!("let {name} = {value}"))
}

/// Whether the bridge call behind a Swift function or method can fail: for the Rust error, as a spawned
/// async task, or for an argument the bridge rejects. ~keep
pub(crate) fn bridge_call_can_fail(
    params: &[crate::core::ir::ParamDef],
    error_type: Option<&String>,
    is_async: bool,
    api: &crate::core::ir::ApiSurface,
) -> bool {
    error_type.is_some()
        || is_async
        || forces_fallible_argument_bridge(params, error_type, |name| {
            api.enums.iter().any(|item| item.name == name)
        })
}

/// Whether the Swift method of the client class `type_name` is `throws`, or `None` when the type has
/// no generated client class.
pub(crate) fn client_method_throws(
    api: &crate::core::ir::ApiSurface,
    config: &ResolvedCrateConfig,
    type_name: &str,
    method: &MethodDef,
) -> Option<bool> {
    let has_client_class = config
        .swift
        .as_ref()
        .is_some_and(|swift| swift.client_constructor_body.contains_key(type_name))
        && api
            .types
            .iter()
            .any(|ty| ty.name == type_name && !ty.is_trait && (ty.is_opaque || !ty.has_serde));
    if !has_client_class || method.is_static {
        return None;
    }
    let serde_enums = || api.enums.iter().filter(|item| item.has_serde);
    let all: std::collections::HashSet<String> = serde_enums().map(|item| item.name.clone()).collect();
    let unit: std::collections::HashSet<String> = serde_enums()
        .filter(|item| item.variants.iter().all(|variant| variant.fields.is_empty()))
        .map(|item| item.name.clone())
        .collect();
    let dto_names = super::throwing_dto_names(api);
    let class_names = std::collections::HashSet::new();
    let handle_types = crate::backends::swift::gen_rust_crate::type_bridge::compute_handle_returned_types(api);
    let enums = EnumParamTypes { all: &all, unit: &unit };
    let return_types = ClientReturnTypes::new(&dto_names, &class_names).with_bridge_types(enums, &handle_types);
    Some(return_types.method_throws(method))
}

pub(super) fn first_param_is(func_def: &FunctionDef, ty: &TypeRef) -> bool {
    func_def.params.first().map(|p| &p.ty == ty).unwrap_or(false)
}

pub(super) fn emit_convenience_wrappers(
    api: &ApiSurface,
    exclude_types: &std::collections::HashSet<String>,
    bridgeability: &crate::backends::swift::gen_rust_crate::shims::BridgeabilityFilter<'_>,
    known_dto_names: &std::collections::HashSet<String>,
    enum_names: &std::collections::HashSet<String>,
    capsule_types: &std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
    out: &mut String,
) {
    let exclude_functions = bridgeability.exclude_functions();

    let bridgeable = |f: &&FunctionDef| {
        !f.binding_excluded && !exclude_functions.contains(&f.name) && bridgeability.is_bridgeable(f)
    };

    let bytes_candidates: Vec<&FunctionDef> = api
        .functions
        .iter()
        .filter(|f| {
            first_param_is(f, &TypeRef::Bytes)
                && !f.is_async
                && !super::overloads::convenience_name_shadows_bridge(f)
                && !super::forwarders::function_references_excluded_type(f, exclude_types)
                && bridgeable(f)
        })
        .collect();

    let path_candidates: Vec<&FunctionDef> = api
        .functions
        .iter()
        .filter(|f| {
            first_param_is(f, &TypeRef::Path)
                && !f.is_async
                && !super::overloads::convenience_name_shadows_bridge(f)
                && !super::forwarders::function_references_excluded_type(f, exclude_types)
                && bridgeable(f)
        })
        .collect();

    if bytes_candidates.is_empty() && path_candidates.is_empty() {
        return;
    }

    out.push_str("// MARK: - Convenience Wrapper Functions\n");
    out.push_str("// These wrappers accept a file path as a `String`, or bytes as a `String` or\n");
    out.push_str("// `[UInt8]`, and call the typed forwarder of the same function.\n\n");

    let opaque_types: ahash::AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    let result_of = |func: &FunctionDef| {
        super::forwarders::sync_forwarder_result(func, known_dto_names, enum_names, &opaque_types, capsule_types)
    };

    for func in &bytes_candidates {
        if let Some(result) = result_of(func) {
            super::overloads::emit_bytes_overloads(func, result, out);
        }
    }

    for func in &path_candidates {
        if let Some(result) = result_of(func) {
            super::overloads::emit_path_overload(func, result, out);
        }
    }
}

/// - Constructor bridge fn: `create_<snake_type_name>` → camelCase `create<PascalTypeName>`
/// - Method bridge fn: `<snake_type_name>_<method_name>` → camelCase `<camelTypeName><PascalMethod>`
pub(super) struct ClientReturnTypes<'a> {
    pub dto_names: &'a std::collections::HashSet<String>,
    pub class_names: &'a std::collections::HashSet<String>,
    /// `Clone` argument types the bridge is handed a copy of, and the handle types a method may
    /// borrow instead. See `owned_vector_inputs`.
    cloned_inputs: Option<(
        &'a std::collections::HashSet<String>,
        &'a std::collections::HashSet<String>,
    )>,
    /// The serde enums, and the handle types the bridge returns without JSON.
    bridge: Option<(EnumParamTypes<'a>, &'a std::collections::HashSet<String>)>,
}

impl<'a> ClientReturnTypes<'a> {
    pub(super) fn new(
        dto_names: &'a std::collections::HashSet<String>,
        class_names: &'a std::collections::HashSet<String>,
    ) -> Self {
        Self {
            dto_names,
            class_names,
            cloned_inputs: None,
            bridge: None,
        }
    }

    pub(super) fn with_cloned_inputs(
        mut self,
        cloned: &'a std::collections::HashSet<String>,
        handle_types: &'a std::collections::HashSet<String>,
    ) -> Self {
        self.cloned_inputs = Some((cloned, handle_types));
        self
    }

    pub(super) fn with_bridge_types(
        mut self,
        enums: EnumParamTypes<'a>,
        handle_types: &'a std::collections::HashSet<String>,
    ) -> Self {
        self.bridge = Some((enums, handle_types));
        self
    }

    /// Whether `param` needs a conversion before the bridge takes it: an enum, map or nested list
    /// crosses as text, and a string list as a `RustVec`.
    fn needs_conversion(&self, param: &crate::core::ir::ParamDef) -> bool {
        let Some((enums, _)) = self.bridge else {
            return false;
        };
        let is_enum = |ty: &TypeRef| matches!(ty, TypeRef::Named(name) if enums.all.contains(name));
        match unwrap_optional(&param.ty) {
            TypeRef::Map(_, _) => true,
            TypeRef::Vec(item) => {
                is_enum(item)
                    || matches!(
                        item.as_ref(),
                        TypeRef::String
                            | TypeRef::Char
                            | TypeRef::Path
                            | TypeRef::Json
                            | TypeRef::Vec(_)
                            | TypeRef::Map(_, _)
                    )
            }
            TypeRef::Char => true,
            ty => is_enum(ty),
        }
    }

    /// The setup line and argument of a parameter that the bridge takes in another form. `None` for
    /// any other parameter.
    ///
    /// swift-bridge gives all string parameters of a function one generic type, so once one of them
    /// is a `RustString` the plain strings of the same method have to be too.
    fn text_argument(
        &self,
        method: &MethodDef,
        param: &crate::core::ir::ParamDef,
        swift_name: &str,
    ) -> Option<(Option<String>, String)> {
        let (enums, _) = self.bridge?;
        let joins_converted_strings = matches!(
            unwrap_optional(&param.ty),
            TypeRef::String | TypeRef::Path | TypeRef::Json
        ) && method.params.iter().any(|other| self.needs_conversion(other));
        if !self.needs_conversion(param) && !joins_converted_strings {
            return None;
        }
        let owned = std::collections::HashSet::new();
        // A method takes an optional map or nested list as a plain `String`, with `null` for none.
        let mut param = param.clone();
        param.optional &= !needs_json_bridge(&param.ty);
        let (_, argument) = super::forwarders::prepared_param_signature(
            &param,
            swift_name,
            ForwarderParamTypes {
                known_dto_names: self.dto_names,
                owned_vector_types: &owned,
                enums,
            },
        );
        Some((argument.setup_line, argument.arg_expr))
    }

    /// Whether the bridge function of `method` returns a `Result`.
    fn is_fallible(&self, method: &MethodDef) -> bool {
        method.error_type.is_some()
            || method.is_async
            || self.bridge.is_some_and(|(enums, _)| {
                forces_fallible_argument_bridge(&method.params, method.error_type.as_ref(), |name| {
                    enums.all.contains(name)
                })
            })
    }

    /// The statements that return the Swift value of `bridge_call` when the bridge hands back
    /// JSON text or an enum handle, or `None` for any other return type.
    fn decoded_return(&self, method: &MethodDef, bridge_call: &str, fallible: bool) -> Option<String> {
        let (enums, handle_types) = self.bridge?;
        let ty = &method.return_type;
        let json = if fallible {
            result_ok_needs_json_bridge_with_handles(ty, handle_types)
        } else {
            needs_json_bridge_with_handles(ty, handle_types)
        };
        if json {
            let decode = super::forwarders::forwarder_return_type(ty);
            return Some(format!(
                "        let _rb = {bridge_call}.toString()\n        return try JSONDecoder().decode({decode}.self, from: Data(_rb.utf8))\n"
            ));
        }
        if let TypeRef::Named(name) = ty
            && enums.all.contains(name)
        {
            let swift_name = swift_ident(name);
            let value = if enums.unit.contains(name) {
                format!(
                    "try JSONDecoder().decode({swift_name}.self, from: JSONEncoder().encode(_rb.to_string().toString()))"
                )
            } else {
                data_enum_from_bridge(&swift_name, "_rb")
            };
            return Some(format!("        let _rb = {bridge_call}\n        return {value}\n"));
        }
        let suffix = enum_container_suffix(ty, enums).or_else(|| match ty {
            TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Named(name) if self.dto_names.contains(name)) => {
                Some(super::forwarders::forwarder_return_conversion_suffix_with_throws(ty, self.dto_names, fallible))
            }
            _ => None,
        })?;
        Some(format!(
            "        return try {}{suffix}\n",
            bridge_call.trim_start_matches("try ")
        ))
    }

    /// The argument expression for a parameter that is not a DTO.
    /// Whether the Swift method declared for `method` is `throws`: its bridge call can fail, or
    /// converting an argument or the returned value can.
    fn method_throws(&self, method: &MethodDef) -> bool {
        let fallible = self.is_fallible(method);
        let dto = |ty: &TypeRef| matches!(ty, TypeRef::Named(name) if self.dto_names.contains(name));
        fallible
            || method.params.iter().any(|param| dto(&param.ty))
            || dto(&method.return_type)
            || self.decoded_return(method, "", fallible).is_some()
            || super::forwarders::return_value_conversion_throws(&method.return_type, self.dto_names)
    }

    fn argument(&self, method: &MethodDef, param: &crate::core::ir::ParamDef, swift_name: String) -> String {
        let Some((cloned, handle_types)) = self.cloned_inputs else {
            return swift_name;
        };
        match crate::backends::swift::owned_vector_inputs::single(param) {
            // The bridge declares `&T` for these, so it never takes the caller's object. ~keep
            Some(name) if !method.is_async && param.is_ref && !param.optional && handle_types.contains(name) => {
                swift_name
            }
            Some(name) if cloned.contains(name) => {
                let optional = param.optional || matches!(param.ty, TypeRef::Optional(_));
                let chain = if optional { "?" } else { "" };
                format!("{swift_name}{chain}.__alefOwnedVectorInput()")
            }
            _ => swift_name,
        }
    }
}

pub(super) fn emit_client_class(
    type_name: &str,
    methods: &[MethodDef],
    mapper: &impl TypeMapper,
    config: &ResolvedCrateConfig,
    return_types: ClientReturnTypes<'_>,
    out: &mut String,
) {
    use heck::ToSnakeCase;
    let first_class_types = return_types.dto_names;

    let snake_name = type_name.to_snake_case();
    let constructor_fn = swift_ident(&format!("create_{snake_name}").to_lower_camel_case());

    let mut methods_body = String::new();
    for method in methods {
        // The bridge has no function for a static method. ~keep
        if method.sanitized || method.is_static {
            continue;
        }
        let method_snake = method.name.to_snake_case();
        let method_camel = swift_ident(&method_snake.to_lower_camel_case());
        let bridge_fn_snake = format!("{snake_name}_{method_snake}");
        let bridge_fn_camel = swift_ident(&bridge_fn_snake.to_lower_camel_case());

        let params: Vec<String> = method
            .params
            .iter()
            .map(|p| {
                let swift_name = swift_ident(&p.name.to_lower_camel_case());
                let ty_str = if p.optional {
                    format!("{}?", mapper.map_type(&p.ty))
                } else {
                    mapper.map_type(&p.ty)
                };
                format!("_ {swift_name}: {ty_str}")
            })
            .collect();
        let params_str = params.join(", ");

        // The bridge takes a path as a string, so the `URL` is replaced before any other conversion. ~keep
        let path_lines = method.params.iter().filter_map(path_text);
        let setup_lines: Vec<String> = path_lines
            .chain(method.params.iter().filter_map(|p| {
                return_types
                    .text_argument(method, p, &swift_ident(&p.name.to_lower_camel_case()))?
                    .0
            }))
            .collect();
        let fallible = return_types.is_fallible(method);
        let args: Vec<String> = method
            .params
            .iter()
            .map(|p| {
                let swift_name = swift_ident(&p.name.to_lower_camel_case());
                match &p.ty {
                    TypeRef::Named(n) if first_class_types.contains(n) => {
                        if p.optional {
                            format!("try {swift_name}?.intoRust()")
                        } else {
                            format!("try {swift_name}.intoRust()")
                        }
                    }
                    _ => match return_types.text_argument(method, p, &swift_name) {
                        Some((_, argument)) => argument,
                        None => return_types.argument(method, p, swift_name),
                    },
                }
            })
            .collect();
        let args_str = if args.is_empty() {
            String::new()
        } else {
            format!(", {}", args.join(", "))
        };

        let return_ty = mapper.map_type(&method.return_type);
        let needs_return_init = matches!(&method.return_type, TypeRef::Named(n) if first_class_types.contains(n));
        // An async bridge function is always `async throws`: the Rust shim is forced fallible so a
        // spawned task's `JoinError` surfaces as an error instead of leaving the continuation
        // unresumed. ~keep
        let needs_throws = return_types.method_throws(method);
        let throws_clause = if needs_throws { " throws" } else { "" };
        let async_clause = if method.is_async { " async" } else { "" };
        let return_clause = if matches!(method.return_type, TypeRef::Unit) {
            String::new()
        } else {
            format!(" -> {return_ty}")
        };

        emit_doc_comment(&method.doc, "    ", &mut methods_body);
        let mut method_body = String::new();
        for line in &setup_lines {
            method_body.push_str(&format!("        {line}\n"));
        }
        let bridge_call = super::bridged_call::bridged_call(
            &format!("RustBridge.{bridge_fn_camel}(self.inner{args_str})"),
            fallible,
            method.is_async,
        );
        let decoded = return_types.decoded_return(method, &bridge_call, fallible);
        let converted_call =
            super::owned_returns::array_suffix(&method.return_type, first_class_types, return_types.class_names)
                .map(|suffix| {
                    let conversion_throws =
                        super::forwarders::return_value_conversion_throws(&method.return_type, first_class_types);
                    let prefix = if conversion_throws && !bridge_call.starts_with("try ") {
                        "try "
                    } else {
                        ""
                    };
                    format!("{prefix}{bridge_call}{suffix}")
                })
                .or_else(|| matches!(method.return_type, TypeRef::String).then(|| format!("{bridge_call}.toString()")));
        if let Some(statements) = decoded {
            method_body.push_str(&statements);
        } else if let Some(expression) = converted_call {
            method_body.push_str(&crate::backends::swift::template_env::render(
                "swift_client_method_return_body.swift.jinja",
                crate::alef_context! { bridge_call => expression },
            ));
        } else if matches!(method.return_type, TypeRef::Unit) {
            method_body.push_str(&crate::backends::swift::template_env::render(
                "swift_client_method_unit_body.swift.jinja",
                crate::alef_context! {
                    bridge_call => &bridge_call,
                },
            ));
        } else {
            let bytes_suffix = if matches!(method.return_type, TypeRef::Bytes) {
                ".map { Data($0.map { $0 }) }"
            } else {
                ""
            };
            if bytes_suffix.is_empty() {
                if needs_return_init {
                    method_body.push_str(&crate::backends::swift::template_env::render(
                        "swift_client_method_dto_return_body.swift.jinja",
                        crate::alef_context! {
                            return_type => &return_ty,
                            bridge_call => &bridge_call,
                        },
                    ));
                } else {
                    method_body.push_str(&crate::backends::swift::template_env::render(
                        "swift_client_method_return_body.swift.jinja",
                        crate::alef_context! {
                            bridge_call => &bridge_call,
                        },
                    ));
                }
            } else {
                method_body.push_str(&crate::backends::swift::template_env::render(
                    "swift_client_method_bytes_body.swift.jinja",
                    crate::alef_context! {
                        bridge_call => &bridge_call,
                    },
                ));
            }
        }
        methods_body.push_str(&crate::backends::swift::template_env::render(
            "swift_client_method.swift.jinja",
            crate::alef_context! {
                method_name => &method_camel,
                params => &params_str,
                async_clause => async_clause,
                throws_clause => throws_clause,
                return_clause => return_clause,
                body => method_body,
            },
        ));
    }

    let mut streaming_methods = String::new();
    for adapter in config
        .adapters
        .iter()
        .filter(|a| matches!(a.pattern, AdapterPattern::Streaming))
        .filter(|a| a.owner_type.as_deref() == Some(type_name))
    {
        let cloned = return_types.cloned_inputs.map(|(cloned, _)| cloned);
        emit_streaming_client_method(adapter, &snake_name, first_class_types, cloned, &mut streaming_methods);
    }

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_client_class.swift.jinja",
        crate::alef_context! {
            type_name => type_name,
            constructor_fn => constructor_fn,
            methods => methods_body,
            streaming_methods => streaming_methods,
        },
    ));
}

/// Emit an `AsyncThrowingStream<Item, Error>` wrapper for a streaming adapter
/// method on a Swift client class.
pub(super) fn emit_streaming_client_method(
    adapter: &AdapterConfig,
    owner_snake: &str,
    first_class_types: &std::collections::HashSet<String>,
    cloned_inputs: Option<&std::collections::HashSet<String>>,
    out: &mut String,
) {
    use heck::{AsSnakeCase, ToLowerCamelCase};
    let method_camel = swift_ident(&adapter.name.to_lower_camel_case());
    let start_fn_snake = format!("{owner_snake}_{}_start", adapter.name);
    let start_fn_camel = swift_ident(&start_fn_snake.to_lower_camel_case());

    let item_type = adapter.item_type.as_deref().unwrap_or("String");
    let item_type_from_json = swift_ident(&format!("{}_from_json", AsSnakeCase(item_type)).to_lower_camel_case());

    let params: Vec<String> = adapter
        .params
        .iter()
        .map(|p| {
            let swift_name = swift_ident(&p.name.to_lower_camel_case());
            let simple_ty = p.ty.rsplit("::").next().unwrap_or(&p.ty);
            format!("_ {swift_name}: {simple_ty}")
        })
        .collect();
    let params_str = params.join(", ");

    let call_args: Vec<String> = adapter
        .params
        .iter()
        .map(|p| {
            let swift_name = swift_ident(&p.name.to_lower_camel_case());
            let simple_ty = p.ty.rsplit("::").next().unwrap_or(&p.ty);
            if first_class_types.contains(simple_ty) {
                format!("(try {swift_name}.intoRust())")
            } else if cloned_inputs.is_some_and(|cloned| cloned.contains(simple_ty)) {
                format!("{swift_name}.__alefOwnedVectorInput()")
            } else {
                swift_name
            }
        })
        .collect();
    let call_args_str = if call_args.is_empty() {
        String::new()
    } else {
        format!(", {}", call_args.join(", "))
    };

    let chunk_decode = render_streaming_chunk_decode(
        item_type,
        &item_type_from_json,
        first_class_types.contains(item_type),
        "                        ",
    );
    out.push_str(&crate::backends::swift::template_env::render(
        "swift_streaming_client_method.swift.jinja",
        crate::alef_context! {
            method_name => &method_camel,
            params => &params_str,
            item_type => item_type,
            start_fn => &start_fn_camel,
            call_args => call_args_str,
            chunk_decode => chunk_decode,
        },
    ));
}

/// Emit an `extension RustBridge.{Owner}{Adapter}StreamHandle: @unchecked Sendable {}`
/// declaration for the given streaming adapter.
pub(super) fn emit_stream_handle_sendable(adapter: &AdapterConfig, owner_type: &str, out: &mut String) {
    use heck::ToPascalCase;
    let owner_pascal = owner_type.to_pascal_case();
    let adapter_pascal = adapter.name.to_pascal_case();
    let handle_name = format!("{owner_pascal}{adapter_pascal}StreamHandle");
    super::emit_sendable_conformance(
        out,
        &handle_name,
        None,
        &[
            "swift-bridge opaque types are not automatically Sendable.  The Rust",
            "side uses Mutex<stream> + tokio Runtime — both Send + Sync — so",
            "@unchecked is correct: thread-safety is enforced by Rust.",
        ],
    );
}

/// Emit top-level `public func` streaming wrappers for adapters whose owner type
/// is **not** wrapped in a Swift client class (i.e. no `client_constructor_body` in
/// alef.toml).
pub(super) fn emit_streaming_free_functions(
    config: &ResolvedCrateConfig,
    first_class_types: &std::collections::HashSet<String>,
    cloned_inputs: &std::collections::HashSet<String>,
    sendable_emitted: &mut std::collections::HashSet<String>,
    out: &mut String,
) {
    use heck::{AsSnakeCase, ToLowerCamelCase, ToSnakeCase};

    let client_constructor_types: std::collections::HashSet<&str> = config
        .swift
        .as_ref()
        .map(|c| c.client_constructor_body.keys().map(String::as_str).collect())
        .unwrap_or_default();

    let orphan_adapters: Vec<&AdapterConfig> = config
        .adapters
        .iter()
        .filter(|a| matches!(a.pattern, AdapterPattern::Streaming))
        .filter(|a| !a.skip_languages.iter().any(|l| l == "swift"))
        .filter(|a| {
            a.owner_type
                .as_deref()
                .map(|t| !client_constructor_types.contains(t))
                .unwrap_or(false)
        })
        .collect();

    if orphan_adapters.is_empty() {
        return;
    }

    out.push_str("// MARK: - Streaming free functions\n");
    out.push_str(
        "// These adapters are owned by opaque handle types that do not have a\n\
         // Swift class wrapper (no client_constructor_body in alef.toml).  The\n\
         // streaming methods are therefore exposed as module-level free functions\n\
         // that accept the owner handle as their first parameter.\n\n",
    );
    for adapter in &orphan_adapters {
        let owner_type = adapter.owner_type.as_deref().unwrap_or("");
        if sendable_emitted.insert(owner_type.to_string()) {
            super::emit_sendable_conformance(
                out,
                owner_type,
                Some("streaming owner"),
                &[
                    "swift-bridge opaque types are not automatically Sendable.",
                    "Captured by Task.detached in streaming free functions — Rust type is Send + Sync.",
                ],
            );
            out.push('\n');
        }
        emit_stream_handle_sendable(adapter, owner_type, out);
        out.push('\n');
        for param in &adapter.params {
            let simple_ty = param.ty.rsplit("::").next().unwrap_or(&param.ty);
            if !first_class_types.contains(simple_ty) {
                let key = format!("param:{simple_ty}");
                if sendable_emitted.insert(key) {
                    super::emit_sendable_conformance(
                        out,
                        simple_ty,
                        Some("streaming request param"),
                        &[
                            "swift-bridge opaque types are not automatically Sendable.",
                            "Passed into Task.detached for streaming — Rust type is Send + Sync.",
                        ],
                    );
                    out.push('\n');
                }
            }
        }
    }

    for adapter in &orphan_adapters {
        let owner_type = adapter.owner_type.as_deref().unwrap_or("");
        let owner_snake = owner_type.to_snake_case();
        let method_camel = swift_ident(&adapter.name.to_lower_camel_case());
        let start_fn_snake = format!("{owner_snake}_{}_start", adapter.name);
        let start_fn_camel = swift_ident(&start_fn_snake.to_lower_camel_case());

        let item_type = adapter.item_type.as_deref().unwrap_or("String");
        let item_type_from_json = swift_ident(&format!("{}_from_json", AsSnakeCase(item_type)).to_lower_camel_case());

        let owner_camel = swift_ident(&owner_type.to_lower_camel_case());
        let mut sig_params: Vec<String> = vec![format!("_ {owner_camel}: {owner_type}")];
        let mut call_args: Vec<String> = vec![];

        for param in &adapter.params {
            let swift_name = swift_ident(&param.name.to_lower_camel_case());
            let simple_ty = param.ty.rsplit("::").next().unwrap_or(&param.ty);
            sig_params.push(format!("_ {swift_name}: {simple_ty}"));
            if first_class_types.contains(simple_ty) {
                call_args.push(format!("(try {swift_name}.intoRust())"));
            } else if cloned_inputs.contains(simple_ty) {
                call_args.push(format!("{swift_name}.__alefOwnedVectorInput()"));
            } else {
                call_args.push(swift_name);
            }
        }

        let params_str = sig_params.join(", ");
        let call_args_str = if call_args.is_empty() {
            String::new()
        } else {
            format!(", {}", call_args.join(", "))
        };

        let chunk_decode = render_streaming_chunk_decode(
            item_type,
            &item_type_from_json,
            first_class_types.contains(item_type),
            "                    ",
        );
        out.push_str(&crate::backends::swift::template_env::render(
            "swift_streaming_free_function.swift.jinja",
            crate::alef_context! {
                function_name => &method_camel,
                params => &params_str,
                item_type => item_type,
                start_fn => &start_fn_camel,
                owner_arg => &owner_camel,
                call_args => call_args_str,
                chunk_decode => chunk_decode,
            },
        ));
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backends::swift::type_map::SwiftMapper;
    use crate::core::config::{AdapterConfig, AdapterPattern};
    use crate::core::ir::ParamDef;
    use std::collections::HashSet;

    fn client_method(name: &str, is_async: bool, error_type: Option<&str>, return_type: TypeRef) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![ParamDef {
                name: "id".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            return_type,
            error_type: error_type.map(str::to_string),
            is_async,
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            ..Default::default()
        }
    }

    fn render(methods: &[MethodDef]) -> String {
        let mut out = String::new();
        emit_client_class(
            "Client",
            methods,
            &SwiftMapper,
            &ResolvedCrateConfig::default(),
            ClientReturnTypes::new(&HashSet::new(), &HashSet::new()),
            &mut out,
        );
        out
    }

    /// The bridge function behind an async method is a swift-bridge `async fn`, so the facade must
    /// await it directly; wrapping the call in a detached task would park a pool thread again.
    #[test]
    fn async_methods_await_the_bridge_and_always_throw() {
        let out = render(&[
            client_method("fetch", true, Some("ClientError"), TypeRef::String),
            client_method("infallible", true, None, TypeRef::String),
            client_method("remove", true, Some("ClientError"), TypeRef::Unit),
        ]);

        assert!(
            out.contains("public func fetch(_ id: String) async throws -> String {"),
            "got:\n{out}"
        );
        assert!(
            out.contains("return try await alefBridgedCallAsync { try await RustBridge.clientFetch(self.inner, id) }"),
            "got:\n{out}"
        );
        assert!(
            out.contains("public func infallible(_ id: String) async throws -> String {"),
            "an infallible async bridge function is forced fallible, so its facade must throw; got:\n{out}"
        );
        assert!(
            out.contains(
                "        try await alefBridgedCallAsync { try await RustBridge.clientRemove(self.inner, id) }"
            ),
            "a unit-returning async method must await the bridge call too; got:\n{out}"
        );
        assert!(!out.contains("Task.detached"), "got:\n{out}");
    }

    #[test]
    fn sync_methods_are_not_awaited() {
        let out = render(&[client_method("fetch", false, Some("ClientError"), TypeRef::String)]);

        assert!(
            out.contains("public func fetch(_ id: String) throws -> String {"),
            "got:\n{out}"
        );
        assert!(
            out.contains("return try alefBridgedCall { try RustBridge.clientFetch(self.inner, id) }"),
            "got:\n{out}"
        );
        assert!(!out.contains("await"), "got:\n{out}");
    }

    fn streaming_adapter() -> AdapterConfig {
        AdapterConfig {
            name: "chat_stream".to_string(),
            pattern: AdapterPattern::Streaming,
            core_path: "chat_stream".to_string(),
            params: vec![crate::core::config::AdapterParam {
                name: "req".to_string(),
                ty: "ChatRequest".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: Some("String".to_string()),
            owner_type: Some("Client".to_string()),
            item_type: Some("Chunk".to_string()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: Some("ChatRequest".to_string()),
            skip_languages: vec![],
        }
    }

    /// Opening the stream and pulling each chunk are `async fn` bridge calls, so the facade awaits
    /// them directly. A detached task around a synchronous call would pin a pool thread for the
    /// whole life of every open stream.
    #[test]
    fn streaming_method_awaits_the_async_start_and_next_bridge_calls() {
        let mut out = String::new();
        emit_streaming_client_method(&streaming_adapter(), "client", &HashSet::new(), None, &mut out);

        assert!(
            out.contains("let handle = try await alefBridgedCallAsync { try await RustBridge.clientChatStreamStart(self.inner, req) }"),
            "got:\n{out}"
        );
        assert!(
            out.contains("let json = try await alefBridgedCallAsync { try await handle.next() }.toString()"),
            "got:\n{out}"
        );
        assert!(
            !out.contains("try RustBridge.clientChatStreamStart"),
            "the start call must not be a blocking synchronous call, got:\n{out}"
        );
    }

    #[test]
    fn streaming_free_function_awaits_the_async_start_and_next_bridge_calls() {
        let config = ResolvedCrateConfig {
            adapters: vec![streaming_adapter()],
            ..ResolvedCrateConfig::default()
        };
        let mut out = String::new();
        emit_streaming_free_functions(&config, &HashSet::new(), &HashSet::new(), &mut HashSet::new(), &mut out);

        assert!(
            out.contains("let handle = try await alefBridgedCallAsync { try await RustBridge.clientChatStreamStart(client, req) }"),
            "got:\n{out}"
        );
        assert!(
            out.contains("let json = try await alefBridgedCallAsync { try await handle.next() }.toString()"),
            "got:\n{out}"
        );
    }
}
