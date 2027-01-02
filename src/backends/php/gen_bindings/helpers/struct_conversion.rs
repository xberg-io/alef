use crate::backends::php::gen_bindings::types::ty_is_or_wraps_json;
use crate::codegen::conversions::bytes_vec::{bytes_list_to_core, is_bytes_list};
use crate::codegen::conversions::containers::{self, Ints};
use crate::codegen::conversions::helpers::{apply_field_newtype_to_core, is_explicit_newtype};
use crate::core::ir::{CoreWrapper, EnumDef, FieldDef, TypeDef, TypeRef};
use ahash::AHashSet;

use super::enum_defaults::{gen_string_to_enum_expr, get_direct_enum_named, get_vec_enum_named};
use super::primitives::{core_prim_str, needs_i64_cast};
use crate::codegen::checked_int::{checked_int_expr, checked_millis_expr};

/// Detect whether a field's `TypeRef` references an untagged data enum.
/// The PHP backend maps these to `serde_json::Value` in the binding struct, so
/// inline `Into::into` cannot be used at the binding→core boundary; callers must
/// roundtrip via `serde_json::from_value` to recover the typed core enum.
///
/// Returns a tuple describing the wrapping shape so the caller can emit the
/// correct conversion expression: `(direct, optional_named, vec_named, optional_vec_named)`.
fn untagged_data_enum_shape(ty: &TypeRef, untagged_data_enum_names: &AHashSet<String>) -> Option<UntaggedShape> {
    let is_untagged = |n: &str| untagged_data_enum_names.contains(n);
    match ty {
        TypeRef::Named(n) if is_untagged(n) => Some(UntaggedShape::Direct),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(n) if is_untagged(n) => Some(UntaggedShape::OptionalNamed),
            TypeRef::Vec(vi) => match vi.as_ref() {
                TypeRef::Named(n) if is_untagged(n) => Some(UntaggedShape::OptionalVecNamed),
                _ => None,
            },
            _ => None,
        },
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(n) if is_untagged(n) => Some(UntaggedShape::VecNamed),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum UntaggedShape {
    /// `Named` directly — emit `serde_json::from_value(...).unwrap_or_default()`.
    Direct,
    /// `Option<Named>` — emit `.and_then(|v| serde_json::from_value(v).ok())`.
    OptionalNamed,
    /// `Vec<Named>` — emit `into_iter().filter_map(... from_value ...).collect()`.
    VecNamed,
    /// `Option<Vec<Named>>` — emit `.map(|v| v.into_iter().filter_map(...).collect())`.
    OptionalVecNamed,
}

/// Render the binding→core expression for an untagged-data-enum field, mirroring
/// the dedicated `From` impl emitted by `gen_from_binding_to_core_cfg` for PHP.
/// The expressions use `self.<name>.clone()` (rather than `val.<name>`) because
/// accessor delegation runs on `&self` and must not move the wrapper fields.
fn untagged_data_enum_expr(field_name: &str, shape: UntaggedShape, optional: bool) -> String {
    match shape {
        UntaggedShape::Direct => {
            if optional {
                format!("self.{field_name}.clone().and_then(|v| serde_json::from_value(v).ok())")
            } else {
                format!("serde_json::from_value(self.{field_name}.clone()).unwrap_or_default()")
            }
        }
        UntaggedShape::OptionalNamed => {
            format!("self.{field_name}.clone().and_then(|v| serde_json::from_value(v).ok())")
        }
        UntaggedShape::VecNamed => {
            if optional {
                format!(
                    "self.{field_name}.clone().map(|v| v.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect())"
                )
            } else {
                format!(
                    "self.{field_name}.clone().into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect()"
                )
            }
        }
        UntaggedShape::OptionalVecNamed => {
            format!(
                "self.{field_name}.clone().map(|v| v.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect())"
            )
        }
    }
}

/// PHP-specific lossy binding->core struct literal.
pub(crate) fn gen_php_lossy_binding_to_core_fields(
    typ: &TypeDef,
    core_import: &str,
    enum_names: &AHashSet<String>,
    untagged_data_enum_names: &AHashSet<String>,
    enums: &[EnumDef],
) -> String {
    let core_path = crate::codegen::conversions::core_type_path(typ, core_import);

    if typ.has_lifetime_params {
        return format!("let core_self = {core_path}::from(self.clone());\n        ");
    }

    let carried_fields: Vec<&FieldDef> = crate::codegen::skipped_fields::carried_skipped_fields(typ).collect();
    let context = PhpFieldExprContext {
        typ_has_default: typ.has_default,
        core_path: &core_path,
        enum_names,
        untagged_data_enum_names,
        enums,
        core_import,
    };
    let out = render_php_lossy_binding_fields(typ, context, !carried_fields.is_empty());
    append_carried_restores(out, &carried_fields)
}

fn render_php_lossy_binding_fields(typ: &TypeDef, context: PhpFieldExprContext, mutable_core_self: bool) -> String {
    let mut out = crate::backends::php::template_env::render(
        "php_lossy_binding_struct_begin.jinja",
        crate::alef_context! {
            core_type => context.core_path,
            emit_spread => typ.has_default,
        },
    );
    if mutable_core_self {
        out = out.replacen("let core_self =", "let mut core_self =", 1);
    }
    for field in &typ.fields {
        if field.binding_excluded {
            if !typ.has_default {
                out.push_str(&crate::backends::php::template_env::render(
                    "php_struct_field_assignment.jinja",
                    crate::alef_context! {
                        field_name => field.name.as_str(),
                        field_expr => "Default::default()",
                    },
                ));
            }
            continue;
        }
        if field.cfg.is_some() {
            continue;
        }
        let name = &field.name;
        if field.sanitized {
            out.push_str(&crate::backends::php::template_env::render(
                "php_struct_field_assignment.jinja",
                crate::alef_context! {
                    field_name => name.as_str(),
                    field_expr => "Default::default()",
                },
            ));
        } else {
            let expr = crate::codegen::conversions::wrap_self_field_in_arc(gen_php_field_expr(field, context), field);
            out.push_str(&crate::backends::php::template_env::render(
                "php_struct_field_assignment.jinja",
                crate::alef_context! {
                    field_name => name.as_str(),
                    field_expr => &expr,
                },
            ));
        }
    }
    if typ.has_default {
        out.push_str(&crate::backends::php::template_env::render(
            "php_default_update.jinja",
            minijinja::Value::default(),
        ));
    }
    out.push_str(&crate::backends::php::template_env::render(
        "php_lossy_binding_struct_end.jinja",
        minijinja::Value::default(),
    ));
    out
}

fn append_carried_restores(mut out: String, carried_fields: &[&FieldDef]) -> String {
    for field in carried_fields {
        let carry_name = crate::codegen::skipped_fields::carried_field_name(&field.name);
        out.push_str(&format!(
            "\n        if let Some(__alef_carried_value) = self.{carry_name}.clone() {{ \
             core_self.{} = __alef_carried_value; }}",
            field.name
        ));
    }
    out
}

/// Compute the binding->core conversion expression for a single non-sanitized field.
/// Extracted from `gen_php_lossy_binding_to_core_fields` to keep that function's
/// complexity and nesting within limits; the resulting expression is unchanged.
#[derive(Clone, Copy)]
pub(super) struct PhpFieldExprContext<'a> {
    pub(super) typ_has_default: bool,
    pub(super) core_path: &'a str,
    pub(super) enum_names: &'a AHashSet<String>,
    pub(super) untagged_data_enum_names: &'a AHashSet<String>,
    pub(super) enums: &'a [EnumDef],
    pub(super) core_import: &'a str,
}

