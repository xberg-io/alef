use super::*;
use crate::backends::swift::gen_bindings::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::{MethodDef, ReceiverKind};

fn swift_config() -> ResolvedCrateConfig {
    let toml_src =
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n";
    let cfg: NewAlefConfig = toml::from_str(toml_src).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn generated_swift_module(api: &ApiSurface, marker: &str) -> String {
    let files = SwiftBackend
        .generate_bindings(api, &swift_config())
        .expect("swift generation must succeed");
    files
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "swift"))
        .find(|file| file.content.contains(marker))
        .unwrap_or_else(|| panic!("no emitted Swift file contains {marker:?}"))
        .content
}

/// A stored property and a nullary method with the same name both land in the first-class
/// struct body, and Swift rejects that with `invalid redeclaration of 'providers()'`. The
/// property is emitted first and wins.
#[test]
fn first_class_struct_skips_nullary_method_colliding_with_a_property() {
    let ty = TypeDef {
        name: "LlmConfig".to_string(),
        rust_path: "demo::LlmConfig".to_string(),
        has_serde: true,
        fields: vec![FieldDef {
            name: "providers".to_string(),
            ty: TypeRef::String,
            optional: true,
            ..Default::default()
        }],
        methods: vec![MethodDef {
            name: "providers".to_string(),
            return_type: TypeRef::String,
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        }],
        ..Default::default()
    };

    let mut out = String::new();
    emit_first_class_struct(
        &ty,
        &SwiftMapper,
        &HashSet::new(),
        &classifier_for_types(std::slice::from_ref(&ty)),
        &InlineRecursion::default(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &std::collections::HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        false,
        &mut out,
    )
    .unwrap();

    assert!(
        out.contains("public let providers: String?"),
        "the stored property must still be emitted:\n{out}"
    );
    let methods = out.matches("public func providers(").count();
    assert_eq!(
        methods, 0,
        "the same-named nullary method must be skipped, found {methods}:\n{out}"
    );
}

/// Only nullary methods redeclare a property in Swift — `providers(limit:)` has a distinct
/// selector and must survive.
#[test]
fn first_class_struct_keeps_method_with_params_despite_same_base_name() {
    let ty = TypeDef {
        name: "LlmConfig".to_string(),
        rust_path: "demo::LlmConfig".to_string(),
        has_serde: true,
        fields: vec![FieldDef {
            name: "providers".to_string(),
            ty: TypeRef::String,
            optional: true,
            ..Default::default()
        }],
        methods: vec![MethodDef {
            name: "providers".to_string(),
            return_type: TypeRef::String,
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            params: vec![crate::core::ir::ParamDef {
                name: "limit".to_string(),
                ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };

    let mut out = String::new();
    emit_first_class_struct(
        &ty,
        &SwiftMapper,
        &HashSet::new(),
        &classifier_for_types(std::slice::from_ref(&ty)),
        &InlineRecursion::default(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &std::collections::HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        false,
        &mut out,
    )
    .unwrap();

    assert!(
        out.contains("public func providers(limit: UInt32)"),
        "a method with parameters must not be dropped:\n{out}"
    );
}

#[test]
fn a_first_class_method_passes_a_list_to_the_bridge_as_json_text() {
    let method = MethodDef {
        name: "tag".to_string(),
        return_type: TypeRef::String,
        receiver: Some(ReceiverKind::Ref),
        params: vec![crate::core::ir::ParamDef {
            name: "labels".to_string(),
            ty: TypeRef::Vec(Box::new(TypeRef::String)),
            is_ref: true,
            ..Default::default()
        }],
        ..Default::default()
    };

    let mut out = String::new();
    emit_instance_method_for_first_class_struct(&method, "Settings", &SwiftMapper, &mut out);

    assert!(out.contains("try JSONEncoder().encode(labels)"), "{out}");
    assert!(out.contains("(selfString, labelsJson)"), "{out}");
}

/// A field whose Rust default is a `#[serde(default = "path")]` function. Its value is not in
/// the IR, so the decoder must not invent one: `?? 0` on a `UInt32` is a silent disagreement
/// with the source crate (`default_archive_depth()` returns 1 in the crate this was found in),
/// while a plain `decode` makes an absent key a visible `DecodingError`.
#[test]
fn a_function_call_default_never_becomes_a_swift_zero() {
    let field = FieldDef {
        name: "max_archive_depth".to_string(),
        ty: TypeRef::Primitive(PrimitiveType::U32),
        typed_default: Some(DefaultValue::FunctionCall("default_archive_depth".to_string())),
        ..Default::default()
    };

    let mut out = String::new();
    emit_decoder_init(&SwiftMapper, &[&field], &HashSet::new(), true, false, &mut out);

    assert!(
        out.contains("try container.decode(UInt32.self, forKey: .maxArchiveDepth)"),
        "an unreadable default must leave the key required:\n{out}"
    );
    assert!(
        !out.contains("self.maxArchiveDepth = 0"),
        "the UInt32 zero is not the Rust default and must never stand in for it:\n{out}"
    );
}

/// The apparatus check for the test above. `Empty` *is* `Default::default()`, so the type zero
/// is exact there and must still be emitted — without this, the assertion above would pass
/// just as well against an emitter that had stopped producing `??` fallbacks at all.
#[test]
fn an_empty_default_still_becomes_the_swift_zero() {
    let field = FieldDef {
        name: "max_archive_depth".to_string(),
        ty: TypeRef::Primitive(PrimitiveType::U32),
        typed_default: Some(DefaultValue::Empty),
        ..Default::default()
    };

    let mut out = String::new();
    emit_decoder_init(&SwiftMapper, &[&field], &HashSet::new(), true, false, &mut out);

    assert!(
        out.contains("self.maxArchiveDepth = 0"),
        "`Empty` is the type's own default and keeps the zero fallback:\n{out}"
    );
}

/// `Option<T>` carrying `Some(x)` reaches the IR as the bare literal for `x` — the extractor
/// unwraps `Some` (`extract::extractor::defaults`). Decoding an absent key as `nil` therefore
/// substitutes a value the source crate never produces. 30000 is deliberately not the Swift
/// zero for the type and not `nil`, so a drop cannot look like a render.
#[test]
fn an_optional_field_defaulting_to_some_keeps_the_value() {
    let field = FieldDef {
        name: "timeout_ms".to_string(),
        ty: TypeRef::Primitive(PrimitiveType::U32),
        optional: true,
        typed_default: Some(DefaultValue::IntLiteral(30_000)),
        ..Default::default()
    };

    let mut out = String::new();
    emit_decoder_init(&SwiftMapper, &[&field], &HashSet::new(), true, false, &mut out);

    assert!(
        out.contains("self.timeoutMs = 30000"),
        "`Some(30_000)` must survive into the decoder:\n{out}"
    );
    assert!(
        !out.contains("?? nil"),
        "`nil` is not what `Some(30_000)` means:\n{out}"
    );
}

/// The memberwise `init` used to spell no default at all: every defaulted field was a required
/// argument, and every optional one was `= nil` regardless of what Rust said. Both fixture
/// values differ from the Swift zero for their type, so a dropped default cannot pass as a
/// rendered one.
#[test]
fn the_memberwise_init_carries_the_rust_default() {
    let ty = TypeDef {
        name: "RetryPolicy".to_string(),
        rust_path: "demo::RetryPolicy".to_string(),
        has_serde: true,
        has_default: true,
        fields: vec![
            FieldDef {
                name: "attempts".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                typed_default: Some(DefaultValue::IntLiteral(7)),
                ..Default::default()
            },
            FieldDef {
                name: "timeout_ms".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                optional: true,
                typed_default: Some(DefaultValue::IntLiteral(30_000)),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let mut out = String::new();
    emit_first_class_struct(
        &ty,
        &SwiftMapper,
        &HashSet::new(),
        &classifier_for_types(std::slice::from_ref(&ty)),
        &InlineRecursion::default(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &std::collections::HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        false,
        &mut out,
    )
    .unwrap();

    assert!(
        out.contains("attempts: UInt32 = 7"),
        "a defaulted field must not stay a required init argument:\n{out}"
    );
    assert!(
        out.contains("timeoutMs: UInt32? = 30000"),
        "an optional field defaulting to `Some(30_000)` must not initialise to nil:\n{out}"
    );
    assert!(
        !out.contains("timeoutMs: UInt32? = nil"),
        "`nil` is not what `Some(30_000)` means:\n{out}"
    );
}

fn string_map() -> TypeRef {
    TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String))
}

fn named_field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn serde_struct(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        has_serde: true,
        fields,
        ..Default::default()
    }
}

fn classifier_for_types(types: &[TypeDef]) -> FirstClassClassifier {
    FirstClassClassifier::classify(types, &[], &HashSet::new())
}

#[test]
fn should_accept_a_string_keyed_map_field_when_classifying_first_class() {
    let known = HashSet::new();
    assert!(
        first_class_field_supported(&string_map(), &known),
        "`Map<String, String>` is a Swift `[String: String]`, which is Codable"
    );
    assert!(
        first_class_field_supported(&TypeRef::Optional(Box::new(string_map())), &known),
        "`Option<Map<String, String>>` must be accepted too"
    );
    let map_of_vec = TypeRef::Map(
        Box::new(TypeRef::String),
        Box::new(TypeRef::Vec(Box::new(TypeRef::String))),
    );
    assert!(
        first_class_field_supported(&map_of_vec, &known),
        "a Map value recurses like any other accepted type"
    );
}

#[test]
fn should_reject_a_map_field_when_the_key_is_not_a_string() {
    let known: HashSet<String> = ["Tag".to_string()].into_iter().collect();
    let u32_keyed = TypeRef::Map(
        Box::new(TypeRef::Primitive(PrimitiveType::U32)),
        Box::new(TypeRef::String),
    );
    assert!(
        !first_class_field_supported(&u32_keyed, &known),
        "Swift encodes a non-String/Int-keyed Dictionary as an array, not the serde_json object"
    );
    assert!(
        !first_class_field_supported(
            &TypeRef::Map(Box::new(TypeRef::Named("Tag".to_string())), Box::new(TypeRef::String)),
            &known
        ),
        "a generated enum is Hashable but not CodingKeyRepresentable, so it hits the array encoding"
    );
}

#[test]
fn should_reject_a_string_keyed_map_when_the_value_type_is_unknown() {
    let known = HashSet::new();
    assert!(
        !first_class_field_supported(
            &TypeRef::Map(
                Box::new(TypeRef::String),
                Box::new(TypeRef::Named("Mystery".to_string()))
            ),
            &known
        ),
        "an unknown Named value is still a typealias to an opaque class and cannot be Codable"
    );
    assert!(
        !first_class_field_supported(
            &TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Duration)),
            &known
        ),
        "the value side must keep the same rejections as any other field position"
    );
}

/// Apparatus check for the two tests above: widening `Map` must not have widened anything
/// else. Without this, an emitter that had started accepting every type would pass them.
#[test]
fn should_still_reject_path_duration_char_and_unit_fields() {
    let known = HashSet::new();
    assert!(
        first_class_field_supported(&TypeRef::Bytes, &known),
        "a byte buffer is a Data property"
    );
    for ty in [TypeRef::Path, TypeRef::Duration, TypeRef::Char, TypeRef::Unit] {
        assert!(
            !first_class_field_supported(&ty, &known),
            "{ty:?} has no idiomatic Swift stored-property form and must still fall back"
        );
    }
    assert!(
        first_class_field_supported(&TypeRef::Json, &known),
        "a bare Json field uses the Codable JSONValue stand-in"
    );
    assert!(
        !first_class_field_supported(&TypeRef::Optional(Box::new(TypeRef::Json)), &known),
        "Optional<Json> still has no Codable substitute and must stay rejected"
    );
    assert!(
        !first_class_field_supported(&TypeRef::Vec(Box::new(TypeRef::Json)), &known),
        "Vec<Json> still has no Codable substitute and must stay rejected"
    );
}

/// The shipped defect: `HtmlMetadata` carries three `BTreeMap<String, String>` fields, so it
/// was not first-class, so `FormatMetadata::Html(HtmlMetadata)` failed
/// `all_variants_codable_safe` and *all* of the enum's variants collapsed into a single
/// payload-erased `typealias`. Both halves are asserted: the struct must enter the
/// first-class set, and the enum that carries it must survive as a real Swift enum.
#[test]
fn should_keep_a_data_enum_first_class_when_a_variant_payload_carries_map_fields() {
    let html_metadata = serde_struct(
        "HtmlMetadata",
        vec![
            named_field("title", TypeRef::String),
            named_field("meta_tags", string_map()),
            named_field("open_graph", string_map()),
            named_field("twitter_card", string_map()),
        ],
    );
    let api = ApiSurface {
        types: vec![html_metadata],
        enums: vec![crate::core::ir::EnumDef {
            name: "FormatMetadata".to_string(),
            rust_path: "demo::FormatMetadata".to_string(),
            has_serde: true,
            variants: vec![crate::core::ir::EnumVariant {
                name: "Html".to_string(),
                is_tuple: true,
                fields: vec![named_field("0", TypeRef::Named("HtmlMetadata".to_string()))],
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());

    assert!(
        known.contains("HtmlMetadata"),
        "a struct whose only exotic fields are String-keyed maps must be first-class, got {known:?}"
    );
    assert!(
        super::super::enums::all_variants_codable_safe(&api.enums[0], &known),
        "the payload struct being first-class is what keeps the enum's variants from collapsing"
    );
}

/// A `Map` field must render as a Swift `Dictionary` property and be read back through the
/// getter's serde_json `String`, which is what `needs_json_bridge_for_swift` already routes
/// it to. A property typed `RustBridge.…` or an `rb.metaTags()` read with no JSON decode
/// would both compile-fail in the consuming package, so both are pinned.
#[test]
fn should_render_a_map_field_as_a_swift_dictionary_property() {
    let ty = serde_struct(
        "HtmlMetadata",
        vec![
            named_field("meta_tags", string_map()),
            named_field("title", TypeRef::String),
        ],
    );

    let mut out = String::new();
    emit_first_class_struct(
        &ty,
        &SwiftMapper,
        &HashSet::new(),
        &classifier_for_types(std::slice::from_ref(&ty)),
        &InlineRecursion::default(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &std::collections::HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        false,
        &mut out,
    )
    .unwrap();

    assert!(
        out.contains("public let metaTags: [String: String]"),
        "the Map field must be a Swift Dictionary stored property:\n{out}"
    );
    assert!(
        out.contains("self.metaTags = try JSONDecoder().decode([String: String].self"),
        "the FFI init must JSON-decode the getter's serde_json String:\n{out}"
    );
}

/// GH#1594: `CodeDataNode { children: Vec<CodeDataNode>, .. }` is legitimately recursive --
/// `struct Node: Codable { var children: [Node] }` compiles in Swift because `Array` boxes
/// its elements. The fixed-point loop in `compute_first_class_dto_names` seeds only serde
/// enums, so without `is_self_reference_through_indirection` a type can never enter `known`
/// before checking its own fields, and a self-referencing struct is permanently excluded no
/// matter how many iterations run.
#[test]
fn a_struct_recursing_only_through_vec_of_self_stays_first_class() {
    let node = serde_struct(
        "CodeDataNode",
        vec![
            named_field("key", TypeRef::String),
            named_field(
                "children",
                TypeRef::Vec(Box::new(TypeRef::Named("CodeDataNode".to_string()))),
            ),
        ],
    );
    let api = ApiSurface {
        types: vec![node],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());

    assert!(
        known.contains("CodeDataNode"),
        "Vec<Self> is Swift-legal recursion and must not block first-class status: {known:?}"
    );
}

/// A *bare* self-reference (`Option<Self>` etc.) is not Swift-legal for a struct — Swift's
/// value-type `Optional` does not indirect, so `struct Foo { var next: Foo? }` fails to
/// compile. `is_self_reference_through_indirection` must not treat this the same as the
/// `Vec<Self>` case above; the type stays excluded.
#[test]
fn a_struct_recursing_through_a_bare_optional_self_is_not_first_class() {
    let node = serde_struct(
        "LinkedNode",
        vec![named_field(
            "next",
            TypeRef::Optional(Box::new(TypeRef::Named("LinkedNode".to_string()))),
        )],
    );
    let api = ApiSurface {
        types: vec![node],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());

    assert!(
        !known.contains("LinkedNode"),
        "a bare Optional<Self> is not Swift-legal recursion and must stay excluded: {known:?}"
    );
}

/// GH#1594's second blocker: `DocxMetadata.custom_properties: Option<HashMap<String,
/// serde_json::Value>>`. `serde_json::Value` alone stays rejected (`TypeRef::Json` has no
/// Codable Swift form), but as a Map *value* it substitutes the Codable `JSONValue` stand-in,
/// so the field — and the struct carrying it — must stay first-class.
#[test]
fn a_map_with_arbitrary_json_values_stays_first_class() {
    let map_of_json = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json));
    let known = HashSet::new();
    assert!(
        first_class_field_supported(&map_of_json, &known),
        "Map<String, Json> has a Codable JSONValue stand-in and must be accepted"
    );
    assert!(
        first_class_field_supported(&TypeRef::Optional(Box::new(map_of_json)), &known),
        "Option<Map<String, Json>> must be accepted too"
    );

    let docx_metadata = serde_struct(
        "DocxMetadata",
        vec![named_field(
            "custom_properties",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json)),
        )],
    );
    let api = ApiSurface {
        types: vec![docx_metadata],
        ..Default::default()
    };
    let known = compute_first_class_dto_names(&api, &HashSet::new());
    assert!(
        known.contains("DocxMetadata"),
        "a struct whose only exotic field is Map<String, Json> must be first-class: {known:?}"
    );
}

/// The Map<String, Json> value position must render as `JSONValue`, not the `String` a bare
/// Json leaf renders as (`SwiftMapper::json()`) — `[String: String]` would throw decoding the
/// first non-string JSON value the real wire format actually carries.
#[test]
fn should_render_a_json_valued_map_field_using_the_json_value_stand_in() {
    let ty = serde_struct(
        "DocxMetadata",
        vec![named_field(
            "customProperties",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json)),
        )],
    );

    let mut out = String::new();
    emit_first_class_struct(
        &ty,
        &SwiftMapper,
        &HashSet::new(),
        &classifier_for_types(std::slice::from_ref(&ty)),
        &InlineRecursion::default(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &std::collections::HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        false,
        &mut out,
    )
    .unwrap();

    assert!(
        out.contains("public let customProperties: [String: JSONValue]"),
        "the Map<String, Json> field must be a [String: JSONValue] stored property:\n{out}"
    );
    assert!(
        !out.contains("[String: String]"),
        "the Json value must not fall back to the leaf-JSON String convention:\n{out}"
    );
}

/// Regression: a required bare `Json` field used to prune the containing struct to an opaque
/// alias. An enum carrying that struct then aliased too, and a DTO holding the enum kept a
/// non-Codable stored property, so the generated module did not compile. `JSONValue` makes the
/// bare field representable, so the struct, the enum and the holder all stay first-class.
#[test]
fn a_required_bare_json_field_keeps_its_enum_and_holder_codable() {
    let json_schema = serde_struct(
        "JsonSchemaFormat",
        vec![
            named_field("name", TypeRef::Optional(Box::new(TypeRef::String))),
            named_field("schema", TypeRef::Json),
        ],
    );
    let response_format = crate::core::ir::EnumDef {
        name: "ResponseFormat".to_string(),
        rust_path: "demo::ResponseFormat".to_string(),
        has_serde: true,
        variants: vec![crate::core::ir::EnumVariant {
            name: "JsonSchema".to_string(),
            is_tuple: true,
            fields: vec![named_field("0", TypeRef::Named("JsonSchemaFormat".to_string()))],
            ..Default::default()
        }],
        ..Default::default()
    };
    let request = serde_struct(
        "ChatCompletionRequest",
        vec![named_field(
            "response_format",
            TypeRef::Optional(Box::new(TypeRef::Named("ResponseFormat".to_string()))),
        )],
    );
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![json_schema, request],
        enums: vec![response_format],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());
    assert!(
        known.contains("JsonSchemaFormat"),
        "a bare Json field has a Codable JSONValue stand-in: {known:?}"
    );
    assert!(
        known.contains("ChatCompletionRequest"),
        "the DTO holding the enum must stay first-class: {known:?}"
    );
    assert!(
        super::super::enums::all_variants_codable_safe(&api.enums[0], &known),
        "the enum payload must stay Codable: {known:?}"
    );

    let mut out = String::new();
    emit_first_class_struct(
        &api.types[0],
        &SwiftMapper,
        &HashSet::new(),
        &classifier_for_types(&api.types),
        &InlineRecursion::default(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &std::collections::HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        false,
        &mut out,
    )
    .unwrap();

    assert!(
        out.contains("public let schema: JSONValue"),
        "the bare Json field must be a JSONValue stored property:\n{out}"
    );
}

/// The shipped defect: one `serde_json::Value` field made the whole containing type fall through
/// to `public typealias AssistantMessage = RustBridge.AssistantMessage`, silently dropping
/// `Codable`/`Hashable`/`Sendable`, every stored property and the initializer signature for it and
/// every type embedding it. An unrepresentable field must be held untyped instead, with a warning
/// naming the owner and the field, while the type stays a normal first-class struct.
#[tracing_test::traced_test]
#[test]
fn an_unrepresentable_field_is_held_untyped_without_aliasing_the_containing_struct() {
    let ty = serde_struct(
        "AssistantMessage",
        vec![
            named_field("role", TypeRef::String),
            named_field(
                "citations",
                TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Json)))),
            ),
        ],
    );
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![ty],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());
    let classifier = FirstClassClassifier::classify(&api.types, &api.enums, &HashSet::new());
    let recursion = InlineRecursion::new(api.types.iter());
    assert!(
        known.contains("AssistantMessage"),
        "one unrepresentable field must not keep the type out of the first-class set: {known:?}"
    );
    assert!(
        can_emit_first_class_struct(&api.types[0], &SwiftMapper, &HashSet::new(), &classifier, &recursion),
        "the type must still be emittable as a first-class struct"
    );

    let mut out = String::new();
    emit_first_class_struct(
        &api.types[0],
        &SwiftMapper,
        &HashSet::new(),
        &classifier,
        &recursion,
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &std::collections::HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        false,
        &mut out,
    )
    .unwrap();

    assert!(
        out.contains("public struct AssistantMessage: Codable, Sendable, Hashable"),
        "the containing type must stay a normal struct:\n{out}"
    );
    assert!(
        out.contains("public let role: String"),
        "the representable field must survive:\n{out}"
    );
    assert!(
        out.contains("public let citations: JSONValue?") && out.contains("rb.__alef_json_citations()"),
        "the unrepresentable field must stay reachable, read from its JSON getter:\n{out}"
    );

    let module = generated_swift_module(&api, "public struct AssistantMessage");
    assert!(
        !module.contains("public typealias AssistantMessage = RustBridge.AssistantMessage"),
        "the whole type must never collapse into a bridge alias:\n{module}"
    );

    logs_assert(|lines: &[&str]| {
        if lines
            .iter()
            .any(|line| line.contains("AssistantMessage") && line.contains("citations"))
        {
            Ok(())
        } else {
            Err(format!(
                "expected a warning naming the owner type and field, got: {lines:?}"
            ))
        }
    });
}

