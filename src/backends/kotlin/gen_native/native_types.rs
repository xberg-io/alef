//! Kotlin/Native type, enum, and error emission for data class declarations.
//!
//! These emitters produce Kotlin code for data types — they are distinct from
//! function body emission because data classes use the Kotlin/Native type set
//! (no `cinterop` types in struct fields).

use crate::core::ir::{EnumDef, ErrorDef, FieldDef, TypeDef};

use super::native_type_str;
use crate::backends::kotlin::gen_bindings::{
    escape_kotlin_ident, kotlin_field_name, to_lower_camel, to_screaming_snake,
};

pub(super) fn emit_native_type(ty: &TypeDef, out: &mut String) {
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
    use crate::codegen::shared::partition_methods;
    let (mut instance_methods, _) = partition_methods(&ty.methods);
    instance_methods.retain(|method| !method.sanitized);

    // With every field excluded there is no constructor property, so a data class would not
    // compile. Keep the empty-class shortcut only when no instance method needs emitting; a type
    // with methods becomes a plain class carrying the same method body.
    if visible_fields.is_empty() {
        if instance_methods.is_empty() {
            out.push_str(&crate::backends::kotlin::template_env::render(
                "empty_class.jinja",
                crate::alef_context! {
                    name => &ty.name,
                },
            ));
            return;
        }
        out.push_str("class ");
        out.push_str(&ty.name);
        out.push_str(" {\n");
        for method in &instance_methods {
            emit_native_instance_method(out, ty, method);
        }
        out.push_str("}\n");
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

    if !instance_methods.is_empty() {
        out.push_str(") {\n");
        for method in &instance_methods {
            emit_native_instance_method(out, ty, method);
        }
        out.push_str("}\n");
    } else {
        out.push_str(")\n");
    }
}

/// Emit one Kotlin/Native instance method backed by the `nativeInterop` shim.
fn emit_native_instance_method(out: &mut String, ty: &TypeDef, method: &crate::core::ir::MethodDef) {
    let method_name = to_lower_camel(&method.name);
    let return_type_str = native_type_str(&method.return_type, false);

    // Parameters here keep their raw Rust `snake_case` spelling rather than being
    // lower-camelCased like every other Kotlin parameter site; only the keyword
    // escape is applied, so fixing the reserved-word break does not also migrate
    // the parameter names of every existing Kotlin/Native consumer. ~keep
    let params_sig: Vec<String> = method
        .params
        .iter()
        .map(|p| {
            let ptype = native_type_str(&p.ty, p.optional);
            format!("{}: {ptype}", escape_kotlin_ident(&p.name))
        })
        .collect();

    out.push_str("    fun ");
    out.push_str(&method_name);
    out.push('(');
    out.push_str(&params_sig.join(", "));
    out.push_str("): ");
    out.push_str(&return_type_str);
    out.push_str(" = nativeInterop.");
    out.push_str(&ty.name);
    out.push('_');
    out.push_str(&method.name);
    out.push('(');
    out.push_str("this");
    for p in &method.params {
        out.push_str(", ");
        out.push_str(&escape_kotlin_ident(&p.name));
    }
    out.push_str(")\n");
}

pub(super) fn emit_native_enum(en: &EnumDef, out: &mut String) {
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
                        parent_name => &en.name,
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
                    let ty_str = native_type_str(&f.ty, f.optional);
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
                        parent_name => &en.name,
                    },
                ));
            }
        }
        out.push_str("}\n");
    }
}

pub(super) fn emit_native_error(error: &ErrorDef, out: &mut String) {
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
        },
    ));
    for variant in &error.variants {
        if variant.is_unit {
            out.push_str(&crate::backends::kotlin::template_env::render(
                "error_object_variant.jinja",
                crate::alef_context! {
                    name => &variant.name,
                    parent_name => &error.name,
                    message => variant.message_template.as_deref().unwrap_or(&variant.name),
                },
            ));
        } else {
            out.push_str(&crate::backends::kotlin::template_env::render(
                "variant_data_class_header.jinja",
                crate::alef_context! {
                    name => &variant.name,
                },
            ));
            let visible_fields: Vec<(usize, &FieldDef)> = variant
                .fields
                .iter()
                .enumerate()
                .filter(|(_, field)| !field.binding_excluded)
                .collect();
            for (position, (idx, f)) in visible_fields.iter().enumerate() {
                let ty_str = native_type_str(&f.ty, f.optional);
                let name = kotlin_field_name(&f.name, *idx);
                let modifier = if name == "message" { "override " } else { "" };
                let comma = if position + 1 == visible_fields.len() { "" } else { "," };
                out.push_str(&crate::backends::kotlin::template_env::render(
                    "error_field.jinja",
                    crate::alef_context! {
                        modifier => modifier,
                        name => &name,
                        type => &ty_str,
                        comma => comma,
                    },
                ));
            }
            let message_template = variant.message_template.as_deref().unwrap_or(&variant.name);
            out.push_str(&crate::backends::kotlin::template_env::render(
                "error_variant_close.jinja",
                crate::alef_context! {
                    parent_name => &error.name,
                    message => message_template,
                },
            ));
        }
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
        emit_native_enum(&en, &mut enum_out);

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
        emit_native_error(&error, &mut error_out);

        assert!(
            enum_out.contains("val message: String"),
            "non-excluded variant field must remain: {enum_out}"
        );
        assert!(
            !enum_out.contains("upstream") && !enum_out.contains("String?"),
            "excluded enum variant field must be omitted: {enum_out}"
        );
        assert!(
            !error_out.contains("upstream") && !error_out.contains("String?"),
            "excluded error variant field must be omitted: {error_out}"
        );
    }

    /// With every field excluded there is no data-class constructor, but the type still carries
    /// instance methods: emit a plain class with the method body instead of the empty-class
    /// shortcut, which would silently drop them.
    #[test]
    fn all_excluded_fields_keep_native_instance_methods() {
        let mut skipped = make_field("upstream", TypeRef::String, true);
        skipped.binding_excluded = true;
        let ty = TypeDef {
            name: "Failure".to_string(),
            rust_path: "sample::Failure".to_string(),
            fields: vec![skipped],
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

        assert!(
            out.contains("class Failure {"),
            "a class with methods is not empty: {out}"
        );
        assert!(
            out.contains("fun describe(): String = nativeInterop.Failure_describe(this)"),
            "the instance method must survive the excluded-field path: {out}"
        );
        assert!(
            !out.contains("class Failure {}") && !out.contains("data class Failure"),
            "the empty-class shortcut must not drop the method body: {out}"
        );
    }
}
