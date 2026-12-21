use crate::backends::rustler::template_env;
use crate::codegen::cfg::is_host_owned_rust_path;
use crate::codegen::conversions::{
    VariantDeclaration, enum_conversion_needs_catch_all_for_features, enum_variant_declaration,
};
use crate::codegen::shared::binding_fields;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
use ahash::AHashSet;

mod manual_codec;

/// Whether `variant`'s `#[cfg(...)]` is safe to re-emit verbatim on its match arm.
///
/// A variant merged in from a foreign `[[crates.source_crates]]` crate carries that crate's own
/// cfg gate; this Rustler crate never declares a Cargo feature for it (see
/// `codegen::cfg::collect_cfg_gates`), so forwarding it verbatim as `#[cfg(feature = "...")]` is
/// an `unexpected cfg condition value` error. Such a variant is dropped entirely instead --
/// named and counted via `tracing::debug!`, not silently; `codegen::foreign_cfg_variants` raises
/// the same fact to WARN once for the whole run -- mirroring
/// `codegen::conversions::enums::emit_cfg_gated_arm`. A host-owned cfg keeps its arm and its
/// `#[cfg(...)]`: forwarding already declared that feature, so the gate is valid. ~keep
fn rustler_flat_variant_kept(enum_def: &EnumDef, variant: &EnumVariant, is_host_enum: bool, direction: &str) -> bool {
    if variant.cfg.is_none() || is_host_enum {
        return true;
    }
    tracing::debug!(
        enum_name = %enum_def.name,
        enum_rust_path = %enum_def.rust_path,
        variant_name = %variant.name,
        cfg = variant.cfg.as_deref().unwrap_or_default(),
        direction = direction,
        "dropping Rustler flat-data-enum conversion match arm for a foreign-crate variant behind \
         a #[cfg(...)] this crate cannot declare as a Cargo feature; the variant is unreachable \
         from this conversion"
    );
    false
}

/// Generate a Rustler opaque resource wrapper for a type.
pub(super) fn gen_opaque_resource(typ: &TypeDef, core_import: &str, _opaque_types: &AHashSet<String>) -> String {
    let mut out = String::with_capacity(512);
    out.push_str("#[derive(Clone)]\n");
    let core_path = crate::codegen::conversions::core_type_path(typ, core_import);
    out.push_str(&template_env::render(
        "rust_opaque_struct.jinja",
        crate::alef_context! {
            struct_name => &typ.name,
            core_path => &core_path,
        },
    ));
    out
}