/// A type with nothing representable left after skipping keeps its `RustBridge` typealias (so it
/// stays reachable) with a warning naming the omitted fields, rather than failing generation or
/// emitting an empty struct.
#[tracing_test::traced_test]
#[test]
fn a_type_whose_only_field_is_unrepresentable_keeps_the_bridge_typealias() {
    let ty = serde_struct(
        "ServerToolBlock",
        vec![named_field("block", TypeRef::Optional(Box::new(TypeRef::Json)))],
    );
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![ty],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());
    assert!(
        !known.contains("ServerToolBlock"),
        "a type with no representable field must not be classified first-class: {known:?}"
    );

    let module = generated_swift_module(&api, "public typealias ServerToolBlock = RustBridge.ServerToolBlock");
    assert!(
        module.contains("public typealias ServerToolBlock = RustBridge.ServerToolBlock"),
        "the type must stay reachable through its bridge alias:\n{module}"
    );
    assert!(
        !module.contains("public struct ServerToolBlock"),
        "an empty struct must never be emitted:\n{module}"
    );
    logs_assert(|lines: &[&str]| {
        if lines
            .iter()
            .any(|line| line.contains("ServerToolBlock") && line.contains("block"))
        {
            Ok(())
        } else {
            Err(format!(
                "expected a warning naming the owner type and field, got: {lines:?}"
            ))
        }
    });
}

