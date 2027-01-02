//! Kotlin/Native type, enum, and error emission for data class declarations.
//!
//! These emitters produce Kotlin code for data types — they are distinct from
//! function body emission because data classes use the Kotlin/Native type set
//! (no `cinterop` types in struct fields).

use crate::codegen::error_gen::LastErrorField;
use crate::core::ir::{EnumDef, ErrorDef, FieldDef, TypeDef};

use super::{error_properties, native_type_str};
use crate::backends::kotlin::gen_bindings::{kotlin_field_name, to_screaming_snake};

pub(crate) fn emit_native_type(ty: &TypeDef, out: &mut String) {
    if !ty.doc.is_empty() {
        let doc_lines: Vec<String> = ty.doc.lines().map(ToString::to_string).collect();
        out.push_str(&crate::backends::kotlin::template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "",
                lines => doc_lines,
            },
        ));
    }
    // Enumerate before filtering so `original_idx` stays stable for positional field naming, then
    // drop `binding_excluded` fields entirely — a field-level `alef(skip)` must never reach the
    // public data class. The extract sanitizer rewrites an unresolvable field type to `String`,
    // so emitting a skipped field here fabricates a nullable scalar the Rust side cannot fill.
    let visible_fields: Vec<(usize, &FieldDef)> = ty
        .fields
        .iter()
        .enumerate()
        .filter(|(_, field)| !field.binding_excluded)
        .collect();
    // Instance methods are not generated, only named: this backend has no handle type to call
    // them on.
    let (instance_methods, _) = crate::codegen::shared::partition_methods(&ty.methods);
    for method in instance_methods.iter().filter(|method| !method.sanitized) {
        tracing::warn!(type_name = %ty.name, method = %method.name, "method omitted from the Kotlin/Native bindings");
        out.push_str(&format!(
            "// `{}.{}` is not generated: instance methods are unsupported.\n",
            ty.name, method.name
        ));
    }
    // With every field excluded there is no constructor property for a data class. ~keep
    if visible_fields.is_empty() {
        out.push_str(&crate::backends::kotlin::template_env::render(
            "empty_class.jinja",
            crate::alef_context! {
                name => &ty.name,
            },
        ));
        return;
    }
    out.push_str(&crate::backends::kotlin::template_env::render(
        "data_class_header.jinja",
        crate::alef_context! {
            name => &ty.name,
        },
    ));
    for (position, (idx, field)) in visible_fields.iter().enumerate() {
        let ty_str = native_type_str(&field.ty, field.optional);
        let name = kotlin_field_name(&field.name, *idx);
        let comma = if position + 1 == visible_fields.len() { "" } else { "," };
        out.push_str(&crate::backends::kotlin::template_env::render(
            "class_field.jinja",
            crate::alef_context! {
                name => &name,
                type => &ty_str,
                comma => comma,
            },
        ));
    }

    out.push_str(")\n");
}

/// `name` as written inside a sealed class whose variants are `shadowing`: a variant of the same
/// name hides the type, which then needs its package.
fn unshadowed(name: &str, shadowing: &[&str], package: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in name.chars().chain([' ']) {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        if shadowing.contains(&word.as_str()) {
            out.push_str(match word.as_str() {
                "List" | "Map" => "kotlin.collections",
                "Boolean" | "Byte" | "ByteArray" | "Char" | "Double" | "Float" | "Int" | "Long" | "Short"
                | "String" | "Unit" => "kotlin",
                _ => package,
            });
            out.push('.');
        }
        out.push_str(&word);
        word.clear();
        out.push(c);
    }
    out.pop();
    out
}

