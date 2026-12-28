use super::*;

/// Regression test: tagged enum where each variant holds a different Named struct type
/// (all in the same positional field `_0`) must generate `.into()` conversions, not
/// `serde_json::from_str`. The binding struct stores `Option<JsXxx>`, not `Option<String>`.
#[test]
fn test_tagged_enum_different_named_types_per_variant_uses_into_not_serde_json() {
    let backend = NapiBackend;

    // #[serde(tag = "role")] #[serde(rename = "system")]  System(SystemMessage),
    //     #[serde(rename = "user")]    User(UserMessage),
    let make_variant = |name: &str, rename: &str, struct_name: &str| EnumVariant {
        is_non_exhaustive: false,
        serde_untagged: false,
        name: name.to_string(),
        fields: vec![FieldDef {
            version: Default::default(),
            name: "_0".to_string(),
            ty: TypeRef::Named(struct_name.to_string()),
            optional: false,
            default: None,
            doc: String::new(),
            sanitized: false,
            is_boxed: false,
            type_rust_path: None,
            cfg: None,
            typed_default: None,
            core_wrapper: CoreWrapper::None,
            vec_inner_core_wrapper: CoreWrapper::None,
            newtype_wrapper: None,
            is_set: false,
            serde_rename: None,
            serde_flatten: false,
            serde_with: None,
            serde_skip_serializing_if: false,
            serde_skip: false,
            sensitive: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            original_type: None,
            ..Default::default()
        }],
        doc: String::new(),
        is_default: false,
        serde_rename: Some(rename.to_string()),
        binding_excluded: false,
        binding_exclusion_reason: None,
        // The extractor sets `is_tuple` and names the field `_0` TOGETHER for `Fields::Unnamed`.
        // With the flag left false this fixture modelled a named-fields variant whose field is
        // literally called `_0`, which serde does not flatten -- so the nested shape was emitted
        // and the `pub content: Option<String>` assertion below passed vacuously off the
        // `JsSystemMessage`/`JsUserMessage` structs' own fields rather than off any flattening.
        // ~keep
        is_tuple: true,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    };

    let make_type = |name: &str| TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        original_rust_path: String::new(),
        fields: vec![make_field("content", TypeRef::String, false)],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        is_trait: false,
        has_default: true,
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

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![make_type("SystemMessage"), make_type("UserMessage")],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Message".to_string(),
            rust_path: "test_lib::Message".to_string(),
            original_rust_path: String::new(),
            serde_tag: Some("role".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            methods: vec![],
            doc: String::new(),
            cfg: None,
            variants: vec![
                make_variant("System", "system", "SystemMessage"),
                make_variant("User", "user", "UserMessage"),
                // A struct variant, which serde never flattens. It keeps the enum only PARTIALLY
                // flattened, so it stays on the nominal `#[napi(object)]` path that emits the
                // `From` impls this test inspects. Without it every data variant would flatten,
                // the enum would route to the `serde_json::Value` passthrough, and there would be
                // no destructure left to assert a qualified path on. ~keep
                EnumVariant {
                    fields: vec![make_field("tool_name", TypeRef::String, false)],
                    name: "Tool".to_string(),
                    serde_rename: Some("tool".to_string()),
                    is_tuple: false,
                    ..make_variant("Tool", "tool", "ToolMessage")
                },
            ],
            is_copy: false,
            has_serde: false,
            has_default: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config();

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "generate_bindings should succeed");

    let files = result.unwrap();
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .unwrap()
        .content
        .as_str();

    assert!(
        !content.contains("serde_json::from_str"),
        "binding→core conversion should use typed .into() conversion for single-tuple Named variants"
    );
    assert!(
        !content.contains("serde_json::to_string"),
        "core→binding conversion should use typed .into() conversion for single-tuple Named variants"
    );
    // `Message` is internally tagged, so serde merges each payload's own fields as siblings of
    // the tag instead of nesting them under a per-variant key -- there is no `system:`/`user:`
    // field to assert any more. The property this test exists to protect is unchanged: the
    // payload reaches the binding as its CONCRETE type, never a `serde_json` round-trip. Assert
    // that on the flattened field and on both typed destructures. ~keep
    assert!(
        content.contains("pub content: Option<String>"),
        "flattened payload field must keep its concrete binding type\n--- GENERATED ---\n{content}"
    );
    // Both directions must name the payload by its QUALIFIED path, not its short name. The
    // binding crate has only `core_import` in scope, so a payload that is not re-exported at the
    // core crate's root (`xberg::pdf::metadata::PdfMetadata`) fails to resolve as a bare name --
    // E0422, 42 of them, the whole enum. Asserting the short name cannot catch that: it is a
    // substring of the qualified form and passes either way. ~keep
    for payload in ["SystemMessage", "UserMessage"] {
        assert!(
            content.contains(&format!("let test_lib::{payload} {{ content, .. }} =")),
            "core->binding destructure must use the qualified payload path\n--- GENERATED ---\n{content}"
        );
        assert!(
            content.contains(&format!("test_lib::{payload} {{ content:")),
            "binding->core struct literal must use the qualified payload path\n--- GENERATED ---\n{content}"
        );
    }
}