/// `Option<Box<Node>>` extracts as `Option<Named(Node)>`: `Box` made the Rust value
/// heap-allocated, but Swift's inline `Optional` does not reproduce that indirection. Once
/// `label` admits `Node` into `known`, a naive `Named` check would accept `next` as a stored
/// `Node?` property, which Swift rejects as a recursive value type. The cycle check must reject
/// it independently of first-class membership.
#[tracing_test::traced_test]
#[test]
fn an_inline_self_reference_is_held_untyped_not_bound_as_a_recursive_value() {
    let ty = serde_struct(
        "Node",
        vec![
            named_field("label", TypeRef::String),
            named_field("next", TypeRef::Optional(Box::new(TypeRef::Named("Node".to_string())))),
        ],
    );
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![ty],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());
    let classifier = FirstClassClassifier::classify(&api.types, &api.enums, &HashSet::new());
    let recursion = InlineRecursion::new(api.types.iter());
    assert!(
        known.contains("Node"),
        "`label` must still admit Node as a first-class struct: {known:?}"
    );
    assert!(
        !first_class_field_emitted(&api.types[0].fields[1], "Node", &classifier, &recursion),
        "`next: Option<Box<Node>>` reaches Node inline and must not be emitted as a stored property"
    );
    let visible: Vec<&str> = first_class_visible_fields(&api.types[0], &classifier, &recursion)
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(visible, vec!["label"], "only the scalar field is representable");

    let mut out = String::new();
    emit_first_class_struct(
        &api.types[0],
        &SwiftMapper,
        &HashSet::new(),
        &classifier,
        &recursion,
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &std::collections::HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        false,
        &mut out,
    )
    .unwrap();

    assert!(
        out.contains("public struct Node: Codable, Sendable, Hashable"),
        "the type must stay a normal struct:\n{out}"
    );
    assert!(
        out.contains("public let label: String"),
        "the representable field must survive:\n{out}"
    );
    assert!(
        out.contains("public let next: JSONValue?") && !out.contains("let next: Node"),
        "the inline self-reference must be reachable without a recursive stored property:\n{out}"
    );
    logs_assert(|lines: &[&str]| {
        if lines
            .iter()
            .any(|line| line.contains("Swift DTO 'Node'") && line.contains("'next'"))
        {
            Ok(())
        } else {
            Err(format!("expected a warning naming Node and next, got: {lines:?}"))
        }
    });
}

