use super::*;

fn document_api() -> ApiSurface {
    ApiSurface {
        crate_name: "fixture_core".to_string(),
        types: vec![crate::core::ir::TypeDef {
            name: "Document".to_string(),
            rust_path: "fixture_core::Document".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn post_processor(is_async: bool, fallible: bool) -> MethodDef {
    MethodDef {
        name: "process".to_string(),
        params: vec![ParamDef {
            name: "document".to_string(),
            ty: TypeRef::Named("Document".to_string()),
            is_ref: true,
            is_mut: true,
            ..Default::default()
        }],
        return_type: TypeRef::Unit,
        is_async,
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        error_type: fallible.then(|| "SinkError".to_string()),
        ..Default::default()
    }
}

/// #1049: the Swift host returns the (optionally) updated document as JSON; the Rust wrapper
/// must apply it to the caller's `&mut` parameter instead of discarding it.
#[test]
fn mut_dto_post_processor_applies_the_swift_reply() {
    let api = document_api();
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &post_processor(false, true),
        "post_processor",
        "",
        "PostProcessor",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &std::collections::HashSet::new(),
        "SwiftFixtureWrapper",
    );

    assert!(
        out.contains("decode_inbound_envelope::<Option<fixture_core::Document>>(&envelope)"),
        "fallible write-back must decode the optional updated document:\n{out}"
    );
    assert!(
        out.contains("if let Some(__updated) = __updated") && out.contains("*document = __updated"),
        "write-back must assign to the caller's `&mut` parameter:\n{out}"
    );
}

/// The serialized JSON for a parameter is bound under a distinct name. A `let document =
/// serde_json::to_string(&document)` shadow made the write-back `*document = __updated`
/// assign through a `String`, so the caller's DTO was never updated and the code did not
/// compile. Every serialized parameter (read-only ones too) uses the one rule, so the
/// shadowing form cannot reappear beside a write-back. ~keep
#[test]
fn serialized_inbound_params_do_not_shadow_a_writeback_parameter() {
    let api = document_api();
    let mut method = post_processor(true, true);
    method.params.push(ParamDef {
        name: "config".to_string(),
        ty: TypeRef::Named("ExtractionConfig".to_string()),
        is_ref: true,
        ..Default::default()
    });
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "post_processor",
        "",
        "PostProcessor",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &std::collections::HashSet::new(),
        "SwiftFixtureWrapper",
    );

    assert!(
        out.contains("let __alef_document_json = ::serde_json::to_string(&document)")
            && out.contains("let __alef_config_json = ::serde_json::to_string(&config)"),
        "every serialized parameter must use a distinct binding name:\n{out}"
    );
    assert!(
        !out.contains("let document = ::serde_json::to_string")
            && !out.contains("let config = ::serde_json::to_string"),
        "a serialized parameter must not shadow its own name:\n{out}"
    );
    assert!(
        out.contains("*document = __updated"),
        "the write-back must still target the original `&mut` binding:\n{out}"
    );
    assert!(
        out.contains("inner.alef_process(__alef_document_json, __alef_config_json)"),
        "the Swift shim call must receive the serialized bindings:\n{out}"
    );
}

/// #1125 follow-up: an infallible write-back method must not panic when Swift returns an
/// updated value the core type rejects; it logs and leaves the caller's value unchanged,
/// matching the JNI bridge.
#[test]
fn infallible_writeback_invalid_json_warns_and_leaves_caller_value_unchanged() {
    let api = document_api();
    let method = post_processor(false, false);
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "post_processor",
        "",
        "PostProcessor",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &std::collections::HashSet::new(),
        "SwiftFixtureWrapper",
    );

    assert!(
        out.contains("tracing::warn!") && out.contains("returned invalid updated JSON; leaving the original unchanged"),
        "invalid infallible write-back JSON must warn and leave the original unchanged:\n{out}"
    );
    assert!(
        out.contains("None")
            && out.contains("if let Some(__updated) = __updated")
            && out.contains("*document = __updated"),
        "an invalid reply must decode to None and skip the write-back:\n{out}"
    );
    assert!(
        !out.contains(".expect(\"swift post_processor.process returned invalid updated JSON\")"),
        "an invalid write-back reply must not panic:\n{out}"
    );
}

/// #1052: the extern "Swift" shim is synchronous; an async trait method must run it on the
/// blocking pool instead of parking an async runtime worker.
#[test]
fn async_inbound_method_runs_the_shim_on_the_blocking_pool() {
    let api = document_api();
    let mut method = post_processor(true, true);
    method.return_type = TypeRef::String;
    method.params.clear();
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "post_processor",
        "",
        "PostProcessor",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &std::collections::HashSet::new(),
        "SwiftFixtureWrapper",
    );

    assert!(
        out.contains("tokio::task::spawn_blocking(move ||"),
        "async method must offload the shim call:\n{out}"
    );
    assert!(
        out.contains("inner.alef_process()"),
        "the shim call must move into the blocking task:\n{out}"
    );
}

/// #1121: a Rust-defaulted trait method forwarded to Swift must check the box
/// sentinel flag and run the shared default delegate when the host omitted it.
#[test]
fn defaulted_inbound_method_delegates_on_sentinel() {
    let api = document_api();
    let method = MethodDef {
        name: "capabilities".to_string(),
        return_type: TypeRef::Named("SinkStats".to_string()),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        has_default_impl: true,
        ..Default::default()
    };
    let mut forwarded = std::collections::HashSet::new();
    forwarded.insert("capabilities".to_string());
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "renderer",
        "",
        "Renderer",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &forwarded,
        "SwiftRendererWrapper",
    );

    assert!(
        out.contains("let (__alef_reply, __alef_is_default) = crate::alef_run_off_worker(|| {"),
        "defaulted method must capture the sentinel flag with the reply:\n{out}"
    );
    assert!(
        out.contains("let __alef_is_default = self.inner.alef_bridge_last_call_was_default();"),
        "defaulted method must read the box sentinel flag:\n{out}"
    );
    assert!(
        out.contains("return SwiftRendererWrapperDefaultCapabilities(self).capabilities();"),
        "omitted host method must run the trait default through the delegate:\n{out}"
    );
}