/// Generate a Rustler NIF struct definition using the shared TypeMapper.
/// Rustler 0.37: NifStruct is a derive macro with #[module = "..."] attribute.
///
/// Fields listed in `exclude_fields` are omitted from the generated struct —
/// used to skip bridge fields (e.g. visitor) that are handled at the Elixir layer
/// and cannot implement Rustler's Encoder/Decoder traits.
///
/// `delegatable_deserialize_types` is the "core→binding convertible" set already used to gate
/// `gen_from_core_to_binding_cfg` in `native.rs` (`core_to_binding_for_deserialize`) -- reusing
/// it here guarantees the `From<core::Type>` a delegating `Deserialize` needs is always emitted
/// for any type it names. See `struct_wants_deserialize_delegation`'s doc comment. ~keep
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn gen_struct(
    typ: &TypeDef,
    mapper: &crate::backends::rustler::type_map::RustlerMapper,
    module_prefix: &str,
    exclude_fields: &AHashSet<String>,
    core_import: &str,
    opaque_type_names: &[String],
    delegatable_deserialize_types: &AHashSet<String>,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    gen_struct_with_term_decoder(
        typ,
        mapper,
        module_prefix,
        exclude_fields,
        core_import,
        opaque_type_names,
        delegatable_deserialize_types,
        type_paths,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn gen_struct_with_term_decoder(
    typ: &TypeDef,
    mapper: &crate::backends::rustler::type_map::RustlerMapper,
    module_prefix: &str,
    exclude_fields: &AHashSet<String>,
    core_import: &str,
    opaque_type_names: &[String],
    delegatable_deserialize_types: &AHashSet<String>,
    type_paths: &std::collections::HashMap<String, String>,
    has_term_decoder: bool,
) -> String {
    let mut out = String::with_capacity(512);
    let delegate_deserialize = delegatable_deserialize_types.contains(&typ.name)
        && crate::codegen::generators::struct_wants_deserialize_delegation(typ, opaque_type_names, &[]);
    let nif_derive = if typ.has_default {
        "rustler::NifMap"
    } else {
        "rustler::NifStruct"
    };
    let visible_fields: Vec<&FieldDef> = binding_fields(&typ.fields)
        .filter(|field| !exclude_fields.contains(&field.name))
        .collect();
    let carried_fields: Vec<&FieldDef> = crate::codegen::skipped_fields::carried_skipped_fields(typ)
        .filter(|field| !exclude_fields.contains(&field.name))
        .collect();
    let has_sensitive = visible_fields.iter().any(|field| field.sensitive);
    let use_from_term_decoder = has_term_decoder && typ.has_default;
    if carried_fields.is_empty() {
        out.push_str(&template_env::render(
            "rust_struct_derive_line.jinja",
            crate::alef_context! {
                delegate_deserialize => delegate_deserialize,
                nif_derive => if use_from_term_decoder { "" } else { nif_derive },
                has_sensitive => has_sensitive,
            },
        ));
    } else {
        let deserialize = if delegate_deserialize {
            ""
        } else {
            ", serde::Deserialize"
        };
        // A hand-written Debug impl follows so the private carried storage need not implement
        // Debug, and sensitive visible fields still stay redacted. ~keep
        out.push_str(&format!("#[derive(Clone, Default, serde::Serialize{deserialize})]\n"));
    }
    if !typ.has_default && carried_fields.is_empty() {
        out.push_str(&template_env::render(
            "rust_module_attr.jinja",
            crate::alef_context! {
                module_prefix => module_prefix,
                struct_name => &typ.name,
            },
        ));
    }
    out.push_str(&template_env::render(
        "rust_struct_header.jinja",
        crate::alef_context! {
            struct_name => &typ.name,
        },
    ));

    for field in &visible_fields {
        let field_type = if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
            mapper.optional(&mapper.map_type(&field.ty))
        } else {
            mapper.map_type(&field.ty)
        };
        out.push_str(&template_env::render(
            "rust_struct_field.jinja",
            crate::alef_context! {
                name => crate::codegen::naming::internal_rust_identifier(&field.name),
                type => &field_type,
            },
        ));
    }
    for field in &carried_fields {
        let field_type = crate::codegen::skipped_fields::carried_core_type(field, core_import, Some(type_paths), &[]);
        out.push_str(&format!(
            "    #[serde(skip)]\n    #[allow(dead_code)]\n    {}: Option<{field_type}>,\n",
            crate::codegen::skipped_fields::carried_field_name(&field.name)
        ));
    }

    out.push_str("}\n");
    if use_from_term_decoder {
        out.push_str(&manual_codec::gen_rustler_from_term_codec(
            typ,
            &visible_fields,
            &carried_fields,
            module_prefix,
        ));
    } else if !carried_fields.is_empty() {
        out.push_str(&manual_codec::gen_rustler_manual_codec(
            typ,
            &visible_fields,
            &carried_fields,
            module_prefix,
        ));
    }
    if carried_fields.is_empty() {
        out.push_str(&crate::codegen::generators::gen_redacted_struct_debug_impl(
            &typ.name,
            None,
            visible_fields.iter().copied(),
        ));
    } else {
        out.push_str(&crate::codegen::generators::gen_struct_debug_impl(
            &typ.name,
            None,
            visible_fields.iter().copied(),
        ));
    }
    if delegate_deserialize {
        out.push_str(&crate::codegen::generators::gen_delegating_deserialize_impl(
            typ,
            core_import,
            "",
            &[],
        ));
    }
    out
}

/// Generate a Rustler config constructor impl for a type with `has_default`.
/// Fields in `exclude_fields` are skipped in both the struct and the constructor.
pub(super) fn gen_rustler_config_impl(
    typ: &TypeDef,
    mapper: &crate::backends::rustler::type_map::RustlerMapper,
    exclude_fields: &AHashSet<String>,
    term_decoded_types: &AHashSet<String>,
    core_default: Option<&str>,
    default_marker_fields: &AHashSet<String>,
    unit_enums: &AHashSet<String>,
) -> String {
    let mut out = String::with_capacity(512);

    out.push_str(&template_env::render(
        "rust_impl_header.jinja",
        crate::alef_context! {
            struct_name => &typ.name,
        },
    ));

    let excl_std: std::collections::HashSet<String> = exclude_fields.iter().cloned().collect();
    let map_fn = |ty: &TypeRef| mapper.map_type(ty);
    let config_method =
        crate::codegen::config_gen::gen_rustler_kwargs_constructor_with_exclude(typ, &map_fn, &excl_std, core_default);
    out.push_str(config_method.trim_start());

    let term_decoder = crate::codegen::config_gen::gen_rustler_term_decoder_with_markers(
        typ,
        &map_fn,
        &excl_std,
        term_decoded_types,
        core_default,
        default_marker_fields,
        unit_enums,
    );
    out.push_str(term_decoder.trim_start());

    out.push_str("}\n");
    out
}

/// Map a field's TypeRef to a Rust type string suitable for use in a Rustler NifTaggedEnum variant.
/// Named types are emitted by short name (the binding-layer mirror struct).
/// Vec<Named> recurses so JSON arrays round-trip as actual arrays.
/// Map and complex types collapse to String for JSON round-trip.
fn field_type_for_rustler(field: &FieldDef) -> String {
    let base = field_type_for_rustler_inner(&field.ty);
    if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
        format!("Option<{base}>")
    } else {
        base
    }
}

