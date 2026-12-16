//! The Rust reference page documents the Rust crate itself, so it must show canonical Rust --
//! borrows, `&mut`, and the real source type names -- rather than the binding-normalized shape
//! every other language page is built from.

use super::*;
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, MethodDef, ParamDef, ReceiverKind};

fn borrowed_param(name: &str, type_name: &str) -> ParamDef {
    ParamDef {
        is_ref: true,
        ..make_param(name, TypeRef::Named(type_name.to_string()), false)
    }
}

fn mutably_borrowed_param(name: &str, type_name: &str) -> ParamDef {
    ParamDef {
        is_ref: true,
        is_mut: true,
        ..make_param(name, TypeRef::Named(type_name.to_string()), false)
    }
}

fn rust_and_python_pages(api: &ApiSurface) -> (String, String) {
    let config = config_from_toml(
        r#"
[workspace]
languages = ["python", "rust"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]
"#,
    );
    let files = generate_docs(api, &config, &[Language::Python, Language::Rust], "out").unwrap();
    (
        doc_content(&files, "api-rust").to_string(),
        doc_content(&files, "api-python").to_string(),
    )
}

fn api_with_borrowed_function() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");
    api.types = vec![empty_type("TextOptions")];
    api.functions = vec![make_function(
        "convert",
        vec![
            make_param("input", TypeRef::String, false),
            borrowed_param("options", "TextOptions"),
        ],
        TypeRef::String,
        false,
        None,
    )];
    api
}

#[test]
fn rust_reference_renders_a_borrowed_function_param_as_a_reference() {
    let (rust, _) = rust_and_python_pages(&api_with_borrowed_function());
    assert!(
        rust.contains("options: &TextOptions"),
        "rust reference must borrow the param the source borrows; got:\n{rust}"
    );
    assert!(
        !rust.contains("options: TextOptions"),
        "rust reference must not document the by-value binding shape; got:\n{rust}"
    );
}

#[test]
fn binding_reference_still_normalizes_a_borrowed_function_param() {
    let (_, python) = rust_and_python_pages(&api_with_borrowed_function());
    assert!(
        python.contains("options: TextOptions"),
        "the python page binds by value and must keep doing so; got:\n{python}"
    );
    assert!(
        !python.contains('&'),
        "no borrow marker may leak into a binding page; got:\n{python}"
    );
}

#[test]
fn binding_reference_sanitizes_a_visible_param_whose_rust_type_is_excluded() {
    let mut api = make_minimal_api("1.0.0");
    api.enums = vec![EnumDef {
        name: "RustOnlyPolicy".to_string(),
        rust_path: "mylib::RustOnlyPolicy".to_string(),
        binding_excluded: true,
        ..Default::default()
    }];
    api.functions = vec![make_function(
        "describe",
        vec![make_param(
            "policy",
            TypeRef::Named("RustOnlyPolicy".to_string()),
            false,
        )],
        TypeRef::Unit,
        false,
        None,
    )];

    let (_, python) = rust_and_python_pages(&api);
    assert!(
        python.contains("def describe(policy: str) -> None"),
        "binding docs must match the sanitized binding signature: {python}"
    );
    assert!(!python.contains("RustOnlyPolicy"), "Rust-only type leaked: {python}");
}

fn api_with_mutating_trait_method() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");
    let mut processor = empty_type("DocumentProcessor");
    processor.is_trait = true;
    let mut process = MethodDef {
        receiver: Some(ReceiverKind::Ref),
        ..make_method(
            "process",
            vec![
                mutably_borrowed_param("document", "Document"),
                borrowed_param("options", "TextOptions"),
            ],
            TypeRef::Unit,
            false,
            false,
            None,
        )
    };
    process.doc = "Rewrites `document` in place.".to_string();
    processor.methods = vec![process];
    api.types = vec![empty_type("Document"), empty_type("TextOptions"), processor];
    api
}

