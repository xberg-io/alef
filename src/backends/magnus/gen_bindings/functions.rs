//! Free function and module-init code generators for the Magnus (Ruby) backend.

mod async_wrappers;
mod module_init;
mod scan_args_defaults;
mod serde_bindings;
mod sync_wrappers;

pub(super) use async_wrappers::{ASYNC_RETURN_IS_FALLIBLE, gen_async_function};
pub(super) use module_init::gen_module_init;
pub(super) use sync_wrappers::{gen_function, gen_magnus_unimplemented_body};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::ResolvedCrateConfig;
    use crate::core::config::new_config::NewAlefConfig;
    use crate::core::ir::{FunctionDef, ParamDef, PrimitiveType, TypeRef};

    fn resolved_one(toml: &str) -> ResolvedCrateConfig {
        let cfg: NewAlefConfig = toml::from_str(toml).unwrap();
        cfg.resolve().unwrap().remove(0)
    }

    fn make_config() -> ResolvedCrateConfig {
        resolved_one(
            r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"
"#,
        )
    }

    fn simple_func(name: &str, error: bool) -> FunctionDef {
        FunctionDef {
            name: name.to_string(),
            rust_path: format!("test_lib::{name}"),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "input".to_string(),
                ty: TypeRef::String,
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
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: if error { Some("Error".to_string()) } else { None },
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
        }
    }

    #[test]
    fn gen_function_emits_fn_name() {
        let func = simple_func("process", false);
        let mapper = crate::backends::magnus::type_map::MagnusMapper;
        let api = crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
            unresolved_modules: Vec::new(),
        };
        let code = gen_function(
            &func,
            &mapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &api,
        );
        assert!(code.contains("fn process("), "must emit function name");
        assert!(code.contains("input: String"), "must include typed param");
    }

    #[test]
    fn gen_function_with_error_wraps_result() {
        let func = simple_func("process", true);
        let mapper = crate::backends::magnus::type_map::MagnusMapper;
        let api = crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
            unresolved_modules: Vec::new(),
        };
        let code = gen_function(
            &func,
            &mapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &api,
        );
        assert!(code.contains("Result<"), "error function must return Result");
    }

    #[test]
    fn gen_sync_function_releases_the_gvl_around_the_core_call() {
        let code = gen_function(
            &simple_func("process", false),
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &crate::core::ir::ApiSurface::default(),
        );
        assert!(
            code.contains("alef_magnus_run_without_gvl(move || test_lib::process(input))"),
            "a sync core call must run detached from the GVL: {code}"
        );
    }

    #[test]
    fn gen_sync_function_with_error_converts_the_error_under_the_gvl() {
        let code = gen_function(
            &simple_func("process", true),
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &crate::core::ir::ApiSurface::default(),
        );
        assert!(
            code.contains("alef_magnus_run_without_gvl(move || test_lib::process(input)).map_err(alef_magnus_err)?"),
            "the magnus error conversion needs the GVL and must stay outside the detached closure: {code}"
        );
    }

    #[test]
    fn gen_zero_arg_sync_function_allows_redundant_closure_on_wrapper_fn() {
        let mut func = simple_func("inventory", false);
        func.params.clear();
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &crate::core::ir::ApiSurface::default(),
        );
        assert!(
            code.starts_with("#[allow(clippy::redundant_closure)]\nfn inventory()"),
            "zero-arg sync wrapper must place #[allow(clippy::redundant_closure)] on the fn itself (no braced tail): {code}"
        );
        assert!(
            code.contains("alef_magnus_run_without_gvl(move || test_lib::inventory())"),
            "zero-arg sync wrapper must keep the closure for extern \"C\" compatibility: {code}"
        );
        assert!(
            !code.contains("{ #[allow(clippy::redundant_closure)]"),
            "must not emit a braced tail expression that triggers unused_braces: {code}"
        );
    }

    #[test]
    fn gen_sync_function_keeps_the_gvl_for_a_borrowed_return() {
        let mut func = simple_func("process", false);
        func.returns_ref = true;
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &crate::core::ir::ApiSurface::default(),
        );
        assert!(
            !code.contains("alef_magnus_run_without_gvl"),
            "a borrow cannot cross the closure boundary, so the call keeps the GVL: {code}"
        );
    }

    #[test]
    fn gen_module_init_emits_magnus_init_attr() {
        let config = make_config();
        let api = crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
            unresolved_modules: Vec::new(),
        };
        let code = gen_module_init(
            "TestLib",
            &api,
            &config,
            &Default::default(),
            &Default::default(),
            &Default::default(),
            &[],
            &Default::default(),
            &[],
        );
        assert!(code.contains("#[magnus::init]"), "must emit #[magnus::init]");
        assert!(code.contains("fn ruby_init(ruby: &Ruby)"), "must emit init fn");
        assert!(code.contains("define_module(\"TestLib\")"), "must define the module");
    }

    fn zero_arg_func(name: &str, cfg: Option<&str>) -> FunctionDef {
        FunctionDef {
            params: vec![],
            cfg: cfg.map(str::to_string),
            ..simple_func(name, false)
        }
    }

    /// Regression for a `#[cfg(feature = "X")]`-gated top-level function reaching a binding
    /// crate that does not declare `X`: the `fn` definition (see `prepend_cfg` in
    /// `gen_bindings::mod`) and its `define_module_function` registration must carry the exact
    /// same gate, or the registration names a function the gate compiled out
    /// (`E0425 cannot find value`). Before the fix, this registration was emitted ungated
    /// regardless of `func.cfg`.
    #[test]
    fn gen_module_init_gates_function_registration_to_match_its_definition() {
        let config = make_config();
        let gated = zero_arg_func("count_tokens", Some(r#"feature = "tokenizer""#));
        let api = crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![gated],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
            unresolved_modules: Vec::new(),
        };
        let code = gen_module_init(
            "TestLib",
            &api,
            &config,
            &Default::default(),
            &Default::default(),
            &Default::default(),
            &[],
            &Default::default(),
            &[],
        );
        assert_eq!(
            code.matches(
                "#[cfg(feature = \"tokenizer\")]\n    module.define_module_function(\"count_tokens\", \
                 function!(count_tokens, 0))?;"
            )
            .count(),
            1,
            "the registration must carry the identical `#[cfg(feature = \"tokenizer\")]` gate as \
             the function definition; got:\n{code}"
        );
    }

    /// An ungated function's registration must stay exactly as it was: no `#[cfg(...)]` line
    /// introduced by the fix above.
    #[test]
    fn gen_module_init_leaves_ungated_function_registration_unchanged() {
        let config = make_config();
        let ungated = zero_arg_func("completion_cost", None);
        let api = crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![ungated],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
            unresolved_modules: Vec::new(),
        };
        let code = gen_module_init(
            "TestLib",
            &api,
            &config,
            &Default::default(),
            &Default::default(),
            &Default::default(),
            &[],
            &Default::default(),
            &[],
        );
        assert!(
            code.contains("module.define_module_function(\"completion_cost\", function!(completion_cost, 0))?;"),
            "must still register the ungated function; got:\n{code}"
        );
        assert!(
            !code.contains("#[cfg("),
            "an ungated function must not gain a cfg gate; got:\n{code}"
        );
    }

    fn bytes_param(name: &str) -> ParamDef {
        ParamDef {
            name: name.to_string(),
            ty: TypeRef::Bytes,
            is_ref: true,
            ..ParamDef::default()
        }
    }

    fn named_ref_param(name: &str, ty: &str) -> ParamDef {
        ParamDef {
            name: name.to_string(),
            ty: TypeRef::Named(ty.to_string()),
            is_ref: true,
            ..ParamDef::default()
        }
    }

    fn optional_named_ref_param(name: &str, ty: &str) -> ParamDef {
        ParamDef {
            name: name.to_string(),
            ty: TypeRef::Named(ty.to_string()),
            optional: true,
            is_ref: true,
            ..ParamDef::default()
        }
    }

    fn default_struct_api() -> crate::core::ir::ApiSurface {
        crate::core::ir::ApiSurface {
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![crate::core::ir::TypeDef {
                name: "Table".to_string(),
                rust_path: "test_lib::Table".to_string(),
                has_default: true,
                ..crate::core::ir::TypeDef::default()
            }],
            ..crate::core::ir::ApiSurface::default()
        }
    }

    /// A `&[u8]` parameter crosses as `magnus::RString`, so the wrapper must copy it into a
    /// `Vec<u8>` before the core call. A `&Named` parameter forces the serde let-binding path,
    /// which used to skip the byte conversion and pass `&pdf: &RString` straight to a function
    /// expecting `&[u8]` (E0308).
    #[test]
    fn bytes_param_in_a_free_function_is_converted_before_the_core_call() {
        let func = FunctionDef {
            name: "append_polygon_annotation".to_string(),
            rust_path: "test_lib::write::append_polygon_annotation".to_string(),
            params: vec![
                bytes_param("pdf"),
                ParamDef {
                    name: "page_index".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::Usize),
                    ..ParamDef::default()
                },
                named_ref_param("annotation", "PolygonAnnotationInput"),
            ],
            return_type: TypeRef::Bytes,
            error_type: Some("Error".to_string()),
            ..FunctionDef::default()
        };
        let api = crate::core::ir::ApiSurface {
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![crate::core::ir::TypeDef {
                name: "PolygonAnnotationInput".to_string(),
                rust_path: "test_lib::write::PolygonAnnotationInput".to_string(),
                ..crate::core::ir::TypeDef::default()
            }],
            ..crate::core::ir::ApiSurface::default()
        };
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &api,
        );
        let conversion = "let pdf = unsafe { pdf.as_slice() }.to_vec();";
        let conversion_at = code.find(conversion).unwrap_or_else(|| {
            panic!("the RString parameter must be copied into a byte buffer before the core call:\n{code}")
        });
        let call_at = code
            .find("append_polygon_annotation(&pdf, page_index, &annotation_core)")
            .unwrap_or_else(|| panic!("expected the core call to borrow the converted buffer:\n{code}"));
        assert!(
            conversion_at < call_at,
            "the conversion must precede the call that borrows it:\n{code}"
        );
        assert!(
            code.contains("pdf: magnus::RString"),
            "the Ruby-facing parameter still decodes as a String:\n{code}"
        );
    }

    /// `Option<&[u8]>` reaches the same serde path; it converts to `Option<Vec<u8>>` and the
    /// shared call-arg builder borrows it with `.as_deref()`.
    #[test]
    fn optional_bytes_param_in_a_free_function_is_converted_before_the_core_call() {
        let func = FunctionDef {
            name: "append".to_string(),
            rust_path: "test_lib::write::append".to_string(),
            params: vec![
                ParamDef {
                    name: "pdf".to_string(),
                    ty: TypeRef::Bytes,
                    is_ref: true,
                    optional: true,
                    ..ParamDef::default()
                },
                named_ref_param("annotation", "PolygonAnnotationInput"),
            ],
            return_type: TypeRef::Unit,
            error_type: Some("Error".to_string()),
            ..FunctionDef::default()
        };
        let api = crate::core::ir::ApiSurface {
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![crate::core::ir::TypeDef {
                name: "PolygonAnnotationInput".to_string(),
                rust_path: "test_lib::write::PolygonAnnotationInput".to_string(),
                ..crate::core::ir::TypeDef::default()
            }],
            ..crate::core::ir::ApiSurface::default()
        };
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &api,
        );
        assert!(
            code.contains("let pdf = pdf.map(|value| unsafe { value.as_slice() }.to_vec());"),
            "an optional byte parameter must map its RString into an owned buffer:\n{code}"
        );
        assert!(
            code.contains("append(pdf.as_deref(), &annotation_core)"),
            "the core call must borrow the converted buffer:\n{code}"
        );
    }

    /// The async wrapper shares the serde let-binding preamble, so it needs the same byte
    /// conversion before the detached core call.
    #[test]
    fn bytes_param_in_an_async_free_function_is_converted_before_the_core_call() {
        let func = FunctionDef {
            name: "append_polygon_annotation".to_string(),
            rust_path: "test_lib::write::append_polygon_annotation".to_string(),
            params: vec![
                bytes_param("pdf"),
                ParamDef {
                    name: "page_index".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::Usize),
                    ..ParamDef::default()
                },
                named_ref_param("annotation", "PolygonAnnotationInput"),
            ],
            return_type: TypeRef::Bytes,
            is_async: true,
            error_type: Some("Error".to_string()),
            ..FunctionDef::default()
        };
        let api = crate::core::ir::ApiSurface {
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![crate::core::ir::TypeDef {
                name: "PolygonAnnotationInput".to_string(),
                rust_path: "test_lib::write::PolygonAnnotationInput".to_string(),
                ..crate::core::ir::TypeDef::default()
            }],
            ..crate::core::ir::ApiSurface::default()
        };
        let code = gen_async_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &api,
        );
        let conversion_at = code
            .find("let pdf = unsafe { pdf.as_slice() }.to_vec();")
            .unwrap_or_else(|| panic!("the RString parameter must be copied into a byte buffer:\n{code}"));
        let call_at = code
            .find("append_polygon_annotation(&pdf, page_index, &annotation_core)")
            .unwrap_or_else(|| panic!("expected the core call to borrow the converted buffer:\n{code}"));
        assert!(
            conversion_at < call_at,
            "the conversion must precede the call that borrows it:\n{code}"
        );
    }

    /// Regression for #1129: a defaulted non-opaque struct makes the signature variadic via
    /// `scan_args`, but `magnus_serde_recoverable` received a `has_error` that omitted the
    /// variadic bit. The wrapper then fell through to the unimplemented stub instead of
    /// deserializing the argument and calling the infallible core function.
    #[test]
    fn variadic_infallible_borrowed_default_struct_delegates_to_core() {
        let func = FunctionDef {
            name: "table_to_markdown".to_string(),
            rust_path: "test_lib::table_to_markdown".to_string(),
            params: vec![named_ref_param("table", "Table")],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &default_struct_api(),
        );
        assert!(
            code.contains("let table_core: test_lib::Table = match table {"),
            "the defaulted borrowed struct must be deserialized into an owned core value:\n{code}"
        );
        assert!(
            code.contains("Ok(alef_magnus_run_without_gvl(move || test_lib::table_to_markdown(&table_core)))"),
            "the wrapper must call the core function with a borrow of the converted value:\n{code}"
        );
        assert!(
            !code.contains("Not implemented"),
            "a recoverable variadic borrowed-struct function must not emit a stub:\n{code}"
        );
    }

    /// An explicit trailing optional parameter also makes the signature variadic; the same
    /// borrowed struct parameter must still route through the serde let-binding path.
    #[test]
    fn variadic_infallible_borrowed_struct_with_optional_param_delegates_to_core() {
        let func = FunctionDef {
            name: "summarize_table".to_string(),
            rust_path: "test_lib::summarize_table".to_string(),
            params: vec![
                named_ref_param("table", "Table"),
                ParamDef {
                    name: "limit".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::U32),
                    optional: true,
                    ..ParamDef::default()
                },
            ],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &default_struct_api(),
        );
        assert!(
            code.contains("let table_core: test_lib::Table ="),
            "the borrowed struct must be converted into an owned core value:\n{code}"
        );
        assert!(
            code.contains("Ok(alef_magnus_run_without_gvl(move || test_lib::summarize_table(&table_core, limit)))"),
            "the wrapper must forward both converted arguments to the core function:\n{code}"
        );
        assert!(
            !code.contains("Not implemented"),
            "a recoverable variadic borrowed-struct function must not emit a stub:\n{code}"
        );
    }

    /// `Option<&Table>` must bind an owned `Option<Table>` and expose `table_core: Option<&Table>`
    /// via `as_ref()`, matching the shared `call_args` contract that passes `table_core` for
    /// optional borrowed Named parameters. Binding `Option<Table>` directly passed `Option<Table>` to
    /// a core function expecting `Option<&Table>` (E0308).
    #[test]
    fn infallible_non_variadic_optional_borrowed_struct_binds_ref() {
        let func = FunctionDef {
            name: "describe_table".to_string(),
            rust_path: "test_lib::describe_table".to_string(),
            params: vec![optional_named_ref_param("table", "Table")],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &default_struct_api(),
        );
        assert!(
            code.contains("let table_owned: Option<test_lib::Table> = match table {"),
            "the optional borrowed struct must be deserialized into an owned Option:\n{code}"
        );
        assert!(
            code.contains("let table_core = table_owned.as_ref();"),
            "the core binding must borrow the owned Option as Option<&Table>:\n{code}"
        );
        assert!(
            !code.contains("let table_core: Option<test_lib::Table>"),
            "the core binding must not keep the owned Option<Table> type:\n{code}"
        );
        assert!(
            code.contains("Ok(alef_magnus_run_without_gvl(move || test_lib::describe_table(table_core)))"),
            "the wrapper must pass the borrowed Option<&Table> binding:\n{code}"
        );
    }

    /// A trailing optional parameter makes the signature variadic; `Option<&Table>` must still
    /// bind `table_core: Option<&Table>` rather than `Option<Table>`.
    #[test]
    fn infallible_variadic_optional_borrowed_struct_with_trailing_optional_binds_ref() {
        let func = FunctionDef {
            name: "summarize_table".to_string(),
            rust_path: "test_lib::summarize_table".to_string(),
            params: vec![
                optional_named_ref_param("table", "Table"),
                ParamDef {
                    name: "limit".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::U32),
                    optional: true,
                    ..ParamDef::default()
                },
            ],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &default_struct_api(),
        );
        assert!(
            code.contains("scan_args"),
            "the trailing optional parameter must keep the variadic scan_args prologue:\n{code}"
        );
        assert!(
            code.contains("let table_owned: Option<test_lib::Table> = match table {"),
            "the optional borrowed struct must be deserialized into an owned Option:\n{code}"
        );
        assert!(
            code.contains("let table_core = table_owned.as_ref();"),
            "the core binding must borrow the owned Option as Option<&Table>:\n{code}"
        );
        assert!(
            !code.contains("let table_core: Option<test_lib::Table>"),
            "the core binding must not keep the owned Option<Table> type:\n{code}"
        );
        assert!(
            code.contains("Ok(alef_magnus_run_without_gvl(move || test_lib::summarize_table(table_core, limit)))"),
            "the wrapper must pass the borrowed Option<&Table> binding and the trailing optional:\n{code}"
        );
    }

    /// A trailing defaulted config struct also makes the signature variadic; the optional
    /// borrowed struct must still bind `table_core: Option<&Table>`.
    #[test]
    fn infallible_variadic_optional_borrowed_struct_with_defaulted_config_binds_ref() {
        let func = FunctionDef {
            name: "summarize_table_with_config".to_string(),
            rust_path: "test_lib::summarize_table_with_config".to_string(),
            params: vec![
                optional_named_ref_param("table", "Table"),
                ParamDef {
                    name: "config".to_string(),
                    ty: TypeRef::Named("Config".to_string()),
                    ..ParamDef::default()
                },
            ],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let api = crate::core::ir::ApiSurface {
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![
                crate::core::ir::TypeDef {
                    name: "Table".to_string(),
                    rust_path: "test_lib::Table".to_string(),
                    ..crate::core::ir::TypeDef::default()
                },
                crate::core::ir::TypeDef {
                    name: "Config".to_string(),
                    rust_path: "test_lib::Config".to_string(),
                    has_default: true,
                    ..crate::core::ir::TypeDef::default()
                },
            ],
            ..crate::core::ir::ApiSurface::default()
        };
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &api,
        );
        assert!(
            code.contains("let table_owned: Option<test_lib::Table> = match table {"),
            "the optional borrowed struct must be deserialized into an owned Option:\n{code}"
        );
        assert!(
            code.contains("let table_core = table_owned.as_ref();"),
            "the core binding must borrow the owned Option as Option<&Table>:\n{code}"
        );
        assert!(
            !code.contains("let table_core: Option<test_lib::Table>"),
            "the core binding must not keep the owned Option<Table> type:\n{code}"
        );
        assert!(
            code.contains(
                "Ok(alef_magnus_run_without_gvl(move || test_lib::summarize_table_with_config(table_core, config_core)))"
            ),
            "the wrapper must pass the borrowed binding and the defaulted config:\n{code}"
        );
    }

    /// Negative control: a variadic function whose sanitized parameter is not recoverable by
    /// serde still falls back to the unimplemented error body.
    #[test]
    fn variadic_non_recoverable_sanitized_param_still_emits_unimplemented_stub() {
        let func = FunctionDef {
            name: "unsupported_operation".to_string(),
            rust_path: "test_lib::unsupported_operation".to_string(),
            params: vec![ParamDef {
                name: "secret".to_string(),
                ty: TypeRef::String,
                optional: true,
                sanitized: true,
                original_type: Some("Secret".to_string()),
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let code = gen_function(
            &func,
            &crate::backends::magnus::type_map::MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &default_struct_api(),
        );
        assert!(
            code.contains("Not implemented: unsupported_operation"),
            "a non-recoverable variadic function must keep the unimplemented error body:\n{code}"
        );
        assert!(
            !code.contains("alef_magnus_run_without_gvl"),
            "a non-recoverable variadic function must not emit a core call:\n{code}"
        );
    }

    #[test]
    fn needs_variadic_arity_detects_optional_params() {
        let required = ParamDef {
            name: "x".to_string(),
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
        };
        let optional = ParamDef {
            optional: true,
            ..required.clone()
        };
        assert!(
            !scan_args_defaults::needs_variadic_arity(std::slice::from_ref(&required)),
            "required-only: no variadic"
        );
        assert!(
            scan_args_defaults::needs_variadic_arity(&[optional]),
            "optional param: needs variadic"
        );
    }
}
