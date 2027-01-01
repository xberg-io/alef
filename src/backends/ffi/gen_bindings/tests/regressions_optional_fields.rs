use super::super::FfiBackend;
use super::common::*;
use crate::backends::ffi::gen_bindings::types::gen_field_accessor;
use crate::core::backend::Backend;
use crate::core::ir::*;

/// Build an `ApiSurface` with a free function whose `metadata` param is
/// `Option<&AHashMap<Cow<'static, str>, serde_json::Value>>` — the shape that
/// `sample_core::text::quality::calculate_quality_score` uses. The IR records
/// `map_is_ahash=true` and `map_key_is_cow=true` on the param.
fn ahashmap_cow_api() -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "calculate_quality_score".to_string(),
            rust_path: "my_lib::calculate_quality_score".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "text".to_string(),
                    ty: TypeRef::String,
                    optional: false,
                    default: None,
                    sanitized: false,
                    typed_default: None,
                    is_ref: true,
                    is_mut: false,
                    newtype_wrapper: None,
                    original_type: None,
                    map_is_ahash: false,
                    map_key_is_cow: false,
                    vec_inner_is_ref: false,
                    map_is_btree: false,
                    core_wrapper: crate::core::ir::CoreWrapper::None,
                },
                ParamDef {
                    name: "metadata".to_string(),
                    ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json)),
                    optional: true,
                    default: None,
                    sanitized: false,
                    typed_default: None,
                    is_ref: true,
                    is_mut: false,
                    newtype_wrapper: None,
                    original_type: None,
                    map_is_ahash: true,
                    map_key_is_cow: true,
                    vec_inner_is_ref: false,
                    map_is_btree: false,
                    core_wrapper: crate::core::ir::CoreWrapper::None,
                },
            ],
            return_type: TypeRef::Primitive(PrimitiveType::F64),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: "Calculate quality score for text.".to_string(),
            cfg: None,
            sanitized: false,
            return_sanitized: false,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    }
}

/// The FFI wrapper for a function with `Option<&AHashMap<Cow<'static, str>, Value>>` must:
/// 1. Deserialize into a `HashMap` with `Cow` keys and collect it, so the binding names no `ahash` type
/// 2. Pass `.as_ref()` to the core function (not `.as_deref()`, which fails for HashMap)
#[test]
fn test_optional_ahashmap_cow_key_uses_as_ref_not_as_deref() {
    let api = ahashmap_cow_api();
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("std::collections::HashMap<std::borrow::Cow<'static, str>,"),
        "should deserialize into HashMap<Cow<'static, str>, ...>, got:\n{}",
        if lib.content.len() > 3000 {
            &lib.content[lib.content.len() - 3000..]
        } else {
            &lib.content
        }
    );

    assert!(
        lib.content
            .contains("metadata_rs.map(|m| m.into_iter().collect()).as_ref()"),
        "should pass the collected map with .as_ref() (not .as_deref()), got:\n{}",
        if lib.content.len() > 3000 {
            &lib.content[lib.content.len() - 3000..]
        } else {
            &lib.content
        }
    );
    assert!(
        !lib.content.contains("metadata_rs.as_deref()"),
        "must NOT use .as_deref() on HashMap — HashMap does not impl Deref"
    );
}

/// Regression guard: `Option<Vec<String>>` with `is_ref=true` must still use
/// `.as_deref()` since `Vec<T>: Deref<Target=[T]>`.
#[test]
fn test_optional_vec_still_uses_as_deref() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "process_items".to_string(),
            rust_path: "my_lib::process_items".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "items".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::String)),
                optional: true,
                default: None,
                sanitized: false,
                typed_default: None,
                is_ref: true,
                is_mut: false,
                newtype_wrapper: None,
                original_type: None,
                map_is_ahash: false,
                map_key_is_cow: false,
                vec_inner_is_ref: false,
                map_is_btree: false,
                core_wrapper: crate::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: String::new(),
            cfg: None,
            sanitized: false,
            return_sanitized: false,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("items_rs.as_deref()"),
        "Optional Vec<String> with is_ref=true should still use .as_deref()"
    );
}