#[test]
fn rust_reference_renders_a_mutably_borrowed_trait_method_param() {
    let (rust, _) = rust_and_python_pages(&api_with_mutating_trait_method());
    assert!(
        rust.contains("document: &mut Document"),
        "an in-place trait method must document its `&mut` param; got:\n{rust}"
    );
    assert!(
        rust.contains("options: &TextOptions"),
        "a shared-borrow trait method param must stay borrowed; got:\n{rust}"
    );
    assert!(
        !rust.contains("document: Document"),
        "the owned binding shape contradicts the in-place prose; got:\n{rust}"
    );
}

#[test]
fn rust_reference_example_passes_borrowed_params_borrowed() {
    let (rust, _) = rust_and_python_pages(&api_with_mutating_trait_method());
    assert!(
        rust.contains("instance.process(&mut todo!(), &todo!());"),
        "the example must compile against the signature printed above it; got:\n{rust}"
    );

    let (rust, python) = rust_and_python_pages(&api_with_borrowed_function());
    assert!(
        rust.contains(r#"convert("value", &todo!())"#),
        "a free function's example must borrow what its signature borrows; got:\n{rust}"
    );
    assert!(
        python.contains(r#"convert("value", TextOptions())"#),
        "the python example must keep passing by value; got:\n{python}"
    );
}

#[test]
fn rust_reference_renders_a_mutable_self_receiver() {
    let mut api = make_minimal_api("1.0.0");
    let mut session = empty_type("Session");
    session.is_opaque = true;
    session.methods = vec![
        MethodDef {
            receiver: Some(ReceiverKind::RefMut),
            ..make_method("reset", vec![], TypeRef::Unit, false, false, None)
        },
        MethodDef {
            receiver: Some(ReceiverKind::Owned),
            ..make_method("finish", vec![], TypeRef::String, false, false, None)
        },
    ];
    api.types = vec![session];

    let (rust, _) = rust_and_python_pages(&api);
    assert!(
        rust.contains("pub fn reset(&mut self)"),
        "a `&mut self` method must not be documented as `&self`; got:\n{rust}"
    );
    assert!(
        rust.contains("pub fn finish(self) -> String"),
        "a by-value receiver must not be documented as `&self`; got:\n{rust}"
    );
}

fn api_with_rust_only_field() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");
    let mut config_type = empty_type("TextOptions");
    let mut visible = make_field("width", TypeRef::Primitive(PrimitiveType::U32), false, None);
    visible.doc = "Wrap width.".to_string();
    // `PoolSettings` is not part of the binding surface, so the extract pipeline's
    // `sanitize_unknown_types` pass rewrites the field's leaf type to `String`. ~keep
    let mut rust_only = make_field("pool", TypeRef::String, true, None);
    rust_only.doc = "Rust-only pool settings.".to_string();
    rust_only.sanitized = true;
    rust_only.original_type = Some("PoolSettings".to_string());
    rust_only.binding_excluded = true;
    rust_only.binding_exclusion_reason = Some("alef(skip)".to_string());
    config_type.fields = vec![visible, rust_only];
    api.types = vec![config_type];
    api
}

#[test]
fn rust_reference_renders_a_rust_only_field_with_its_source_type() {
    let (rust, _) = rust_and_python_pages(&api_with_rust_only_field());
    assert!(
        rust.contains("Option<PoolSettings>"),
        "a sanitized-away field type must be restored on the rust page; got:\n{rust}"
    );
    assert!(
        !rust.contains("Option<String>"),
        "the sanitized placeholder type must not reach the rust page; got:\n{rust}"
    );
}

#[test]
fn binding_reference_still_omits_a_rust_only_field() {
    let (_, python) = rust_and_python_pages(&api_with_rust_only_field());
    assert!(python.contains("width"), "the bound field must stay; got:\n{python}");
    assert!(
        !python.contains("pool"),
        "an `alef(skip)` field must never reach a binding page; got:\n{python}"
    );
}

fn api_with_rust_only_enum_param() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");
    api.enums = vec![
        rust_only_enum(
            "CaptionAltTextPolicy",
            "mylib::CaptionAltTextPolicy",
            true,
            &[("Preserve", true), ("Replace", false)],
        ),
        rust_only_enum(
            "FallbackPolicy",
            "mylib::FallbackPolicy",
            false,
            &[("First", false), ("Second", false)],
        ),
        EnumDef {
            name: "FieldOnlyPolicy".to_string(),
            rust_path: "mylib::FieldOnlyPolicy".to_string(),
            has_default: true,
            binding_excluded: true,
            variants: vec![EnumVariant {
                name: "Data".to_string(),
                is_default: true,
                fields: vec![FieldDef::default()],
                ..EnumVariant::default()
            }],
            ..EnumDef::default()
        },
        rust_only_enum(
            "QualifiedPolicy",
            "mylib::one::QualifiedPolicy",
            false,
            &[("One", true)],
        ),
        rust_only_enum(
            "QualifiedPolicy",
            "mylib::two::QualifiedPolicy",
            false,
            &[("Two", true)],
        ),
    ];
    let mut options = empty_type("RustOnlyOptions");
    options.rust_path = "mylib::RustOnlyOptions".to_string();
    options.has_default = true;
    options.binding_excluded = true;
    let mut token = empty_type("OpaqueToken");
    token.rust_path = "mylib::OpaqueToken".to_string();
    token.binding_excluded = true;
    api.types = vec![options, token];

    let mut policy_param = make_param("policy", TypeRef::String, false);
    policy_param.sanitized = true;
    policy_param.original_type = Some("CaptionAltTextPolicy".to_string());

    let mut function = make_function(
        "extract_with_caption_alt_text_policy",
        vec![policy_param],
        TypeRef::Unit,
        true,
        None,
    );
    function.binding_excluded = true;

    let mut optional_policy_param = make_param("policy", TypeRef::String, true);
    optional_policy_param.sanitized = true;
    optional_policy_param.original_type = Some("CaptionAltTextPolicy".to_string());
    let mut optional_function = make_function(
        "serve_with_caption_alt_text_policy",
        vec![optional_policy_param],
        TypeRef::Unit,
        true,
        None,
    );
    optional_function.binding_excluded = true;

    let mut borrowed_policy = make_param("policy", TypeRef::String, false);
    borrowed_policy.sanitized = true;
    borrowed_policy.original_type = Some("CaptionAltTextPolicy".to_string());
    borrowed_policy.is_ref = true;

    let cases = [
        ("borrow_policy", borrowed_policy),
        ("fallback_policy", sanitized_param("policy", "FallbackPolicy", false)),
        ("field_only_policy", sanitized_param("policy", "FieldOnlyPolicy", false)),
        (
            "rust_only_options",
            sanitized_param("options", "RustOnlyOptions", false),
        ),
        ("opaque_token", sanitized_param("token", "OpaqueToken", false)),
        (
            "qualified_policy",
            sanitized_param("policy", "mylib::two::QualifiedPolicy", false),
        ),
        ("ambiguous_policy", sanitized_param("policy", "QualifiedPolicy", false)),
    ];

    api.functions = vec![function, optional_function];
    api.functions.extend(cases.into_iter().map(|(name, param)| {
        let mut function = make_function(name, vec![param], TypeRef::Unit, false, None);
        function.binding_excluded = true;
        function
    }));
    api
}

