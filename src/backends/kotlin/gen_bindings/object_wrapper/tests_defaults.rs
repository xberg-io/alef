use super::tests::{make_enum, make_field, make_variant};
use super::*;
use crate::core::ir::TypeRef;

/// A Rust `Default` impl is not enough to make the emitted Kotlin data class constructible with
/// no arguments: every constructor parameter must also carry a Kotlin default. A non-optional
/// scalar with no typed default emits a bare `val count: Int`, so `Counters()` would not compile.
#[test]
fn default_constructible_excludes_types_with_a_bare_constructor_parameter() {
    let counters = crate::core::ir::TypeDef {
        name: "Counters".to_string(),
        rust_path: "crate::Counters".to_string(),
        fields: vec![make_field(
            "count",
            TypeRef::Primitive(crate::core::ir::PrimitiveType::I32),
        )],
        has_default: true,
        ..Default::default()
    };

    let constructible =
        default_constructible_type_names(std::slice::from_ref(&counters), &std::collections::HashMap::new());

    assert!(
        !constructible.contains("Counters"),
        "a type with a bare `val count: Int` parameter is not default-constructible; got {constructible:?}",
    );
}

/// Types whose every parameter defaults — here a `Vec` (`= emptyList()`) and an `Option`
/// (`= null`) — stay in the set.
#[test]
fn default_constructible_keeps_types_whose_every_parameter_defaults() {
    let mut maybe_name = make_field("name", TypeRef::String);
    maybe_name.optional = true;
    let settings = crate::core::ir::TypeDef {
        name: "Settings".to_string(),
        rust_path: "crate::Settings".to_string(),
        fields: vec![make_field("tags", TypeRef::Vec(Box::new(TypeRef::String))), maybe_name],
        has_default: true,
        ..Default::default()
    };

    let constructible =
        default_constructible_type_names(std::slice::from_ref(&settings), &std::collections::HashMap::new());

    assert!(
        constructible.contains("Settings"),
        "every parameter defaults, so the type is default-constructible; got {constructible:?}",
    );
}

/// The set must be a greatest fixpoint, not a single pass. `Outer`'s only field defaults to
/// `Inner()`, which is valid only while `Inner` is itself constructible — so dropping `Inner`
/// has to drop `Outer` on a later iteration.
#[test]
fn default_constructible_propagates_removal_to_dependent_types() {
    let inner = crate::core::ir::TypeDef {
        name: "Inner".to_string(),
        rust_path: "crate::Inner".to_string(),
        fields: vec![make_field(
            "count",
            TypeRef::Primitive(crate::core::ir::PrimitiveType::I32),
        )],
        has_default: true,
        ..Default::default()
    };
    let mut nested = make_field("inner", TypeRef::Named("Inner".to_string()));
    nested.typed_default = Some(crate::core::ir::DefaultValue::Empty);
    let outer = crate::core::ir::TypeDef {
        name: "Outer".to_string(),
        rust_path: "crate::Outer".to_string(),
        fields: vec![nested],
        has_default: true,
        ..Default::default()
    };

    let constructible = default_constructible_type_names(&[inner, outer], &std::collections::HashMap::new());

    assert!(
        !constructible.contains("Inner"),
        "Inner has a bare parameter; got {constructible:?}",
    );
    assert!(
        !constructible.contains("Outer"),
        "Outer defaulted to `Inner()`, so dropping Inner must drop Outer too; got {constructible:?}",
    );
}

