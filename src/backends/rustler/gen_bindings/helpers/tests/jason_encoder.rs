use super::super::*;
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};
use ahash::AHashSet;

/// A flat `NifStruct` enum decodes to a map, which Jason cannot encode (a struct without an
/// implementation is a `Protocol.UndefinedError`). The generated encoder must emit the serde
/// representation instead: the bare wire string for an externally tagged unit variant, and
/// `{"Variant": payload}` for a data variant.
#[test]
fn gen_elixir_enum_module_flat_data_enum_jason_encoder_matches_external_serde_shape() {
    let def = EnumDef {
        name: "AuthHeaderFormat".to_string(),
        rust_path: "my_crate::AuthHeaderFormat".to_string(),
        variants: vec![
            EnumVariant {
                name: "Bearer".to_string(),
                is_default: true,
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "ApiKey".to_string(),
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                is_tuple: true,
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "None".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    };

    let result = gen_elixir_enum_module(&def, "SampleCrate");

    assert!(
        result.contains("defimpl Jason.Encoder, for: SampleCrate.AuthHeaderFormat"),
        "a flat NifStruct enum needs a Jason.Encoder; got:\n{result}"
    );
    assert!(
        result.contains(
            "def encode(%{type: \"Bearer\"}, opts) do\n      Jason.Encoder.encode(\"Bearer\", opts)\n    end"
        ),
        "an external unit variant is the bare wire string; got:\n{result}"
    );
    assert!(
        result.contains(
            "def encode(%{type: \"ApiKey\", api_key: payload}, opts) do\n      \
             Jason.Encoder.encode(%{\"ApiKey\" => payload}, opts)\n    end"
        ),
        "an external data variant is `{{\"Variant\" => payload}}`; got:\n{result}"
    );
    assert!(
        result.contains("def encode(%{type: \"None\"}, opts) do"),
        "every unit variant needs a clause so the catch-all cannot mis-encode it; got:\n{result}"
    );
}

/// Internally tagged serde puts the variant under the tag object; the flat map's discriminator
/// is already that tag, but `wire_value/1` only returns its string. The encoder must build the
/// discriminator object and flatten a data variant's payload beside the tag.
#[test]
fn gen_elixir_enum_module_flat_data_enum_jason_encoder_uses_discriminator_object() {
    let def = EnumDef {
        name: "FormatMetadata".to_string(),
        rust_path: "my_crate::FormatMetadata".to_string(),
        serde_tag: Some("format_type".to_string()),
        variants: vec![
            EnumVariant {
                name: "Native".to_string(),
                is_default: true,
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Pdf".to_string(),
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::Named("PdfMetadata".to_string()),
                    ..FieldDef::default()
                }],
                is_tuple: true,
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    };

    let result = gen_elixir_enum_module(&def, "SampleCrate");

    assert!(
        result.contains(
            "def encode(%{format_type: \"Native\"}, opts) do\n      \
             Jason.Encoder.encode(%{\"format_type\" => \"Native\"}, opts)\n    end"
        ),
        "an internally tagged unit variant is the discriminator object; got:\n{result}"
    );
    assert!(
        result.contains(
            "def encode(%{format_type: \"Pdf\", pdf: payload}, opts) do\n      \
             Jason.Encoder.encode(merge_payload(%{\"format_type\" => \"Pdf\"}, payload), opts)\n    end"
        ),
        "an internally tagged data variant flattens its payload beside the tag; got:\n{result}"
    );
    assert!(
        result.contains("Jason.encode_to_iodata!()")
            && result.contains("Jason.decode!()")
            && !result.contains("Map.from_struct"),
        "the flatten helper must re-encode the payload through its own Jason.Encoder so a \
         payload encoder that differs from the raw struct is preserved; got:\n{result}"
    );
}

/// `EnumVariant::serde_untagged` overrides the container representation for that variant only.
/// An externally tagged enum's untagged data variant is the payload alone, never
/// `{"Text": payload}`.
#[test]
fn gen_elixir_enum_module_flat_data_enum_jason_encoder_honours_variant_untagged() {
    let mut untagged_text = EnumVariant {
        name: "Text".to_string(),
        fields: vec![FieldDef {
            name: "_0".to_string(),
            ty: TypeRef::String,
            ..FieldDef::default()
        }],
        is_tuple: true,
        ..EnumVariant::default()
    };
    untagged_text.serde_untagged = true;
    let def = EnumDef {
        name: "Content".to_string(),
        rust_path: "my_crate::Content".to_string(),
        variants: vec![
            EnumVariant {
                name: "Empty".to_string(),
                is_default: true,
                ..EnumVariant::default()
            },
            untagged_text,
        ],
        ..EnumDef::default()
    };

    let result = gen_elixir_enum_module(&def, "SampleCrate");

    assert!(
        result.contains(
            "def encode(%{type: \"Text\", text: payload}, opts) do\n      \
             Jason.Encoder.encode(payload, opts)\n    end"
        ),
        "a variant-level serde_untagged data variant is the payload alone; got:\n{result}"
    );
    assert!(
        !result.contains("%{\"Text\" => payload}"),
        "the container's external shape must not wrap an untagged variant; got:\n{result}"
    );
}

/// A struct without a Rust `Default` still mirrors a plain Elixir struct (a map at runtime),
/// which Jason cannot encode without an implementation. Every non-opaque struct module needs
/// its `Jason.Encoder`, and `serde_json::Value` fields arrive as JSON strings from Rustler so
/// the encoder must decode them before handing the map to Jason.
#[test]
fn gen_elixir_struct_module_encodes_without_default_and_decodes_json_fields() {
    let typ = crate::core::ir::TypeDef {
        name: "Response".to_string(),
        rust_path: "my_crate::Response".to_string(),
        has_default: false,
        has_serde: true,
        fields: vec![
            FieldDef {
                name: "payload".to_string(),
                ty: TypeRef::Json,
                ..FieldDef::default()
            },
            FieldDef {
                name: "extra".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::Json)),
                optional: true,
                ..FieldDef::default()
            },
        ],
        ..Default::default()
    };
    let code = gen_elixir_struct_module(
        &typ,
        "SampleCrate",
        &std::collections::HashMap::new(),
        &AHashSet::new(),
        &AHashSet::new(),
        &AHashSet::new(),
    );
    assert!(
        code.contains("defimpl Jason.Encoder do"),
        "a struct without Default still needs a Jason.Encoder:\n{code}"
    );
    assert!(
        code.contains("when key in [:payload, :extra] and is_binary(json)")
            && code.contains("{key, Jason.decode!(json)}"),
        "JSON fields must be decoded before Jason encodes them:\n{code}"
    );
}

