//! `#[doc(hidden)]` items are hidden by rustdoc and stay off every reference page, the Rust one
//! included, while `alef(skip)` items are still public Rust and stay on the Rust page.

use super::*;
use crate::core::ir::{
    DefaultValue, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, MethodDef, ReceiverKind, ServiceDef,
};

fn excluded_type(name: &str, reason: &str) -> TypeDef {
    TypeDef {
        binding_excluded: true,
        binding_exclusion_reason: Some(reason.to_string()),
        ..empty_type(name)
    }
}

fn excluded_field(name: &str, reason: &str) -> FieldDef {
    FieldDef {
        binding_excluded: true,
        binding_exclusion_reason: Some(reason.to_string()),
        ..make_field(name, TypeRef::String, false, None)
    }
}

fn method(name: &str) -> MethodDef {
    MethodDef {
        receiver: Some(ReceiverKind::Ref),
        ..make_method(name, vec![], TypeRef::Unit, false, false, None)
    }
}

fn variant(name: &str, reason: Option<&str>) -> EnumVariant {
    EnumVariant {
        name: name.to_string(),
        binding_excluded: reason.is_some(),
        binding_exclusion_reason: reason.map(str::to_string),
        ..EnumVariant::default()
    }
}

fn api_with_hidden_and_skipped_items() -> ApiSurface {
    let mut api = make_minimal_api("1.0.0");

    let mut options = empty_type("TextOptions");
    options.fields = vec![
        make_field("visible_field", TypeRef::String, false, None),
        excluded_field("hidden_field", "doc(hidden)"),
        excluded_field("skipped_field", "alef(skip)"),
        // No variant is marked default, so the Default column falls back to a listed one. ~keep
        FieldDef {
            typed_default: Some(DefaultValue::Empty),
            ..make_field("mode", TypeRef::Named("Mode".to_string()), false, None)
        },
        FieldDef {
            typed_default: Some(DefaultValue::EnumVariant("Mode::Concealed".to_string())),
            ..make_field("explicit_mode", TypeRef::Named("Mode".to_string()), false, None)
        },
    ];
    options.has_default = true;
    options.methods = vec![
        method("visible_method"),
        MethodDef {
            binding_excluded: true,
            binding_exclusion_reason: Some("doc(hidden)".to_string()),
            ..method("hidden_method")
        },
    ];
    api.types = vec![
        options,
        excluded_type("HiddenSwitches", "doc(hidden)"),
        excluded_type("SkippedSwitches", "alef(skip)"),
        // Binding projection keeps a service owner even though it is excluded. ~keep
        excluded_type("HiddenService", "doc(hidden)"),
    ];
    api.services = vec![ServiceDef {
        name: "HiddenService".to_string(),
        rust_path: "mylib::HiddenService".to_string(),
        constructor: method("new"),
        configurators: vec![],
        registrations: vec![],
        entrypoints: vec![],
        doc: String::new(),
        cfg: None,
    }];

    let mut hidden_function = make_function("hidden_call", vec![], TypeRef::Unit, false, None);
    hidden_function.binding_excluded = true;
    hidden_function.binding_exclusion_reason = Some("doc(hidden)".to_string());
    api.functions = vec![hidden_function];

    api.enums = vec![EnumDef {
        name: "Mode".to_string(),
        rust_path: "mylib::Mode".to_string(),
        variants: vec![
            variant("Concealed", Some("doc(hidden)")),
            variant("Visible", None),
            variant("RetainedMode", Some("alef(skip)")),
        ],
        ..EnumDef::default()
    }];
    api.errors = vec![ErrorDef {
        exception_base: None,
        name: "LoadError".to_string(),
        rust_path: "mylib::LoadError".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            ErrorVariant {
                name: "Missing".to_string(),
                ..ErrorVariant::default()
            },
            ErrorVariant {
                name: "Undisclosed".to_string(),
                doc_hidden: true,
                ..ErrorVariant::default()
            },
        ],
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }];
    api
}

#[test]
fn doc_hidden_items_are_omitted_from_every_reference_page() {
    let config = config_from_toml(
        r#"
[workspace]
languages = ["python", "rust"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]
"#,
    );
    let files = generate_docs(
        &api_with_hidden_and_skipped_items(),
        &config,
        &[Language::Python, Language::Rust],
        "out",
    )
    .unwrap();

    for file in &files {
        for hidden in [
            "HiddenSwitches",
            "hidden_field",
            "hidden_method",
            "hidden_call",
            "Concealed",
            "CONCEALED",
            "Undisclosed",
            "UNDISCLOSED",
            "HiddenService",
        ] {
            assert!(
                !file.content.contains(hidden),
                "{} must not document the doc(hidden) `{hidden}`; got:\n{}",
                file.path.display(),
                file.content
            );
        }
    }

    let rust = doc_content(&files, "api-rust");
    for listed in [
        "TextOptions",
        "visible_field",
        "visible_method",
        "Visible",
        "SkippedSwitches",
        "skipped_field",
        "RetainedMode",
        "Missing",
    ] {
        assert!(
            rust.contains(listed),
            "rust page must document `{listed}`; got:\n{rust}"
        );
    }
    let errors = doc_content(&files, "errors");
    assert!(
        errors.contains("Missing"),
        "errors page must keep the visible variant; got:\n{errors}"
    );
    let python = doc_content(&files, "api-python");
    for absent in ["SkippedSwitches", "skipped_field"] {
        assert!(
            !python.contains(absent),
            "python page must not document `{absent}`; got:\n{python}"
        );
    }
}