fn rust_only_enum(name: &str, rust_path: &str, has_default: bool, variants: &[(&str, bool)]) -> EnumDef {
    EnumDef {
        name: name.to_string(),
        rust_path: rust_path.to_string(),
        has_default,
        binding_excluded: true,
        variants: variants
            .iter()
            .map(|(name, is_default)| EnumVariant {
                name: (*name).to_string(),
                is_default: *is_default,
                ..EnumVariant::default()
            })
            .collect(),
        ..EnumDef::default()
    }
}

fn sanitized_param(name: &str, original_type: &str, optional: bool) -> ParamDef {
    let mut param = make_param(name, TypeRef::String, optional);
    param.sanitized = true;
    param.original_type = Some(original_type.to_string());
    param
}

#[test]
fn rust_reference_restores_a_rust_only_enum_function_param_and_example() {
    let (rust, _) = rust_and_python_pages(&api_with_rust_only_enum_param());
    assert!(
        rust.contains("pub async fn extract_with_caption_alt_text_policy(policy: CaptionAltTextPolicy)"),
        "the Rust signature must use the source enum type; got:\n{rust}"
    );
    assert!(
        rust.contains("extract_with_caption_alt_text_policy(CaptionAltTextPolicy::Preserve).await;"),
        "the Rust example must pass a real enum variant; got:\n{rust}"
    );
    assert!(
        rust.contains("pub async fn serve_with_caption_alt_text_policy(policy: Option<CaptionAltTextPolicy>)"),
        "the Rust signature must preserve optionality around the source enum; got:\n{rust}"
    );
    assert!(
        rust.contains("serve_with_caption_alt_text_policy(Some(CaptionAltTextPolicy::Preserve)).await;"),
        "the Rust example must wrap an optional enum value in Some; got:\n{rust}"
    );
    assert!(
        rust.contains("borrow_policy(&CaptionAltTextPolicy::Preserve);"),
        "a borrowed Rust-only enum sample must borrow the real variant; got:\n{rust}"
    );
    assert!(
        rust.contains("fallback_policy(FallbackPolicy::First);")
            && rust.contains("field_only_policy(FieldOnlyPolicy::default());"),
        "enum examples must prefer a default unit, then a fallback unit, then Default; got:\n{rust}"
    );
    assert!(
        rust.contains("rust_only_options(RustOnlyOptions::default());") && rust.contains("opaque_token(todo!());"),
        "non-enum source types need a valid default or typed placeholder; got:\n{rust}"
    );
    assert!(
        rust.contains("qualified_policy(mylib::two::QualifiedPolicy::Two);"),
        "a qualified original type must select the exact retained path before the ambiguous short name; got:\n{rust}"
    );
    let qualified_call = rust
        .lines()
        .find(|line| line.starts_with("qualified_policy("))
        .expect("qualified example call");
    syn::parse_str::<syn::Expr>(qualified_call.trim_end_matches(';')).expect("qualified example must parse as Rust");
    assert!(
        rust.contains("ambiguous_policy(todo!());"),
        "an ambiguous short type name must not select arbitrary construction metadata; got:\n{rust}"
    );
    assert!(
        !rust.contains("policy: String") && !rust.contains("extract_with_caption_alt_text_policy(\"value\")"),
        "binding placeholders must not reach the Rust reference; got:\n{rust}"
    );
}

