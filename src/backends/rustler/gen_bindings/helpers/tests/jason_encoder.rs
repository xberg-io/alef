use super::super::*;
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};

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
