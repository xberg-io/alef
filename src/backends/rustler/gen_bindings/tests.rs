use super::super::RustlerBackend;
use crate::core::backend::Backend;
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::ApiSurface;
use tracing_test::traced_test;

mod async_lock_tests;
mod config_marshalling_fixtures;
mod config_marshalling_tests;
mod determinism;
mod dto_term_decoding_tests;
mod flat_enum_decoding_tests;
mod scheduler;
mod tagged_enum_values;
mod trait_object_items;

fn test_config() -> ResolvedCrateConfig {
    let toml = r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.elixir]
app_name = "my_lib"
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn test_api() -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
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
    }
}

/// The generated lib.rs must be placed in `{name}_nif/src/lib.rs` by default —
/// matching the scaffold's Cargo.toml at `{name}_nif/Cargo.toml`.
///
/// Previously the backend used `{name}_rustler/src/` which caused a 3-way mismatch:
/// scaffold Cargo.toml in `_nif/`, generated lib.rs in `_rustler/`, native.ex `crate:` = `_nif`.
#[test]
fn test_generate_bindings_output_path_is_nif_not_rustler() {
    let config = test_config();
    let api = test_api();
    let backend = RustlerBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    assert_eq!(files.len(), 1, "expected exactly one generated file");
    let lib_rs_path = files[0].path.to_string_lossy();
    assert!(
        lib_rs_path.ends_with("lib.rs"),
        "generated file must be a lib.rs; got: {lib_rs_path}"
    );
    assert!(
        !lib_rs_path.contains("_rustler"),
        "generated lib.rs must not be inside a _rustler/ directory; got: {lib_rs_path}"
    );
}

#[test]
fn generated_elixir_api_does_not_expose_environment_mutation() {
    let config = test_config();
    let api = test_api();
    let backend = RustlerBackend;

    let native_files = backend.generate_bindings(&api, &config).unwrap();
    assert!(native_files.iter().all(|file| !file.content.contains("set_env")));

    let public_files = backend.generate_public_api(&api, &config).unwrap();
    assert!(public_files.iter().all(|file| !file.content.contains("def set_env")));
}

/// The `crate:` field in native.ex must match the `[package] name` in the scaffold's Cargo.toml.
/// Both must be `{app_name}_nif` so rustler_precompiled can locate the shared library.
#[test]
fn test_native_ex_crate_field_matches_nif_crate_name() {
    let config = test_config();
    let api = test_api();
    let backend = RustlerBackend;
    let files = backend.generate_public_api(&api, &config).unwrap();
    let native_ex = files.iter().find(|f| f.path.ends_with("native.ex")).unwrap();
    assert!(
        native_ex.content.contains("crate: \"my_lib_nif\""),
        "native.ex crate: field must match the _nif Cargo.toml package name; content: {}",
        native_ex.content
    );
}

/// When services are present, lib.rs must declare `pub mod service;` so that
/// the `service.rs` module (containing `#[rustler::nif]` functions) is included
/// in the module tree and discovered by the `rustler::init!` macro.
#[test]
fn test_service_module_included_when_services_present() {
    use crate::core::ir::{EntrypointDef, EntrypointKind, MethodDef, ServiceDef, TypeRef};

    let config = test_config();
    let mut api = test_api();

    let service = ServiceDef {
        name: "TestService".to_string(),
        rust_path: "test::TestService".to_string(),
        constructor: MethodDef {
            name: "new".to_string(),
            params: vec![],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            is_static: true,
            error_type: None,
            doc: "Create service".to_string(),
            receiver: None,
            cfg: None,
            sanitized: false,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        },
        configurators: vec![],
        registrations: vec![],
        entrypoints: vec![EntrypointDef {
            method: "run".to_string(),
            kind: EntrypointKind::Run,
            is_async: true,
            params: vec![],
            return_type: TypeRef::Unit,
            error_type: None,
            doc: "Run service".to_string(),
        }],
        doc: "Test service".to_string(),
        cfg: None,
    };

    api.services.push(service);

    let backend = RustlerBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();

    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    assert!(
        lib_rs.content.contains("pub mod service;"),
        "lib.rs must declare 'pub mod service;' when services are present; content:\n{}",
        lib_rs.content
    );
}