#[test]
fn binding_reference_still_omits_a_rust_only_enum_function() {
    let (_, python) = rust_and_python_pages(&api_with_rust_only_enum_param());
    assert!(
        !python.contains("extract_with_caption_alt_text_policy"),
        "a binding-excluded Rust function must stay absent from binding docs; got:\n{python}"
    );
}

fn api_with_sanitized_free_function_return() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");
    let mut function = make_function(
        "split_and_extract_with_options",
        vec![],
        TypeRef::Vec(Box::new(TypeRef::String)),
        true,
        Some("XbergError"),
    );
    function.sanitized = true;
    function.return_sanitized = true;
    function.original_return_type = Some("Vec<SplitSegment>".to_string());
    api.functions = vec![function];
    api
}

#[test]
fn rust_reference_restores_a_sanitized_free_function_return_type() {
    let (rust, python) = rust_and_python_pages(&api_with_sanitized_free_function_return());

    assert!(
        rust.contains("pub async fn split_and_extract_with_options() -> Result<Vec<SplitSegment>, XbergError>"),
        "the Rust signature must name the declared return type; got:\n{rust}"
    );
    assert!(
        rust.contains("**Returns:** `Vec<SplitSegment>`"),
        "the Returns line must name the declared return type; got:\n{rust}"
    );
    assert!(
        !rust.contains("Result<Vec<String>, XbergError>") && !rust.contains("**Returns:** `Vec<String>`"),
        "the sanitized String placeholder must not reach the Rust reference; got:\n{rust}"
    );
    assert!(
        python.contains("-> list[str]") && !python.contains("SplitSegment"),
        "binding docs must keep rendering the sanitized return type; got:\n{python}"
    );
}

