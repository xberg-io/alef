use super::*;

fn named_vec_param(name: &str, type_name: &str, optional: bool, is_ref: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Named(type_name.to_string()))),
        optional,
        is_ref,
        ..Default::default()
    }
}

#[test]
fn test_param_to_bridge_vec_named_encodes_per_element_owned() {
    let p = named_vec_param("entries", "SinkStats", false, false);
    let line = inbound_param_to_bridge(&p).expect("Vec<Named> param needs a bridge line");

    assert_eq!(
        line,
        "let __alef_entries_json = entries.iter().map(|e| ::serde_json::to_string(e)\
             .expect(\"serializable param entries element\")).collect::<Vec<String>>();"
    );
}

#[test]
fn test_param_to_bridge_vec_named_encodes_per_element_ref() {
    let p = named_vec_param("entries", "SinkStats", false, true);
    let line = inbound_param_to_bridge(&p).expect("Vec<Named> param needs a bridge line");

    assert!(
        line.contains(".iter().map(|e| ::serde_json::to_string(e)"),
        "got: {line}"
    );
    assert!(
        !line.contains("to_string(&e)"),
        "an element borrow must not be re-borrowed: {line}"
    );
}

#[test]
fn test_param_to_bridge_vec_named_encodes_per_element_optional() {
    let p = named_vec_param("entries", "SinkStats", true, false);
    let line = inbound_param_to_bridge(&p).expect("Vec<Named> param needs a bridge line");

    assert!(
        line.starts_with("let __alef_entries_json = entries.as_ref().map(|v| v.iter().map(|e|"),
        "got: {line}"
    );
    assert!(line.ends_with("collect::<Vec<String>>());"), "got: {line}");
}

/// A whole-Vec `serde_json::to_string` would produce one `String`, not the `Vec<String>`
/// the extern "Swift" declaration expects (alef-tasks #308).
#[test]
fn test_param_to_bridge_vec_named_is_not_a_single_blob() {
    let p = named_vec_param("entries", "SinkStats", false, false);
    let line = inbound_param_to_bridge(&p).expect("Vec<Named> param needs a bridge line");

    assert!(
        !line.contains("::serde_json::to_string(&entries)"),
        "must not serialize the whole Vec as one blob: {line}"
    );
}

fn stats_history_method() -> MethodDef {
    MethodDef {
        name: "stats_history".to_string(),
        return_type: TypeRef::Vec(Box::new(TypeRef::Named("SinkStats".to_string()))),
        ..Default::default()
    }
}

/// alef-tasks #308: before the fix, `needs_inbound_json_bridge(Vec<Named>)` was `false`, so
/// the method fell through to a bare passthrough of `call_expr` -- which the extern block
/// declares `Vec<String>` -- into an impl return type of `Vec<SinkStats>`. That is a type
/// mismatch the SwiftPM gate cannot see because it never compiles this generator's Rust
/// output.
#[test]
fn test_emit_inbound_method_impl_vec_named_return_decodes_per_element() {
    let method = stats_history_method();
    let api = ApiSurface::default();
    let mut out = String::new();

    emit_inbound_method_impl(
        &mut out,
        &method,
        "document_sink",
        "",
        "DocumentSink",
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
        out.contains("__strings"),
        "expected the per-element decode helper, got:\n{out}"
    );
    assert!(
        out.contains(".map(|s| ::serde_json::from_str::<fixture_core::SinkStats>(&s))"),
        "expected each element decoded on its own, got:\n{out}"
    );
    assert!(
        out.contains("::std::result::Result<Vec<fixture_core::SinkStats>, _>"),
        "expected the collected native Vec<T>, got:\n{out}"
    );
    assert!(
        out.contains("tracing::warn!") && out.contains("returning default") && out.contains("Default::default()"),
        "an undecodable reply must log and return the default, got:\n{out}"
    );
    assert!(
        !out.contains(".expect(\"swift document_sink.stats_history"),
        "an undecodable reply must not panic, got:\n{out}"
    );
    assert!(
        !out.contains("let json = self.inner.alef_stats_history();"),
        "must not treat Vec<String> as a single JSON blob, got:\n{out}"
    );
}

fn optional_stats_history_method() -> MethodDef {
    MethodDef {
        name: "stats_history".to_string(),
        return_type: TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Named(
            "SinkStats".to_string(),
        ))))),
        ..Default::default()
    }
}