#[test]
fn test_napi_visitor_bridge_produces_visitor_struct() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi("HtmlVisitor", vec![make_visitor_method_napi("visit_node")]);
    let bridge_cfg = make_visitor_bridge_cfg("HtmlVisitor", "HtmlVisitor");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("JsHtmlVisitorBridge"),
        "visitor bridge struct must be named Js{{TraitName}}Bridge"
    );
    assert!(
        code.code.contains("impl my_lib::HtmlVisitor for JsHtmlVisitorBridge"),
        "visitor bridge must implement the trait"
    );
}

#[test]
fn test_napi_visitor_bridge_has_obj_field() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi("HtmlVisitor", vec![make_visitor_method_napi("visit_node")]);
    let bridge_cfg = make_visitor_bridge_cfg("HtmlVisitor", "HtmlVisitor");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code
            .contains("obj_ref: Option<napi::bindgen_prelude::ObjectRef<false>>"),
        "NAPI visitor bridge must store a persistent ObjectRef"
    );
}

#[test]
fn test_napi_sync_slow_path_waits_off_the_async_worker() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("crate::alef_run_off_worker(|| {"),
        "the non-JS-thread slow path must wait for the threadsafe call off the async worker:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("return crate::alef_run_off_worker"),
        "the helper call is the tail expression; a return would trip clippy::needless_return:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("\nlet __payload ="),
        "the send/recv body must sit inside the helper closure:\n{}",
        code.code
    );
    assert!(
        code.code
            .contains("match __rx.recv_timeout(std::time::Duration::from_millis(250))"),
        "the slow path must keep a bounded reply wait:\n{}",
        code.code
    );
    assert!(
        code.code.contains("if __tsfn.aborted() {"),
        "the bounded wait must observe an aborted threadsafe call:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("match __rx.recv() {"),
        "a plain recv() can hang when napi aborts a queued call without dropping its sender:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("return match"),
        "the settled reply match must be the closure tail, not a needless return:\n{}",
        code.code
    );
}

/// napi-rs can abort a queued threadsafe call during environment teardown without running the
/// callback, so its sender is never dropped. The slow path must therefore return from the
/// `aborted()` arm of a bounded wait instead of blocking a plain `recv()`. ~keep
#[test]
fn test_napi_sync_slow_path_returns_when_the_threadsafe_call_is_aborted() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    let aborted = code
        .code
        .find("if __tsfn.aborted() {")
        .expect("the slow path must check whether the threadsafe call was aborted");
    let branch_end = code.code[aborted..]
        .find('}')
        .map(|offset| aborted + offset)
        .unwrap_or(code.code.len());
    let branch = &code.code[aborted..branch_end];
    assert!(
        branch.contains("return "),
        "an aborted call must return the timeout error instead of waiting forever:\n{}",
        code.code
    );
}