fn api_with_sanitized_method_return() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");
    let mut ty = empty_type("Splitter");
    ty.is_opaque = true;
    let mut method = MethodDef {
        receiver: Some(ReceiverKind::Ref),
        ..make_method(
            "segments",
            vec![],
            TypeRef::Vec(Box::new(TypeRef::String)),
            false,
            false,
            Some("XbergError"),
        )
    };
    method.sanitized = true;
    method.original_return_type = Some("Vec<SplitSegment>".to_string());
    ty.methods = vec![method];
    api.types = vec![ty];
    api
}

#[test]
fn rust_reference_restores_a_sanitized_method_return_type() {
    let (rust, python) = rust_and_python_pages(&api_with_sanitized_method_return());

    assert!(
        rust.contains("pub fn segments(&self) -> Result<Vec<SplitSegment>, XbergError>"),
        "the Rust method signature must name the declared return type; got:\n{rust}"
    );
    assert!(
        rust.contains("**Returns:** `Vec<SplitSegment>`"),
        "the method Returns line must name the declared return type; got:\n{rust}"
    );
    assert!(
        !rust.contains("Result<Vec<String>, XbergError>") && !rust.contains("**Returns:** `Vec<String>`"),
        "the sanitized String placeholder must not reach the Rust reference; got:\n{rust}"
    );
    assert!(
        python.contains("-> list[str]") && !python.contains("SplitSegment"),
        "binding docs must keep rendering the sanitized method return type; got:\n{python}"
    );
}

fn api_with_sanitized_optional_tuple_vec_return() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");
    let mut function = make_function(
        "pair_entries",
        vec![],
        TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::String)))),
        false,
        None,
    );
    function.sanitized = true;
    function.return_sanitized = true;
    function.original_return_type = Some("Option<Vec<(String, String)>>".to_string());
    api.functions = vec![function];
    api
}

#[test]
fn rust_reference_restores_an_optional_tuple_vec_return_with_its_option_wrapper() {
    let (rust, _) = rust_and_python_pages(&api_with_sanitized_optional_tuple_vec_return());

    assert!(
        rust.contains("pub fn pair_entries() -> Option<Vec<(String, String)>>"),
        "the Rust signature must keep the declared Option wrapper around the tuple Vec; got:\n{rust}"
    );
    assert!(
        rust.contains("**Returns:** `Option<Vec<(String, String)>>`"),
        "the Returns line must keep the declared Option wrapper around the tuple Vec; got:\n{rust}"
    );
    assert!(
        !rust.contains("**Returns:** `Vec<(String, String)>`"),
        "the Returns line must not drop the outer Option; got:\n{rust}"
    );
}

fn api_with_lossless_fixed_array_returns() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");
    api.types = vec![empty_type("Point")];
    let mut fixed = make_function(
        "unit_corners",
        vec![],
        TypeRef::Vec(Box::new(TypeRef::Named("Point".to_string()))),
        false,
        None,
    );
    fixed.original_return_type = Some("[Point ; 4]".to_string());
    let mut optional = make_function(
        "optional_corners",
        vec![],
        TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Named("Point".to_string()))))),
        false,
        None,
    );
    optional.original_return_type = Some("Option<[Point ; 4]>".to_string());
    api.functions = vec![fixed, optional];
    api
}