/// alef-tasks #333: before the fix, `is_vec_of_named(Optional<Vec<Named>>)` was `false` (it
/// only matches a bare `Vec<Named>`), so the method fell through to
/// `needs_inbound_json_bridge` -- `true` for any `Optional(_)` -- and rendered
/// `inbound_method_json_return.rs.jinja`, which binds `call_expr` to a `let json: String`
/// and calls `serde_json::from_str` on it. The extern block declares
/// `Option<Vec<String>>` for this shape (`inbound_bridge_type`), not `String`, so `let json
/// = self.inner.alef_stats_history();` would not type-check. This is exactly the kind of
/// generator-output type mismatch the SwiftPM compile gate cannot see, since that gate never
/// compiles this generator's Rust output -- only these string assertions catch it.
#[test]
fn test_emit_inbound_method_impl_optional_vec_named_return_decodes_per_element() {
    let method = optional_stats_history_method();
    let api = ApiSurface::default();
    let mut out = String::new();

    emit_inbound_method_impl(
        &mut out,
        &method,
        "document_sink",
        "",
        "DocumentSink",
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
        out.contains("__strings"),
        "expected the per-element decode helper, got:\n{out}"
    );
    assert!(
        out.contains("Some(__strings) => {"),
        "expected the Option case wrapper around the per-element decode, got:\n{out}"
    );
    assert!(
        out.contains(".map(|s| ::serde_json::from_str::<fixture_core::SinkStats>(&s))"),
        "expected each present element decoded on its own, got:\n{out}"
    );
    assert!(
        out.contains("::std::result::Result<Vec<fixture_core::SinkStats>, _>"),
        "expected the collected native Vec<T> inside the Option, got:\n{out}"
    );
    assert!(
        out.contains("tracing::warn!") && out.contains("returning default") && out.contains("Default::default()"),
        "an undecodable reply must log and return the default, got:\n{out}"
    );
    assert!(
        !out.contains(".expect(\"swift document_sink.stats_history"),
        "an undecodable reply must not panic, got:\n{out}"
    );
    assert!(
        !out.contains("let json = self.inner.alef_stats_history();"),
        "must not treat Option<Vec<String>> as a single JSON blob, got:\n{out}"
    );
}