fn field_type_for_rustler_inner(ty: &TypeRef) -> String {
    use crate::core::ir::PrimitiveType;
    match ty {
        TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json => "String".to_string(),
        TypeRef::Bytes => "AlefBytes".to_string(),
        TypeRef::Primitive(PrimitiveType::Bool) => "bool".to_string(),
        TypeRef::Primitive(PrimitiveType::U8) => "u8".to_string(),
        TypeRef::Primitive(PrimitiveType::U16) => "u16".to_string(),
        TypeRef::Primitive(PrimitiveType::U32) => "u32".to_string(),
        TypeRef::Primitive(PrimitiveType::U64) => "u64".to_string(),
        TypeRef::Primitive(PrimitiveType::Usize) => "usize".to_string(),
        TypeRef::Primitive(PrimitiveType::I8) => "i8".to_string(),
        TypeRef::Primitive(PrimitiveType::I16) => "i16".to_string(),
        TypeRef::Primitive(PrimitiveType::I32) => "i32".to_string(),
        TypeRef::Primitive(PrimitiveType::I64) => "i64".to_string(),
        TypeRef::Primitive(PrimitiveType::Isize) => "isize".to_string(),
        TypeRef::Primitive(PrimitiveType::F32) => "f32".to_string(),
        TypeRef::Primitive(PrimitiveType::F64) => "f64".to_string(),
        TypeRef::Duration => "u64".to_string(),
        TypeRef::Named(n) => n.clone(),
        TypeRef::Vec(inner) => format!("Vec<{}>", field_type_for_rustler_inner(inner)),
        TypeRef::Map(k, v) => format!(
            "std::collections::HashMap<{}, {}>",
            field_type_for_rustler_inner(k),
            field_type_for_rustler_inner(v)
        ),
        TypeRef::Optional(inner) => format!("Option<{}>", field_type_for_rustler_inner(inner)),
        TypeRef::Unit => "()".to_string(),
    }
}

/// Return the serde wire name for a variant, applying serde_rename_all if set.
fn variant_wire_name(variant: &crate::core::ir::EnumVariant, enum_def: &EnumDef) -> String {
    crate::codegen::naming::wire_variant_value(
        &variant.name,
        variant.serde_rename.as_deref(),
        enum_def.serde_rename_all.as_deref(),
    )
}

/// Generate a Rustler flat struct enum for data enums with tuple fields containing Named types.
///
/// Instead of NifTaggedEnum with `{:Variant, inner_data}` tuples, this generates:
/// - A flat NifStruct with all variant inner types as optional fields
/// - A discriminator string field for the variant type
/// - From impls that populate the appropriate field and set the discriminator
///
/// Example: Shape enum with Excel(ExcelMetadata) → struct with `type: String` and
/// `excel: Option<ExcelMetadata>`, with other optional fields (see
/// [`super::helpers::flat_data_enum_discriminator`] for the `"type"` fallback name).
/// `declared_variants` must be the SAME filtered list `gen_enum` (the caller) already computed
/// via `enum_variant_declaration` -- not re-derived here -- so the flat `NifStruct` this function
/// declares can never disagree with the `NifUnitEnum`/`NifTaggedEnum` declaration the sibling
/// branches emit for the same cfg-gated-variant question. Before this fix this function read
/// `enum_def.variants` directly and had no cfg awareness at all: a foreign cfg-gated variant this
/// binding's own configured feature set proves unreachable still got its own `pub {name}:
/// Option<T>` field on the struct -- an Elixir caller could set that key in the map handed to the
/// NIF and it would silently decode as a value the real conversion (`rustler_flat_variant_kept`
/// in this file's `From` impls) never produces, the same declaration/conversion mismatch the
/// unit/tagged branches had. ~keep
fn gen_rustler_flat_data_enum(enum_def: &EnumDef, module_prefix: &str, declared_variants: &[&EnumVariant]) -> String {
    let name = &enum_def.name;
    let mut out = String::with_capacity(1024);

    out.push_str(&template_env::render(
        "flat_enum_derive.jinja",
        crate::alef_context! {
            has_sensitive => crate::codegen::generators::enum_has_sensitive_representation(enum_def),
        },
    ));
    out.push_str(&template_env::render(
        "flat_enum_struct_header.jinja",
        crate::alef_context! {
            module_prefix => module_prefix,
            name => name,
        },
    ));

    let discriminator_field =
        crate::codegen::naming::internal_rust_identifier(super::helpers::flat_data_enum_discriminator(enum_def));
    out.push_str(&template_env::render(
        "flat_enum_discriminator_field.jinja",
        crate::alef_context! {
            discriminator_field => discriminator_field,
        },
    ));

    for variant in declared_variants {
        if !variant.fields.is_empty()
            && variant.is_tuple
            && let Some(first_field) = variant.fields.first()
        {
            let field_name = crate::codegen::naming::pascal_to_snake(&variant.name);
            let field_type = field_type_for_rustler(first_field);
            out.push_str(&template_env::render(
                "flat_enum_variant_field.jinja",
                crate::alef_context! {
                    field_name => &field_name,
                    field_type => &field_type,
                },
            ));
        }
    }

    out.push_str(&template_env::render(
        "flat_enum_struct_footer.jinja",
        crate::alef_context! {},
    ));

    out.push_str(&template_env::render(
        "flat_enum_default_impl.jinja",
        crate::alef_context! {
            name => name,
            discriminator_field => discriminator_field,
        },
    ));

    for variant in declared_variants {
        if !variant.fields.is_empty() && variant.is_tuple {
            let field_name = crate::codegen::naming::pascal_to_snake(&variant.name);
            out.push_str(&template_env::render(
                "flat_enum_default_variant_field.jinja",
                crate::alef_context! {
                    field_name => &field_name,
                },
            ));
        }
    }

    out.push_str(&template_env::render(
        "flat_enum_default_impl_footer.jinja",
        crate::alef_context! {},
    ));
    out.push_str(&crate::codegen::generators::gen_redacted_enum_debug_impl(enum_def));

    out
}