pub(super) fn gen_php_field_expr(field: &FieldDef, context: PhpFieldExprContext) -> String {
    let PhpFieldExprContext {
        typ_has_default,
        core_path,
        enum_names,
        untagged_data_enum_names,
        enums,
        core_import,
    } = context;
    let name = &field.name;
    // `Arc` elements are wrapped afterwards by `wrap_self_field_in_arc`. ~keep
    if is_bytes_list(field) && field.vec_inner_core_wrapper == CoreWrapper::None {
        return bytes_list_to_core(&format!("self.{name}.clone()"), field);
    }
    if let Some(shape) = untagged_data_enum_shape(&field.ty, untagged_data_enum_names) {
        return untagged_data_enum_expr(name, shape, field.optional);
    }
    if let Some(enum_name) = get_direct_enum_named(&field.ty, enum_names) {
        return gen_string_to_enum_expr(
            &format!("self.{name}"),
            &enum_name,
            field.optional,
            enums,
            core_import,
            name,
        );
    }
    if let Some(enum_name) = get_vec_enum_named(&field.ty, enum_names) {
        let elem_conv = gen_string_to_enum_expr("s", &enum_name, false, enums, core_import, name);
        return if field.optional {
            format!("self.{name}.clone().map(|v| v.into_iter().map(|s| {elem_conv}).collect())")
        } else {
            format!("self.{name}.clone().into_iter().map(|s| {elem_conv}).collect()")
        };
    }
    let expr = gen_php_field_expr_by_type(
        &field.ty,
        PhpFieldExprByTypeContext {
            name,
            optional: field.optional,
            is_boxed: field.is_boxed,
            core_wrapper: &field.core_wrapper,
            has_default: typ_has_default,
            core_path,
            enum_names,
        },
    );
    // The binding holds a JSON field unwrapped, so the core's newtype goes back around it. ~keep
    match field.newtype_wrapper.as_deref() {
        Some(wrapper) if ty_is_or_wraps_json(&field.ty) => {
            // An explicit conversion names its own containers, so it reads the field itself. ~keep
            let held = if is_explicit_newtype(wrapper) {
                format!("self.{name}.clone()")
            } else {
                expr
            };
            apply_field_newtype_to_core(&held, &field.ty, field.optional, wrapper)
        }
        _ => expr,
    }
}