#[test]
fn rust_reference_resolves_module_relative_local_paths_and_formats_types() {
    let mut api = make_minimal_api("1.0.0");
    api.types = vec![
        empty_type("RehydrationMap"),
        empty_type("GlinerManifestEntry"),
        empty_type("SparseEmbeddingPreset"),
        empty_type("TessdataModel"),
        empty_type("Document"),
    ];

    let mut redact = make_function(
        "redact_capturing_rehydration_map",
        vec![make_param("map", TypeRef::Named("RehydrationMap".to_string()), false)],
        TypeRef::String,
        true,
        Some("XbergError"),
    );
    redact.original_return_type = Some("super::rehydration::RehydrationMap".to_string());
    let mut manifest = make_function("manifest", vec![], TypeRef::Vec(Box::new(TypeRef::String)), false, None);
    manifest.original_return_type = Some("Vec<gline::GlinerManifestEntry>".to_string());
    let mut preset = make_function(
        "get_sparse_embedding_preset",
        vec![],
        TypeRef::Optional(Box::new(TypeRef::String)),
        false,
        None,
    );
    preset.original_return_type = Some("Option<sparse_embeddings::SparseEmbeddingPreset>".to_string());
    let mut tessdata = make_function("effective_tessdata_model", vec![], TypeRef::String, false, None);
    tessdata.original_return_type = Some("super::super::ocr::TessdataModel".to_string());
    let mut bytes = make_function("raw_bytes", vec![], TypeRef::String, false, None);
    bytes.original_return_type = Some("bytes::Bytes".to_string());
    let mut tuple = make_function("pair", vec![], TypeRef::String, false, None);
    tuple.original_return_type = Some("Result<(usize , f64) , Error>".to_string());
    let mut cow = make_function("cow_map", vec![], TypeRef::String, false, None);
    cow.original_return_type = Some("Option<&AHashMap<Cow<'static ,str>,serde_json::Value>>".to_string());
    let mut borrowed = make_function(
        "take_map",
        vec![{
            let mut param = make_param("map", TypeRef::String, false);
            param.is_ref = true;
            param.original_type = Some("&super::rehydration::RehydrationMap".to_string());
            param
        }],
        TypeRef::Unit,
        false,
        None,
    );
    borrowed.binding_excluded = false;
    api.functions = vec![redact, manifest, preset, tessdata, bytes, tuple, cow, borrowed];

    let (rust, _) = rust_and_python_pages(&api);
    for expected in [
        "pub async fn redact_capturing_rehydration_map(map: RehydrationMap) -> Result<RehydrationMap, XbergError>",
        "**Returns:** `RehydrationMap`",
        "pub fn manifest() -> Vec<GlinerManifestEntry>",
        "pub fn get_sparse_embedding_preset() -> Option<SparseEmbeddingPreset>",
        "pub fn effective_tessdata_model() -> TessdataModel",
        "pub fn raw_bytes() -> bytes::Bytes",
        "pub fn pair() -> Result<(usize, f64), Error>",
        "pub fn cow_map() -> Option<&AHashMap<Cow<'static, str>, serde_json::Value>>",
        "pub fn take_map(map: &RehydrationMap)",
    ] {
        assert!(
            rust.contains(expected),
            "missing `{expected}` in Rust reference:\n{rust}"
        );
    }
    for stale in [
        "super::rehydration::RehydrationMap",
        "gline::GlinerManifestEntry",
        "sparse_embeddings::SparseEmbeddingPreset",
        "super::super::ocr::TessdataModel",
        "(usize,f64)",
        "Cow<'static ,str>",
    ] {
        assert!(
            !rust.contains(stale),
            "unreadable source spelling `{stale}` leaked:\n{rust}"
        );
    }
}

#[test]
fn rust_reference_renders_lossless_fixed_array_return_declarations() {
    let (rust, _) = rust_and_python_pages(&api_with_lossless_fixed_array_returns());

    assert!(
        rust.contains("pub fn unit_corners() -> [Point; 4]"),
        "the Rust signature must render the declared fixed-array length; got:\n{rust}"
    );
    assert!(
        rust.contains("**Returns:** `[Point; 4]`"),
        "the Returns line must render the declared fixed-array length; got:\n{rust}"
    );
    assert!(
        rust.contains("pub fn optional_corners() -> Option<[Point; 4]>"),
        "the Rust signature must render the declared optional fixed-array length; got:\n{rust}"
    );
    assert!(
        rust.contains("**Returns:** `Option<[Point; 4]>`"),
        "the Returns line must render the declared optional fixed-array length; got:\n{rust}"
    );
    assert!(
        !rust.contains("**Returns:** `Vec<Point>`") && !rust.contains("**Returns:** `Option<Vec<Point>>`"),
        "the lowered binding shape must not replace the declared array on the Rust reference; got:\n{rust}"
    );
}