/// A two-hop inline cycle (`A { b: Option<B> }`, `B { a: Option<A> }`) is not resolved by only
/// checking the owner's own name. Both cycle edges must be omitted while the non-cyclic fields
/// survive. A *required* inline edge (what `Box` hides from the extractor, leaving a bare `Named`)
/// would make the omitted field lossy and force the opaque alias instead.
#[tracing_test::traced_test]
#[test]
fn a_mutual_inline_recursion_omits_both_cycle_edges() {
    let a = serde_struct(
        "A",
        vec![
            named_field("label", TypeRef::String),
            named_field("b", TypeRef::Optional(Box::new(TypeRef::Named("B".to_string())))),
        ],
    );
    let b = serde_struct(
        "B",
        vec![
            named_field("tag", TypeRef::String),
            named_field("a", TypeRef::Optional(Box::new(TypeRef::Named("A".to_string())))),
        ],
    );
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![a, b],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());
    let classifier = FirstClassClassifier::classify(&api.types, &api.enums, &HashSet::new());
    let recursion = InlineRecursion::new(api.types.iter());
    assert!(
        known.contains("A") && known.contains("B"),
        "each scalar field must admit its type despite the cycle: {known:?}"
    );

    let visible = |index: usize| -> Vec<String> {
        first_class_visible_fields(&api.types[index], &classifier, &recursion)
            .iter()
            .map(|field| field.name.clone())
            .collect()
    };
    assert_eq!(visible(0), vec!["label"], "A.b participates in the inline cycle");
    assert_eq!(visible(1), vec!["tag"], "B.a participates in the inline cycle");

    let mut out = String::new();
    for ty in &api.types {
        emit_first_class_struct(
            ty,
            &SwiftMapper,
            &HashSet::new(),
            &classifier,
            &recursion,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            "DemoError",
            &std::collections::HashSet::new(),
            &Default::default(),
            "AlefWireKey",
            false,
            &mut out,
        )
        .unwrap();
    }
    assert!(
        out.contains("public let label: String") && out.contains("public let tag: String"),
        "the non-cyclic fields must survive:\n{out}"
    );
    assert!(
        !out.contains("let b: B") && !out.contains("let a: A"),
        "both inline cycle edges must be omitted:\n{out}"
    );
}