/// Conversely, when no services are present, lib.rs should not declare the service module.
#[test]
fn test_service_module_omitted_when_no_services() {
    let config = test_config();
    let api = test_api();
    let backend = RustlerBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();

    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    assert!(
        !lib_rs.content.contains("pub mod service;"),
        "lib.rs must NOT declare 'pub mod service;' when no services are present; content:\n{}",
        lib_rs.content
    );
}

fn tagged_enum_api_surface_page_action() -> crate::core::ir::EnumDef {
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeRef};

    EnumDef {
        serde_deny_unknown_fields: false,
        serde_variant_field_aliases: Default::default(),
        serde_variant_write_only_fields: Default::default(),
        is_non_exhaustive: false,
        is_clone: false,
        name: "PageAction".to_string(),
        rust_path: "demo_crawler::PageAction".to_string(),
        original_rust_path: "demo_crawler::PageAction".to_string(),
        variants: vec![
            EnumVariant {
                name: "Click".to_string(),
                fields: vec![FieldDef {
                    name: "selector".to_string(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                ..Default::default()
            },
            EnumVariant {
                name: "TypeText".to_string(),
                serde_rename: Some("type".to_string()),
                fields: vec![
                    FieldDef {
                        name: "selector".to_string(),
                        ty: TypeRef::String,
                        ..Default::default()
                    },
                    FieldDef {
                        name: "text".to_string(),
                        ty: TypeRef::String,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            EnumVariant {
                name: "Screenshot".to_string(),
                fields: vec![FieldDef {
                    name: "full_page".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::Bool),
                    optional: true,
                    serde_rename: Some("fullPage".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
            EnumVariant {
                name: "Scrape".to_string(),
                fields: vec![],
                is_default: true,
                ..Default::default()
            },
        ],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        has_default: false,
        serde_content: None,
        serde_tag: Some("type".to_string()),
        serde_untagged: false,
        serde_rename_all: Some("camelCase".to_string()),
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
    }
}

fn tagged_enum_api_surface_interact() -> crate::core::ir::FunctionDef {
    use crate::core::ir::{FunctionDef, ParamDef, TypeRef};

    FunctionDef {
        name: "interact_async".to_string(),
        rust_path: "demo_crawler::interact_async".to_string(),
        original_rust_path: "demo_crawler::interact_async".to_string(),
        params: vec![
            ParamDef {
                name: "engine".to_string(),
                ty: TypeRef::Named("CrawlEngine".to_string()),
                ..Default::default()
            },
            ParamDef {
                name: "url".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
            ParamDef {
                name: "actions".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("PageAction".to_string()))),
                ..Default::default()
            },
        ],
        return_type: TypeRef::Unit,
        is_async: true,
        error_type: Some("CrawlError".to_string()),
        ..Default::default()
    }
}

/// Build an `ApiSurface` mirroring the demo_crawler `interact_async(engine, url, Vec<PageAction>)`
/// shape. `PageAction` is a serde-tagged enum with `tag = "type", rename_all = "camelCase"` and
/// has unit, struct, and explicitly-renamed variants. The wrapper must therefore route the
/// `actions` param through a `encode_page_action/1` helper before `Jason.encode!`, and that
/// helper must accept tuple, atom, and map shapes — see the bug recap on the upstream task.
fn tagged_enum_api_surface() -> ApiSurface {
    use crate::core::ir::TypeDef;

    let page_action = tagged_enum_api_surface_page_action();

    let engine_type = TypeDef {
        name: "CrawlEngine".to_string(),
        rust_path: "demo_crawler::CrawlEngine".to_string(),
        is_opaque: true,
        ..Default::default()
    };

    let interact = tagged_enum_api_surface_interact();

    let mut api = test_api();
    api.types.push(engine_type);
    api.enums.push(page_action);
    api.functions.push(interact);
    api
}

/// When a wrapper function takes a `Vec<TaggedEnum>`, the generated Elixir wrapper must
/// route that param through a per-enum `encode_<snake>/1` helper before `Jason.encode!`,
/// and the helper must be emitted exactly once in the module.
#[test]
fn test_tagged_enum_param_invokes_encoder_in_nif_call() {
    let config = test_config();
    let api = tagged_enum_api_surface();
    let backend = RustlerBackend;
    let files = backend.generate_public_api(&api, &config).unwrap();
    let wrapper = files
        .iter()
        .find(|f| f.path.ends_with("my_lib.ex"))
        .expect("expected my_lib.ex wrapper to be generated");
    let body = &wrapper.content;

    assert!(
        body.contains("Jason.encode!(Enum.map(actions, &encode_page_action/1))"),
        "interact_async must JSON-encode actions through the encode_page_action helper; got:\n{body}"
    );
    assert!(
        !body.contains("Jason.encode!(actions)"),
        "interact_async must NOT call Jason.encode!(actions) directly — Jason cannot encode tuples; got:\n{body}"
    );
}

#[test]
fn test_default_typed_named_param_is_passed_through_in_public_wrapper() {
    use crate::core::ir::{FunctionDef, ParamDef, TypeDef, TypeRef};

    let config = test_config();
    let mut api = test_api();
    api.types.push(TypeDef {
        name: "ExtractInput".to_string(),
        rust_path: "my_lib::ExtractInput".to_string(),
        original_rust_path: "my_lib::ExtractInput".to_string(),
        has_default: true,
        has_serde: true,
        ..Default::default()
    });
    api.functions.push(FunctionDef {
        name: "extract".to_string(),
        rust_path: "my_lib::extract".to_string(),
        original_rust_path: "my_lib::extract".to_string(),
        params: vec![ParamDef {
            name: "input".to_string(),
            ty: TypeRef::Named("ExtractInput".to_string()),
            ..Default::default()
        }],
        return_type: TypeRef::Unit,
        original_return_type: None,
        is_async: false,
        error_type: Some("MyError".to_string()),
        doc: "Extract a document.".to_string(),
        cfg: None,
        sanitized: false,
        return_sanitized: false,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    });

    let backend = RustlerBackend;
    let files = backend.generate_public_api(&api, &config).unwrap();
    let wrapper = files
        .iter()
        .find(|f| f.path.ends_with("my_lib.ex"))
        .expect("expected my_lib.ex wrapper");
    let body = &wrapper.content;

    assert!(
        body.contains("MyLib.Native.extract(input)"),
        "a default-typed Named param must be handed to the NIF as a native term so `bytes` \
         fields stay binaries; body:\n{body}"
    );
    assert!(
        !body.contains("Jason.encode!(input)"),
        "a default-typed Named param must not be JSON-encoded; body:\n{body}"
    );
}

#[test]
fn struct_jason_encoder_normalizes_only_binary_byte_fields() {
    use crate::core::ir::{FieldDef, TypeDef, TypeRef};

    let mut api = test_api();
    api.types.push(TypeDef {
        name: "ExtractInput".to_string(),
        rust_path: "my_lib::ExtractInput".to_string(),
        original_rust_path: "my_lib::ExtractInput".to_string(),
        has_default: true,
        has_serde: true,
        fields: [
            ("rawData", TypeRef::Bytes),
            ("optionalData", TypeRef::Optional(Box::new(TypeRef::Bytes))),
            ("title", TypeRef::String),
        ]
        .into_iter()
        .map(|(name, ty)| FieldDef {
            name: name.to_string(),
            ty,
            ..Default::default()
        })
        .collect(),
        ..Default::default()
    });

    let files = RustlerBackend.generate_public_api(&api, &test_config()).unwrap();
    let module = files
        .iter()
        .find(|file| file.path.ends_with("extract_input.ex"))
        .unwrap();
    let expected = r#"      |> Map.from_struct()
      |> Enum.reject(fn {k, v} -> k in [:optional_data, :title] and v == :"$alef_default" end)
      |> Enum.map(fn
        {key, bytes} when key in [:raw_data, :optional_data] and is_binary(bytes) ->
          {key, :binary.bin_to_list(bytes)}

        field -> field
      end)
      |> Enum.into(%{})
      |> Jason.Encoder.encode(opts)"#;
    assert!(
        module.content.contains(expected),
        "unexpected struct module:\n{}",
        module.content
    );
}

fn push_struct_return_types(api: &mut ApiSurface) {
    use crate::core::ir::{FieldDef, TypeDef, TypeRef};

    let field = || FieldDef {
        name: "title".to_string(),
        ty: TypeRef::String,
        ..Default::default()
    };
    // (name, has_default, fields, binding_excluded)
    for (name, has_default, with_field, binding_excluded) in [
        ("Book", true, true, false),
        ("Shelf", false, true, false),
        ("Empty", true, false, false),
        ("Hidden", true, true, true),
    ] {
        api.types.push(TypeDef {
            name: name.to_string(),
            rust_path: format!("my_lib::{name}"),
            original_rust_path: format!("my_lib::{name}"),
            has_default,
            has_serde: true,
            fields: if with_field { vec![field()] } else { vec![] },
            binding_excluded,
            ..Default::default()
        });
    }
}

fn push_struct_return_functions(api: &mut ApiSurface) {
    use crate::core::ir::{FunctionDef, ParamDef, TypeRef};

    let named = |n: &str| TypeRef::Named(n.to_string());
    let optional_author = || ParamDef {
        name: "author".to_string(),
        ty: TypeRef::Optional(Box::new(TypeRef::String)),
        optional: true,
        ..Default::default()
    };
    let returns = [
        ("get_book", named("Book"), None, vec![]),
        ("get_shelf", named("Shelf"), None, vec![]),
        ("find_book", TypeRef::Optional(Box::new(named("Book"))), None, vec![]),
        (
            "list_books",
            TypeRef::Vec(Box::new(named("Book"))),
            None,
            vec![optional_author()],
        ),
        (
            "all_books",
            TypeRef::Vec(Box::new(named("Book"))),
            Some("MyError".to_string()),
            vec![optional_author()],
        ),
        ("get_empty", named("Empty"), None, vec![]),
        ("get_hidden", named("Hidden"), None, vec![]),
        ("list_hidden", TypeRef::Vec(Box::new(named("Hidden"))), None, vec![]),
    ];
    for (name, return_type, error_type, params) in returns {
        api.functions.push(FunctionDef {
            name: name.to_string(),
            rust_path: format!("my_lib::{name}"),
            original_rust_path: format!("my_lib::{name}"),
            params,
            return_type,
            error_type,
            doc: "Return books.".to_string(),
            ..Default::default()
        });
    }
}

fn push_struct_return_error(api: &mut ApiSurface) {
    use crate::core::ir::TypeRef;

    let named = |n: &str| TypeRef::Named(n.to_string());
    api.errors.push(crate::core::ir::ErrorDef {
        exception_base: None,
        name: "MyError".to_string(),
        rust_path: "my_lib::MyError".to_string(),
        original_rust_path: "my_lib::MyError".to_string(),
        variants: vec![],
        doc: String::new(),
        methods: vec![crate::core::ir::MethodDef {
            name: "detail".to_string(),
            return_type: named("Book"),
            ..Default::default()
        }],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    });
}

#[test]
fn struct_returns_are_specced_with_the_struct_module_type() {
    let config = test_config();
    let mut api = test_api();
    push_struct_return_types(&mut api);
    push_struct_return_functions(&mut api);
    push_struct_return_error(&mut api);

    let files = RustlerBackend.generate_public_api(&api, &config).unwrap();
    let body = &files
        .iter()
        .find(|f| f.path.ends_with("my_lib.ex"))
        .expect("expected my_lib.ex wrapper")
        .content;

    for expected in [
        "@spec get_book() :: MyLib.Book.t()",
        "@spec myerror_detail(String.t()) :: MyLib.Book.t()",
        "@spec get_shelf() :: MyLib.Shelf.t()",
        "@spec find_book() :: MyLib.Book.t() | nil",
        "@spec list_books(String.t() | nil) :: [MyLib.Book.t()]",
        "@spec all_books(String.t() | nil) ::\n          {:ok, [MyLib.Book.t()]} | {:error, String.t() | Exception.t()}",
        // A struct with no generated module has no `t()` to name.
        "@spec get_empty() :: map()",
        "@spec get_hidden() :: map()",
        "@spec list_hidden() :: [map()]",
    ] {
        assert!(body.contains(expected), "missing `{expected}`; body:\n{body}");
    }
}

#[test]
fn opaque_methods_should_json_encode_default_typed_named_params() {
    config_marshalling_tests::assert_opaque_methods_json_encode_named_params();
}

#[test]
fn public_sync_wrappers_should_unwrap_deserialization_results_and_preserve_success_values() {
    config_marshalling_tests::assert_public_sync_wrapper_contracts();
}

#[test]
fn returns_self_wrappers_should_preserve_async_and_explicit_error_result_shapes() {
    config_marshalling_tests::assert_returns_self_result_shapes();
}

#[test]
fn json_deserialization_should_be_fallible_only_when_the_generated_body_parses_json() {
    config_marshalling_tests::assert_json_deserialization_contracts();
}

/// The encoder helper must define dedicated clauses for each variant shape:
///   * unit variant accepts bare atom AND tuple form,
///   * struct variant accepts tuple form and emits the correct discriminator wire name,
///   * explicit `serde(rename = "...")` on a variant overrides `rename_all`,
///   * explicit `serde(rename = "...")` on a field is honored,
///   * a catch-all clause raises ArgumentError for unknown inputs.
#[test]
fn test_tagged_enum_encoder_emits_per_variant_clauses() {
    let config = test_config();
    let api = tagged_enum_api_surface();
    let backend = RustlerBackend;
    let files = backend.generate_public_api(&api, &config).unwrap();
    let wrapper = files.iter().find(|f| f.path.ends_with("my_lib.ex")).unwrap();
    let body = &wrapper.content;

    assert!(
        body.contains("defp encode_page_action(:scrape), do: %{\"type\" => \"scrape\"}"),
        "missing unit variant atom clause; body:\n{body}"
    );
    assert!(
        body.contains("defp encode_page_action({:scrape, _}), do: %{\"type\" => \"scrape\"}"),
        "missing unit variant tuple clause; body:\n{body}"
    );
    assert!(
        body.contains("defp encode_page_action({:click, %{} = data}) do"),
        "missing click struct-variant clause; body:\n{body}"
    );
    assert!(
        body.contains("|> Map.put(\"type\", \"click\")"),
        "click clause must put discriminator with wire-cased value; body:\n{body}"
    );
    assert!(
        body.contains("|> Map.put(\"type\", \"type\")"),
        "TypeText variant must use serde(rename = \"type\") as wire name; body:\n{body}"
    );
    assert!(
        body.contains(":full_page -> \"fullPage\""),
        "Screenshot.full_page must be wire-renamed to fullPage; body:\n{body}"
    );
    assert!(
        body.contains("defp encode_page_action(%{} = m), do: m"),
        "encoder must passthrough wire-shaped maps; body:\n{body}"
    );
    assert!(
        body.contains("raise(ArgumentError"),
        "encoder must raise ArgumentError for unrecognized inputs; body:\n{body}"
    );

    let occurrences = body.matches("defp encode_page_action(:scrape),").count();
    assert_eq!(
        occurrences, 1,
        "encode_page_action must be emitted exactly once; got {occurrences} occurrences; body:\n{body}"
    );
}

/// Bug 2: Multi-clause defp functions must have blank lines between clauses.
/// When `mix format --check-formatted` runs on generated elixir code, it requires
/// blank lines between consecutive function clauses in multi-clause definitions.
/// This test ensures the encoder emits proper formatting that passes mix format.
#[test]
fn test_tagged_enum_encoder_blank_lines_between_clauses() {
    let config = test_config();
    let api = tagged_enum_api_surface();
    let backend = RustlerBackend;
    let files = backend.generate_public_api(&api, &config).unwrap();
    let wrapper = files.iter().find(|f| f.path.ends_with("my_lib.ex")).unwrap();
    let body = &wrapper.content;

    let encoder_start = body.find("defp encode_page_action").expect("encoder must exist");
    let encoder_end = body[encoder_start..].rfind("end\n").expect("encoder must have an end");
    let encoder_section = &body[encoder_start..encoder_start + encoder_end + 4];

    let clause_count = encoder_section.matches("  defp encode_page_action").count();
    assert!(
        clause_count >= 2,
        "test requires at least 2 defp clauses; got {}",
        clause_count
    );

    let has_unit_spacing = encoder_section.contains(":scrape), do: %{\"type\" => \"scrape\"}\n\n  defp");
    assert!(
        has_unit_spacing,
        "unit variant clauses must have a blank line between them; got:\n{}",
        encoder_section
    );

    let has_struct_spacing = encoder_section.contains("end\n\n  defp");
    assert!(
        has_struct_spacing,
        "struct variant clauses must have a blank line between them; got:\n{}",
        encoder_section
    );
}

/// Bug 1: NIF [features] section respects nif_features config parameter.
/// When `[crates.elixir] nif_features = []` is set in alef.toml, the generated
/// Cargo.toml must use an empty [features] default instead of forwarding missing core features.
#[test]
fn test_elixir_config_parses_nif_features() {
    let toml_empty = r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.elixir]
app_name = "my_lib"
nif_features = []
"#;
    let cfg_empty: NewAlefConfig = toml::from_str(toml_empty).expect("config must parse");
    let config_empty = cfg_empty.resolve().expect("config must resolve").remove(0);

    assert!(
        config_empty
            .elixir
            .as_ref()
            .and_then(|e| e.nif_features.as_ref())
            .map(|f| f.is_empty())
            .unwrap_or(false),
        "nif_features = [] should be parsed as empty list; got: {:?}",
        config_empty.elixir.as_ref().and_then(|e| e.nif_features.as_ref())
    );

    let toml_default = r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.elixir]
app_name = "my_lib"
"#;
    let cfg_default: NewAlefConfig = toml::from_str(toml_default).expect("config must parse");
    let config_default = cfg_default.resolve().expect("config must resolve").remove(0);

    assert!(
        config_default
            .elixir
            .as_ref()
            .and_then(|e| e.nif_features.as_ref())
            .is_none(),
        "unset nif_features should be None; got: {:?}",
        config_default.elixir.as_ref().and_then(|e| e.nif_features.as_ref())
    );

    let toml_custom = r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.elixir]
app_name = "my_lib"
nif_features = ["foo", "bar"]
"#;
    let cfg_custom: NewAlefConfig = toml::from_str(toml_custom).expect("config must parse");
    let config_custom = cfg_custom.resolve().expect("config must resolve").remove(0);

    let nif_features = config_custom
        .elixir
        .as_ref()
        .and_then(|e| e.nif_features.as_ref())
        .expect("should parse custom features");
    assert_eq!(nif_features.len(), 2, "should have 2 custom features");
    assert!(nif_features.contains(&"foo".to_string()), "should contain foo");
    assert!(nif_features.contains(&"bar".to_string()), "should contain bar");
}

/// End-to-end reproduction of the silent-NIF failure, Elixir side: `#[rustler::nif]`
/// auto-registers, so there is no separate registration statement to desync from a `#[cfg]`-gated
/// definition (unlike Ruby) -- but that also means an undeclared feature never fails the build.
/// The NIF just silently does not exist while `packages/elixir/native/{nif}/Cargo.toml` (stale,
/// as it legitimately goes once a core crate gains a cfg-gated item after the last scaffold run)
/// never declares the feature. `alef build` must surface that with a warning.
#[traced_test]
#[test]
fn generate_bindings_warns_when_the_scaffolded_manifest_is_missing_a_referenced_feature() {
    let backend = RustlerBackend;
    let mut config = test_config();
    let workspace = tempfile::tempdir().expect("tempdir");
    config.workspace_root = Some(workspace.path().to_path_buf());

    // Same formula `RustlerBackend::generate_bindings` itself reads the manifest back from, so
    // this test does not depend on guessing the scaffold's directory layout.
    let manifest_path = workspace
        .path()
        .join(crate::scaffold::elixir_native_crate_dir(&config))
        .join("Cargo.toml");
    std::fs::create_dir_all(manifest_path.parent().expect("manifest has a parent dir"))
        .expect("create native crate dir");
    std::fs::write(
        &manifest_path,
        "[package]\nname = \"my_lib_nif\"\n\n[features]\ndefault = []\n",
    )
    .expect("write stale manifest");

    let mut api = test_api();
    api.functions.push(crate::core::ir::FunctionDef {
        name: "count_tokens".to_string(),
        rust_path: "my_lib::count_tokens".to_string(),
        cfg: Some(r#"feature = "tokenizer""#.to_string()),
        ..Default::default()
    });

    let _ = backend.generate_bindings(&api, &config).unwrap();

    assert!(
        logs_contain("does not enable by default"),
        "a stale scaffolded manifest missing a referenced feature must warn during `alef build`"
    );
}

/// The same manifest, but declaring `tokenizer` -- the normal, up-to-date case -- must stay
/// silent.
#[traced_test]
#[test]
fn generate_bindings_stays_silent_when_the_scaffolded_manifest_declares_the_feature() {
    let backend = RustlerBackend;
    let mut config = test_config();
    let workspace = tempfile::tempdir().expect("tempdir");
    config.workspace_root = Some(workspace.path().to_path_buf());

    let manifest_path = workspace
        .path()
        .join(crate::scaffold::elixir_native_crate_dir(&config))
        .join("Cargo.toml");
    std::fs::create_dir_all(manifest_path.parent().expect("manifest has a parent dir"))
        .expect("create native crate dir");
    std::fs::write(
        &manifest_path,
        "[package]\nname = \"my_lib_nif\"\n\n[features]\ndefault = [\"tokenizer\"]\ntokenizer = [\"my-lib/tokenizer\"]\n",
    )
    .expect("write up-to-date manifest");

    let mut api = test_api();
    api.functions.push(crate::core::ir::FunctionDef {
        name: "count_tokens".to_string(),
        rust_path: "my_lib::count_tokens".to_string(),
        cfg: Some(r#"feature = "tokenizer""#.to_string()),
        ..Default::default()
    });

    let _ = backend.generate_bindings(&api, &config).unwrap();

    assert!(
        !logs_contain("does not enable by default"),
        "an up-to-date manifest must not warn"
    );
}

#[test]
fn deprecated_function_carries_elixir_attribute_and_full_doc_note() {
    use crate::core::ir::{DeprecationInfo, FunctionDef, ParamDef, TypeRef, VersionAnnotation};

    let mut api = test_api();
    api.functions.push(FunctionDef {
        name: "old_api".to_string(),
        rust_path: "my_lib::old_api".to_string(),
        params: vec![ParamDef {
            name: "input".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        doc: "Do the old thing.\n\nUse the new API instead.".to_string(),
        version: VersionAnnotation {
            deprecated: Some(DeprecationInfo {
                since: Some("1.2.0".to_string()),
                note: Some("use new_api".to_string()),
            }),
            ..Default::default()
        },
        ..Default::default()
    });

    let files = RustlerBackend.generate_public_api(&api, &test_config()).unwrap();
    let content = files
        .iter()
        .map(|file| file.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        content.contains("@deprecated \"Deprecated since 1.2.0: use new_api\""),
        "missing @deprecated attribute:\n{content}"
    );
    assert!(
        content.contains("Deprecated: Deprecated since 1.2.0: use new_api"),
        "@doc must carry the deprecation note, not only the summary:\n{content}"
    );
}

#[test]
fn deprecated_opaque_method_escapes_the_attribute_in_its_template() {
    use crate::core::ir::{DeprecationInfo, MethodDef, ReceiverKind, TypeDef, TypeRef, VersionAnnotation};

    let mut api = test_api();
    api.types.push(TypeDef {
        name: "Engine".to_string(),
        rust_path: "my_lib::Engine".to_string(),
        is_opaque: true,
        doc: "An engine.".to_string(),
        methods: vec![MethodDef {
            name: "run".to_string(),
            return_type: TypeRef::String,
            receiver: Some(ReceiverKind::Ref),
            doc: "Run the engine.".to_string(),
            version: VersionAnnotation {
                deprecated: Some(DeprecationInfo {
                    since: None,
                    note: Some(r"use #{1 + 1} and \".to_string()),
                }),
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    });

    let files = RustlerBackend.generate_public_api(&api, &test_config()).unwrap();
    let content = files
        .iter()
        .map(|file| file.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        content.contains(r#"@deprecated "use \#{1 + 1} and \\""#),
        "opaque-method template must write the escaped attribute, not the raw note:\n{content}"
    );
}

#[test]
fn non_deprecated_function_gets_no_elixir_deprecation_marker() {
    use crate::core::ir::{FunctionDef, ParamDef, TypeRef};

    let mut api = test_api();
    api.functions.push(FunctionDef {
        name: "current_api".to_string(),
        rust_path: "my_lib::current_api".to_string(),
        params: vec![ParamDef {
            name: "input".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        doc: "Do the current thing.".to_string(),
        ..Default::default()
    });

    let files = RustlerBackend.generate_public_api(&api, &test_config()).unwrap();
    let content = files
        .iter()
        .map(|file| file.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(!content.contains("@deprecated"), "unexpected attribute:\n{content}");
    assert!(
        !content.contains("Deprecated:"),
        "unexpected deprecation note:\n{content}"
    );
}

#[test]
fn trait_send_never_runs_inline_off_a_tokio_runtime() {
    let rendered =
        crate::backends::rustler::template_env::render("trait_reply_helpers.rs.jinja", crate::alef_context! {});
    let send_fn = rendered
        .split("fn alef_trait_send")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("alef_trait_send is emitted");
    assert!(
        send_fn.contains("alef_nif_runtime().map(|runtime| runtime.spawn_blocking(send))"),
        "off-runtime sends must hop to the NIF runtime's blocking pool:\n{send_fn}"
    );
    assert!(
        !send_fn.lines().any(|l| l.trim() == "send();"),
        "OwnedEnv::send_and_clear panics on a BEAM-managed thread, so send must not run inline:\n{send_fn}"
    );
}

/// `rustler::init!` must name the module the generated `.ex` files declare, also without a
/// `[crates.elixir]` section.
#[test]
fn nif_init_module_defaults_to_the_elixir_app_module() {
    let toml = r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let files = RustlerBackend
        .generate_bindings(&test_api(), &config)
        .expect("generate bindings");

    assert!(
        files[0].content.contains("\"Elixir.MyLib.Native\""),
        "{}",
        files[0].content
    );
}