/// Core→binding payload expression for a flat data enum's tuple variant.
///
/// A payload declared `Arc<T>` / `Arc<Mutex<T>>` must be deref-cloned before converting, since
/// the binding type only implements `From<T>`. Returns `None` for every other shape so the
/// caller's existing `is_boxed`/string/vec handling stays in charge.
fn flat_enum_from_core_payload_expr(field: &crate::core::ir::FieldDef) -> Option<String> {
    use crate::codegen::conversions::helpers::unwrap_smart_pointer;

    match &field.ty {
        TypeRef::Named(_) => {
            let unwrapped = unwrap_smart_pointer("v", &field.core_wrapper)?;
            Some(if field.optional {
                format!("_0.map(|v| {unwrapped}.into())")
            } else {
                format!("{}.into()", unwrap_smart_pointer("_0", &field.core_wrapper)?)
            })
        }
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)) => {
            let unwrapped = unwrap_smart_pointer("v", &field.vec_inner_core_wrapper)?;
            let element = format!("|v| {unwrapped}.into()");
            Some(if field.optional {
                format!("_0.map(|v| v.into_iter().map({element}).collect())")
            } else {
                format!("_0.into_iter().map({element}).collect()")
            })
        }
        _ => None,
    }
}

/// Binding→core payload expression for a flat data enum's tuple variant, mirroring
/// [`flat_enum_from_core_payload_expr`]: re-wrap an `Arc` payload in a fresh `Arc` (and each
/// `Vec<Arc<T>>` element) so the core field type is satisfied.
fn flat_enum_to_core_payload_expr(field: &crate::core::ir::FieldDef, field_name: &str) -> Option<String> {
    use crate::codegen::conversions::helpers::wrap_smart_pointer;

    let base = format!("val.{field_name}.unwrap_or_default().into()");
    match &field.ty {
        TypeRef::Named(_) => wrap_smart_pointer(&base, &field.core_wrapper),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)) => {
            let wrapped = wrap_smart_pointer("v.into()", &field.vec_inner_core_wrapper)?;
            let element = format!("|v| {wrapped}");
            Some(format!(
                "val.{field_name}.unwrap_or_default().into_iter().map({element}).collect()"
            ))
        }
        _ => None,
    }
}