/// A struct parameter that the bridge method takes by value is consumed into the owned payload;
/// cloning it there deep-copied the whole DTO for a value the method body never uses again. ~keep
#[test]
fn test_napi_by_value_struct_param_moves_into_the_payload() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let mut method = make_method_napi("apply", TypeRef::Unit, true, false);
    method.is_async = true;
    method.params = vec![ParamDef {
        name: "document".to_string(),
        ty: TypeRef::Named("NodeContext".to_string()),
        is_ref: false,
        ..Default::default()
    }];
    let trait_def = make_trait_def_napi("DocumentProcessor", vec![method]);
    let bridge_cfg = make_plugin_bridge_cfg("DocumentProcessor");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("let __payload = (document,);"),
        "a by-value struct param must move into the payload:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("let __payload = (document.clone(),);"),
        "a by-value struct param must not be cloned into the payload:\n{}",
        code.code
    );
}

#[test]
fn test_napi_plugin_crate_emits_worker_offload_helper() {
    let mut api = make_api_napi();
    api.types.push(make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    ));
    let mut config = make_config();
    config.replace_trait_bridges(vec![make_plugin_bridge_cfg("OcrBackend")]);

    let lib = NapiBackend
        .generate_bindings(&api, &config)
        .expect("napi binding generation must succeed")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("napi backend must emit lib.rs")
        .content;

    assert!(
        lib.contains("fn alef_run_off_worker<F, R>"),
        "the sync bridge calls crate::alef_run_off_worker, so lib.rs must define it:\n{lib}"
    );
    assert!(
        lib.contains("crate::alef_run_off_worker(|| {"),
        "the generated sync bridge must route through the helper:\n{lib}"
    );
    assert!(
        !lib.contains("return crate::alef_run_off_worker"),
        "the helper call is the tail expression; a return would trip clippy::needless_return:\n{lib}"
    );
}

#[test]
fn test_napi_plugin_bridge_produces_wrapper_struct_with_obj_ref_and_cached_name() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("pub struct JsOcrBackendBridge"),
        "plugin bridge wrapper struct must be JsOcrBackendBridge"
    );
    assert!(
        code.code.contains("obj_ref:"),
        "plugin bridge wrapper must hold a persistent 'obj_ref' (ObjectRef), not a borrowed 'inner'"
    );
    assert!(
        !code.code.contains("Object<'static>"),
        "plugin bridge wrapper must NOT store a borrowed Object<'static> (pins the event loop)"
    );
    assert!(
        code.code.contains("cached_name: String"),
        "plugin bridge wrapper must have a 'cached_name: String' field"
    );
}

#[test]
fn napi_plugin_bridge_preserves_callback_errors_with_a_source_constructor() {
    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![
            make_method_napi("process_sync", TypeRef::String, true, false),
            make_async_method_napi("process_async", TypeRef::String),
        ],
    );
    let mut api = make_api_napi();
    api.types.push(trait_def);
    let mut config = make_config();
    let mut bridge = make_plugin_bridge_cfg("OcrBackend");
    bridge.super_trait = None;
    bridge.unregister_fn = Some("unregister_ocr_backend".to_owned());
    bridge.clear_fn = Some("clear_ocr_backends".to_owned());
    config.push_trait_bridge(bridge);
    config.error_type = Some("BackendError".to_owned());
    config.error_constructor = Some("test_lib::BackendError::new({msg}, {source})".to_owned());

    let files = NapiBackend.generate_bindings(&api, &config).unwrap();
    let lib = &files
        .iter()
        .find(|file| file.path.ends_with("src/lib.rs"))
        .unwrap()
        .content;
    assert!(!lib.contains("{source}"), "unexpanded source placeholder");
    assert_eq!(lib.matches("Some(Box::new(e)").count(), 4, "{lib}");
    assert!(lib.contains("downcast_ref::<test_lib::BackendError>()"), "{lib}");
    assert!(lib.contains("downcast_ref::<napi::Error>()"), "{lib}");
    assert!(lib.contains("std::error::Error::source"), "{lib}");
    assert!(
        lib.contains(r#"alef_napi_lifecycle_error(e, "Failed to register backend: ")"#),
        "{lib}"
    );
    assert_eq!(lib.matches(r#"alef_napi_lifecycle_error(e, "")"#).count(), 2, "{lib}");
}

#[test]
fn test_napi_plugin_bridge_generates_super_trait_impl() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("impl my_lib::Plugin for JsOcrBackendBridge"),
        "plugin bridge must implement Plugin super-trait"
    );
    assert!(code.code.contains("fn name("), "Plugin impl must contain name()");
    assert!(
        code.code.contains("fn initialize("),
        "Plugin impl must contain initialize()"
    );
    assert!(
        code.code.contains("fn shutdown("),
        "Plugin impl must contain shutdown()"
    );
}