#[test]
fn dto_bare_enum_default_is_omittable_while_required_sibling_stays_required() {
    let mut alt_text = make_field("alt_text", TypeRef::Named("CaptionAltTextMode".to_string()));
    alt_text.default = Some("/* serde(default) */".to_string());
    alt_text.typed_default = Some(crate::core::ir::DefaultValue::EnumVariant("Preserve".to_string()));
    let ty = crate::core::ir::TypeDef {
        name: "CaptioningConfig".to_string(),
        fields: vec![make_field("llm", TypeRef::Named("LlmConfig".to_string())), alt_text],
        ..Default::default()
    };
    let enum_defaults = std::collections::HashMap::from([("CaptionAltTextMode".to_string(), "Preserve".to_string())]);
    let mut out = String::new();
    emit_type_with_imports(
        &ty,
        &mut out,
        &mut std::collections::BTreeSet::new(),
        &enum_defaults,
        &std::collections::HashSet::new(),
        &std::collections::HashSet::new(),
        None,
    );

    assert!(out.contains("val llm: LlmConfig"), "{out}");
    assert!(!out.contains("val llm: LlmConfig ="), "{out}");
    assert!(
        out.contains("val altText: CaptionAltTextMode = CaptionAltTextMode.PRESERVE"),
        "{out}"
    );
}

/// Kotlin's half of the cross-language default control, against the same oracle C# and Java use
/// (`backends::csharp::gen_bindings::types::tests`,
/// `backends::java::gen_bindings::types::tests`). See `backends::default_agreement_tests` for the
/// argument: a backend that stops consuming `typed_default` renders its type's zero, which looks
/// exactly like a real initializer until another backend is asked the same question.
///
/// `kotlin_field_default` returns the whole ` = <literal>` suffix, so the comparison strips the
/// assignment as well as the width suffix.
#[test]
fn kotlin_field_defaults_agree_with_the_swift_renderer() {
    use crate::backends::swift::gen_bindings::dto::swift_typed_default_literal;
    use crate::core::ir::{DefaultValue, PrimitiveType};
    use std::collections::{HashMap, HashSet};

    let fixture = [
        (
            "bool true",
            TypeRef::Primitive(PrimitiveType::Bool),
            DefaultValue::BoolLiteral(true),
        ),
        (
            "fractional f32",
            TypeRef::Primitive(PrimitiveType::F32),
            DefaultValue::FloatLiteral(0.7),
        ),
        (
            "whole-valued f64",
            TypeRef::Primitive(PrimitiveType::F64),
            DefaultValue::FloatLiteral(2.0),
        ),
        (
            "large integer",
            TypeRef::Primitive(PrimitiveType::U64),
            DefaultValue::IntLiteral(10_485_760),
        ),
        (
            "string",
            TypeRef::String,
            DefaultValue::StringLiteral("balanced".to_string()),
        ),
    ];

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    for (label, ty, value) in fixture {
        let swift = swift_typed_default_literal(&value).expect("the oracle renders every fixture value");
        let kotlin = super::types::kotlin_field_default(&ty, false, Some(&value), &enum_defaults, &constructible);
        let literal = kotlin
            .strip_prefix(" = ")
            .unwrap_or_else(|| panic!("kotlin dropped the default for `{label}`, rendering `{kotlin}`"));

        // Kotlin suffixes a `Float` with `f` and a 64-bit integer with `L`; Swift suffixes
        // neither. Normalising rather than skipping those cases keeps every fixture value inside
        // the comparison. ~keep
        assert_eq!(
            literal.trim_end_matches(['f', 'L']),
            swift,
            "Kotlin and Swift disagree on the default for `{label}`: kotlin `{literal}`, swift `{swift}`"
        );
    }
}