/// Render the binding->core expression for a field's `TypeRef` shape, once the
/// untagged-enum/direct-enum/vec-enum special cases have been ruled out.
/// Extracted from `gen_php_field_expr`; each arm's emitted text is unchanged.
struct PhpFieldExprByTypeContext<'a> {
    name: &'a str,
    optional: bool,
    is_boxed: bool,
    core_wrapper: &'a CoreWrapper,
    has_default: bool,
    core_path: &'a str,
    enum_names: &'a AHashSet<String>,
}

/// [`gen_php_field_expr_of_type`] with the keys of a map of bytes recast first.
fn gen_php_field_expr_by_type(ty: &TypeRef, context: PhpFieldExprByTypeContext) -> String {
    let source = format!("self.{}.clone()", context.name);
    let ints = Ints::ToCore(context.name, Some(context.enum_names));
    match containers::rekeyed_field(&source, ty, context.optional, ints) {
        Some(rekeyed) => gen_php_field_expr_of_type(ty, context).replace(&source, &rekeyed),
        None => gen_php_field_expr_of_type(ty, context),
    }
}

fn gen_php_field_expr_of_type(ty: &TypeRef, context: PhpFieldExprByTypeContext) -> String {
    let PhpFieldExprByTypeContext {
        name,
        optional,
        is_boxed,
        core_wrapper,
        has_default,
        core_path,
        enum_names,
    } = context;
    if let Some(durations) = containers::from_self(
        name,
        ty,
        optional,
        &checked_millis_expr("v", name),
        Ints::ToCore(name, Some(enum_names)),
    ) {
        return durations;
    }
    match ty {
        TypeRef::Primitive(p) if needs_i64_cast(p) => gen_php_primitive_cast_expr(name, optional, core_prim_str(p)),
        TypeRef::Primitive(_) => format!("self.{name}"),
        TypeRef::Duration => gen_php_duration_expr(name, optional, has_default, core_path),
        TypeRef::String | TypeRef::Char => gen_php_string_like_expr(name, optional, core_wrapper),
        TypeRef::Bytes => {
            if optional {
                format!("self.{name}.clone().map(Into::into)")
            } else {
                format!("self.{name}.clone().into()")
            }
        }
        TypeRef::Path => {
            if optional {
                format!("self.{name}.clone().map(Into::into)")
            } else {
                format!("self.{name}.clone().into()")
            }
        }
        TypeRef::Named(_) => gen_php_named_expr(name, optional, is_boxed),
        TypeRef::Vec(inner) => gen_php_vec_field_expr(inner.as_ref(), name, optional),
        TypeRef::Optional(inner) => gen_php_optional_field_expr(inner.as_ref(), name, is_boxed),
        TypeRef::Map(k, v) if matches!(v.as_ref(), TypeRef::Json) => {
            gen_php_json_map_expr(name, optional, k, enum_names)
        }
        TypeRef::Map(_, v) if matches!(v.as_ref(), TypeRef::Named(_)) => gen_php_map_named_expr(name, optional),
        TypeRef::Map(_, _) => gen_php_map_plain_expr(name, optional),
        TypeRef::Unit => format!("self.{name}.clone()"),
        TypeRef::Json if optional => format!("self.{name}.clone().map(Into::into)"),
        TypeRef::Json => format!("self.{name}.clone().into()"),
    }
}