#[test]
fn test_napi_plugin_bridge_generates_trait_impl_with_forwarded_methods() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("impl my_lib::OcrBackend for JsOcrBackendBridge"),
        "plugin bridge must implement the trait itself"
    );
    assert!(
        code.code.contains("fn process("),
        "trait impl must forward the 'process' method"
    );
}

#[test]
fn test_napi_plugin_bridge_generates_registration_fn_with_napi_attribute() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("#[napi]"),
        "NAPI registration function must carry the #[napi] attribute"
    );
    assert!(
        code.code.contains("pub fn register_ocrbackend("),
        "registration function must use the configured name"
    );
}

#[test]
fn test_napi_plugin_bridge_validates_required_methods() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "Analyzer",
        vec![
            make_method_napi("analyze", TypeRef::String, true, false),
            make_method_napi("describe", TypeRef::String, false, true),
        ],
    );
    let bridge_cfg = alef::core::config::TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Analyzer".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("my_lib::get_registry".to_string()),
        register_fn: Some("register_analyzer".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    };
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("\"analyze\""),
        "constructor must validate the required method 'analyze'"
    );
}

/// Regression coverage for `writeback_param`'s unenforced invariant: a `Unit`-returning method
/// with exactly one `&mut` native-marshalled-struct param is the `PostProcessor::process`
/// write-back shape, but `writeback_param` picked its single candidate via `.find()` with no
/// check that there wasn't a second one. A second such param's mutations would be silently
/// discarded the same way defect #4 (discarded `PostProcessor` mutations) was before this
/// bridge tracked write-backs at all. Generation must now fail loudly instead.
#[test]
fn test_napi_trait_bridge_rejects_multiple_writeback_params() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let mut refine = make_method_napi("refine", TypeRef::Unit, false, false);
    refine.params = vec![
        ParamDef {
            name: "primary".to_string(),
            ty: TypeRef::Named("NodeContext".to_string()),
            is_ref: true,
            is_mut: true,
            ..Default::default()
        },
        ParamDef {
            name: "secondary".to_string(),
            ty: TypeRef::Named("NodeContext".to_string()),
            is_ref: true,
            is_mut: true,
            ..Default::default()
        },
    ];

    let trait_def = make_trait_def_napi("DocumentProcessor", vec![refine]);
    let bridge_cfg = make_plugin_bridge_cfg("DocumentProcessor");
    let api = make_api_napi();

    let result = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api);
    let err = match result {
        Ok(_) => panic!("a method with two &mut native-struct params must fail generation, not silently drop one"),
        Err(e) => e,
    };

    let message = err.to_string();
    assert!(
        message.contains("DocumentProcessor::refine") && message.contains("more than one"),
        "error must name the offending trait::method and explain the conflict; got: {message}"
    );
}