/// Regression test for the sample_crate issue tracker.
/// Struct fields typed `Option<Bytes>` / `Option<Vec<u8>>` (e.g. EmailAttachment.data)
/// must emit the same (ptr, out_len: *mut usize) contract as non-optional Bytes fields.
/// Previously the needs_len_out predicate only matched `Bytes && !optional`.
#[test]
fn test_optional_bytes_field_accessor_emits_out_len_and_length_writes() {
    let field = FieldDef {
        version: Default::default(),
        name: "data".to_string(),
        ty: TypeRef::Bytes,
        optional: true,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: None,
        core_wrapper: crate::core::ir::CoreWrapper::None,
        vec_inner_core_wrapper: crate::core::ir::CoreWrapper::None,
        newtype_wrapper: None,
        is_set: false,
        serde_rename: None,
        serde_flatten: false,
        serde_with: None,
        serde_skip_serializing_if: false,
        serde_skip: false,
        sensitive: false,
        original_type: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        core_field_wrapper_modeled: false,
        carried_core_eligible: None,
    };

    let typ = TypeDef {
        name: "EmailAttachment".to_string(),
        rust_path: "my_lib::EmailAttachment".to_string(),
        original_rust_path: String::new(),
        fields: vec![field.clone()],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        is_trait: false,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        doc: String::new(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let code = gen_field_accessor(
        &typ,
        &field,
        "kr",
        "my_lib",
        &ahash::AHashMap::<String, String>::new(),
        &ahash::AHashSet::<String>::new(),
        &ahash::AHashSet::<String>::new(),
        &::std::collections::HashMap::<String, String>::new(),
    )
    .expect("optional bytes accessor");

    assert!(
        code.contains("out_len: *mut usize"),
        "optional Bytes field accessor must declare out_len param (issue #118), got:\n{code}"
    );

    assert!(
        code.contains("*out_len"),
        "optional Bytes field must write length to out_len (Some path writes real len, None writes 0), got:\n{code}"
    );

    assert!(
        code.contains("*out_len = 0"),
        "optional Bytes None arm must write 0 to out_len, got:\n{code}"
    );

    assert!(
        code.contains("!out_len.is_null()"),
        "optional Bytes field must null-check out_len before writing, got:\n{code}"
    );
}

#[test]
fn overridden_named_field_accessor_returns_handle_token() {
    let field = FieldDef {
        name: "child".to_string(),
        ty: TypeRef::Named("Child".to_string()),
        ..FieldDef::default()
    };
    let typ = TypeDef {
        name: "Container".to_string(),
        rust_path: "sample_lib::Container".to_string(),
        fields: vec![field.clone()],
        ..TypeDef::default()
    };
    let fields_c_types = std::collections::HashMap::from([("container.child".to_string(), "Child".to_string())]);
    let clone_names = ahash::AHashSet::from_iter(["Child".to_string()]);

    let code = gen_field_accessor(
        &typ,
        &field,
        "sample",
        "sample_lib",
        &ahash::AHashMap::new(),
        &ahash::AHashSet::new(),
        &clone_names,
        &fields_c_types,
    )
    .expect("cloneable handle accessor");

    assert!(code.contains(") -> AlefHandle"), "{code}");
    assert!(code.contains("catch_ffi_panic(0, ||"), "{code}");
    assert!(!code.contains("std::ptr::null_mut()"), "{code}");
    assert!(code.contains("insert_handle"), "{code}");
    syn::parse_file(&code).expect("handle-token accessor must parse");
}

/// A data-carrying enum (`Verdict`) returned by one function and taken by another,
/// so the fixture exercises both the return-side (`_free`/`_to_json`/`_to_string`) and
/// the parameter-side (`_from_json`, and the enum used directly as a function argument)
/// of the enum FFI surface. `has_serde: true` makes it eligible for the JSON/string
/// companions, matching how a real tagged-union type (e.g. an outcome or content enum)
/// looks once extracted.
fn scalar_handle_enum_api() -> ApiSurface {
    let verdict = EnumDef {
        name: "Verdict".to_string(),
        rust_path: "my_lib::Verdict".to_string(),
        variants: vec![
            EnumVariant {
                name: "Approved".to_string(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Rejected".to_string(),
                fields: vec![visitor_result_string_field("reason")],
                ..EnumVariant::default()
            },
        ],
        has_serde: true,
        is_clone: true,
        ..EnumDef::default()
    };
    ApiSurface {
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        enums: vec![verdict],
        functions: vec![
            FunctionDef {
                name: "evaluate_text".to_string(),
                rust_path: "my_lib::evaluate_text".to_string(),
                params: vec![ParamDef {
                    name: "text".to_string(),
                    ty: TypeRef::String,
                    ..ParamDef::default()
                }],
                return_type: TypeRef::Named("Verdict".to_string()),
                ..FunctionDef::default()
            },
            FunctionDef {
                name: "describe_verdict".to_string(),
                rust_path: "my_lib::describe_verdict".to_string(),
                params: vec![ParamDef {
                    name: "verdict".to_string(),
                    ty: TypeRef::Named("Verdict".to_string()),
                    ..ParamDef::default()
                }],
                return_type: TypeRef::String,
                ..FunctionDef::default()
            },
        ],
        ..ApiSurface::default()
    }
}

/// C ABI regression for the alef-abi provider fix: a data-carrying enum returned by a
/// function must have its `_free`/`_to_json`/`_to_string` companions declared over the
/// *same* scalar `AlefHandle` the producer hands out, never a `TYPE *`/`const TYPE *`
/// struct pointer. Before the fix, `gen_enum_free`/`gen_enum_to_json`/`gen_enum_to_string`
/// unconditionally emitted pointer-shaped signatures for every enum that ever appeared as
/// a return type, which cbindgen renders as an incompatible C type from the scalar
/// `uint64_t` handle the producer function returns — this is the defect that broke the
/// generated Go binding (`cannot use ... as *_Ctype_struct_... value`).
#[test]
fn enum_free_to_json_and_to_string_take_scalar_handle_matching_producer_return() {
    let api = scalar_handle_enum_api();
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("fn my_lib_evaluate_text(") && lib.content.contains(") -> AlefHandle"),
        "producer function must hand out a scalar handle, got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("fn my_lib_verdict_free(handle: AlefHandle)"),
        "enum free must take the same scalar handle the producer returns, got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("fn my_lib_verdict_to_json(handle: AlefHandle) -> *mut c_char"),
        "enum to_json must take a scalar handle, not a struct pointer, got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("fn my_lib_verdict_to_string(handle: AlefHandle) -> *mut c_char"),
        "enum to_string must take a scalar handle, not a struct pointer, got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("*mut my_lib::Verdict") && !lib.content.contains("*const my_lib::Verdict"),
        "no function may reference Verdict by raw pointer once it is a scalar-handle type, got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("remove_handle::<my_lib::Verdict>(handle)"),
        "free must release the same handle-registry slot the producer inserted into, got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("with_handle::<my_lib::Verdict, _>(handle, serde_json::to_string)"),
        "to_json must borrow the enum out of the handle registry, not dereference a pointer, got:\n{}",
        lib.content
    );

    syn::parse_file(&lib.content).expect("scalar-handle enum exports must parse as valid Rust");
}

/// Rustc-consistency regression: the enum's `_from_json` producer and any function that
/// consumes the same enum *as a parameter* must agree on the scalar `AlefHandle` type too.
/// Before the fix, `gen_enum_from_json` returned `*mut Verdict` while every consumer of an
/// FFI-crossing enum parameter already expected `AlefHandle` — a mismatch that, unlike the
/// return-side defect, would have failed to compile even within the single generated crate.
/// `syn::parse_file` proves the whole generated module is still structurally valid Rust
/// after the fix.
#[test]
fn enum_from_json_and_enum_valued_parameter_agree_on_scalar_alef_handle() {
    let api = scalar_handle_enum_api();
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("fn my_lib_verdict_from_json(json: *const c_char) -> AlefHandle"),
        "enum from_json must hand out the same scalar handle type the free function consumes, got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("insert_handle(val)"),
        "from_json must register the deserialized enum in the handle registry, got:\n{}",
        lib.content
    );

    let describe = lib
        .content
        .split("fn my_lib_describe_verdict")
        .nth(1)
        .expect("describe_verdict wrapper must be emitted");
    assert!(
        describe.contains("verdict: AlefHandle"),
        "a function taking the enum by value must take the same scalar handle, not a struct pointer, got:\n{describe}"
    );
    assert!(
        !describe.contains("*const my_lib::Verdict") && !describe.contains("*mut my_lib::Verdict"),
        "must not fall back to a raw pointer parameter for the enum, got:\n{describe}"
    );

    syn::parse_file(&lib.content).expect("scalar-handle enum parameter wiring must parse as valid Rust");
}

/// Consumers run clippy at deny level over the generated crate and cannot patch it — the file is
/// emitted with a DO-NOT-EDIT header and its `Cargo.toml` and `poly.toml` are generated too, so no
/// downstream escape hatch exists. The `_free` templates that originally forced this allow now
/// emit a let-chain instead (asserted by
/// `handle_registry::generated_free_functions_guard_remove_handle_with_a_let_chain`), but the
/// allow stays: it covers the whole emitted crate, not one shape, and alef's CI never runs clippy
/// over that crate to discover the next nested `if`. This test only pins the header, so it
/// deliberately makes no claim about which emitted shape needs it. ~keep
#[test]
fn generated_ffi_crate_allows_collapsible_if_over_the_whole_emitted_crate() {
    let api = sample_api();
    let config = sample_config();

    let files = crate::core::backend::Backend::generate_bindings(&FfiBackend, &api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("clippy::collapsible_if"),
        "generated FFI lib.rs must allow clippy::collapsible_if, otherwise any nested `if` it \
         emits fails a consumer's deny-level clippy run, got header:\n{}",
        lib.content.lines().take(30).collect::<Vec<_>>().join("\n")
    );
}

/// Regression for a `cargo check` warning: a void, infallible free function (e.g.
/// `fn clear()`) was unconditionally routed through the `let result = …;` template even
/// though there is nothing to convert or propagate, leaving `result` bound and unused.
#[test]
fn free_function_void_non_error_return_binds_no_result_variable() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"
"#,
    );
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![FunctionDef {
            name: "clear".to_string(),
            rust_path: "sample_lib::clear".to_string(),
            return_type: TypeRef::Unit,
            error_type: None,
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap();

    // A zero-param, void, infallible free function is exactly the shape that gets inlined into
    // `AssertUnwindSafe(<path>)` rather than wrapped in a closure, so the callee appears as a bare
    // path with no `()`. What this test guards is that the call is still reached at all and that no
    // `result` is bound for it -- both hold in the inlined form. ~keep
    assert!(
        lib.content.contains("std::panic::AssertUnwindSafe(sample_lib::clear))"),
        "expected the call itself to still be emitted, got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("let result = sample_lib::clear()"),
        "a void, infallible free function must not bind an unused `result`, got:\n{}",
        lib.content
    );

    syn::parse_file(&lib.content).expect("void free function body must parse as valid Rust");
}

/// Companion regression: a void but *fallible* free function (`Result<(), E>`) must keep
/// binding `result` — the existing status-code error channel (`error_match_void.jinja`)
/// matches on it to report the error via `set_last_error` and return `-1`.
#[test]
fn free_function_void_error_return_still_binds_result_for_error_channel() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"
"#,
    );
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![FunctionDef {
            name: "install".to_string(),
            rust_path: "sample_lib::install".to_string(),
            return_type: TypeRef::Unit,
            error_type: Some("SampleError".to_string()),
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("let result = sample_lib::install();"),
        "a fallible void free function must still bind `result` to route through the error match, got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("match result {\n        Ok(()) => 0,"),
        "expected the existing void error-match arm (status-code channel) to fire, got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("set_last_error_from(&e, &e.to_string());"),
        "the error must still be reported through the existing last-error channel, got:\n{}",
        lib.content
    );

    syn::parse_file(&lib.content).expect("fallible void free function body must parse as valid Rust");
}

/// Same defect, method-shaped: a void, infallible instance method must not bind an unused
/// `result` either. `can_inline` governs the method path the same way `can_inline_fn` governs
/// the free-function path above.
#[test]
fn instance_method_void_non_error_return_binds_no_result_variable() {
    let mut session = TypeDef {
        name: "Session".into(),
        is_opaque: true,
        ..Default::default()
    };
    session.methods.push(MethodDef {
        name: "reset".into(),
        receiver: Some(ReceiverKind::RefMut),
        cfg: None,
        return_type: TypeRef::Unit,
        error_type: None,
        ..Default::default()
    });
    let api = ApiSurface {
        crate_name: "sample".into(),
        types: vec![session],
        ..Default::default()
    };
    let config = sample_config();

    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("fn my_lib_session_reset("),
        "expected the reset wrapper to be emitted, got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("obj.reset()"),
        "expected the call itself to still be emitted, got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("let result = obj.reset()"),
        "a void, infallible instance method must not bind an unused `result`, got:\n{}",
        lib.content
    );

    syn::parse_file(&lib.content).expect("void instance method body must parse as valid Rust");
}

