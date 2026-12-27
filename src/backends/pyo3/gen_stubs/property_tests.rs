//! Attributes the native module exposes through getters alone are read-only properties.

use super::{gen_type_stub, property_stub};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};

fn render(fields: &[&str], emit_docstrings: bool) -> String {
    let typ = TypeDef {
        name: "Options".into(),
        fields: fields
            .iter()
            .map(|name| FieldDef {
                name: (*name).to_string(),
                ty: TypeRef::String,
                doc: "The value.".into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    gen_type_stub(
        &typ,
        &ApiSurface::default(),
        &ResolvedCrateConfig::default(),
        &std::collections::HashSet::new(),
        &super::OptionsFieldBridges::default(),
        emit_docstrings,
        &std::collections::HashMap::new(),
    )
}

#[test]
fn a_struct_field_is_a_read_only_property() {
    let stub = render(&["label"], false);

    assert!(
        stub.contains("    @property\n    def label(self) -> str: ...\n"),
        "{stub}"
    );
    assert!(!stub.contains("    label: str\n"), "{stub}");
}

#[test]
fn a_documented_property_holds_its_docstring_as_its_body() {
    let stub = render(&["label"], true);

    assert!(
        stub.contains("    @property\n    def label(self) -> str:\n        \"\"\"The value.\"\"\"\n"),
        "{stub}"
    );
}

#[test]
fn a_member_named_property_does_not_shadow_the_decorator() {
    let stub = render(&["property", "size"], false);

    assert!(
        stub.contains("    @builtins.property\n    def size(self) -> str: ..."),
        "{stub}"
    );
    assert!(!stub.contains("    @property\n"), "{stub}");
    assert_eq!(
        property_stub("property", "size", "str", None),
        "    @property\n    def size(self) -> str: ..."
    );
}
