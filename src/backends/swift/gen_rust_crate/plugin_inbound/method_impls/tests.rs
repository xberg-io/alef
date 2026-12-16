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