/// `Optional<Bytes>` must ride the same byte-buffer out-param convention as bare `Bytes`
/// rather than the `*mut c_char` + `_len()` companion convention `Optional<String>` uses:
/// bytes carry no NUL terminator, so a companion has no length to recover. Absence is
/// encoded as a null `*out_ptr` with a zero length, which keeps `-1` the only error signal
/// a C caller has to test and leaves `Some(&[])` — a non-null pointer with a zero length —
/// distinguishable from `None`. ~keep
#[test]
fn optional_bytes_return_uses_bytes_out_params_with_null_ptr_for_none() {
    let api = optional_bytes_api(TypeRef::Optional(Box::new(TypeRef::Bytes)), Some("MyError".to_string()));
    let files = FfiBackend.generate_bindings(&api, &sample_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("out_ptr: *mut *mut u8"),
        "Optional<Bytes> must declare the out_ptr out-param;\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("out_len: *mut usize"),
        "Optional<Bytes> must declare the out_len out-param;\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("out_cap: *mut usize"),
        "Optional<Bytes> must declare the out_cap out-param;\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("fn my_lib_maybe_thumbnail("),
        "Optional<Bytes> function must be emitted under its FFI name;\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("fn my_lib_maybe_thumbnail_len("),
        "Optional<Bytes> must not get a `_len()` companion — bytes have no NUL terminator;\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("fn my_lib_free_bytes("),
        "an Optional<Bytes>-only surface must still emit the free_bytes companion;\n{}",
        lib.content
    );

    assert!(
        lib.content.contains("Ok(Some(val)) => {"),
        "present arm must match `Ok(Some(val))`;\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("unsafe { *out_ptr = ptr; *out_len = len; *out_cap = len; }"),
        "present arm must publish the boxed-slice pointer and its length;\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("Ok(None) => {"),
        "absent arm must match `Ok(None)`;\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("unsafe { *out_ptr = std::ptr::null_mut(); *out_len = 0; *out_cap = 0; }"),
        "absent arm must publish a null pointer with a zero length;\n{}",
        lib.content
    );

    syn::parse_file(&lib.content).expect("Optional<Bytes> wrapper must parse as valid Rust");
}

/// Present-but-empty is the case a length-plus-null scheme most easily conflates with
/// absent. The emitted code must distinguish them structurally: the `Some` arm always runs
/// `Box::into_raw` (non-null even for an empty boxed slice) and never writes a null pointer,
/// so `*out_ptr != NULL && *out_len == 0` can only mean `Some(&[])`. ~keep
#[test]
fn optional_bytes_present_arm_never_writes_null_so_empty_is_not_absent() {
    let api = optional_bytes_api(TypeRef::Optional(Box::new(TypeRef::Bytes)), None);
    let files = FfiBackend.generate_bindings(&api, &sample_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    let some_arm_start = lib.content.find("Some(val) => {").expect("infallible present arm");
    let none_arm_offset = lib.content[some_arm_start..]
        .find("None => {")
        .expect("infallible absent arm must follow the present arm");
    let some_arm = &lib.content[some_arm_start..some_arm_start + none_arm_offset];

    assert!(
        some_arm.contains("let buffer = Vec::<u8>::from(&val[..]).into_boxed_slice();"),
        "present arm must box the bytes so even an empty value yields a non-null pointer;\n{some_arm}"
    );
    assert!(
        some_arm.contains("let ptr = Box::into_raw(buffer).cast::<u8>();"),
        "present arm must take the boxed-slice pointer;\n{some_arm}"
    );
    assert!(
        !some_arm.contains("std::ptr::null_mut()"),
        "present arm must never write a null pointer — that is the `None` encoding;\n{some_arm}"
    );
    assert!(
        lib.content
            .contains("unsafe { *out_ptr = std::ptr::null_mut(); *out_len = 0; *out_cap = 0; }"),
        "absent arm must be the only writer of a null pointer;\n{}",
        lib.content
    );

    syn::parse_file(&lib.content).expect("infallible Optional<Bytes> wrapper must parse as valid Rust");
}

fn optional_bytes_api(return_type: TypeRef, error_type: Option<String>) -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "maybe_thumbnail".to_string(),
            rust_path: "my_lib::maybe_thumbnail".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "page_index".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                optional: false,
                default: None,
                sanitized: false,
                typed_default: None,
                is_ref: false,
                is_mut: false,
                newtype_wrapper: None,
                original_type: None,
                map_is_ahash: false,
                map_key_is_cow: false,
                vec_inner_is_ref: false,
                map_is_btree: false,
                core_wrapper: crate::core::ir::CoreWrapper::None,
            }],
            return_type,
            original_return_type: None,
            is_async: false,
            error_type,
            doc: "Render a page thumbnail when one exists.".to_string(),
            cfg: None,
            sanitized: false,
            return_sanitized: false,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    }
}

/// #1048: a batch function whose first argument is `Vec<T>` (where `T` opts into split-byte
/// transport via `from_json_with_bytes`) used to serialise every element, bytes included, into
/// one JSON payload. It must get the same byte-aware `_owned` companion as a single input, taking
/// one already-constructed `AlefHandle` per element.
#[test]
fn split_byte_batch_input_gets_per_element_owned_companion() {
    let mut api = sample_api();
    let typ = &mut api.types[0];
    typ.has_serde = true;
    typ.fields.push(FieldDef {
        name: "payload".into(),
        ty: TypeRef::Bytes,
        optional: true,
        ..Default::default()
    });
    let bytes = ParamDef {
        name: "bytes".into(),
        ty: TypeRef::Bytes,
        ..Default::default()
    };
    typ.methods.extend([
        MethodDef {
            name: "from_bytes".into(),
            is_static: true,
            params: vec![bytes.clone()],
            return_type: TypeRef::Named(typ.name.clone()),
            ..Default::default()
        },
        MethodDef {
            name: "from_json_with_bytes".into(),
            is_static: true,
            params: vec![
                bytes,
                ParamDef {
                    name: "metadata_json".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                },
            ],
            return_type: TypeRef::Named(typ.name.clone()),
            error_type: Some("Error".into()),
            ..Default::default()
        },
    ]);
    let type_name = typ.name.clone();
    api.functions.push(FunctionDef {
        name: "extract_batch".into(),
        rust_path: "my_lib::extract_batch".into(),
        params: vec![ParamDef {
            name: "inputs".into(),
            ty: TypeRef::Vec(Box::new(TypeRef::Named(type_name.clone()))),
            ..Default::default()
        }],
        return_type: TypeRef::Named(type_name),
        is_async: true,
        ..Default::default()
    });

    let source = FfiBackend
        .generate_bindings(&api, &sample_config())
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .unwrap()
        .content;

    let companion = source
        .split("fn my_lib_extract_batch_owned(")
        .nth(1)
        .unwrap_or_else(|| panic!("missing batch byte-aware companion:\n{source}"));
    assert!(
        companion.contains("inputs: *mut AlefHandle") && companion.contains("inputs_len: usize"),
        "batch companion must take a writable handle slot per element:\n{companion}"
    );
    assert!(
        source.contains("#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn my_lib_extract_batch_owned("),
        "the byte-aware batch companion must be exported so cbindgen declares it in the header:\n{source}"
    );
    assert!(
        source.contains("pub unsafe extern \"C\" fn my_lib_extract_batch("),
        "the existing JSON batch symbol must stay exported and unchanged:\n{source}"
    );
    assert!(
        companion.contains("take_handle::<my_lib::Config>"),
        "batch companion must consume each element handle:\n{companion}"
    );
    assert!(
        companion.contains("if inputs.is_null() && inputs_len != 0")
            && companion.contains("Null batch handle array with non-zero length"),
        "a null array with a non-zero length must be rejected:\n{companion}"
    );
    assert!(
        companion.contains("unsafe { *inputs.add(__alef_i) = 0 }"),
        "each consumed slot must be zeroed so a mid-batch failure cannot double-free:\n{companion}"
    );
    assert!(
        source.contains("set to zero when ownership transfers, even if extraction fails"),
        "the exported doc comment must state the ownership contract:\n{source}"
    );
    assert!(
        !companion.contains("\"inputs\":"),
        "batch companion must not re-serialise the elements into JSON:\n{companion}"
    );
}

/// #1045: a `Vec<Named>` field crosses as one JSON string, so every nested `Bytes` field becomes a
/// decimal array. The element accessor lets a host walk the list and use each element's own
/// zero-JSON `Bytes` accessor instead.
#[test]
fn vec_named_field_gets_indexed_element_accessor() {
    let mut api = sample_api();
    api.types.push(TypeDef {
        name: "Image".into(),
        rust_path: "my_lib::Image".into(),
        is_clone: true,
        has_serde: true,
        fields: vec![FieldDef {
            name: "data".into(),
            ty: TypeRef::Bytes,
            ..Default::default()
        }],
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "Document".into(),
        rust_path: "my_lib::Document".into(),
        is_clone: true,
        has_serde: true,
        fields: vec![FieldDef {
            name: "images".into(),
            ty: TypeRef::Vec(Box::new(TypeRef::Named("Image".into()))),
            ..Default::default()
        }],
        ..Default::default()
    });

    let source = FfiBackend
        .generate_bindings(&api, &sample_config())
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .unwrap()
        .content;

    assert!(
        source.contains("fn my_lib_document_images_get(handle: AlefHandle, index: usize) -> AlefHandle"),
        "Vec<Named> field must expose an indexed element handle accessor:\n{source}"
    );
    assert!(
        source.contains("fn my_lib_image_data(handle: AlefHandle, out_len: *mut usize) -> *mut u8"),
        "the element's Bytes field must keep its zero-JSON accessor:\n{source}"
    );
}
