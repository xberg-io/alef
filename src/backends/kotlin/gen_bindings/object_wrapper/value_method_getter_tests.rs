use std::collections::{BTreeSet, HashMap, HashSet};

use super::dto::emit_type_with_imports;
use crate::backends::kotlin::gen_bindings::shared::ValueMethodBridge;
use crate::core::ir::{FieldDef, MethodDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};

const IGNORE: &str = "    @com.fasterxml.jackson.annotation.JsonIgnore\n";

fn method(name: &str, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        return_type,
        receiver: Some(ReceiverKind::Ref),
        ..Default::default()
    }
}

fn render(fields: &[(&str, TypeRef)], methods: Vec<MethodDef>) -> String {
    render_type(&vector(fields, methods))
}

fn vector(fields: &[(&str, TypeRef)], methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: "Vector".to_string(),
        rust_path: "demo::Vector".to_string(),
        fields: fields
            .iter()
            .map(|(name, ty)| FieldDef {
                name: (*name).to_string(),
                ty: ty.clone(),
                ..Default::default()
            })
            .collect(),
        methods,
        has_serde: true,
        ..Default::default()
    }
}

fn render_type(ty: &TypeDef) -> String {
    let serde_type_names = HashSet::from(["Vector"]);
    let mut out = String::new();
    emit_type_with_imports(
        ty,
        &mut out,
        &mut BTreeSet::new(),
        &HashMap::new(),
        &HashSet::new(),
        &HashSet::new(),
        Some(ValueMethodBridge {
            bridge_class: "DemoBridge",
            serde_type_names: &serde_type_names,
        }),
    );
    out
}

fn boolean() -> TypeRef {
    TypeRef::Primitive(PrimitiveType::Bool)
}

/// Jackson reads a zero-argument `isX(): Boolean` or `getX()` as a bean getter, and the method
/// serializes `this`, so an unannotated one recurses until the stack overflows.
#[test]
fn bean_getter_shaped_value_methods_are_hidden_from_jackson() {
    for (name, return_type, kotlin_name) in [
        ("is_empty", boolean(), "isEmpty"),
        ("get_label", TypeRef::String, "getLabel"),
        ("isolated", boolean(), "isolated"),
    ] {
        let out = render(&[("data", TypeRef::String)], vec![method(name, return_type)]);
        assert!(
            out.contains(&format!("{IGNORE}    fun {kotlin_name}()")),
            "{name} must be hidden from Jackson:\n{out}"
        );
    }
}

#[test]
fn value_methods_jackson_cannot_mistake_for_getters_stay_unannotated() {
    let out = render(
        &[("data", TypeRef::String)],
        vec![
            method("len", TypeRef::Primitive(PrimitiveType::U64)),
            method("is_kind", TypeRef::String),
            method("get", TypeRef::String),
        ],
    );
    assert!(!out.contains("JsonIgnore\n"), "{out}");
}

/// `@JsonIgnore` on `isEmpty()` drops the whole `empty` property unless the field names itself.
#[test]
fn a_field_sharing_an_ignored_getter_property_keeps_its_wire_name() {
    let out = render(&[("empty", boolean())], vec![method("is_empty", boolean())]);
    assert!(
        out.contains(
            "    @get:com.fasterxml.jackson.annotation.JsonProperty(\"empty\")\n\
             \x20   @param:com.fasterxml.jackson.annotation.JsonProperty(\"empty\")\n"
        ),
        "{out}"
    );
}

#[test]
fn an_explicit_wire_name_follows_the_containers_rename_all() {
    let fields = [("is_empty_flag", boolean()), ("n_widgets", boolean())];
    let mut ty = vector(&fields, vec![method("is_empty_flag", boolean())]);
    ty.serde_rename_all = Some("camelCase".to_string());

    let out = render_type(&ty);

    for wire_name in ["isEmptyFlag", "nWidgets"] {
        assert!(
            out.contains(&format!(
                "@param:com.fasterxml.jackson.annotation.JsonProperty(\"{wire_name}\")"
            )),
            "{wire_name}:\n{out}"
        );
    }
}