fn gen_php_primitive_cast_expr(name: &str, optional: bool, core_ty: &str) -> String {
    if optional {
        format!("self.{name}.map(|v| {})", checked_int_expr("v", core_ty, name))
    } else {
        checked_int_expr(&format!("self.{name}"), core_ty, name)
    }
}

fn gen_php_duration_expr(name: &str, optional: bool, has_default: bool, core_path: &str) -> String {
    if optional {
        format!("self.{name}.map(|v| {})", checked_millis_expr("v", name))
    } else if has_default {
        crate::backends::php::template_env::render(
            "php_duration_default_expr.jinja",
            crate::alef_context! {
                value_expr => &format!("self.{name}"),
                millis => &checked_int_expr("v", "u64", name),
                core_type => core_path,
                field_name => name,
            },
        )
    } else {
        checked_millis_expr(&format!("self.{name}"), name)
    }
}

fn gen_php_string_like_expr(name: &str, optional: bool, core_wrapper: &CoreWrapper) -> String {
    if matches!(core_wrapper, CoreWrapper::Cow | CoreWrapper::Box) {
        if optional {
            format!("self.{name}.clone().map(Into::into)")
        } else {
            format!("self.{name}.clone().into()")
        }
    } else {
        format!("self.{name}.clone()")
    }
}

fn gen_php_named_expr(name: &str, optional: bool, is_boxed: bool) -> String {
    if optional {
        if is_boxed {
            format!("self.{name}.clone().map(|v| Box::new(v.into()))")
        } else {
            format!("self.{name}.clone().map(Into::into)")
        }
    } else {
        format!("self.{name}.clone().into()")
    }
}

fn gen_php_vec_field_expr(inner: &TypeRef, name: &str, optional: bool) -> String {
    match inner {
        TypeRef::Named(_) => {
            if optional {
                format!("self.{name}.clone().map(|v| v.into_iter().map(Into::into).collect())")
            } else {
                format!("self.{name}.clone().into_iter().map(Into::into).collect()")
            }
        }
        TypeRef::Primitive(p) if needs_i64_cast(p) => {
            let core_ty = core_prim_str(p);
            if optional {
                let cast = checked_int_expr("x", core_ty, name);
                format!("self.{name}.clone().map(|v| v.into_iter().map(|x| {cast}).collect())")
            } else {
                let cast = checked_int_expr("v", core_ty, name);
                format!("self.{name}.clone().into_iter().map(|v| {cast}).collect()")
            }
        }
        _ => format!("self.{name}.clone()"),
    }
}

