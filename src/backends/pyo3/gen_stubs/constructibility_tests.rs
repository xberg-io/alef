//! A stub lets a type checker construct exactly the classes the native module can construct.

use super::{NOT_CONSTRUCTIBLE_INIT, gen_stubs};
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, MethodDef, ParamDef, TypeDef, TypeRef};

fn render(api: &ApiSurface) -> String {
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = ['python']\n[[crates]]\nname = 'test-lib'\nsources = []\n\
         [crates.python]\nmodule_name = 'test_lib'\n",
    )
    .expect("configuration");
    let config = config.resolve().expect("resolved configuration").remove(0);
    gen_stubs(api, &[], &config, &ahash::AHashSet::default()).expect("stubs")
}

/// The body of `class name`, up to the next top-level line.
fn class_body(stub: &str, name: &str) -> String {
    let header = format!("class {name}:");
    let start = stub.find(&header).unwrap_or_else(|| panic!("no {header}:\n{stub}"));
    let body = stub[start..].lines().skip(1);
    body.take_while(|line| line.is_empty() || line.starts_with(' '))
        .collect::<Vec<_>>()
        .join("\n")
}

fn static_new(owner: &str) -> MethodDef {
    MethodDef {
        name: "new".into(),
        params: vec![ParamDef {
            name: "limit".into(),
            ty: TypeRef::String,
            optional: true,
            ..Default::default()
        }],
        return_type: TypeRef::Named(owner.into()),
        is_static: true,
        ..Default::default()
    }
}

fn field(name: &str) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty: TypeRef::String,
        ..Default::default()
    }
}

#[test]
fn a_class_without_a_native_constructor_takes_no_call() {
    let opaque = TypeDef {
        name: "Handle".into(),
        is_opaque: true,
        ..Default::default()
    };
    let explicit_new = TypeDef {
        name: "Sized".into(),
        fields: vec![field("side")],
        methods: vec![static_new("Sized")],
        ..Default::default()
    };
    let fieldless = TypeDef {
        name: "Fieldless".into(),
        ..Default::default()
    };
    let wire_less_enum = EnumDef {
        name: "Plain".into(),
        variants: vec![EnumVariant {
            name: "One".into(),
            fields: vec![field("key")],
            ..Default::default()
        }],
        ..Default::default()
    };
    let api = ApiSurface {
        types: vec![opaque, explicit_new, fieldless],
        enums: vec![wire_less_enum],
        ..Default::default()
    };

    let stub = render(&api);

    for name in ["Handle", "Sized", "Fieldless", "Plain"] {
        let body = class_body(&stub, name);
        assert!(body.contains(NOT_CONSTRUCTIBLE_INIT), "{name}:\n{stub}");
        assert_eq!(body.matches("def __init__(").count(), 1, "{name}:\n{stub}");
    }
    assert!(stub.contains("from typing import Any, Never\n"), "{stub}");
}

#[test]
fn a_registration_variant_type_takes_the_arguments_of_its_new() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "Builder".into(),
            is_opaque: true,
            is_variant_wrapper: true,
            methods: vec![static_new("Builder")],
            ..Default::default()
        }],
        ..Default::default()
    };

    let stub = render(&api);

    assert!(
        stub.contains("    def __init__(self, limit: str | None) -> None: ..."),
        "{stub}"
    );
    assert!(!stub.contains("Never"), "{stub}");
}

#[test]
fn a_class_with_a_native_constructor_keeps_it() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "Options".into(),
            fields: vec![field("label")],
            doc: "Never empty.".into(),
            ..Default::default()
        }],
        ..Default::default()
    };

    let stub = render(&api);

    assert!(stub.contains("def __init__(self, label: str) -> None: ..."), "{stub}");
    assert!(!stub.contains("from typing import"), "{stub}");
}