/// The regression this control was extended for: `{f}` on a whole-valued `f64` prints `1`, and
/// `val ratio: Double = 1` is an integer literal Kotlin refuses to widen. NaN and the infinities
/// print as `NaN`/`inf`, which name nothing — those must drop to "no default" rather than to
/// source that does not parse.
#[test]
fn whole_valued_and_non_finite_float_defaults_stay_valid_kotlin() {
    use crate::core::ir::{DefaultValue, PrimitiveType};
    use std::collections::{HashMap, HashSet};

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    assert_eq!(
        super::types::kotlin_field_default(
            &TypeRef::Primitive(PrimitiveType::F64),
            false,
            Some(&DefaultValue::FloatLiteral(1.0)),
            &enum_defaults,
            &constructible,
        ),
        " = 1.0",
        "a Double initializer needs a decimal point"
    );
    assert_eq!(
        super::types::kotlin_field_default(
            &TypeRef::Primitive(PrimitiveType::F32),
            false,
            Some(&DefaultValue::FloatLiteral(1.0)),
            &enum_defaults,
            &constructible,
        ),
        " = 1.0f"
    );

    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let rendered = super::types::kotlin_field_default(
            &TypeRef::Primitive(PrimitiveType::F64),
            false,
            Some(&DefaultValue::FloatLiteral(value)),
            &enum_defaults,
            &constructible,
        );
        assert_eq!(
            rendered, "",
            "a non-finite default has no Kotlin literal and must leave the parameter required"
        );
    }
}

/// The function-call half of the same control. A `#[serde(default = "path")]` whose body alef
/// never sees used to fall through to the type-driven fallbacks, so a `Vec` field answered with
/// `emptyList()` and a `Map` field with `emptyMap()` — a *claim* about the Rust value, and a wrong
/// one for every default function that returns a populated collection. Kotlin cannot call the Rust
/// function from a data-class parameter default, so the only honest rendering is none at all,
/// which is what the non-finite `FloatLiteral` case above already does.
#[test]
fn a_function_call_default_never_becomes_an_empty_kotlin_collection() {
    use crate::core::ir::DefaultValue;
    use std::collections::{HashMap, HashSet};

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    for default in [
        DefaultValue::FunctionCall("default_stop_words".to_string()),
        DefaultValue::PublicFunctionCall("Settings::default_stop_words".to_string()),
    ] {
        for ty in [
            TypeRef::Vec(Box::new(TypeRef::String)),
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        ] {
            let rendered =
                super::types::kotlin_field_default(&ty, false, Some(&default), &enum_defaults, &constructible);
            assert_eq!(
                rendered, "",
                "a `{default:?}` on `{ty:?}` has no Kotlin literal and must leave the parameter required, \
                 not claim the empty collection"
            );
        }
    }
}

/// The apparatus check for the test above. A field with *no* typed default at all still needs the
/// empty-collection fallback — that is the feature-gated-field case `kotlin_field_default` was
/// written for, and the Jackson Kotlin module fails deserialization without it. Without this, the
/// assertion above would pass equally against an emitter that had stopped defaulting collections
/// entirely.
#[test]
fn a_field_with_no_default_still_gets_the_empty_kotlin_collection() {
    use std::collections::{HashMap, HashSet};

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    assert_eq!(
        super::types::kotlin_field_default(
            &TypeRef::Vec(Box::new(TypeRef::String)),
            false,
            None,
            &enum_defaults,
            &constructible,
        ),
        " = emptyList()"
    );
    assert_eq!(
        super::types::kotlin_field_default(
            &TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            false,
            None,
            &enum_defaults,
            &constructible,
        ),
        " = emptyMap()"
    );
}