#[test]
fn test_napi_sync_method_body_uses_get_named_property() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi("Scanner", vec![make_method_napi("scan", TypeRef::String, true, false)]);
    let bridge_cfg = make_plugin_bridge_cfg("Scanner");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("get_named_property"),
        "NAPI sync method body must use get_named_property to retrieve JS methods"
    );

    // Regression coverage: the sync fast path (the on-JS-thread body reached by "the
    // overwhelming common case", per its own doc comment) must decode the JS return value
    // through the same native `AlefJsReply<T>` machinery the async and off-thread slow paths
    // use, not `coerce_to_string()` + `serde_json::from_str::<String>(..)`. A bare JS string
    // return (e.g. `"# Rendered"`) is not valid JSON, so the coercion+reparse path takes the
    // parse-error arm on every real invocation even when the JS side is correct — this
    // assertion fails against that code and passes only once the fast path is rewired.
    assert!(
        code.code.contains("AlefJsReply<String>"),
        "sync fast path must declare the JS function's return type as AlefJsReply<T> to decode \
         it natively instead of round-tripping through JSON text; content:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("coerce_to_string"),
        "sync fast path must not decode a String return via coerce_to_string() + JSON \
         re-parsing (an unquoted JS string is not valid JSON, so this path always fails); \
         content:\n{}",
        code.code
    );
}

/// Regression coverage for xberg#1636 defects #1/#2: the async body must dispatch through the
/// method's own `ThreadsafeFunction` (built once in `new()`, on the JS thread) rather than
/// calling `self.env()`/`self.obj()` synchronously from whatever thread polls the async trait
/// method — and it must actually `.await` both the threadsafe call and the settled reply, not
/// silently drop the `Promise` a JS `async` implementation returns. The prior version of this
/// test asserted only `code.contains("get_named_property(\"run\")")`, which the broken body
/// (synchronous call, no `.await` at all) also satisfied — it caught neither defect.
#[test]
fn test_napi_async_method_body_dispatches_through_threadsafe_function_and_awaits() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi("Processor", vec![make_async_method_napi("run", TypeRef::Unit)]);
    let bridge_cfg = make_plugin_bridge_cfg("Processor");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    // The TSFN itself is built in `new()` from the live JS object.
    assert!(
        code.code.contains("get_named_property(\"run\")"),
        "the run_tsfn field must be built from the JS object's 'run' method:\n{}",
        code.code
    );
    assert!(
        code.code.contains("run_tsfn"),
        "the bridge struct/constructor must have a dedicated threadsafe function field for 'run':\n{}",
        code.code
    );
    // The trait-impl method body must call through it and await BOTH steps: the enqueue/JS-call
    // round trip, and settling a Promise the host may have returned.
    assert!(
        code.code.contains("call_async_catch(__payload).await"),
        "async method body must call_async_catch (never call_async, whose JS-throw path kills \
         the process) and await it:\n{}",
        code.code
    );
    assert!(
        code.code.contains(".settle().await"),
        "async method body must await AlefJsReply::settle() -- the fix for the historic \
         'no .await at all' defect:\n{}",
        code.code
    );
    // Scoped to the `run` method's own body: the bridge ALSO carries the `Plugin` super-trait's
    // synchronous `version`/`initialize`/`shutdown` methods (via `make_plugin_bridge_cfg`'s
    // `super_trait`), whose fast path legitimately calls `self.env()` on the JS thread -- a
    // blanket "self.env() appears nowhere in the file" assertion would fail on THAT, not on the
    // async defect this test targets.
    let run_method_start = code
        .code
        .find("async fn run(&self)")
        .expect("generated code must declare the async run(&self) trait method");
    let run_method_body = &code.code[run_method_start..];
    let run_method_end = run_method_body
        .find("\n    }\n")
        .map(|i| i + 1)
        .unwrap_or(run_method_body.len());
    let run_method_body = &run_method_body[..run_method_end];
    assert!(
        !run_method_body.contains("self.env()"),
        "the async run() method body must never call self.env()/self.obj() synchronously off \
         the JS thread -- the HandleScope-less-call defect this whole rewrite fixes:\n{}",
        run_method_body
    );
}