/// A non-flat data enum is an atom or `{variant, payload}` tuple at runtime, which Jason
/// cannot encode. It exposes `to_json/1`; a struct containing that enum must route its field
/// through the enum's helper inside its own encoder (including through Option/Vec wrappers).
#[test]
fn nonflat_tagged_enum_exposes_to_json_and_struct_encoder_uses_it() {
    let enum_def = EnumDef {
        name: "Policy".to_string(),
        rust_path: "my_crate::Policy".to_string(),
        variants: vec![
            EnumVariant {
                name: "Allow".to_string(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Deny".to_string(),
                fields: vec![FieldDef {
                    name: "reason".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                is_tuple: false,
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    };
    let enum_code = gen_elixir_enum_module(&enum_def, "SampleCrate");
    assert!(
        enum_code.contains("def to_json(:allow), do: \"Allow\""),
        "unit variant must encode to its serde wire string:\n{enum_code}"
    );
    assert!(
        enum_code.contains("def to_json({:deny, payload}) do"),
        "data variant must encode its tagged object:\n{enum_code}"
    );

    let mut json_enums = AHashSet::new();
    json_enums.insert("Policy".to_string());
    let typ = crate::core::ir::TypeDef {
        name: "Settings".to_string(),
        rust_path: "my_crate::Settings".to_string(),
        has_default: false,
        has_serde: true,
        fields: vec![FieldDef {
            name: "policy".to_string(),
            ty: TypeRef::Named("Policy".to_string()),
            ..FieldDef::default()
        }],
        ..Default::default()
    };
    let code = gen_elixir_struct_module(
        &typ,
        "SampleCrate",
        &std::collections::HashMap::new(),
        &AHashSet::new(),
        &AHashSet::new(),
        &json_enums,
    );
    assert!(
        code.contains("SampleCrate.Policy.to_json(value)"),
        "struct encoder must convert non-flat enum fields with the enum's to_json/1:\n{code}"
    );
}

fn event_enum() -> EnumDef {
    let field = |name: &str, ty: TypeRef| FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    };
    EnumDef {
        name: "Event".to_string(),
        rust_path: "my_crate::Event".to_string(),
        rename_all_fields: Some("camelCase".to_string()),
        variants: vec![
            EnumVariant {
                name: "Text".to_string(),
                fields: vec![field("_0", TypeRef::String)],
                is_tuple: true,
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Data".to_string(),
                fields: vec![
                    field("reason_code", TypeRef::String),
                    field("payload", TypeRef::Json),
                    field("raw", TypeRef::Optional(Box::new(TypeRef::Bytes))),
                    field("policies", TypeRef::Vec(Box::new(TypeRef::Named("Policy".to_string())))),
                ],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn event_module() -> String {
    let json_enums: AHashSet<String> = ["Event".to_string(), "Policy".to_string()].into_iter().collect();
    gen_elixir_enum_module_with_known_types(
        &event_enum(),
        "SampleCrate",
        &AHashSet::new(),
        "my_crate",
        None,
        &json_enums,
    )
}

#[test]
fn nonflat_enum_payload_keys_follow_rename_all_fields() {
    let code = event_module();
    assert!(code.contains(":reason_code => \"reasonCode\""), "{code}");
}

#[test]
fn nonflat_enum_tuple_payload_is_unwrapped_before_tagging() {
    let code = event_module();
    assert!(
        code.contains("%{\"Text\" => __alef_tuple_payload(__alef_wire_payload(payload, %{}, %{}), [\"_0\"])}"),
        "{code}"
    );
}

#[test]
fn nonflat_enum_payload_values_are_converted_for_json() {
    let code = event_module();
    assert!(code.contains(":payload => fn alef_value ->"), "{code}");
    assert!(code.contains("Jason.decode!(alef_value)"), "{code}");
    assert!(code.contains(":binary.bin_to_list(alef_value)"), "{code}");
    assert!(code.contains("SampleCrate.Policy.to_json(alef_item)"), "{code}");
    assert!(
        !code.contains("defp __alef_merge_tag"),
        "an externally tagged enum must not carry an unused private helper:\n{code}"
    );
}

#[test]
fn enum_whose_data_variants_are_all_dropped_still_exposes_to_json() {
    let def = EnumDef {
        name: "State".to_string(),
        rust_path: "dep_crate::State".to_string(),
        variants: vec![
            EnumVariant {
                name: "Ready".to_string(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Detailed".to_string(),
                cfg: Some(r#"feature = "detail""#.to_string()),
                fields: vec![FieldDef {
                    name: "message".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    };
    let code = gen_elixir_enum_module_with_known_types(
        &def,
        "SampleCrate",
        &AHashSet::new(),
        "my_crate",
        Some(&[]),
        &AHashSet::new(),
    );
    assert!(code.contains("def to_json(:ready), do: \"Ready\""), "{code}");
    assert!(!code.contains("detailed"), "{code}");
}

#[test]
fn optional_container_field_does_not_bind_an_unused_variable() {
    let json_enums: AHashSet<String> = ["Policy".to_string()].into_iter().collect();
    let typ = crate::core::ir::TypeDef {
        name: "Settings".to_string(),
        rust_path: "my_crate::Settings".to_string(),
        has_serde: true,
        fields: vec![FieldDef {
            name: "policies".to_string(),
            ty: TypeRef::Vec(Box::new(TypeRef::Named("Policy".to_string()))),
            optional: true,
            ..FieldDef::default()
        }],
        ..Default::default()
    };
    let code = gen_elixir_struct_module(
        &typ,
        "SampleCrate",
        &std::collections::HashMap::new(),
        &AHashSet::new(),
        &AHashSet::new(),
        &json_enums,
    );
    assert!(code.contains("_ -> Enum.map(value,"), "{code}");
    assert!(!code.contains("alef_value -> Enum.map(value"), "{code}");
}