/// Generate a `From<core::EnumName> for FlatStruct` impl for flat data enums.
///
/// The generic `gen_enum_from_core_to_binding_cfg` generates enum→enum arm matching, which
/// does not apply to flat structs. This function generates the correct struct-init form:
///
/// ```text
/// impl From<core::FormatMetadata> for FormatMetadata {
///     fn from(val: core::FormatMetadata) -> Self {
///         match val {
///             core::FormatMetadata::Excel(_0) => Self {
///                 r#type: "Excel".to_string(), excel: Some(_0.into()), ..Default::default()
///             },
///             ...
///         }
///     }
/// }
/// ```
pub(super) fn gen_rustler_flat_data_enum_from_core(
    enum_def: &EnumDef,
    core_import: &str,
    configured_features: Option<&[String]>,
) -> String {
    let name = &enum_def.name;
    let core_path = crate::codegen::conversions::core_enum_path(enum_def, core_import);
    let discriminator =
        crate::codegen::naming::internal_rust_identifier(super::helpers::flat_data_enum_discriminator(enum_def));
    let is_host_enum = is_host_owned_rust_path(core_import, &enum_def.rust_path);
    let mut out = String::with_capacity(512);

    out.push_str(&template_env::render(
        "flat_enum_from_core_impl.jinja",
        crate::alef_context! {
            core_path => &core_path,
            name => name,
        },
    ));

    for variant in &enum_def.variants {
        if !rustler_flat_variant_kept(enum_def, variant, is_host_enum, "from_core") {
            continue;
        }
        let field_name = crate::codegen::naming::pascal_to_snake(&variant.name);
        let wire_name = variant_wire_name(variant, enum_def);

        if variant.fields.is_empty() {
            out.push_str(&template_env::render(
                "flat_enum_from_core_variant_unit.jinja",
                crate::alef_context! {
                    core_path => &core_path,
                    vname => &variant.name,
                    disc => discriminator,
                    wire => &wire_name,
                    cfg => variant.cfg.clone(),
                },
            ));
        } else if variant.is_tuple {
            let first_field = variant.fields.first().unwrap();
            let is_boxed = first_field.is_boxed;
            let is_sanitized_to_string = first_field.sanitized && matches!(first_field.ty, TypeRef::String);
            let is_vec_of_named =
                matches!(&first_field.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)));
            let is_string_field = matches!(first_field.ty, TypeRef::String) && !is_sanitized_to_string;
            let data_expr: String = if is_sanitized_to_string {
                if is_boxed {
                    "format!(\"{:?}\", *_0)".to_string()
                } else {
                    "format!(\"{:?}\", _0)".to_string()
                }
            } else if let Some(arc_expr) = flat_enum_from_core_payload_expr(first_field) {
                arc_expr
            } else if is_vec_of_named {
                if is_boxed {
                    "(*_0).into_iter().map(Into::into).collect()".to_string()
                } else {
                    "_0.into_iter().map(Into::into).collect()".to_string()
                }
            } else if is_string_field {
                if is_boxed {
                    "(*_0)".to_string()
                } else {
                    "_0".to_string()
                }
            } else if is_boxed {
                "(*_0).into()".to_string()
            } else {
                "_0.into()".to_string()
            };
            // `..Default::default()` triggers clippy::needless_update. When there are
            let tuple_variant_count = enum_def.variants.iter().filter(|v| v.is_tuple).count();
            let all_fields_specified = tuple_variant_count == 1;
            out.push_str(&template_env::render(
                "flat_enum_from_core_variant_tuple.jinja",
                crate::alef_context! {
                    core_path => &core_path,
                    vname => &variant.name,
                    disc => discriminator,
                    wire => &wire_name,
                    fname => &field_name,
                    expr => &data_expr,
                    all_fields_specified => all_fields_specified,
                    cfg => variant.cfg.clone(),
                },
            ));
        }
    }

    // Previously triggered on ANY cfg-gated variant, host-owned or not, and papered over the
    // resulting `unreachable_patterns` (rather than the genuinely non-exhaustive case this
    // catch-all exists for) with `#[allow(unreachable_patterns)]`. A host-owned variant's arm
    // carries the identical `#[cfg(...)]` as the variant itself (see `rustler_flat_variant_kept`
    // above), so the two always compile in or out together and the match stays exhaustive either
    // way. A FOREIGN cfg-gated variant's arm is unconditionally dropped instead (same function),
    // so whether a catch-all is still needed for it depends on whether this binding's own
    // configured feature set proves the variant unreachable -- delegated to
    // `codegen::conversions::enum_conversion_needs_catch_all_for_features`, the same resolver
    // every `ConversionConfig`-driven enum conversion already uses, so this bespoke flat-data
    // generator can't drift from that verdict (alef #544). ~keep
    // This match is over the real CORE type (`core_path` above) -- a shape this generator does
    // not declare and cannot influence, so `configured_features`' proof about the dependency is
    // already the complete answer regardless of any binding declaration. `true` here. See
    // `ConversionConfig::declaration_drops_unreachable_foreign_variants`'s doc comment. ~keep
    if enum_conversion_needs_catch_all_for_features(
        enum_def,
        is_host_enum,
        enum_def.admits_variants_beyond_generated_arms(),
        configured_features,
        true,
    ) {
        out.push_str("            _ => Self::default(),\n");
    }

    out.push_str(&template_env::render(
        "flat_enum_from_core_impl_footer.jinja",
        crate::alef_context! {},
    ));

    out
}