/// The regression this control exists for: `Unresolved` is a manual `impl Default` body alef read
/// but could not constant-fold (`Self::builder().build()`, a `match`, a computed constructor) —
/// distinct from `Empty`, which *is* the type's own zero. A prior fix folded `Unresolved` into the
/// same `render_kotlin_default` match arm as `Empty`, so every one of these shapes silently got the
/// target-language zero instead of staying required — the same "plausible wrong value" defect the
/// `FunctionCall` control above exists to prevent, just reached through a different `DefaultValue`
/// variant. Every shape here must render exactly the empty string: no default at all.
#[test]
fn an_unresolved_default_never_becomes_a_kotlin_zero() {
    use crate::core::ir::{DefaultValue, PrimitiveType};
    use std::collections::{HashMap, HashSet};

    let enum_defaults: HashMap<String, String> = [("Mode".to_string(), "Fast".to_string())].into();
    let default_constructible: HashSet<String> = ["Settings".to_string()].into();
    let unresolved = DefaultValue::Unresolved("Self::builder().build()".to_string());

    let cases: Vec<(&str, TypeRef, bool)> = vec![
        ("bool", TypeRef::Primitive(PrimitiveType::Bool), false),
        ("i64", TypeRef::Primitive(PrimitiveType::I64), false),
        ("f64", TypeRef::Primitive(PrimitiveType::F64), false),
        ("string", TypeRef::String, false),
        ("vec", TypeRef::Vec(Box::new(TypeRef::String)), false),
        (
            "map",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            false,
        ),
        (
            "optional scalar, not marked optional",
            TypeRef::Optional(Box::new(TypeRef::String)),
            false,
        ),
        ("optional field flag", TypeRef::Primitive(PrimitiveType::I64), true),
        // A `Named` type with a declared `#[default]` enum variant: `render_kotlin_default`'s
        // `Empty` arm would answer `Mode.FAST`, guessing the *declared* variant rather than the
        // one this specific field's unreadable `impl Default` actually picks. ~keep
        (
            "named enum with a declared default",
            TypeRef::Named("Mode".to_string()),
            false,
        ),
        // A `Named` struct type in `default_constructible_types`: the `Empty` arm would answer
        // `Settings()`, which is that type's *own* zero-arg constructor, not necessarily what this
        // field's unreadable default produces. ~keep
        (
            "named default-constructible struct",
            TypeRef::Named("Settings".to_string()),
            false,
        ),
        // A `Named` type with no declared default and not default-constructible: this is the one
        // shape that already returned "no default" before the fix, via the catch-all `_ => None`
        // inside the `Empty` arm. ~keep
        (
            "named type with no default at all",
            TypeRef::Named("Opaque".to_string()),
            false,
        ),
    ];

    for (label, ty, optional) in cases {
        let rendered = super::types::kotlin_field_default(
            &ty,
            optional,
            Some(&unresolved),
            &enum_defaults,
            &default_constructible,
        );
        assert_eq!(
            rendered, "",
            "an `Unresolved` default on `{label}` must leave the parameter required, not guess a zero: got `{rendered}`"
        );
    }
}

/// The disambiguation control at the Kotlin rendering layer, mirroring
/// `default_agreement_tests::empty_and_unresolved_are_distinct_values` but proving the two diverge
/// where it actually matters: the emitted parameter text. `Empty` is exactly `Default::default()`,
/// so the type-zero is the correct rendering and must be unaffected by the `Unresolved` fix above —
/// without this, a regression that reverted the split by re-merging the two match arms would pass
/// every other test in this file while reintroducing the exact defect just fixed.
#[test]
fn empty_and_unresolved_render_differently_for_the_same_shapes() {
    use crate::core::ir::{DefaultValue, PrimitiveType};
    use std::collections::{HashMap, HashSet};

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    let shapes = [
        ("bool", TypeRef::Primitive(PrimitiveType::Bool)),
        ("vec", TypeRef::Vec(Box::new(TypeRef::String))),
        (
            "map",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        ),
        ("string", TypeRef::String),
    ];

    for (label, ty) in shapes {
        let empty =
            super::types::kotlin_field_default(&ty, false, Some(&DefaultValue::Empty), &enum_defaults, &constructible);
        let unresolved = super::types::kotlin_field_default(
            &ty,
            false,
            Some(&DefaultValue::Unresolved("computed()".to_string())),
            &enum_defaults,
            &constructible,
        );
        assert_ne!(
            empty, unresolved,
            "`Empty` and `Unresolved` must render differently for `{label}`: `Empty` is a known zero, \
             `Unresolved` is not — got `{empty}` for both"
        );
        assert!(
            !empty.is_empty(),
            "`Empty` on `{label}` is the type's own zero and must still render one: got `{empty}`"
        );
        assert_eq!(
            unresolved, "",
            "`Unresolved` on `{label}` must leave the parameter required: got `{unresolved}`"
        );
    }
}