pub(crate) fn emit_native_enum(en: &EnumDef, package: &str, out: &mut String) {
    let shadowing: Vec<&str> = en.variants.iter().map(|variant| variant.name.as_str()).collect();
    let parent = unshadowed(&en.name, &shadowing, package);
    if !en.doc.is_empty() {
        let doc_lines: Vec<String> = en.doc.lines().map(ToString::to_string).collect();
        out.push_str(&crate::backends::kotlin::template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "",
                lines => doc_lines,
            },
        ));
    }
    let all_unit = en.variants.iter().all(|v| v.fields.is_empty());
    if all_unit {
        out.push_str(&crate::backends::kotlin::template_env::render(
            "enum_class_header.jinja",
            crate::alef_context! {
                name => &en.name,
            },
        ));
        let names: Vec<String> = en.variants.iter().map(|v| to_screaming_snake(&v.name)).collect();
        for (idx, name) in names.iter().enumerate() {
            let comma = if idx + 1 == names.len() { ";" } else { "," };
            out.push_str(&crate::backends::kotlin::template_env::render(
                "enum_variant.jinja",
                crate::alef_context! {
                    name => name,
                    comma => comma,
                },
            ));
        }
        out.push_str("}\n");
    } else {
        out.push_str(&crate::backends::kotlin::template_env::render(
            "sealed_class_header.jinja",
            crate::alef_context! {
                name => &en.name,
            },
        ));
        for variant in &en.variants {
            let visible_fields: Vec<(usize, &FieldDef)> = variant
                .fields
                .iter()
                .enumerate()
                .filter(|(_, field)| !field.binding_excluded)
                .collect();
            if visible_fields.is_empty() {
                out.push_str(&crate::backends::kotlin::template_env::render(
                    "sealed_object_variant.jinja",
                    crate::alef_context! {
                        name => &variant.name,
                        parent_name => &parent,
                    },
                ));
            } else {
                out.push_str(&crate::backends::kotlin::template_env::render(
                    "variant_data_class_header.jinja",
                    crate::alef_context! {
                        name => &variant.name,
                    },
                ));
                for (position, (idx, f)) in visible_fields.iter().enumerate() {
                    let ty_str = unshadowed(&native_type_str(&f.ty, f.optional), &shadowing, package);
                    let name = kotlin_field_name(&f.name, *idx);
                    let comma = if position + 1 == visible_fields.len() { "" } else { "," };
                    out.push_str(&crate::backends::kotlin::template_env::render(
                        "variant_class_field.jinja",
                        crate::alef_context! {
                            name => &name,
                            type => &ty_str,
                            comma => comma,
                        },
                    ));
                }
                out.push_str(&crate::backends::kotlin::template_env::render(
                    "variant_close.jinja",
                    crate::alef_context! {
                        parent_name => &parent,
                    },
                ));
            }
        }
        out.push_str("}\n");
    }
}