/// Generate the binding-to-core direction for a flat data enum.
///
/// Local representation is a struct with a discriminator field plus one optional payload
/// field per variant. Dispatches on the discriminator string to produce the matching core
/// enum variant, threading per-payload conversions (`.into()`, or iter-map for `Vec<Named>`).
pub(super) fn gen_rustler_flat_data_enum_to_core(enum_def: &EnumDef, core_import: &str) -> String {
    let name = &enum_def.name;
    let core_path = crate::codegen::conversions::core_enum_path(enum_def, core_import);
    let discriminator =
        crate::codegen::naming::internal_rust_identifier(super::helpers::flat_data_enum_discriminator(enum_def));
    let is_host_enum = is_host_owned_rust_path(core_import, &enum_def.rust_path);
    let mut out = String::with_capacity(512);

    out.push_str(&template_env::render(
        "flat_enum_to_core_impl_header.jinja",
        crate::alef_context! {
            name => name,
            core_path => &core_path,
            discriminator => discriminator,
        },
    ));

    for variant in &enum_def.variants {
        if !rustler_flat_variant_kept(enum_def, variant, is_host_enum, "to_core") {
            continue;
        }
        let field_name = crate::codegen::naming::pascal_to_snake(&variant.name);
        let wire_name = variant_wire_name(variant, enum_def);

        if variant.fields.is_empty() {
            out.push_str(&template_env::render(
                "flat_enum_to_core_variant_unit.jinja",
                crate::alef_context! {
                    wire => &wire_name,
                    core_path => &core_path,
                    variant_name => &variant.name,
                    cfg => variant.cfg.clone(),
                },
            ));
        } else if variant.is_tuple {
            let first_field = variant.fields.first().unwrap();
            let is_boxed = first_field.is_boxed;
            let is_sanitized_to_string = first_field.sanitized && matches!(first_field.ty, TypeRef::String);
            let is_vec_of_named =
                matches!(&first_field.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)));
            let is_string_field = matches!(first_field.ty, TypeRef::String) && !is_sanitized_to_string;
            let payload_expr = if is_sanitized_to_string {
                "Default::default()".to_string()
            } else if let Some(arc_expr) = flat_enum_to_core_payload_expr(first_field, &field_name) {
                arc_expr
            } else if is_vec_of_named {
                format!("val.{field_name}.unwrap_or_default().into_iter().map(Into::into).collect()")
            } else if is_string_field {
                format!("val.{field_name}.unwrap_or_default()")
            } else {
                format!("val.{field_name}.unwrap_or_default().into()")
            };
            let payload_expr = if is_boxed {
                format!("Box::new({payload_expr})")
            } else {
                payload_expr
            };
            out.push_str(&template_env::render(
                "flat_enum_to_core_variant_tuple.jinja",
                crate::alef_context! {
                    wire => &wire_name,
                    core_path => &core_path,
                    variant_name => &variant.name,
                    payload_expr => &payload_expr,
                    cfg => variant.cfg.clone(),
                },
            ));
        }
    }

    out.push_str(&template_env::render(
        "flat_enum_to_core_impl_footer.jinja",
        crate::alef_context! {},
    ));
    out
}