/// Regression (A4): an internally tagged enum whose variants are all struct or unit variants
/// must carry Jackson's *declarative* polymorphism — `@JsonTypeInfo` + `@JsonSubTypes` — the
/// same model the Java emitter uses.
///
/// The previous shape put a custom `@JsonSerialize(using = …Serializer::class)` on the sealed
/// base and cancelled it on every subclass with `using = JsonSerializer.None::class`. Jackson
/// resolves a serializer by *runtime* class, so passing `List<PageAction>` as `Object` reached
/// the subclass, whose `None` reset suppressed the inherited base serializer: the only code
/// that wrote the `type` tag never ran and the payload went out untagged.
#[test]
fn internally_tagged_sealed_class_uses_declarative_jackson_polymorphism() {
    let en = make_enum(
        "PageAction",
        Some("type"),
        false,
        Some("camelCase"),
        vec![
            make_variant("Click", None, vec![make_field("selector", TypeRef::String)]),
            make_variant(
                "ExecuteJs",
                Some("executeJs"),
                vec![make_field("script", TypeRef::String)],
            ),
            make_variant("Scrape", None, vec![]),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains(
            "@com.fasterxml.jackson.annotation.JsonTypeInfo(use = com.fasterxml.jackson.annotation.JsonTypeInfo.Id.NAME, property = \"type\", visible = false)"
        ),
        "internally tagged sealed class must declare @JsonTypeInfo with the serde tag; got:\n{out}",
    );
    assert!(
        out.contains(
            "com.fasterxml.jackson.annotation.JsonSubTypes.Type(value = PageAction.Click::class, name = \"click\")"
        ),
        "every variant needs a @JsonSubTypes.Type mapping its wire name; got:\n{out}",
    );
    assert!(
        out.contains(
            "com.fasterxml.jackson.annotation.JsonSubTypes.Type(value = PageAction.ExecuteJs::class, name = \"executeJs\")"
        ),
        "a `#[serde(rename)]`d variant must map to its renamed wire name; got:\n{out}",
    );
    assert!(
        out.contains(
            "com.fasterxml.jackson.annotation.JsonSubTypes.Type(value = PageAction.Scrape::class, name = \"scrape\")"
        ),
        "unit variants need a @JsonSubTypes.Type too; got:\n{out}",
    );
    assert!(
        !out.contains("com.fasterxml.jackson.databind.JsonSerializer.None::class"),
        "no variant may cancel the base serializer — that is the defect; got:\n{out}",
    );
    assert!(
        !out.contains("PageActionSerializer"),
        "the custom base serializer must be gone once polymorphism is declarative; got:\n{out}",
    );
    assert!(
        out.contains("@com.fasterxml.jackson.annotation.JsonIgnoreProperties(ignoreUnknown = true)"),
        "the sealed base must tolerate payload drift like its Java counterpart; got:\n{out}",
    );
    assert!(
        out.contains("private class PageActionScrapeDeserializer"),
        "a unit variant is a Kotlin `object`; without a singleton deserializer Jackson builds a \
         second instance through the private constructor and `==` stops holding; got:\n{out}",
    );
}

/// Regression (A5): a plain unit-only enum must render as its wire value.
///
/// Without the override `LinkType.ANCHOR.toString()` is `"ANCHOR"`, so any assertion or log
/// line comparing against the serde wire form (`"anchor"`) silently fails. The Java emitter
/// already returns the wire value from `toString()`.
#[test]
fn unit_only_enum_to_string_returns_the_wire_value() {
    let en = make_enum(
        "LinkType",
        None,
        false,
        Some("snake_case"),
        vec![
            make_variant("Internal", None, vec![]),
            make_variant("Anchor", None, vec![]),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("override fun toString(): String = toWire()"),
        "a generated enum must render as its wire value, not its Kotlin constant name; got:\n{out}",
    );
}