/// #1125: an infallible method returning a JSON-marshalled DTO used to `.expect` the
/// decoded reply and panic on JSON the core type rejects. It must log and return the
/// default instead, like the other bridges.
#[test]
fn test_emit_inbound_method_impl_scalar_dto_invalid_json_returns_default() {
    let method = MethodDef {
        name: "capabilities".to_string(),
        return_type: TypeRef::Named("SinkStats".to_string()),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "fixture_core".to_string(),
        types: vec![crate::core::ir::TypeDef {
            name: "SinkStats".to_string(),
            rust_path: "fixture_core::SinkStats".to_string(),
            has_default: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "document_sink",
        "",
        "DocumentSink",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &std::collections::HashSet::new(),
        "SwiftDocumentSinkWrapper",
    );

    assert!(
        out.contains("::serde_json::from_str::<fixture_core::SinkStats>(&json)"),
        "expected the DTO JSON decode, got:\n{out}"
    );
    assert!(
        out.contains("tracing::warn!") && out.contains("returning default") && out.contains("Default::default()"),
        "an undecodable DTO reply must log and return the default, got:\n{out}"
    );
    assert!(
        !out.contains(".expect(\"swift document_sink.capabilities returned invalid JSON\")"),
        "an undecodable DTO reply must not panic, got:\n{out}"
    );
}

/// #1125 follow-up: `Default::default()` only compiles when the return type implements
/// `Default`. A non-`Default` DTO must keep the explicit failing decode instead of emitting
/// code that cannot compile.
#[test]
fn test_emit_inbound_method_impl_non_default_dto_preserves_explicit_failure() {
    let method = MethodDef {
        name: "strict_stats".to_string(),
        return_type: TypeRef::Named("StrictStats".to_string()),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "fixture_core".to_string(),
        types: vec![crate::core::ir::TypeDef {
            name: "StrictStats".to_string(),
            rust_path: "fixture_core::StrictStats".to_string(),
            has_default: false,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "document_sink",
        "",
        "DocumentSink",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &std::collections::HashSet::new(),
        "SwiftDocumentSinkWrapper",
    );

    assert!(
        out.contains(".expect(\"swift document_sink.strict_stats returned invalid JSON\")"),
        "a non-Default DTO must preserve the explicit failure path, got:\n{out}"
    );
    assert!(
        !out.contains("Default::default()"),
        "a non-Default DTO must not emit Default::default(), got:\n{out}"
    );
    assert!(
        !out.contains("tracing::warn!"),
        "a non-Default DTO must not log a default fallback that cannot exist, got:\n{out}"
    );
}

/// A defaulted method whose return type lacks `Default` routes a decode failure through
/// the shared default delegate instead of panicking or emitting an impossible default.
#[test]
fn defaulted_non_default_dto_decode_failure_routes_to_delegate() {
    let method = MethodDef {
        name: "strict_stats".to_string(),
        return_type: TypeRef::Named("StrictStats".to_string()),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        has_default_impl: true,
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "fixture_core".to_string(),
        types: vec![crate::core::ir::TypeDef {
            name: "StrictStats".to_string(),
            rust_path: "fixture_core::StrictStats".to_string(),
            has_default: false,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut forwarded = std::collections::HashSet::new();
    forwarded.insert("strict_stats".to_string());
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "document_sink",
        "",
        "DocumentSink",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &forwarded,
        "SwiftDocumentSinkWrapper",
    );

    assert!(
        out.contains("tracing::warn!")
            && out.contains("SwiftDocumentSinkWrapperDefaultStrictStats(self).strict_stats()"),
        "a defaulted non-Default return must fall back through the default delegate, got:\n{out}"
    );
    assert!(
        !out.contains(".expect(\"swift document_sink.strict_stats returned invalid JSON\")"),
        "a defaulted method must not panic on a decode failure, got:\n{out}"
    );
    assert!(
        !out.contains("Default::default()"),
        "a non-Default return must not emit Default::default(), got:\n{out}"
    );
}

/// #1125 follow-up: enums carry `has_default` too; a non-`Default` enum return must not
/// emit `Default::default()`.
#[test]
fn test_emit_inbound_method_impl_non_default_enum_preserves_explicit_failure() {
    let method = MethodDef {
        name: "strict_mode".to_string(),
        return_type: TypeRef::Named("StrictMode".to_string()),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "fixture_core".to_string(),
        enums: vec![crate::core::ir::EnumDef {
            name: "StrictMode".to_string(),
            rust_path: "fixture_core::StrictMode".to_string(),
            has_default: false,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "document_sink",
        "",
        "DocumentSink",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &std::collections::HashSet::new(),
        "SwiftDocumentSinkWrapper",
    );

    assert!(
        out.contains(".expect(\"swift document_sink.strict_mode returned invalid JSON\")"),
        "a non-Default enum must preserve the explicit failure path, got:\n{out}"
    );
    assert!(
        !out.contains("Default::default()"),
        "a non-Default enum must not emit Default::default(), got:\n{out}"
    );
}

/// A `Default`-implementing enum still gets the #1125 decode-safe fallback.
#[test]
fn test_emit_inbound_method_impl_defaultable_enum_invalid_json_returns_default() {
    let method = MethodDef {
        name: "mode".to_string(),
        return_type: TypeRef::Named("Mode".to_string()),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "fixture_core".to_string(),
        enums: vec![crate::core::ir::EnumDef {
            name: "Mode".to_string(),
            rust_path: "fixture_core::Mode".to_string(),
            has_default: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut out = String::new();
    emit_inbound_method_impl(
        &mut out,
        &method,
        "document_sink",
        "",
        "DocumentSink",
        "fixture_core",
        &std::collections::HashMap::new(),
        "SinkError",
        false,
        &std::collections::HashSet::new(),
        &api,
        &std::collections::HashSet::new(),
        "SwiftDocumentSinkWrapper",
    );

    assert!(
        out.contains("tracing::warn!") && out.contains("Default::default()"),
        "a defaultable enum must log and return the default, got:\n{out}"
    );
}

/// #1121 follow-up: an async defaulted method taking an owned `String` used to move the
/// param into `spawn_blocking` while reusing it for the delegate fallback after `.await`
/// (E0382). Call args are bound to fresh locals before the closure.
#[test]
fn async_defaulted_method_keeps_owned_params_for_delegate_fallback() {
    let method = MethodDef {
        name: "echo".to_string(),
        params: vec![ParamDef {
            name: "message".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        return_type: TypeRef::String,
        is_async: true,
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        has_default_impl: true,
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "fixture_core".to_string(),
        ..Default::default()
    };
    let mut forwarded = std::collections::HashSet::new();
    forwarded.insert("echo".to_string());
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
        out.contains("let __alef_call_arg_message = message.clone();"),
        "owned param must be cloned into a fresh local before the closure, got:\n{out}"
    );
    assert!(
        out.contains("inner.alef_echo(__alef_call_arg_message)"),
        "the blocking task must call the shim with the moved local, got:\n{out}"
    );
    assert!(
        out.contains("return SwiftRendererWrapperDefaultEcho(self).echo(message).await;"),
        "delegate fallback must reuse the original parameter binding, got:\n{out}"
    );
    let binding_pos = out.find("let __alef_call_arg_message = message.clone();").unwrap();
    let closure_pos = out.find("spawn_blocking(move ||").unwrap();
    assert!(
        binding_pos < closure_pos,
        "fresh local must be bound before the move closure, got:\n{out}"
    );
}
