use super::enums::gen_enum_type;
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeRef};
use crate::test_support::toolchain;

fn adjacent_enum(name: &str, variants: &[(&str, Option<TypeRef>)]) -> EnumDef {
    EnumDef {
        name: name.to_string(),
        serde_tag: Some("kind".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: variants
            .iter()
            .map(|(variant, payload)| EnumVariant {
                name: (*variant).to_string(),
                is_tuple: payload.is_some(),
                fields: payload
                    .iter()
                    .map(|ty| FieldDef {
                        name: "_0".to_string(),
                        ty: ty.clone(),
                        ..FieldDef::default()
                    })
                    .collect(),
                ..EnumVariant::default()
            })
            .collect(),
        ..EnumDef::default()
    }
}

const OPTIONAL_RUNTIME_TEST: &str = r#"
func TestAbsentOptionalPayloadRoundTrips(t *testing.T) {
	for _, input := range []string{`{"kind":"note","data":null}`, `{"kind":"note"}`} {
		var decoded Maybe
		if err := json.Unmarshal([]byte(input), &decoded); err != nil {
			t.Fatalf("decode %s: %v", input, err)
		}
		data, err := json.Marshal(decoded)
		if err != nil || string(data) != `{"kind":"note","data":null}` {
			t.Fatalf("encode %s: %s, %v", input, data, err)
		}
	}
	if data, err := json.Marshal(NewMaybeNote("x")); err != nil || string(data) != `{"kind":"note","data":"x"}` {
		t.Fatalf("present payload: %s, %v", data, err)
	}
}
"#;

const RUNTIME_TEST: &str = r#"package sample

import (
	"encoding/json"
	"testing"
)

func TestEncodingFailsWhereDecodingWould(t *testing.T) {
	var nilList []string
	for name, value := range map[string]any{
		"zero value":        DiffLine{},
		"unknown tag":       DiffLine{Kind: "bogus"},
		"missing content":   DiffLine{Kind: "added"},
		"zero mixed":        Event{},
		"nil mixed content": Event{Kind: "text"},
		"typed nil content": Event{Kind: "items", Data: nilList},
		"nested zero value": []DiffLine{{}},
	} {
		if data, err := json.Marshal(value); err == nil {
			t.Errorf("%s: encoded %s", name, data)
		}
	}
}

func TestValidValuesRoundTrip(t *testing.T) {
	for want, value := range map[string]DiffLine{
		`{"kind":"added","data":""}`: NewDiffLineAdded(""),
		`{"kind":"hunk_break"}`:      NewDiffLineHunkBreak(),
	} {
		data, err := json.Marshal(value)
		if err != nil || string(data) != want {
			t.Fatalf("got %s, %v; want %s", data, err, want)
		}
		var decoded DiffLine
		if err := json.Unmarshal(data, &decoded); err != nil {
			t.Fatalf("decode %s: %v", data, err)
		}
	}
	data, err := json.Marshal(NewEventItems([]string{}))
	if err != nil || string(data) != `{"kind":"items","data":[]}` {
		t.Fatalf("empty list: %s, %v", data, err)
	}
}
"#;

const RESERVED_NAME_TEST: &str = r#"package sample

import (
	"encoding/json"
	"testing"
)

func TestKeysNamedLikeTheMarshalersKeepTheirWireForm(t *testing.T) {
	data, err := json.Marshal(NewClashA("x"))
	if err != nil || string(data) != `{"marshal_json":"a","unmarshal_json":"x"}` {
		t.Fatalf("got %s, %v", data, err)
	}
	var decoded Clash
	if err := json.Unmarshal(data, &decoded); err != nil || decoded.MarshalJSONField != "a" {
		t.Fatalf("decoded %+v, %v", decoded, err)
	}
}
"#;

#[test]
fn adjacent_tagged_enum_keys_named_like_the_marshalers_compile() {
    let mut clash = adjacent_enum("Clash", &[("A", Some(TypeRef::String))]);
    clash.serde_tag = Some("marshal_json".to_string());
    clash.serde_content = Some("unmarshal_json".to_string());
    run_go_test(&[clash], RESERVED_NAME_TEST.to_string());
}

#[test]
fn adjacent_tagged_enum_encoding_fails_instead_of_writing_rejected_json() {
    let diff_line = adjacent_enum("DiffLine", &[("Added", Some(TypeRef::String)), ("HunkBreak", None)]);
    let event = adjacent_enum(
        "Event",
        &[
            ("Text", Some(TypeRef::String)),
            ("Count", Some(TypeRef::Primitive(PrimitiveType::U32))),
            ("Items", Some(TypeRef::Vec(Box::new(TypeRef::String)))),
        ],
    );
    let mut maybe = adjacent_enum("Maybe", &[("Note", Some(TypeRef::String))]);
    maybe.variants[0].fields[0].optional = true;
    run_go_test(
        &[diff_line, event, maybe],
        format!("{RUNTIME_TEST}{OPTIONAL_RUNTIME_TEST}"),
    );
}

fn run_go_test(enums: &[EnumDef], test: String) {
    let Some(go) = toolchain::GO.open() else {
        return;
    };
    let source = format!(
        "package sample\n\nimport (\n\t\"encoding/json\"\n\t\"fmt\"\n)\n\n{}",
        enums
            .iter()
            .map(|e| gen_enum_type(e, &[]))
            .collect::<Vec<_>>()
            .join("\n"),
    );

    let directory = tempfile::tempdir().expect("create Go runtime fixture");
    for (name, content) in [
        ("go.mod", "module example.com/adjacent\n\ngo 1.24\n"),
        ("enum.go", source.as_str()),
        ("enum_test.go", test.as_str()),
    ] {
        std::fs::write(directory.path().join(name), content).expect("write Go fixture");
    }
    let output = std::process::Command::new(go)
        .args(["test", "-count=1", "./..."])
        .current_dir(directory.path())
        .env("GOPROXY", "off")
        .env("GOSUMDB", "off")
        .env("GOTOOLCHAIN", "local")
        .env("GOWORK", "off")
        .output()
        .expect("run Go runtime test");
    assert!(
        output.status.success(),
        "{}\n{}\n{source}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