/// Generate a Rustler NIF enum definition.
///
/// Unit enums (all variants have no fields) use `NifUnitEnum` — they encode as atoms.
/// Data enums where all tuple variants contain Named types (structs) use flat NifStruct
/// with optional fields. Other data enums use `NifTaggedEnum`.
///
/// `api` is consulted only to decide whether the emitted `NifTaggedEnum` needs a narrow
/// `#[expect(clippy::large_enum_variant, ...)]` -- see
/// [`crate::codegen::enum_variant_size::enum_should_expect_large_variant_lint`] for the
/// heuristic and why it must stay conservative about emitting the attribute (alef #545).
///
/// `core_import`/`configured_features` decide which variants this NIF declaration keeps, via
/// the same [`enum_variant_declaration`] authority every conversion arm below (and every other
/// Rust-emitting backend's own wrapper declaration) already consults: a FOREIGN cfg-gated
/// variant this binding's own configured feature set proves unreachable is dropped from the
/// declaration itself, not just from the `From` impls. Before this fix the declaration always
/// kept every variant regardless of `configured_features` while the conversions already dropped
/// the unreachable ones -- an Elixir caller could pass an atom the NIF decoder never actually
/// matches, decoding as `badarg` instead of failing to compile. A host-owned cfg-gated variant is
/// still always kept (`enum_variant_declaration` never resolves a host-owned gate to `Drop`),
/// matching every other backend's declaration surface. ~keep
pub(super) fn gen_enum(
    enum_def: &EnumDef,
    module_prefix: &str,
    api: &ApiSurface,
    core_import: &str,
    configured_features: Option<&[String]>,
) -> String {
    let name = &enum_def.name;
    let mut out = String::with_capacity(512);

    let is_host_enum = is_host_owned_rust_path(core_import, &enum_def.rust_path);
    let configured_features_set: Option<std::collections::HashSet<&str>> =
        configured_features.map(|features| features.iter().map(String::as_str).collect());
    let declared_variants: Vec<&EnumVariant> = enum_def
        .variants
        .iter()
        .filter(|variant| {
            !matches!(
                enum_variant_declaration(variant, is_host_enum, configured_features_set.as_ref()),
                VariantDeclaration::Drop
            )
        })
        .collect();

    let has_data = enum_def.variants.iter().any(|v| !v.fields.is_empty());

    let use_flat_struct = super::helpers::is_flat_data_enum(enum_def);

    if use_flat_struct {
        return gen_rustler_flat_data_enum(enum_def, module_prefix, &declared_variants);
    }

    if has_data {
        if crate::codegen::enum_variant_size::enum_should_expect_large_variant_lint(enum_def, api) {
            out.push_str(&template_env::render(
                "nif_tagged_enum_large_variant_expect.jinja",
                crate::alef_context! {
                    reason => "this enum's data variants differ substantially in estimated size; \
                               boxing the largest field would change the generated public variant \
                               shape, so the size difference is accepted here instead",
                },
            ));
        }
        if crate::codegen::generators::enum_has_sensitive_representation(enum_def) {
            out.push_str("#[derive(Clone, serde::Serialize, serde::Deserialize, rustler::NifTaggedEnum)]\n");
        } else {
            out.push_str("#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, rustler::NifTaggedEnum)]\n");
        }
        if let Some(tag) = &enum_def.serde_tag {
            out.push_str(&template_env::render(
                "nif_tagged_enum_serde_tag.jinja",
                crate::alef_context! {
                    tag => tag,
                    serde_content => &enum_def.serde_content,
                    serde_rename_all => &enum_def.serde_rename_all,
                },
            ));
        }
        out.push_str(&template_env::render(
            "nif_tagged_enum_header.jinja",
            crate::alef_context! {
                name => name,
            },
        ));
        for variant in &declared_variants {
            if variant.fields.is_empty() {
                out.push_str(&template_env::render(
                    "nif_tagged_enum_variant_unit.jinja",
                    crate::alef_context! {
                        variant_name => &variant.name,
                    },
                ));
            } else {
                out.push_str(&template_env::render(
                    "nif_tagged_enum_variant_struct_header.jinja",
                    crate::alef_context! {
                        variant_name => &variant.name,
                    },
                ));
                for field in &variant.fields {
                    // Optional fields need #[serde(default)] so Rustler's decoder doesn't fail
                    if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
                        out.push_str(&template_env::render(
                            "nif_tagged_enum_variant_field_attr.jinja",
                            crate::alef_context! {
                                attr => "serde(default)",
                            },
                        ));
                    } else if matches!(field.ty, TypeRef::Optional(_)) && field.optional {
                        out.push_str(&template_env::render(
                            "nif_tagged_enum_variant_field_attr.jinja",
                            crate::alef_context! {
                                attr => "serde(default)",
                            },
                        ));
                    }
                    let field_type = field_type_for_rustler(field);
                    out.push_str(&template_env::render(
                        "nif_tagged_enum_variant_field_line.jinja",
                        crate::alef_context! {
                            field_line => format!(
                                "{}: {},",
                                crate::codegen::naming::internal_rust_identifier(&field.name),
                                field_type,
                            ),
                        },
                    ));
                }
                out.push_str(&template_env::render(
                    "nif_tagged_enum_variant_struct_footer.jinja",
                    crate::alef_context! {},
                ));
            }
        }
        out.push_str("}\n");
    } else {
        out.push_str(&template_env::render(
            "nif_unit_enum_header.jinja",
            crate::alef_context! {
                name => name,
                has_sensitive => crate::codegen::generators::enum_has_sensitive_representation(enum_def),
            },
        ));
        for variant in &declared_variants {
            out.push_str(&template_env::render(
                "nif_enum_variant.jinja",
                crate::alef_context! {
                    variant_name => &variant.name,
                },
            ));
        }
        out.push_str("}\n");
        let wire_names: Vec<(String, String)> = declared_variants
            .iter()
            .map(|variant| (variant.name.clone(), variant_wire_name(variant, enum_def)))
            .collect();
        let accepted = wire_names
            .iter()
            .map(|(_, wire)| wire.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let arms = wire_names
            .iter()
            .map(|(variant, wire)| format!("            \"{wire}\" => Ok(Self::{variant}),"))
            .collect::<Vec<_>>()
            .join("\n");
        out.push_str(&format!(
            "impl {name} {{\n    /// Decode an atom or the serde wire-name string for this unit enum.\n    pub fn from_term(value: rustler::Term<'_>) -> Result<Self, String> {{\n        if let Ok(value) = value.decode::<Self>() {{\n            return Ok(value);\n        }}\n        let wire: String = value\n            .decode()\n            .map_err(|_| \"expected an atom or string\".to_string())?;\n        match wire.as_str() {{\n{arms}\n            other => Err(format!(\"unknown variant `{{other}}`, expected one of: {accepted}\")),\n        }}\n    }}\n}}\n"
        ));
    }
    out.push_str(&crate::codegen::generators::gen_redacted_enum_debug_impl(enum_def));

    let default_variant = declared_variants
        .iter()
        .find(|v| v.is_default)
        .or_else(|| declared_variants.first())
        .copied();
    if let Some(dv) = default_variant {
        out.push_str(&template_env::render(
            "nif_enum_default_header.jinja",
            crate::alef_context! {
                name => name,
            },
        ));
        if has_data && !dv.fields.is_empty() {
            let field_defaults: Vec<String> = dv
                .fields
                .iter()
                .map(|f| format!("{}: Default::default()", f.name))
                .collect();
            out.push_str(&template_env::render(
                "nif_enum_default_with_fields.jinja",
                crate::alef_context! {
                    variant_name => &dv.name,
                    field_defaults => field_defaults.join(", "),
                },
            ));
        } else {
            out.push_str(&template_env::render(
                "nif_enum_default_value.jinja",
                crate::alef_context! {
                    variant_name => &dv.name,
                },
            ));
        }
        out.push_str(&template_env::render(
            "nif_enum_default_footer.jinja",
            crate::alef_context! {},
        ));
    }

    out
}