fn gen_php_optional_field_expr(inner: &TypeRef, name: &str, is_boxed: bool) -> String {
    match inner {
        TypeRef::Primitive(p) if needs_i64_cast(p) => {
            let core_ty = core_prim_str(p);
            format!("self.{name}.map(|v| {})", checked_int_expr("v", core_ty, name))
        }
        TypeRef::Duration => {
            format!("self.{name}.map(|v| {})", checked_millis_expr("v", name))
        }
        TypeRef::Named(_) => {
            if is_boxed {
                format!("self.{name}.clone().map(|v| Box::new(v.into()))")
            } else {
                format!("self.{name}.clone().map(Into::into)")
            }
        }
        TypeRef::Vec(vi) if matches!(vi.as_ref(), TypeRef::Named(_)) => {
            format!("self.{name}.clone().map(|v| v.into_iter().map(Into::into).collect())")
        }
        TypeRef::Vec(vi) if matches!(vi.as_ref(), TypeRef::Primitive(p) if needs_i64_cast(p)) => {
            if let TypeRef::Primitive(p) = vi.as_ref() {
                let core_ty = core_prim_str(p);
                let cast = checked_int_expr("x", core_ty, name);
                format!("self.{name}.clone().map(|v| v.into_iter().map(|x| {cast}).collect())")
            } else {
                format!("self.{name}.clone()")
            }
        }
        _ => format!("self.{name}.clone()"),
    }
}

fn gen_php_map_named_expr(name: &str, optional: bool) -> String {
    if optional {
        format!("self.{name}.clone().map(|m| m.into_iter().map(|(k, v)| (k, v.into())).collect())")
    } else {
        format!("self.{name}.clone().into_iter().map(|(k, v)| (k, v.into())).collect()")
    }
}

/// A map of JSON values, which the binding holds as the values themselves.
fn gen_php_json_map_expr(name: &str, optional: bool, key: &TypeRef, enum_names: &AHashSet<String>) -> String {
    let key = match key {
        TypeRef::Named(_) => Ints::ToCore(name, Some(enum_names)).key(key),
        _ => "k.into()".to_string(),
    };
    let entries = format!("into_iter().map(|(k, v)| ({key}, v.into())).collect()");
    if optional {
        format!("self.{name}.clone().map(|m| m.{entries})")
    } else {
        format!("self.{name}.clone().{entries}")
    }
}

