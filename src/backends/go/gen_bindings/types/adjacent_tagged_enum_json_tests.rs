use std::collections::HashSet;

use super::enums::{GoEnumRepresentation, gen_enum_type, go_enum_representation, go_struct_enum_tag_field};
use super::helpers::gen_adjacent_tagged_marshal_helper;
use super::structs::gen_struct_type;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeDef, TypeRef};
use crate::test_support::toolchain;

fn tuple_field(ty: TypeRef) -> FieldDef {
    FieldDef {
        name: "_0".to_string(),
        ty,
        ..FieldDef::default()
    }
}

fn named_field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    }
}

fn diff_line_enum() -> EnumDef {
    EnumDef {
        name: "DiffLine".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("text".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Context".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Added".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Removed".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "HunkBreak".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn heterogeneous_event_enum() -> EnumDef {
    EnumDef {
        name: "StreamEvent".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("camelCase".to_string()),
        variants: vec![
            EnumVariant {
                name: "TextMessage".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "ByteCount".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Primitive(PrimitiveType::U32))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "EndOfStream".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn recursive_tree_enum() -> EnumDef {
    EnumDef {
        name: "Tree".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Branch".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Vec(Box::new(TypeRef::Named("Tree".to_string()))))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Leaf".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn heterogeneous_tree_enum() -> EnumDef {
    EnumDef {
        name: "DynTree".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Branch".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Vec(Box::new(TypeRef::Named(
                    "DynTree".to_string(),
                ))))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Packet".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Named("Packet".to_string()))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Mapping".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Named("DynTree".to_string())),
                ))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Label".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Leaf".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn packet_struct_type() -> TypeDef {
    let mut child = named_field("child", TypeRef::Named("DynTree".to_string()));
    child.optional = true;
    TypeDef {
        name: "Packet".to_string(),
        rust_path: "sample::Packet".to_string(),
        has_serde: true,
        fields: vec![named_field("raw", TypeRef::Bytes), child],
        ..TypeDef::default()
    }
}

fn collection_event_enum() -> EnumDef {
    EnumDef {
        name: "CollectionEvent".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Items".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Vec(Box::new(TypeRef::String)))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Attrs".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Primitive(PrimitiveType::U32)),
                ))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Note".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Done".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn homogeneous_map_enum() -> EnumDef {
    EnumDef {
        name: "MapPayload".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("entries".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Values".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::String),
                ))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Empty".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn colliding_tag_enum() -> EnumDef {
    EnumDef {
        name: "MarshalTagEnum".to_string(),
        serde_tag: Some("marshal_json".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Text".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Empty".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn colliding_content_enum() -> EnumDef {
    EnumDef {
        name: "MarshalContentEnum".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("marshal_json".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Text".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Empty".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn colliding_unmarshal_enum() -> EnumDef {
    EnumDef {
        name: "UnmarshalCollisionEnum".to_string(),
        serde_tag: Some("unmarshal_json".to_string()),
        serde_content: Some("unmarshal_json_field".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Text".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::String)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Empty".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

#[test]
fn adjacent_tagged_homogeneous_enum_emits_validating_marshal_json() {
    let enum_def = diff_line_enum();
    assert_eq!(
        go_enum_representation(&enum_def),
        GoEnumRepresentation::AdjacentTaggedStruct
    );

    let generated = gen_enum_type(&enum_def, &[]);
    assert!(
        generated.contains("Text *string `json:\"text,omitempty\"`"),
        "homogeneous payload should use pointer field:\n{generated}"
    );
    assert!(
        generated.contains("func (value DiffLine) MarshalJSON() ([]byte, error)"),
        "MarshalJSON must use a value receiver so both value and pointer marshaling validate:\n{generated}"
    );

    let (marshal_part, unmarshal_part) = generated
        .split_once("func (value *DiffLine) UnmarshalJSON(")
        .expect("both MarshalJSON and UnmarshalJSON must be emitted");
    assert!(
        marshal_part.contains("func (value DiffLine) alefValidateAdjacentTagged() error")
            && marshal_part.contains("switch value.Kind {"),
        "validation method must switch on the tag field:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("case \"context\":")
            && marshal_part.contains("case \"added\":")
            && marshal_part.contains("case \"removed\":")
            && marshal_part.contains("case \"hunk_break\":"),
        "validation method must cover all renamed variants:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("if alefIsNilAdjacentPayload(value.Text) {")
            && marshal_part.contains("missing text for DiffLine variant %q"),
        "validation method must reject nil content (including typed/dereferenced nil) for payload variants:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("unknown DiffLine kind %q"),
        "validation method must reject unknown (including empty) tags:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("return alefMarshalAdjacentTagged(value)"),
        "MarshalJSON must delegate to shared reflection-rewrite helper:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("\tcase \"hunk_break\":\n\tdefault:"),
        "unit variant must not require non-nil content:\n{marshal_part}"
    );
    assert!(
        unmarshal_part.contains("unknown DiffLine kind %q"),
        "UnmarshalJSON must remain intact:\n{unmarshal_part}"
    );
}

#[test]
fn adjacent_tagged_heterogeneous_enum_emits_validating_marshal_json() {
    let enum_def = heterogeneous_event_enum();
    assert_eq!(
        go_enum_representation(&enum_def),
        GoEnumRepresentation::AdjacentTaggedStruct
    );

    let generated = gen_enum_type(&enum_def, &[]);
    assert!(
        generated.contains("Data any `json:\"data,omitempty\"`"),
        "heterogeneous payload should use any field:\n{generated}"
    );

    let (marshal_part, _) = generated
        .split_once("func (value *StreamEvent) UnmarshalJSON(")
        .expect("both MarshalJSON and UnmarshalJSON must be emitted");
    assert!(
        marshal_part.contains("func (value StreamEvent) MarshalJSON() ([]byte, error)"),
        "MarshalJSON must use a value receiver:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("case \"textMessage\":")
            && marshal_part.contains("case \"byteCount\":")
            && marshal_part.contains("case \"endOfStream\":"),
        "validation method must apply rename_all to variant wire names:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("if alefIsNilAdjacentPayload(value.Data) {")
            && marshal_part.contains("missing data for StreamEvent variant %q"),
        "validation method must reject nil/typed-nil content for payload variants:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("unknown StreamEvent kind %q"),
        "validation method must reject unknown tags:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("return alefMarshalAdjacentTagged(value)"),
        "MarshalJSON must delegate to shared reflection-rewrite helper:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("\tcase \"endOfStream\":\n\tdefault:"),
        "unit variant must not require non-nil content:\n{marshal_part}"
    );
}

#[test]
fn adjacent_tagged_enum_disambiguates_colliding_json_method_field_names() {
    let tag_collision = colliding_tag_enum();
    assert_eq!(
        go_struct_enum_tag_field(&tag_collision),
        Some(("MarshalJSONField".to_string(), "marshal_json"))
    );
    let generated_tag = gen_enum_type(&tag_collision, &[]);
    assert!(
        generated_tag.contains("MarshalJSONField string `json:\"marshal_json\"`"),
        "colliding tag field must be disambiguated while preserving JSON key:\n{generated_tag}"
    );
    assert!(
        !generated_tag.contains("\tMarshalJSON string"),
        "must not emit colliding MarshalJSON struct field:\n{generated_tag}"
    );
    assert!(
        generated_tag.contains("MarshalJSONField: \"text\"")
            && generated_tag.contains("switch value.MarshalJSONField {")
            && generated_tag.contains("switch decoded.MarshalJSONField {"),
        "constructors and marshalers must use the disambiguated tag field:\n{generated_tag}"
    );

    let content_collision = colliding_content_enum();
    let generated_content = gen_enum_type(&content_collision, &[]);
    assert!(
        generated_content.contains("MarshalJSONField *string `json:\"marshal_json,omitempty\"`"),
        "colliding content field must be disambiguated while preserving JSON key:\n{generated_content}"
    );
    assert!(
        generated_content.contains("alefIsNilAdjacentPayload(value.MarshalJSONField)")
            && generated_content.contains("if decoded.MarshalJSONField == nil"),
        "validators and unmarshalers must use disambiguated content field:\n{generated_content}"
    );

    let unmarshal_collision = colliding_unmarshal_enum();
    assert_eq!(
        go_struct_enum_tag_field(&unmarshal_collision),
        Some(("UnmarshalJSONField".to_string(), "unmarshal_json"))
    );
    let generated_unmarshal = gen_enum_type(&unmarshal_collision, &[]);
    assert!(
        generated_unmarshal.contains("UnmarshalJSONField string `json:\"unmarshal_json\"`")
            && generated_unmarshal
                .contains("UnmarshalJSONFieldField *string `json:\"unmarshal_json_field,omitempty\"`"),
        "tag and content collisions with UnmarshalJSON and each other must be disambiguated:\n{generated_unmarshal}"
    );

    let tuple_tagged = EnumDef {
        name: "TupleTaggedCollision".to_string(),
        serde_tag: Some("marshal_json".to_string()),
        variants: vec![EnumVariant {
            name: "First".to_string(),
            is_tuple: true,
            fields: vec![tuple_field(TypeRef::Named("Payload".to_string()))],
            ..EnumVariant::default()
        }],
        ..EnumDef::default()
    };
    assert_eq!(
        go_struct_enum_tag_field(&tuple_tagged),
        Some(("MarshalJSONField".to_string(), "marshal_json"))
    );
    let generated_tuple = gen_enum_type(&tuple_tagged, &[]);
    assert!(
        generated_tuple.contains("MarshalJSONField string `json:\"marshal_json\"`")
            && generated_tuple.contains("switch t.MarshalJSONField {"),
        "TupleTaggedStruct must use the same disambiguated tag field as go_struct_enum_tag_field:\n{generated_tuple}"
    );
}

#[test]
fn generate_bindings_emits_adjacent_tagged_helper_once_and_only_when_needed() {
    use crate::backends::go::GoBackend;
    use crate::core::Backend;
    use crate::core::config::NewAlefConfig;

    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ffi", "go"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.ffi]
prefix = "test"
[crates.go]
module = "github.com/test/test-lib"
"#,
    )
    .unwrap();
    let config = cfg.resolve().unwrap().remove(0);

    let api_with_two = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        enums: vec![diff_line_enum(), heterogeneous_event_enum()],
        ..Default::default()
    };
    let files = GoBackend.generate_bindings(&api_with_two, &config).unwrap();
    let binding = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("binding.go"))
        .expect("binding.go present");
    assert_eq!(
        binding.content.matches("func alefMarshalAdjacentTagged(").count(),
        1,
        "shared helper must be emitted exactly once even with multiple adjacent-tagged enums"
    );
    assert!(
        binding.content.contains("\"encoding\"")
            && binding.content.contains("\"encoding/json\"")
            && binding.content.contains("\"reflect\"")
            && binding.content.contains("\"sync\""),
        "required imports for adjacent-tagged helper must be present:\n{}",
        binding.content
    );

    let api_without = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        ..Default::default()
    };
    let files = GoBackend.generate_bindings(&api_without, &config).unwrap();
    let binding = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("binding.go"))
        .expect("binding.go present");
    assert!(
        !binding.content.contains("alefMarshalAdjacentTagged"),
        "helper must be omitted when no adjacent-tagged enum exists"
    );
    assert!(
        !binding.content.contains("\"reflect\""),
        "reflect must not be imported when unused"
    );
}

fn homogeneous_optional_text_enum() -> EnumDef {
    EnumDef {
        name: "MaybeText".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Value".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Optional(Box::new(TypeRef::String)))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Empty".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn homogeneous_optional_diff_enum() -> EnumDef {
    EnumDef {
        name: "MaybeDiff".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Value".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Optional(Box::new(TypeRef::Named(
                    "DiffLine".to_string(),
                ))))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Empty".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn heterogeneous_optional_event_enum() -> EnumDef {
    EnumDef {
        name: "HeteroOptEvent".to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "MaybeText".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Optional(Box::new(TypeRef::String)))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "MaybeDiff".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Optional(Box::new(TypeRef::Named(
                    "DiffLine".to_string(),
                ))))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Count".to_string(),
                is_tuple: true,
                fields: vec![tuple_field(TypeRef::Primitive(PrimitiveType::U32))],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Done".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

#[test]
fn adjacent_tagged_optional_payload_enums_distinguish_explicit_null_from_missing_content() {
    let homogeneous = gen_enum_type(&homogeneous_optional_text_enum(), &[]);
    assert!(
        homogeneous.contains("Data **string `json:\"data,omitempty\"`"),
        "homogeneous Option<String> should use **string:\n{homogeneous}"
    );
    let (h_marshal, h_unmarshal) = homogeneous
        .split_once("func (value *MaybeText) UnmarshalJSON(")
        .expect("both MarshalJSON and UnmarshalJSON emitted");
    assert!(
        h_marshal.contains("if value.Data == nil {") && !h_marshal.contains("alefIsNilAdjacentPayload(value.Data)"),
        "homogeneous Option<T> validation must check outer pointer only so explicit null is accepted:\n{h_marshal}"
    );
    assert!(
        h_unmarshal.contains("_, hasContent := rawFields[\"data\"]")
            && h_unmarshal.contains("if !hasContent {")
            && h_unmarshal.contains("var nilPayload *string"),
        "homogeneous Option<T> UnmarshalJSON must accept explicit null and reject missing key:\n{h_unmarshal}"
    );

    let heterogeneous = gen_enum_type(&heterogeneous_optional_event_enum(), &[]);
    let (het_marshal, het_unmarshal) = heterogeneous
        .split_once("func (value *HeteroOptEvent) UnmarshalJSON(")
        .expect("both MarshalJSON and UnmarshalJSON emitted");
    assert!(
        het_marshal.contains("case \"maybe_text\":\n\t\tif value.Data == nil {")
            && het_marshal.contains("case \"count\":\n\t\tif alefIsNilAdjacentPayload(value.Data) {"),
        "heterogeneous enum must allow typed nil for Option variants and reject typed nil for non-Option variants:\n{het_marshal}"
    );
    assert!(
        het_unmarshal.contains("_, hasContent := rawFields[\"data\"]")
            && het_unmarshal.contains("case \"maybe_text\":\n\t\tif !hasContent {")
            && het_unmarshal.contains("case \"count\":\n\t\tif decoded.Data == nil {"),
        "heterogeneous UnmarshalJSON must accept explicit null only for Option variants:\n{het_unmarshal}"
    );
}

#[test]
fn adjacent_tagged_enum_go_runtime_json_round_trip_and_rejection() {
    let Some(go) = toolchain::GO.open() else {
        return;
    };

    let helper = gen_adjacent_tagged_marshal_helper();
    let diff_line = gen_enum_type(&diff_line_enum(), &[]);
    let stream_event = gen_enum_type(&heterogeneous_event_enum(), &[]);
    let tree = gen_enum_type(&recursive_tree_enum(), &[]);
    let dyn_tree = gen_enum_type(&heterogeneous_tree_enum(), &[]);
    let collection_event = gen_enum_type(&collection_event_enum(), &[]);
    let map_payload = gen_enum_type(&homogeneous_map_enum(), &[]);
    let marshal_tag = gen_enum_type(&colliding_tag_enum(), &[]);
    let marshal_content = gen_enum_type(&colliding_content_enum(), &[]);
    let unmarshal_collision = gen_enum_type(&colliding_unmarshal_enum(), &[]);
    let maybe_text = gen_enum_type(&homogeneous_optional_text_enum(), &[]);
    let maybe_diff = gen_enum_type(&homogeneous_optional_diff_enum(), &[]);
    let hetero_opt = gen_enum_type(&heterogeneous_optional_event_enum(), &[]);
    let packet_ty = packet_struct_type();
    let packet_struct = gen_struct_type(
        &packet_ty,
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        (
            &HashSet::from(["Packet", "DynTree"]),
            std::slice::from_ref(&packet_ty),
            &[],
        ),
        &[],
    );

    let generated = format!(
        "package sample\n\nimport (\n\t\"encoding\"\n\t\"encoding/json\"\n\t\"fmt\"\n\t\"reflect\"\n\t\"sync\"\n)\n\n{helper}\n{diff_line}\n{stream_event}\n{tree}\n{dyn_tree}\n{collection_event}\n{map_payload}\n{marshal_tag}\n{marshal_content}\n{unmarshal_collision}\n{maybe_text}\n{maybe_diff}\n{hetero_opt}\n{packet_struct}"
    );

    let directory = tempfile::tempdir().expect("create Go runtime fixture");
    std::fs::write(
        directory.path().join("go.mod"),
        "module example.com/adjacentenum\n\ngo 1.24\n",
    )
    .expect("write go.mod");
    std::fs::write(directory.path().join("enum.go"), &generated).expect("write generated Go source");
    std::fs::write(
        directory.path().join("enum_test.go"),
        r#"package sample

import (
	"encoding/json"
	"strings"
	"testing"
	"time"
)

func TestDiffLineZeroValueFailsMarshal(t *testing.T) {
	var zero DiffLine
	if data, err := json.Marshal(zero); err == nil {
		t.Fatalf("expected zero-value DiffLine marshal to fail, got %s", data)
	} else if !strings.Contains(err.Error(), `unknown DiffLine kind ""`) {
		t.Fatalf("unexpected error for zero-value DiffLine: %v", err)
	}

	if data, err := json.Marshal(&zero); err == nil {
		t.Fatalf("expected pointer to zero-value DiffLine marshal to fail, got %s", data)
	}
}

func TestDiffLineValidVariantsRoundTrip(t *testing.T) {
	for _, tc := range []struct {
		name     string
		value    DiffLine
		wantKind string
		wantText *string
	}{
		{
			name:     "added_text",
			value:    NewDiffLineAdded("+hello"),
			wantKind: "added",
			wantText: ptr("+hello"),
		},
		{
			name:     "context_empty_text",
			value:    NewDiffLineContext(""),
			wantKind: "context",
			wantText: ptr(""),
		},
		{
			name:     "unit_hunk_break",
			value:    NewDiffLineHunkBreak(),
			wantKind: "hunk_break",
			wantText: nil,
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			encoded, err := json.Marshal(tc.value)
			if err != nil {
				t.Fatalf("marshal valid variant failed: %v", err)
			}
			var decoded DiffLine
			if err := json.Unmarshal(encoded, &decoded); err != nil {
				t.Fatalf("unmarshal %s failed: %v", encoded, err)
			}
			if decoded.Kind != tc.wantKind {
				t.Fatalf("kind mismatch: got %q, want %q", decoded.Kind, tc.wantKind)
			}
			if tc.wantText == nil {
				if decoded.Text != nil {
					t.Fatalf("expected nil text, got %q", *decoded.Text)
				}
			} else if decoded.Text == nil || *decoded.Text != *tc.wantText {
				t.Fatalf("text mismatch: got %v, want %q", decoded.Text, *tc.wantText)
			}
		})
	}
}

func TestDiffLineInvalidStatesFailMarshal(t *testing.T) {
	nilPayload := DiffLine{Kind: "added"}
	if data, err := json.Marshal(nilPayload); err == nil {
		t.Fatalf("expected known tag with nil content to fail marshal, got %s", data)
	} else if !strings.Contains(err.Error(), `missing text for DiffLine variant "added"`) {
		t.Fatalf("unexpected error for nil content: %v", err)
	}

	text := "line"
	unknownTag := DiffLine{Kind: "bogus", Text: &text}
	if data, err := json.Marshal(unknownTag); err == nil {
		t.Fatalf("expected unknown non-empty tag to fail marshal, got %s", data)
	} else if !strings.Contains(err.Error(), `unknown DiffLine kind "bogus"`) {
		t.Fatalf("unexpected error for unknown tag: %v", err)
	}
}

func TestDiffLineDecoderStillRejectsInvalidJSON(t *testing.T) {
	for _, raw := range []string{
		`{"kind":""}`,
		`{"kind":"bogus","text":"x"}`,
		`{"kind":"added"}`,
	} {
		var decoded DiffLine
		if err := json.Unmarshal([]byte(raw), &decoded); err == nil {
			t.Fatalf("expected unmarshal of %s to fail, got %+v", raw, decoded)
		}
	}
}

func TestHeterogeneousStreamEventMarshalAndRoundTrip(t *testing.T) {
	var zero StreamEvent
	if data, err := json.Marshal(zero); err == nil {
		t.Fatalf("expected zero-value StreamEvent marshal to fail, got %s", data)
	} else if !strings.Contains(err.Error(), `unknown StreamEvent kind ""`) {
		t.Fatalf("unexpected error for zero-value StreamEvent: %v", err)
	}

	nilPayload := StreamEvent{Kind: "textMessage"}
	if data, err := json.Marshal(nilPayload); err == nil {
		t.Fatalf("expected nil payload StreamEvent marshal to fail, got %s", data)
	} else if !strings.Contains(err.Error(), `missing data for StreamEvent variant "textMessage"`) {
		t.Fatalf("unexpected error for nil payload StreamEvent: %v", err)
	}

	unknownTag := StreamEvent{Kind: "unknownEvent", Data: "x"}
	if data, err := json.Marshal(unknownTag); err == nil {
		t.Fatalf("expected unknown tag StreamEvent marshal to fail, got %s", data)
	}

	msg := NewStreamEventTextMessage("hello")
	encoded, err := json.Marshal(msg)
	if err != nil {
		t.Fatalf("marshal textMessage failed: %v", err)
	}
	var decoded StreamEvent
	if err := json.Unmarshal(encoded, &decoded); err != nil {
		t.Fatalf("unmarshal %s failed: %v", encoded, err)
	}
	if decoded.Kind != "textMessage" || decoded.Data != "hello" {
		t.Fatalf("textMessage round-trip mismatch: got %+v", decoded)
	}

	count := NewStreamEventByteCount(42)
	encoded, err = json.Marshal(count)
	if err != nil {
		t.Fatalf("marshal byteCount failed: %v", err)
	}
	var decodedCount StreamEvent
	if err := json.Unmarshal(encoded, &decodedCount); err != nil {
		t.Fatalf("unmarshal %s failed: %v", encoded, err)
	}
	if decodedCount.Kind != "byteCount" || decodedCount.Data != float64(42) {
		t.Fatalf("byteCount round-trip mismatch: got %+v", decodedCount)
	}

	end := NewStreamEventEndOfStream()
	encoded, err = json.Marshal(end)
	if err != nil {
		t.Fatalf("marshal endOfStream failed: %v", err)
	}
	var decodedEnd StreamEvent
	if err := json.Unmarshal(encoded, &decodedEnd); err != nil {
		t.Fatalf("unmarshal %s failed: %v", encoded, err)
	}
	if decodedEnd.Kind != "endOfStream" || decodedEnd.Data != nil {
		t.Fatalf("endOfStream round-trip mismatch: got %+v", decodedEnd)
	}
}

func TestCollidingFieldNamesPreserveJSONKeysAndRoundTrip(t *testing.T) {
	v1 := NewMarshalTagEnumText("hello")
	encoded, err := json.Marshal(v1)
	if err != nil {
		t.Fatalf("marshal MarshalTagEnum failed: %v", err)
	}
	if string(encoded) != `{"marshal_json":"text","data":"hello"}` {
		t.Fatalf("unexpected MarshalTagEnum JSON: %s", encoded)
	}
	var d1 MarshalTagEnum
	if err := json.Unmarshal(encoded, &d1); err != nil {
		t.Fatalf("unmarshal MarshalTagEnum failed: %v", err)
	}
	if d1.MarshalJSONField != "text" || d1.Data == nil || *d1.Data != "hello" {
		t.Fatalf("round-trip MarshalTagEnum mismatch: %+v", d1)
	}

	v2 := NewMarshalContentEnumText("world")
	encoded, err = json.Marshal(v2)
	if err != nil {
		t.Fatalf("marshal MarshalContentEnum failed: %v", err)
	}
	if string(encoded) != `{"kind":"text","marshal_json":"world"}` {
		t.Fatalf("unexpected MarshalContentEnum JSON: %s", encoded)
	}
	var d2 MarshalContentEnum
	if err := json.Unmarshal(encoded, &d2); err != nil {
		t.Fatalf("unmarshal MarshalContentEnum failed: %v", err)
	}
	if d2.Kind != "text" || d2.MarshalJSONField == nil || *d2.MarshalJSONField != "world" {
		t.Fatalf("round-trip MarshalContentEnum mismatch: %+v", d2)
	}

	v3 := NewUnmarshalCollisionEnumText("ok")
	encoded, err = json.Marshal(v3)
	if err != nil {
		t.Fatalf("marshal UnmarshalCollisionEnum failed: %v", err)
	}
	if string(encoded) != `{"unmarshal_json":"text","unmarshal_json_field":"ok"}` {
		t.Fatalf("unexpected UnmarshalCollisionEnum JSON: %s", encoded)
	}
	var d3 UnmarshalCollisionEnum
	if err := json.Unmarshal(encoded, &d3); err != nil {
		t.Fatalf("unmarshal UnmarshalCollisionEnum failed: %v", err)
	}
	if d3.UnmarshalJSONField != "text" || d3.UnmarshalJSONFieldField == nil || *d3.UnmarshalJSONFieldField != "ok" {
		t.Fatalf("round-trip UnmarshalCollisionEnum mismatch: %+v", d3)
	}
}

func TestTypedNilAndHomogeneousNilCollectionPayloadsRejected(t *testing.T) {
	// Heterogeneous any payloads with typed nil slice, map, pointer, func must fail.
	var nilSlice []string
	if data, err := json.Marshal(NewCollectionEventItems(nilSlice)); err == nil {
		t.Fatalf("expected typed nil slice in any to fail marshal, got %s", data)
	}
	var nilMap map[string]uint32
	if data, err := json.Marshal(NewCollectionEventAttrs(nilMap)); err == nil {
		t.Fatalf("expected typed nil map in any to fail marshal, got %s", data)
	}
	if data, err := json.Marshal(CollectionEvent{Kind: "note", Data: (*string)(nil)}); err == nil {
		t.Fatalf("expected typed nil pointer in any to fail marshal, got %s", data)
	}
	if data, err := json.Marshal(CollectionEvent{Kind: "note", Data: (func())(nil)}); err == nil {
		t.Fatalf("expected typed nil func in any to fail marshal, got %s", data)
	}

	// Empty non-nil slices and maps in heterogeneous any must succeed and round-trip.
	encoded, err := json.Marshal(NewCollectionEventItems([]string{}))
	if err != nil {
		t.Fatalf("expected empty non-nil slice to succeed, got %v", err)
	}
	if string(encoded) != `{"kind":"items","data":[]}` {
		t.Fatalf("unexpected empty slice JSON: %s", encoded)
	}
	var decodedItems CollectionEvent
	if err := json.Unmarshal(encoded, &decodedItems); err != nil {
		t.Fatalf("unmarshal empty slice failed: %v", err)
	}

	encoded, err = json.Marshal(NewCollectionEventAttrs(map[string]uint32{}))
	if err != nil {
		t.Fatalf("expected empty non-nil map to succeed, got %v", err)
	}
	if string(encoded) != `{"kind":"attrs","data":{}}` {
		t.Fatalf("unexpected empty map JSON: %s", encoded)
	}
	var decodedAttrs CollectionEvent
	if err := json.Unmarshal(encoded, &decodedAttrs); err != nil {
		t.Fatalf("unmarshal empty map failed: %v", err)
	}

	// Homogeneous *[]Tree pointing to nil slice must fail; empty non-nil slice must succeed.
	if data, err := json.Marshal(NewTreeBranch(nil)); err == nil {
		t.Fatalf("expected homogeneous pointer to nil slice to fail marshal, got %s", data)
	}
	encoded, err = json.Marshal(NewTreeBranch([]Tree{}))
	if err != nil {
		t.Fatalf("expected homogeneous pointer to empty non-nil slice to succeed, got %v", err)
	}
	if string(encoded) != `{"kind":"branch","data":[]}` {
		t.Fatalf("unexpected empty Tree branch JSON: %s", encoded)
	}
	var decodedTree Tree
	if err := json.Unmarshal(encoded, &decodedTree); err != nil {
		t.Fatalf("unmarshal empty Tree branch failed: %v", err)
	}
	if decodedTree.Data == nil || *decodedTree.Data == nil || len(*decodedTree.Data) != 0 {
		t.Fatalf("expected non-nil empty Tree slice on round-trip, got %+v", decodedTree)
	}

	// Homogeneous *map[string]string pointing to nil map must fail; empty non-nil map must succeed.
	if data, err := json.Marshal(NewMapPayloadValues(nil)); err == nil {
		t.Fatalf("expected homogeneous pointer to nil map to fail marshal, got %s", data)
	}
	encoded, err = json.Marshal(NewMapPayloadValues(map[string]string{}))
	if err != nil {
		t.Fatalf("expected homogeneous pointer to empty non-nil map to succeed, got %v", err)
	}
	if string(encoded) != `{"kind":"values","entries":{}}` {
		t.Fatalf("unexpected empty MapPayload JSON: %s", encoded)
	}
	var decodedMap MapPayload
	if err := json.Unmarshal(encoded, &decodedMap); err != nil {
		t.Fatalf("unmarshal empty MapPayload failed: %v", err)
	}
}

func TestRecursiveCycleDetectionAndNestedValidation(t *testing.T) {
	// Direct slice cycle in homogeneous recursive Tree (PR #1313 repro).
	children := make([]Tree, 1)
	root := NewTreeBranch(children)
	children[0] = root
	if data, err := json.Marshal(root); err == nil {
		t.Fatalf("expected homogeneous slice cycle to fail marshal, got %s", data)
	} else if !strings.Contains(err.Error(), "cycle") {
		t.Fatalf("expected cycle error for homogeneous Tree, got: %v", err)
	}

	// Direct slice cycle in heterogeneous DynTree.
	dynChildren := make([]DynTree, 1)
	dynRoot := NewDynTreeBranch(dynChildren)
	dynChildren[0] = dynRoot
	if data, err := json.Marshal(dynRoot); err == nil {
		t.Fatalf("expected heterogeneous slice cycle to fail marshal, got %s", data)
	} else if !strings.Contains(err.Error(), "cycle") {
		t.Fatalf("expected cycle error for DynTree slice, got: %v", err)
	}

	// Map cycle in DynTree.
	m := make(map[string]DynTree)
	mapRoot := NewDynTreeMapping(m)
	m["self"] = mapRoot
	if data, err := json.Marshal(mapRoot); err == nil {
		t.Fatalf("expected map cycle to fail marshal, got %s", data)
	} else if !strings.Contains(err.Error(), "cycle") {
		t.Fatalf("expected cycle error for DynTree map, got: %v", err)
	}

	// Cycle passing through generated []byte struct (Packet.MarshalJSON).
	pkt := &Packet{Raw: []byte{1, 2, 3}}
	pktTree := NewDynTreePacket(*pkt)
	pkt.Child = &pktTree
	pktTree2 := NewDynTreePacket(*pkt)
	// Point pkt.Child back to pktTree2 so pktTree2 -> Packet{Child: &pktTree2} -> pktTree2 cycles.
	pkt.Child = &pktTree2
	pktTree2 = NewDynTreePacket(*pkt)
	if data, err := json.Marshal(pktTree2); err == nil {
		t.Fatalf("expected cycle through Packet struct to fail marshal, got %s", data)
	} else if !strings.Contains(err.Error(), "cycle") {
		t.Fatalf("expected cycle error through Packet, got: %v", err)
	}
	if data, err := json.Marshal(pkt); err == nil {
		t.Fatalf("expected cycle starting at Packet struct to fail marshal, got %s", data)
	} else if !strings.Contains(err.Error(), "cycle") {
		t.Fatalf("expected cycle error starting at Packet, got: %v", err)
	}

	// Nested invalid zero-value enum inside a valid parent must still be rejected.
	invalidNested := NewTreeBranch([]Tree{NewTreeLeaf(), {}})
	if data, err := json.Marshal(invalidNested); err == nil {
		t.Fatalf("expected nested zero-value Tree to fail marshal, got %s", data)
	} else if !strings.Contains(err.Error(), `unknown Tree kind ""`) {
		t.Fatalf("unexpected error for nested invalid Tree: %v", err)
	}

	// Acyclic shared DAG (same slice / leaf reused in siblings) must succeed.
	sharedSub := []Tree{NewTreeLeaf()}
	dag := NewTreeBranch([]Tree{NewTreeBranch(sharedSub), NewTreeBranch(sharedSub)})
	encoded, err := json.Marshal(dag)
	if err != nil {
		t.Fatalf("expected acyclic shared DAG to succeed, got %v", err)
	}
	wantDAG := `{"kind":"branch","data":[{"kind":"branch","data":[{"kind":"leaf"}]},{"kind":"branch","data":[{"kind":"leaf"}]}]}`
	if string(encoded) != wantDAG {
		t.Fatalf("unexpected DAG JSON: got %s, want %s", encoded, wantDAG)
	}
}

func TestNestedBytesStructPreservesIntegerArrayWireFormat(t *testing.T) {
	leaf := NewDynTreeLeaf()
	deep := leaf
	for i := 0; i < 200; i++ {
		child := deep
		deep = NewDynTreePacket(Packet{
			Raw:   []byte{1, 2, 3},
			Child: &child,
		})
	}
	encoded, err := json.Marshal(deep)
	if err != nil {
		t.Fatalf("marshal deep Packet/DynTree chain failed: %v", err)
	}
	if !strings.Contains(string(encoded), `"raw":[1,2,3]`) {
		t.Fatalf("expected []byte to serialize as integer array [1,2,3], got: %s", encoded[:min(len(encoded), 200)])
	}
	if strings.Contains(string(encoded), `"AQID"`) {
		t.Fatalf("[]byte must not be serialized as base64")
	}
}

func TestDeepRecursiveTreeIsLinearNotQuadratic(t *testing.T) {
	buildChain := func(depth int) Tree {
		node := NewTreeLeaf()
		for i := 0; i < depth; i++ {
			node = NewTreeBranch([]Tree{node})
		}
		return node
	}

	// Warm caches.
	if _, err := json.Marshal(buildChain(10)); err != nil {
		t.Fatalf("warmup marshal failed: %v", err)
	}

	tree1000 := buildChain(1000)
	start1000 := time.Now()
	b1000, err := json.Marshal(tree1000)
	dur1000 := time.Since(start1000)
	if err != nil {
		t.Fatalf("marshal depth 1000 failed: %v", err)
	}

	tree2000 := buildChain(2000)
	start2000 := time.Now()
	b2000, err := json.Marshal(tree2000)
	dur2000 := time.Since(start2000)
	if err != nil {
		t.Fatalf("marshal depth 2000 failed: %v", err)
	}

	t.Logf("depth 1000: %v (%d bytes), depth 2000: %v (%d bytes)", dur1000, len(b1000), dur2000, len(b2000))

	if len(b2000) <= len(b1000) {
		t.Fatalf("expected depth 2000 JSON to be larger than depth 1000")
	}
	// Quadratic implementation took ~487ms at depth 2000; linear should be single-digit ms.
	if dur2000 > 200*time.Millisecond {
		t.Fatalf("depth 2000 marshal took %v (depth 1000 took %v); expected linear performance", dur2000, dur1000)
	}
}

func ptr(s string) *string { return &s }

// --- Round-2 edge-case tests ---

// 2a: Embedded struct field resolution by JSON rules (not Go field names).
func TestEmbeddedStructFieldResolutionFollowsJSONRules(t *testing.T) {
	type EmbA struct {
		X string `json:"a"`
	}
	type EmbB struct {
		X string `json:"b"`
	}
	type DistinctJSONNames struct {
		EmbA
		EmbB
		Value DiffLine `json:"value"`
	}
	distinct := DistinctJSONNames{
		EmbA:  EmbA{X: "first"},
		EmbB:  EmbB{X: "second"},
		Value: NewDiffLineHunkBreak(),
	}
	encoded, err := json.Marshal(NewStreamEventTextMessage("placeholder"))
	if err != nil {
		t.Fatal(err)
	}
	_ = encoded
	evt := StreamEvent{Kind: "textMessage", Data: distinct}
	got, err := json.Marshal(evt)
	if err != nil {
		t.Fatalf("marshal distinct embedded JSON names failed: %v", err)
	}
	want := `{"kind":"textMessage","data":{"a":"first","b":"second","value":{"kind":"hunk_break"}}}`
	if string(got) != want {
		t.Fatalf("distinct embedded JSON names mismatch:\n got: %s\nwant: %s", got, want)
	}

	// Ambiguous same JSON name at equal depth must be omitted (matching encoding/json).
	type AmbA struct {
		X string `json:"x"`
	}
	type AmbB struct {
		Y string `json:"x"`
	}
	type AmbiguousSameDepth struct {
		AmbA
		AmbB
		Value DiffLine `json:"value"`
	}
	amb := AmbiguousSameDepth{
		AmbA:  AmbA{X: "one"},
		AmbB:  AmbB{Y: "two"},
		Value: NewDiffLineHunkBreak(),
	}
	got, err = json.Marshal(StreamEvent{Kind: "textMessage", Data: amb})
	if err != nil {
		t.Fatalf("marshal ambiguous embedded fields failed: %v", err)
	}
	want = `{"kind":"textMessage","data":{"value":{"kind":"hunk_break"}}}`
	if string(got) != want {
		t.Fatalf("ambiguous embedded fields mismatch:\n got: %s\nwant: %s", got, want)
	}

	// Tagged field dominates untagged field with same JSON name at equal depth.
	type UntaggedEmb struct {
		X string
	}
	type TaggedEmb struct {
		Y string `json:"X"`
	}
	type TaggedDominates struct {
		UntaggedEmb
		TaggedEmb
		Value DiffLine `json:"value"`
	}
	dom := TaggedDominates{
		UntaggedEmb: UntaggedEmb{X: "untagged"},
		TaggedEmb:   TaggedEmb{Y: "tagged"},
		Value:       NewDiffLineHunkBreak(),
	}
	got, err = json.Marshal(StreamEvent{Kind: "textMessage", Data: dom})
	if err != nil {
		t.Fatalf("marshal tagged-dominates failed: %v", err)
	}
	want = `{"kind":"textMessage","data":{"X":"tagged","value":{"kind":"hunk_break"}}}`
	if string(got) != want {
		t.Fatalf("tagged-dominates mismatch:\n got: %s\nwant: %s", got, want)
	}
}

// 2b: Exported anonymous non-struct fields without explicit JSON names are retained.
type EmbeddedLabel string
type unexportedEmbeddedLabel string

func TestExportedAnonymousNonStructFieldsRetained(t *testing.T) {
	type Holder struct {
		EmbeddedLabel
		unexportedEmbeddedLabel
		Value DiffLine `json:"value"`
	}
	h := Holder{
		EmbeddedLabel:           "hello",
		unexportedEmbeddedLabel: "secret",
		Value:                   NewDiffLineHunkBreak(),
	}
	got, err := json.Marshal(StreamEvent{Kind: "textMessage", Data: h})
	if err != nil {
		t.Fatalf("marshal anonymous non-struct field failed: %v", err)
	}
	want := `{"kind":"textMessage","data":{"EmbeddedLabel":"hello","value":{"kind":"hunk_break"}}}`
	if string(got) != want {
		t.Fatalf("anonymous non-struct field mismatch:\n got: %s\nwant: %s", got, want)
	}
}

// 2c: Descendants of nil embedded struct pointers stay absent; non-nil embedded pointers keep zero values.
func TestNilEmbeddedStructPointerDescendantsStayAbsent(t *testing.T) {
	type Embedded struct {
		Count int  `json:"count"`
		Flag  bool `json:"flag"`
	}
	type Holder struct {
		*Embedded
		Value DiffLine `json:"value"`
	}

	nilEmb := Holder{
		Embedded: nil,
		Value:    NewDiffLineHunkBreak(),
	}
	got, err := json.Marshal(StreamEvent{Kind: "textMessage", Data: nilEmb})
	if err != nil {
		t.Fatalf("marshal nil embedded pointer failed: %v", err)
	}
	want := `{"kind":"textMessage","data":{"value":{"kind":"hunk_break"}}}`
	if string(got) != want {
		t.Fatalf("nil embedded pointer should omit descendants:\n got: %s\nwant: %s", got, want)
	}

	nonNilZeroEmb := Holder{
		Embedded: &Embedded{Count: 0, Flag: false},
		Value:    NewDiffLineHunkBreak(),
	}
	got, err = json.Marshal(StreamEvent{Kind: "textMessage", Data: nonNilZeroEmb})
	if err != nil {
		t.Fatalf("marshal non-nil zero embedded pointer failed: %v", err)
	}
	want = `{"kind":"textMessage","data":{"count":0,"flag":false,"value":{"kind":"hunk_break"}}}`
	if string(got) != want {
		t.Fatalf("non-nil embedded pointer must preserve zero field values:\n got: %s\nwant: %s", got, want)
	}
}

// 2d: Omission rules (omitempty, omitzero, IsZero) are evaluated before validation/rewriting.
type customZeroChild struct {
	Active bool
	Enum   DiffLine `json:"enum"`
}

func (c customZeroChild) IsZero() bool { return !c.Active }

func TestOmitZeroEvaluatedBeforeValidationAndRewriting(t *testing.T) {
	type Child struct {
		Child *DiffLine `json:"child"`
	}
	type Outer struct {
		Data       Child           `json:"data,omitzero"`
		ZeroEnum   DiffLine        `json:"zero_enum,omitzero"`
		CustomZero customZeroChild `json:"custom_zero,omitzero"`
	}

	// All three fields are zero (or IsZero() == true), including zero-value DiffLine which would fail validation if not omitted first.
	got, err := json.Marshal(StreamEvent{Kind: "textMessage", Data: Outer{}})
	if err != nil {
		t.Fatalf("marshal all-zero omitzero struct failed: %v", err)
	}
	want := `{"kind":"textMessage","data":{}}`
	if string(got) != want {
		t.Fatalf("omitzero struct mismatch:\n got: %s\nwant: %s", got, want)
	}

	// Non-zero control must still serialize.
	validEnum := NewDiffLineHunkBreak()
	nonZero := Outer{
		Data:       Child{Child: &validEnum},
		ZeroEnum:   NewDiffLineAdded("+ok"),
		CustomZero: customZeroChild{Active: true, Enum: NewDiffLineHunkBreak()},
	}
	got, err = json.Marshal(StreamEvent{Kind: "textMessage", Data: nonZero})
	if err != nil {
		t.Fatalf("marshal non-zero omitzero struct failed: %v", err)
	}
	want = `{"kind":"textMessage","data":{"data":{"child":{"kind":"hunk_break"}},"zero_enum":{"kind":"added","text":"+ok"},"custom_zero":{"Active":true,"enum":{"kind":"hunk_break"}}}}`
	if string(got) != want {
		t.Fatalf("non-zero omitzero struct mismatch:\n got: %s\nwant: %s", got, want)
	}

	// Non-zero invalid enum must NOT be omitted and must still fail validation.
	invalidNonZero := Outer{
		ZeroEnum: DiffLine{Kind: "added"},
	}
	if data, err := json.Marshal(StreamEvent{Kind: "textMessage", Data: invalidNonZero}); err == nil {
		t.Fatalf("expected non-zero invalid enum in omitzero field to fail marshal, got %s", data)
	}
}

// 2e: Preserve addressability for slice and addressable array elements so pointer-receiver marshalers run.
type ptrCodec struct {
	Raw string
}

func (c *ptrCodec) MarshalJSON() ([]byte, error) {
	return []byte(`"custom"`), nil
}

func TestAddressabilityPreservedForSliceAndArrayElements(t *testing.T) {
	type Holder struct {
		Custom ptrCodec `json:"custom"`
		Value  DiffLine `json:"value"`
	}

	// Slice elements are addressable in Go: *ptrCodec.MarshalJSON must run.
	slicePayload := []Holder{
		{Custom: ptrCodec{Raw: "ignored"}, Value: NewDiffLineHunkBreak()},
	}
	got, err := json.Marshal(StreamEvent{Kind: "textMessage", Data: slicePayload})
	if err != nil {
		t.Fatalf("marshal slice of Holder failed: %v", err)
	}
	want := `{"kind":"textMessage","data":[{"custom":"custom","value":{"kind":"hunk_break"}}]}`
	if string(got) != want {
		t.Fatalf("slice element addressability lost:\n got: %s\nwant: %s", got, want)
	}

	// Addressable array elements (&[1]Holder): *ptrCodec.MarshalJSON must run.
	arrPayload := [1]Holder{
		{Custom: ptrCodec{Raw: "ignored"}, Value: NewDiffLineHunkBreak()},
	}
	got, err = json.Marshal(StreamEvent{Kind: "textMessage", Data: &arrPayload})
	if err != nil {
		t.Fatalf("marshal pointer to array of Holder failed: %v", err)
	}
	if string(got) != want {
		t.Fatalf("addressable array element addressability lost:\n got: %s\nwant: %s", got, want)
	}

	// Non-addressable array elements ([1]Holder by value): matches encoding/json (pointer receiver does not run).
	got, err = json.Marshal(StreamEvent{Kind: "textMessage", Data: arrPayload})
	if err != nil {
		t.Fatalf("marshal non-addressable array of Holder failed: %v", err)
	}
	wantNonAddr := `{"kind":"textMessage","data":[{"custom":{"Raw":"ignored"},"value":{"kind":"hunk_break"}}]}`
	if string(got) != wantNonAddr {
		t.Fatalf("non-addressable array element mismatch:\n got: %s\nwant: %s", got, wantNonAddr)
	}
}

// 4a: Option<T> payloads in both homogeneous and heterogeneous adjacent-tagged enums.
func TestAdjacentTaggedOptionPayloads(t *testing.T) {
	// Homogeneous Option<String>: explicit null accepted & round-trips.
	nullText := NewMaybeTextValue(nil)
	encoded, err := json.Marshal(nullText)
	if err != nil {
		t.Fatalf("expected homogeneous Option<String> explicit null to marshal, got %v", err)
	}
	if string(encoded) != `{"kind":"value","data":null}` {
		t.Fatalf("unexpected homogeneous explicit null JSON: %s", encoded)
	}
	var decodedText MaybeText
	if err := json.Unmarshal(encoded, &decodedText); err != nil {
		t.Fatalf("expected homogeneous Option<String> explicit null to unmarshal, got %v", err)
	}
	if decodedText.Kind != "value" || decodedText.Data == nil || *decodedText.Data != nil {
		t.Fatalf("expected non-nil outer pointer with nil inner *string, got %+v", decodedText)
	}
	reencoded, err := json.Marshal(decodedText)
	if err != nil || string(reencoded) != `{"kind":"value","data":null}` {
		t.Fatalf("round-trip marshal of homogeneous explicit null failed: %s, %v", reencoded, err)
	}

	// Homogeneous Option<String>: non-null value round-trips.
	someText := NewMaybeTextValue(ptr("hello"))
	encoded, err = json.Marshal(someText)
	if err != nil || string(encoded) != `{"kind":"value","data":"hello"}` {
		t.Fatalf("homogeneous non-null marshal mismatch: %s, %v", encoded, err)
	}
	var decodedSome MaybeText
	if err := json.Unmarshal(encoded, &decodedSome); err != nil {
		t.Fatalf("unmarshal homogeneous non-null failed: %v", err)
	}
	if decodedSome.Data == nil || *decodedSome.Data == nil || **decodedSome.Data != "hello" {
		t.Fatalf("homogeneous non-null round-trip mismatch: %+v", decodedSome)
	}

	// Homogeneous Option<String>: missing content and zero value still rejected.
	if data, err := json.Marshal(MaybeText{Kind: "value"}); err == nil {
		t.Fatalf("expected missing content on MaybeText to fail marshal, got %s", data)
	}
	if data, err := json.Marshal(MaybeText{}); err == nil {
		t.Fatalf("expected zero-value MaybeText to fail marshal, got %s", data)
	}
	if err := json.Unmarshal([]byte(`{"kind":"value"}`), &decodedText); err == nil {
		t.Fatalf("expected missing content JSON to fail unmarshal")
	}

	// Homogeneous Option<DiffLine>: explicit null succeeds, valid nested succeeds, invalid nested fails.
	encoded, err = json.Marshal(NewMaybeDiffValue(nil))
	if err != nil || string(encoded) != `{"kind":"value","data":null}` {
		t.Fatalf("homogeneous Option<DiffLine> explicit null mismatch: %s, %v", encoded, err)
	}
	var decodedDiff MaybeDiff
	if err := json.Unmarshal(encoded, &decodedDiff); err != nil {
		t.Fatalf("unmarshal MaybeDiff null failed: %v", err)
	}
	if decodedDiff.Data == nil || *decodedDiff.Data != nil {
		t.Fatalf("expected non-nil outer pointer for MaybeDiff null, got %+v", decodedDiff)
	}
	validDiff := NewDiffLineAdded("+x")
	encoded, err = json.Marshal(NewMaybeDiffValue(&validDiff))
	if err != nil || string(encoded) != `{"kind":"value","data":{"kind":"added","text":"+x"}}` {
		t.Fatalf("homogeneous Option<DiffLine> non-null mismatch: %s, %v", encoded, err)
	}
	invalidDiff := DiffLine{}
	if data, err := json.Marshal(NewMaybeDiffValue(&invalidDiff)); err == nil {
		t.Fatalf("expected invalid nested DiffLine inside MaybeDiff to fail marshal, got %s", data)
	}

	// Heterogeneous Option<String> & Option<DiffLine> alongside non-optional Count(u32).
	encoded, err = json.Marshal(NewHeteroOptEventMaybeText(nil))
	if err != nil || string(encoded) != `{"kind":"maybe_text","data":null}` {
		t.Fatalf("heterogeneous Option<String> explicit null mismatch: %s, %v", encoded, err)
	}
	var decodedHet HeteroOptEvent
	if err := json.Unmarshal(encoded, &decodedHet); err != nil {
		t.Fatalf("unmarshal heterogeneous Option<String> null failed: %v", err)
	}
	reencoded, err = json.Marshal(decodedHet)
	if err != nil || string(reencoded) != `{"kind":"maybe_text","data":null}` {
		t.Fatalf("round-trip marshal of heterogeneous Option<String> null failed: %s, %v", reencoded, err)
	}

	encoded, err = json.Marshal(NewHeteroOptEventMaybeText(ptr("world")))
	if err != nil || string(encoded) != `{"kind":"maybe_text","data":"world"}` {
		t.Fatalf("heterogeneous Option<String> non-null mismatch: %s, %v", encoded, err)
	}

	encoded, err = json.Marshal(NewHeteroOptEventMaybeDiff(nil))
	if err != nil || string(encoded) != `{"kind":"maybe_diff","data":null}` {
		t.Fatalf("heterogeneous Option<DiffLine> explicit null mismatch: %s, %v", encoded, err)
	}
	if data, err := json.Marshal(NewHeteroOptEventMaybeDiff(&invalidDiff)); err == nil {
		t.Fatalf("expected invalid nested DiffLine inside HeteroOptEvent to fail marshal, got %s", data)
	}

	// Missing content on optional variant and typed nil on non-optional variant must both fail.
	if data, err := json.Marshal(HeteroOptEvent{Kind: "maybe_text"}); err == nil {
		t.Fatalf("expected missing content on HeteroOptEvent.maybe_text to fail marshal, got %s", data)
	}
	if data, err := json.Marshal(HeteroOptEvent{Kind: "count", Data: (*uint32)(nil)}); err == nil {
		t.Fatalf("expected typed nil on non-optional HeteroOptEvent.count to fail marshal, got %s", data)
	}
	if err := json.Unmarshal([]byte(`{"kind":"maybe_text"}`), &decodedHet); err == nil {
		t.Fatalf("expected missing content JSON on HeteroOptEvent.maybe_text to fail unmarshal")
	}
	if err := json.Unmarshal([]byte(`{"kind":"count","data":null}`), &decodedHet); err == nil {
		t.Fatalf("expected null content JSON on non-optional HeteroOptEvent.count to fail unmarshal")
	}
}
"#,
    )
    .expect("write Go runtime test");

    let output = std::process::Command::new(go)
        .args(["test", "-v", "-count=1", "./..."])
        .current_dir(directory.path())
        .env("GOPROXY", "off")
        .env("GOSUMDB", "off")
        .env("GOTOOLCHAIN", "local")
        .env("GOWORK", "off")
        .output()
        .expect("run Go runtime test");
    assert!(
        output.status.success(),
        "generated Go runtime tests failed:\n{}\n{}\nGenerated source:\n{generated}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