/// Wrap a return expression for Rustler (opaque types get ResourceArc wrapping).
pub(super) fn gen_rustler_wrap_return(
    expr: &str,
    return_type: &TypeRef,
    _type_name: &str,
    opaque_types: &AHashSet<String>,
    returns_ref: bool,
    returns_cow: bool,
) -> String {
    match return_type {
        TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
            if returns_ref {
                format!("ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new({expr}.clone())) }})")
            } else if returns_cow {
                format!("ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new({expr}.into_owned())) }})")
            } else {
                format!("ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new({expr})) }})")
            }
        }
        TypeRef::Named(_) => {
            if returns_cow {
                format!("{expr}.into_owned().into()")
            } else if returns_ref {
                format!("{expr}.clone().into()")
            } else {
                format!("{expr}.into()")
            }
        }
        TypeRef::String | TypeRef::Char => {
            if returns_cow {
                format!("{expr}.into_owned()")
            } else if returns_ref {
                format!("{expr}.into()")
            } else {
                expr.to_string()
            }
        }
        TypeRef::Bytes if returns_cow => format!("{expr}.into_owned().into()"),
        TypeRef::Bytes => format!("{expr}.to_vec().into()"),
        TypeRef::Path => format!("{expr}.to_string_lossy().to_string()"),
        TypeRef::Duration => format!("{expr}.as_millis() as u64"),
        TypeRef::Json => format!("{expr}.to_string()"),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes) => {
            if returns_ref {
                format!("{expr}.iter().map(|v| v.to_vec().into()).collect()")
            } else {
                format!("{expr}.into_iter().map(|v| v.into()).collect()")
            }
        }
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                if returns_ref {
                    format!(
                        "{expr}.iter().cloned().map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v)) }})).collect()"
                    )
                } else {
                    format!(
                        "{expr}.into_iter().map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v)) }})).collect()"
                    )
                }
            }
            TypeRef::Named(_) if returns_ref => {
                format!("{expr}.iter().cloned().map(Into::into).collect()")
            }
            TypeRef::Named(_) => {
                format!("{expr}.into_iter().map(Into::into).collect()")
            }
            TypeRef::String | TypeRef::Char if returns_ref => {
                format!("{expr}.iter().map(|s| s.to_string()).collect()")
            }
            _ => expr.to_string(),
        },
        TypeRef::Map(_, value) if matches!(value.as_ref(), TypeRef::Bytes) => {
            if returns_ref {
                format!("{expr}.iter().map(|(k, v)| (k.clone(), v.to_vec().into())).collect()")
            } else {
                format!("{expr}.into_iter().map(|(k, v)| (k, v.into())).collect()")
            }
        }
        TypeRef::Map(_, _) => {
            if returns_ref {
                format!("{expr}.iter().map(|(k, v)| (k.clone(), v.clone())).collect()")
            } else {
                expr.to_string()
            }
        }
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Bytes if returns_cow => format!("{expr}.map(|v| v.into_owned().into())"),
            TypeRef::Bytes => format!("{expr}.map(|v| v.to_vec().into())"),
            TypeRef::String | TypeRef::Char if returns_cow => format!("{expr}.map(|v| v.into_owned())"),
            TypeRef::String | TypeRef::Char if returns_ref => format!("{expr}.map(|v| v.into())"),
            TypeRef::Vec(vector_inner) if matches!(vector_inner.as_ref(), TypeRef::Bytes) => {
                if returns_ref {
                    format!("{expr}.map(|v| v.iter().map(|item| item.to_vec().into()).collect())")
                } else {
                    format!("{expr}.map(|v| v.into_iter().map(|item| item.into()).collect())")
                }
            }
            TypeRef::Path => format!("{expr}.map(|v| v.to_string_lossy().to_string())"),
            TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                if returns_ref {
                    format!(
                        "{expr}.map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v.clone())) }}))"
                    )
                } else if returns_cow {
                    format!(
                        "{expr}.map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v.into_owned())) }}))"
                    )
                } else {
                    format!("{expr}.map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v)) }}))")
                }
            }
            TypeRef::Named(_) => {
                if returns_cow {
                    format!("{expr}.map(|v| v.into_owned().into())")
                } else if returns_ref {
                    format!("{expr}.map(|v| v.clone().into())")
                } else {
                    format!("{expr}.map(|v| v.into())")
                }
            }
            _ => expr.to_string(),
        },
        _ => expr.to_string(),
    }
}

#[cfg(test)]
mod cfg_gate_tests;
#[cfg(test)]
mod gen_enum_declaration_cfg_tests;
#[cfg(test)]
mod tests;