fn gen_php_map_plain_expr(name: &str, optional: bool) -> String {
    if optional {
        format!("self.{name}.clone().map(|m| m.into_iter().collect())")
    } else {
        format!("self.{name}.clone().into_iter().collect()")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::FieldDef;

    fn field(name: &str, binding_excluded: bool) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty: TypeRef::String,
            optional: false,
            binding_excluded,
            ..Default::default()
        }
    }

    fn typ(name: &str, has_default: bool, fields: Vec<FieldDef>) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            rust_path: format!("crate::{name}"),
            fields,
            is_clone: true,
            has_default,
            ..Default::default()
        }
    }

    #[test]
    fn binding_excluded_with_default_uses_spread() {
        let typ = typ(
            "ConfigWithDefault",
            true,
            vec![field("name", false), field("internal", true)],
        );
        let out = gen_php_lossy_binding_to_core_fields(&typ, "crate", &AHashSet::new(), &AHashSet::new(), &[]);

        assert!(
            out.contains("..Default::default()"),
            "spread should be emitted when has_default is true; got:\n{out}"
        );
        assert!(
            !out.contains("internal: Default::default()"),
            "binding-excluded field should not be explicitly emitted when has_default is true; got:\n{out}"
        );
        assert!(out.contains("name:"), "non-excluded field should appear; got:\n{out}");
    }

    #[test]
    fn binding_excluded_without_default_emits_explicit_default() {
        let typ = typ(
            "NoDefaultStruct",
            false,
            vec![field("name", false), field("internal", true)],
        );
        let out = gen_php_lossy_binding_to_core_fields(&typ, "crate", &AHashSet::new(), &AHashSet::new(), &[]);

        assert!(
            !out.contains("..Default::default()"),
            "spread must NOT be emitted when has_default is false; got:\n{out}"
        );
        assert!(
            out.contains("internal: Default::default()"),
            "binding-excluded field must be explicitly defaulted when has_default is false; got:\n{out}"
        );
        assert!(
            out.contains("name:"),
            "non-excluded field should still appear; got:\n{out}"
        );
    }

    #[test]
    fn fully_mirrored_with_default_still_emits_spread() {
        let typ = typ("Plain", true, vec![field("name", false), field("value", false)]);
        let out = gen_php_lossy_binding_to_core_fields(&typ, "crate", &AHashSet::new(), &AHashSet::new(), &[]);

        assert!(
            out.contains("..Default::default()"),
            "has_default core type must always get the spread trailer; got:\n{out}"
        );
        assert!(
            out.contains("#[allow(clippy::needless_update)]"),
            "the spread over a fully-mirrored literal needs the needless_update allow; got:\n{out}"
        );
        assert!(out.contains("name:"), "name field should appear; got:\n{out}");
        assert!(out.contains("value:"), "value field should appear; got:\n{out}");
    }

    #[test]
    fn stripped_cfg_without_default_omits_spread() {
        let mut typ = typ("StrippedNoDefault", false, vec![field("kept", false)]);
        typ.has_stripped_cfg_fields = true;
        let out = gen_php_lossy_binding_to_core_fields(&typ, "crate", &AHashSet::new(), &AHashSet::new(), &[]);

        assert!(
            !out.contains("..Default::default()"),
            "spread must NOT be emitted when has_default is false even with stripped cfg fields; got:\n{out}"
        );
    }

    #[test]
    fn carried_skipped_field_restores_core_value_directly_in_php_lossy_conversion() {
        let mut internal = field("internal", true);
        internal.binding_exclusion_reason = Some("alef(skip)".to_string());
        internal.carried_core_eligible = Some(true);
        let typ = typ("CarriedConfig", false, vec![field("name", false), internal]);
        let out = gen_php_lossy_binding_to_core_fields(&typ, "crate", &AHashSet::new(), &AHashSet::new(), &[]);
        assert!(
            out.contains(
                "if let Some(__alef_carried_value) = self.__alef_carried_internal.clone() { core_self.internal = __alef_carried_value; }"
            ),
            "carried core storage must be cloned and restored directly:\n{out}"
        );
        assert!(
            !out.contains("self.internal.clone().into()"),
            "carried field must not be converted through the binding expression:\n{out}"
        );
        assert!(out.contains("internal: Default::default()"), "{out}");
        syn::parse_file(&format!(
            "impl CarriedConfig {{ fn build(&self) -> crate::CarriedConfig {{ {out} core_self }} }}"
        ))
        .expect("PHP lossy struct literal must be valid Rust");
    }

    #[test]
    fn optional_boxed_named_field_boxes_after_conversion() {
        let mut child = field("child", false);
        child.ty = TypeRef::Optional(Box::new(TypeRef::Named("Child".into())));
        child.is_boxed = true;
        let typ = typ("Container", false, vec![child]);
        let output = gen_php_lossy_binding_to_core_fields(&typ, "crate", &AHashSet::new(), &AHashSet::new(), &[]);
        assert!(output.contains("child: self.child.clone().map(|v| Box::new(v.into()))"));
    }

    #[test]
    fn a_method_receiver_converts_every_container_of_durations() {
        let list = TypeRef::Vec(Box::new(TypeRef::Duration));
        let mut delays = field("delays", false);
        delays.ty = list.clone();
        let mut maybe = field("maybe", false);
        (maybe.ty, maybe.optional) = (list.clone(), true);
        let mut wrapped = field("wrapped", false);
        wrapped.ty = TypeRef::Optional(Box::new(list));
        let mut named = field("named", false);
        named.ty = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Duration));
        let typ = typ("Schedule", false, vec![delays, maybe, wrapped, named]);

        let out = gen_php_lossy_binding_to_core_fields(&typ, "crate", &AHashSet::new(), &AHashSet::new(), &[]);

        for (name, shape) in [
            ("delays", "self.delays.clone().into_iter()"),
            ("maybe", "self.maybe.clone().map(|v| v.into_iter()"),
            ("wrapped", "self.wrapped.clone().map(|v| v.into_iter()"),
            ("named", "self.named.clone().into_iter().map(|(k, v)| (k.into(), "),
        ] {
            assert!(out.contains(&format!("{name}: {shape}")), "{name}\n{out}");
        }
        assert_eq!(out.matches("std::time::Duration::from_millis").count(), 4, "{out}");
    }
}
