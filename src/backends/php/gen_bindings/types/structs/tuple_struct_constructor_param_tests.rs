//! A one-field tuple struct ("structural newtype") keeps its positional field in the IR as `_0`.
//! `to_php_name` strips the underscore and leaves the bare index `0`, which is not an identifier,
//! so the generated `#[php(constructor)]` used to open with `0: &Child` and the emitted crate did
//! not compile (#1082). These tests pin the generated name, the `Self { .. }` initialiser that
//! consumes it, and the absence of a positional index in parameter position.

use super::*;
use crate::backends::php::type_map::PhpMapper;
use crate::codegen::naming::{IdentifierContext, is_valid_identifier_for};
use crate::core::config::Language;

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn mapper() -> PhpMapper {
    PhpMapper {
        enum_names: AHashSet::new(),
        data_enum_names: AHashSet::new(),
        untagged_data_enum_names: AHashSet::new(),
        json_string_enum_names: AHashSet::new(),
        debug_enum_names: Default::default(),
        checked_return_names: Default::default(),
    }
}

fn newtype(fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: "Wrapper".to_string(),
        rust_path: "test_lib::Wrapper".to_string(),
        fields,
        has_serde: true,
        ..Default::default()
    }
}

fn generate(typ: &TypeDef) -> String {
    gen_struct_methods_with_exclude(
        typ,
        &mapper(),
        true,
        "test_lib",
        &AHashSet::new(),
        &AHashSet::new(),
        &[],
        &[],
        &AHashSet::new(),
        &[],
        &AHashSet::new(),
        &[],
    )
    .expect("struct methods generate")
}

fn constructor(out: &str) -> &str {
    out.split("#[php(constructor)]")
        .nth(1)
        .unwrap_or_else(|| panic!("no #[php(constructor)] fn emitted:\n{out}"))
}

/// The parameter names of the emitted constructor, in signature order.
fn constructor_param_names(ctor: &str) -> Vec<&str> {
    let after_open = ctor
        .split("pub fn new(")
        .nth(1)
        .unwrap_or_else(|| panic!("constructor has no `pub fn new(` block:\n{ctor}"));
    let params = after_open
        .split(") ->")
        .next()
        .unwrap_or_else(|| panic!("constructor signature has no return type:\n{ctor}"));
    params
        .split(',')
        .map(|param| param.split(':').next().unwrap_or_default().trim())
        .filter(|name| !name.is_empty())
        .collect()
}

#[test]
fn one_field_tuple_struct_gets_a_valid_parameter_name_and_initialises_the_field() {
    let out = generate(&newtype(vec![field("_0", TypeRef::Named("Child".to_string()))]));
    let ctor = constructor(&out);

    assert!(
        ctor.contains("value: &Child"),
        "the positional field must be a named, by-reference parameter:\n{ctor}"
    );
    assert!(
        ctor.contains("Self { _0: value.clone() }"),
        "the initialiser must still key the mirror field by its IR name and read the parameter:\n{ctor}"
    );
    for name in constructor_param_names(ctor) {
        assert!(
            is_valid_identifier_for(Language::Rust, name, IdentifierContext::InternalRust),
            "generated constructor parameter `{name}` is not a valid Rust identifier:\n{ctor}"
        );
    }
}

/// The bug itself: the positional IR name rendered as a bare index used to reach the signature as
/// `0: &Child`. A valid-name check on its own would still pass if the emitter silently dropped the
/// field, so this asserts both that the index is gone and that the field's value is still wired.
#[test]
fn no_positional_index_survives_as_a_constructor_parameter_name() {
    let out = generate(&newtype(vec![field("_0", TypeRef::Named("Child".to_string()))]));
    let ctor = constructor(&out);

    assert!(
        !ctor.contains("\n    0:"),
        "a positional field must never render its index as a parameter name:\n{ctor}"
    );
    assert!(
        !constructor_param_names(ctor).contains(&"0"),
        "the constructor's parameter list must not contain `0`:\n{ctor}"
    );
    assert!(
        !ctor.contains("_0: 0"),
        "the initialiser must not read the parameter by its index:\n{ctor}"
    );
}
