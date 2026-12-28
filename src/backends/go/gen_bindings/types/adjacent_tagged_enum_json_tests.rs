use super::enums::{GoEnumRepresentation, gen_enum_type, go_enum_representation};
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeRef};
use crate::test_support::toolchain;

fn tuple_field(ty: TypeRef) -> FieldDef {
    FieldDef {
        name: "_0".to_string(),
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
        marshal_part.contains("switch value.Kind {"),
        "MarshalJSON must switch on the tag field:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("case \"context\":")
            && marshal_part.contains("case \"added\":")
            && marshal_part.contains("case \"removed\":")
            && marshal_part.contains("case \"hunk_break\":"),
        "MarshalJSON must cover all renamed variants:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("if value.Text == nil {")
            && marshal_part.contains("missing text for DiffLine variant %q"),
        "MarshalJSON must reject nil content for payload variants:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("unknown DiffLine kind %q"),
        "MarshalJSON must reject unknown (including empty) tags:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("type wireValue DiffLine")
            && marshal_part.contains("return json.Marshal(wireValue(value))"),
        "MarshalJSON must marshal via a defined alias type to avoid recursion:\n{marshal_part}"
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
        "MarshalJSON must apply rename_all to variant wire names:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("if value.Data == nil {")
            && marshal_part.contains("missing data for StreamEvent variant %q"),
        "MarshalJSON must reject nil content for payload variants:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("unknown StreamEvent kind %q"),
        "MarshalJSON must reject unknown tags:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("type wireValue StreamEvent")
            && marshal_part.contains("return json.Marshal(wireValue(value))"),
        "MarshalJSON must marshal via a defined alias type:\n{marshal_part}"
    );
    assert!(
        marshal_part.contains("\tcase \"endOfStream\":\n\tdefault:"),
        "unit variant must not require non-nil content:\n{marshal_part}"
    );
}

#[test]
fn adjacent_tagged_enum_go_runtime_json_round_trip_and_rejection() {
    let Some(go) = toolchain::GO.open() else {
        return;
    };

    let diff_line = gen_enum_type(&diff_line_enum(), &[]);
    let stream_event = gen_enum_type(&heterogeneous_event_enum(), &[]);
    let generated =
        format!("package sample\n\nimport (\n\t\"encoding/json\"\n\t\"fmt\"\n)\n\n{diff_line}\n{stream_event}");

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

func ptr(s string) *string { return &s }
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