pub(crate) fn emit_native_error(error: &ErrorDef, captured: &[LastErrorField], out: &mut String) {
    let properties = error_properties::properties(error, captured);
    if !error.doc.is_empty() {
        let doc_lines: Vec<String> = error.doc.lines().map(ToString::to_string).collect();
        out.push_str(&crate::backends::kotlin::template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "",
                lines => doc_lines,
            },
        ));
    }
    out.push_str(&crate::backends::kotlin::template_env::render(
        "error_sealed_class_header.jinja",
        crate::alef_context! {
            name => &error.name,
            base => "Exception",
            thrown => true,
            carries_message => true,
        },
    ));
    for variant in &error.variants {
        let names = error_properties::field_names(variant, &properties);
        let message = error_properties::message(variant, &names);
        let visible_fields: Vec<(usize, &FieldDef)> = variant
            .fields
            .iter()
            .enumerate()
            .filter(|(_, field)| !variant.is_unit && !field.binding_excluded)
            .collect();
        if visible_fields.is_empty() {
            // A class, not an `object`: each throw has its own message and values.
            out.push_str(&crate::backends::kotlin::template_env::render(
                "error_object_variant.jinja",
                crate::alef_context! {
                    keyword => "class",
                    name => &variant.name,
                    parent_name => &error.name,
                    message => message,
                },
            ));
            continue;
        }
        out.push_str(&crate::backends::kotlin::template_env::render(
            "variant_data_class_header.jinja",
            crate::alef_context! {
                name => &variant.name,
            },
        ));
        for (position, (idx, f)) in visible_fields.iter().enumerate() {
            let carried = error_properties::is_the_message(variant, f);
            // A value the C ABI does not carry is `null`, never a made-up one. ~keep
            let mut ty_str = native_type_str(&f.ty, f.optional);
            if !carried && !ty_str.ends_with('?') {
                ty_str.push('?');
            }
            let name = &names[*idx];
            let modifier = if name == "message" { "override " } else { "" };
            let comma = if position + 1 == visible_fields.len() { "" } else { "," };
            out.push_str(&crate::backends::kotlin::template_env::render(
                "error_field.jinja",
                crate::alef_context! {
                    modifier => modifier,
                    name => name,
                    type => &ty_str,
                    comma => comma,
                },
            ));
        }
        out.push_str(&crate::backends::kotlin::template_env::render(
            "error_variant_close.jinja",
            crate::alef_context! {
                parent_name => &error.name,
                message => message,
            },
        ));
    }
    for property in &properties {
        out.push_str(&crate::backends::kotlin::template_env::render(
            "error_open_property.jinja",
            crate::alef_context! {
                assigned => true,
                prop_name => &property.name,
                ty => property.ty,
                initializer => format!("= {}", property.default),
            },
        ));
    }
    out.push_str("}\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{EnumVariant, ErrorVariant, TypeRef};

    fn make_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            optional,
            ..FieldDef::default()
        }
    }

    /// Regression for #986: a field-level `alef(skip)` sets `binding_excluded`, but this emitter
    /// walked every field. When the skipped field's real type is not in the binding surface the
    /// extract sanitizer rewrites it to `String`, so the data class fabricated
    /// `val upstream: String?` — a value the Rust side can never populate.
    #[test]
    fn should_qualify_only_the_names_a_variant_hides() {
        let written = unshadowed(
            "Map<String, List<Settings>>?",
            &["String", "Settings", "Other"],
            "demo.pkg",
        );

        assert_eq!(written, "Map<kotlin.String, List<demo.pkg.Settings>>?");
    }

    #[test]
    fn binding_excluded_field_is_omitted_from_native_data_class() {
        let mut skipped = make_field("upstream", TypeRef::String, true);
        skipped.binding_excluded = true;
        skipped.sanitized = true;
        skipped.original_type = Some("UpstreamError".to_string());

        let ty = TypeDef {
            name: "Failure".to_string(),
            rust_path: "sample::Failure".to_string(),
            fields: vec![make_field("message", TypeRef::String, false), skipped],
            ..TypeDef::default()
        };

        let mut out = String::new();
        emit_native_type(&ty, &mut out);

        assert!(
            out.contains("val message: String"),
            "non-excluded field must remain: {out}"
        );
        assert!(
            !out.contains("upstream") && !out.contains("String?"),
            "binding-excluded field must be omitted entirely, never fabricated as String?: {out}"
        );
    }

    /// The same field walk backs sealed-class variants and error variants, which also dropped the
    /// exclusion flag. A skipped variant field must not surface as a fabricated `String`.
    #[test]
    fn binding_excluded_variant_fields_are_omitted_from_native_variants() {
        let mut skipped = make_field("upstream", TypeRef::String, true);
        skipped.binding_excluded = true;
        skipped.sanitized = true;
        skipped.original_type = Some("UpstreamError".to_string());

        let en = EnumDef {
            name: "Outcome".to_string(),
            rust_path: "sample::Outcome".to_string(),
            variants: vec![EnumVariant {
                name: "Failed".to_string(),
                fields: vec![make_field("message", TypeRef::String, false), skipped.clone()],
                ..EnumVariant::default()
            }],
            ..EnumDef::default()
        };
        let mut enum_out = String::new();
        emit_native_enum(&en, "demo", &mut enum_out);

        let error = ErrorDef {
            exception_base: None,
            name: "SampleError".to_string(),
            rust_path: "sample::SampleError".to_string(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                name: "Invalid".to_string(),
                fields: vec![skipped],
                ..ErrorVariant::default()
            }],
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        };
        let mut error_out = String::new();
        emit_native_error(&error, &[], &mut error_out);

        assert!(
            enum_out.contains("val message: String"),
            "non-excluded variant field must remain: {enum_out}"
        );
        assert!(
            !enum_out.contains("upstream") && !enum_out.contains("String?"),
            "excluded enum variant field must be omitted: {enum_out}"
        );
        assert!(
            !error_out.contains("upstream"),
            "excluded error variant field must be omitted: {error_out}"
        );
    }

    /// Nothing defines a shim for instance methods to call, so none is emitted.
    #[test]
    fn instance_methods_are_not_emitted() {
        let ty = TypeDef {
            name: "Failure".to_string(),
            rust_path: "sample::Failure".to_string(),
            methods: vec![crate::core::ir::MethodDef {
                name: "describe".to_string(),
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                return_type: TypeRef::String,
                ..crate::core::ir::MethodDef::default()
            }],
            ..TypeDef::default()
        };

        let mut out = String::new();
        emit_native_type(&ty, &mut out);

        assert!(out.contains("class Failure"), "the type is declared: {out}");
        assert!(!out.contains("fun describe"), "no method may be emitted: {out}");
        assert!(
            out.contains("`Failure.describe` is not generated"),
            "the omission is named: {out}"
        );
    }

    /// The common header and unit variant templates take the base class and keyword, which this
    /// emitter left empty.
    #[test]
    fn native_error_classes_name_their_base_class_and_keyword() {
        let error = ErrorDef {
            exception_base: None,
            name: "SampleError".to_string(),
            rust_path: "sample::SampleError".to_string(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                name: "Unauthorized".to_string(),
                message_template: Some("denied".to_string()),
                is_unit: true,
                ..ErrorVariant::default()
            }],
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        };
        let mut out = String::new();
        emit_native_error(&error, &[], &mut out);

        assert!(
            out.contains("sealed class SampleError(message: String) : Exception(message) {"),
            "{out}"
        );
        assert!(
            out.contains("    class Unauthorized : SampleError(\"denied\")"),
            "{out}"
        );
    }

    #[test]
    fn native_error_classes_declare_the_values_of_the_error_methods() {
        let method = |name: &str, return_type| crate::core::ir::MethodDef {
            name: name.to_string(),
            return_type,
            ..Default::default()
        };
        let error = ErrorDef {
            exception_base: None,
            name: "SampleError".to_string(),
            rust_path: "sample::SampleError".to_string(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                name: "Unauthorized".to_string(),
                is_unit: true,
                ..ErrorVariant::default()
            }],
            doc: String::new(),
            methods: vec![method(
                "is_transient",
                TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
            )],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        };
        let captured = crate::codegen::error_gen::last_error_fields(std::slice::from_ref(&error));
        let mut out = String::new();
        emit_native_error(&error, &captured, &mut out);

        assert!(
            out.contains("    var isTransient: Boolean = false\n        internal set"),
            "{out}"
        );
        // A singleton could not carry the values of one throw.
        assert!(out.contains("    class Unauthorized : SampleError("), "{out}");
    }

    #[test]
    fn native_error_messages_name_the_renamed_properties() {
        let variant = |name: &str, template: &str, field: &str| ErrorVariant {
            name: name.to_string(),
            message_template: Some(template.to_string()),
            fields: vec![make_field(field, TypeRef::String, false)],
            ..ErrorVariant::default()
        };
        let error = ErrorDef {
            exception_base: None,
            name: "SampleError".to_string(),
            rust_path: "sample::SampleError".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                variant("Http", "HTTP \"{status_code}\"", "status_code"),
                variant("Wrapped", "failed: {cause}", "cause"),
            ],
            doc: String::new(),
            methods: vec![crate::core::ir::MethodDef {
                name: "status_code".to_string(),
                return_type: TypeRef::Primitive(crate::core::ir::PrimitiveType::U16),
                ..Default::default()
            }],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        };
        let captured = crate::codegen::error_gen::last_error_fields(std::slice::from_ref(&error));
        let mut out = String::new();
        emit_native_error(&error, &captured, &mut out);

        assert!(out.contains("val statusCodeValue: String?"), "{out}");
        assert!(out.contains(r#"SampleError("HTTP \"$statusCodeValue\"")"#), "{out}");
        assert!(out.contains("val causeValue: String"), "{out}");
        assert!(out.contains(r#"SampleError("failed: $causeValue")"#), "{out}");
    }
}
