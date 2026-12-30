use super::*;
use crate::core::ir::{ParamDef, TypeRef};
use ahash::AHashSet;

/// A borrowed parameter as extraction records it, with the source spelling kept.
fn borrowed(source: &str) -> ParamDef {
    let element = if source.contains("Doc") {
        TypeRef::Named("Doc".to_string())
    } else if source.contains("char") {
        TypeRef::Char
    } else {
        TypeRef::String
    };
    let ty = if source.contains('[') || source.contains("Vec<") {
        TypeRef::Vec(Box::new(element))
    } else {
        element
    };
    ParamDef {
        name: "v".to_string(),
        ty,
        optional: source.starts_with("Option<"),
        is_ref: true,
        vec_inner_is_ref: source.contains("[&") || source.contains("Vec<&"),
        original_type: Some(source.to_string()),
        ..ParamDef::default()
    }
}

#[test]
fn a_dto_is_lendable_unless_no_conversion_produces_the_borrow() {
    let opaque = AHashSet::new();
    for ty in [
        "&Doc",
        "Option<&Doc>",
        "&[Doc]",
        "&Vec<Doc>",
        "Option<&[Doc]>",
        "&crate::Doc",
        "&[&Doc]",
        "Option<&[&Doc]>",
        "Option<&Vec<Doc>>",
        "&Option<Doc>",
        "&Box<Doc>",
        "&Arc<Doc>",
        "&[Box<Doc>]",
    ] {
        assert!(is_borrowed_dto(&borrowed(ty), &opaque), "{ty}");
    }
    for ty in ["&'static [Doc]", "&Rc<Doc>", "&[&Box<Doc>]"] {
        assert!(!is_borrowed_dto(&borrowed(ty), &opaque), "{ty}");
    }
}

#[test]
fn string_and_char_slices_are_lent_in_the_form_the_core_borrows() {
    for (ty, argument) in [
        ("&[String]", "&v"),
        ("&Vec<String>", "&v"),
        ("Option<&[String]>", "v.as_deref()"),
        ("Option<&Vec<String>>", "v.as_ref()"),
        (
            "Option<&Vec<&str>>",
            "v.as_ref().map(|v| v.iter().map(String::as_str).collect::<Vec<_>>()).as_ref()",
        ),
    ] {
        assert_eq!(
            str_slice_argument(&borrowed(ty), "v").as_deref(),
            Some(argument),
            "{ty}"
        );
    }
    for ty in ["&'static [char]", "&'static [&'static str]", "&Box<[String]>"] {
        assert_eq!(str_slice_argument(&borrowed(ty), "v"), None, "{ty}");
    }
}

#[test]
fn hand_built_ir_without_a_source_spelling_describes_the_plain_form() {
    let param = ParamDef {
        name: "v".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::String)),
        is_ref: true,
        ..ParamDef::default()
    };
    assert_eq!(str_slice_argument(&param, "v").as_deref(), Some("&v"));
}

#[test]
fn references_to_strings_and_chars_are_lent_as_references() {
    for (ty, argument) in [
        ("&[&String]", "&v.iter().collect::<Vec<_>>()"),
        (
            "Option<&[&String]>",
            "v.as_ref().map(|v| v.iter().collect::<Vec<_>>()).as_deref()",
        ),
        (
            "&[&char]",
            "&v.iter().map(|s| s.chars().next().unwrap_or('*')).collect::<Vec<_>>().iter().collect::<Vec<_>>()",
        ),
        (
            "Option<&[&char]>",
            "v.as_ref().map(|v| v.iter().map(|s| s.chars().next().unwrap_or('*')).collect::<Vec<_>>())\
             .as_ref().map(|v| v.iter().collect::<Vec<_>>()).as_deref()",
        ),
    ] {
        assert_eq!(
            str_slice_argument(&borrowed(ty), "v").as_deref(),
            Some(argument),
            "{ty}"
        );
    }
}