/// A strict decoder rejects every key absent from its `CodingKeys`. An omitted field is still
/// serialized by the Rust struct, so no correct strict struct exists: the type keeps the opaque
/// `RustBridge` alias, where Rust serde keeps enforcing the strict key set (alef #1028).
#[test]
fn deny_unknown_fields_with_an_omitted_field_keeps_the_opaque_alias() {
    let mut ty = serde_struct(
        "StrictMessage",
        vec![
            named_field("role", TypeRef::String),
            named_field(
                "citations",
                TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Json)))),
            ),
        ],
    );
    ty.serde_deserialization.deny_unknown_fields = true;
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![ty],
        ..Default::default()
    };

    let files = SwiftBackend
        .generate_bindings(&api, &swift_config())
        .expect("a strict DTO with an omitted field must stay opaque, not fail generation");
    assert!(
        files.iter().any(|file| file
            .content
            .contains("typealias StrictMessage = RustBridge.StrictMessage")),
        "the type must keep the opaque alias"
    );
    assert!(
        !files.iter().any(
            |file| file.content.contains("struct StrictMessage:") || file.content.contains("struct StrictMessage ")
        ),
        "no lenient first-class struct may be emitted for a strict type"
    );
}

/// A `Vec<Named>` field whose element is itself a first-class DTO bridges as the real element
/// handle, so the first-class wrapper maps each `RustBridge` element instead of decoding JSON
/// strings. This matches the RustBridge getter/owned-vec accessor element type.
#[test]
fn first_class_parent_maps_a_vec_of_first_class_dtos_by_handle() {
    let parent = serde_struct(
        "BatchResults",
        vec![named_field(
            "results",
            TypeRef::Vec(Box::new(TypeRef::Named("BatchResult".into()))),
        )],
    );
    let child = serde_struct("BatchResult", vec![named_field("url", TypeRef::String)]);
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![parent, child],
        ..Default::default()
    };

    let module = generated_swift_module(&api, "struct BatchResults");
    assert!(
        module.contains("try rb.results().map { try BatchResult($0) }"),
        "a Vec of first-class DTOs must map the element handles: {module}"
    );
    assert!(
        !module.contains("self.results = try JSONDecoder"),
        "the wrapper must not JSON-decode a handle-backed element: {module}"
    );
}
