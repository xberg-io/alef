//! Range checks for the unsigned integers a DTO parameter carries.
//!
//! Mirrors and Dart carry most unsigned integers as widened `i64`; converting them with `as` would
//! wrap, so fallible bridge calls reject out-of-range values before the mirror-to-core conversion
//! runs. Each DTO type gets one helper function nested in the bridge function, so a type shared by
//! several paths is checked by calls instead of having its whole subtree inlined once per path.

use std::collections::{BTreeSet, VecDeque};

use heck::ToSnakeCase;

use super::super::conversions::primitive_name;
use crate::core::ir::{ParamDef, PrimitiveType, TypeDef, TypeRef};

pub(super) fn unsigned_primitive(ty: &TypeRef) -> Option<&PrimitiveType> {
    match ty {
        TypeRef::Primitive(
            primitive @ (PrimitiveType::U8
            | PrimitiveType::U16
            | PrimitiveType::U32
            | PrimitiveType::U64
            | PrimitiveType::Usize),
        ) => Some(primitive),
        TypeRef::Optional(inner) => unsigned_primitive(inner),
        _ => None,
    }
}

/// The DTO type name of a parameter, whether it is a list of them, and whether it is optional.
pub(super) fn dto_parameter_shape(ty: &TypeRef) -> Option<(&str, bool, bool)> {
    match ty {
        TypeRef::Named(type_name) => Some((type_name, false, false)),
        TypeRef::Optional(inner) => dto_parameter_shape(inner).map(|(name, many, _)| (name, many, true)),
        TypeRef::Vec(inner) => {
            dto_parameter_shape(inner).and_then(|(name, _, optional)| (!optional).then_some((name, true, false)))
        }
        _ => None,
    }
}

fn find<'a>(name: &str, types: &'a [TypeDef]) -> Option<&'a TypeDef> {
    types.iter().find(|candidate| candidate.name == name)
}

/// The DTO name a field value leads to, through any optional, list or map wrapping.
fn referenced_dto(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) | TypeRef::Map(_, inner) => referenced_dto(inner),
        _ => None,
    }
}

fn carries_unsigned(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Optional(inner) | TypeRef::Vec(inner) | TypeRef::Map(_, inner) => carries_unsigned(inner),
        other => unsigned_primitive(other).is_some(),
    }
}

/// Whether any unsigned integer is reachable from the DTO `name`, cycles included.
pub(super) fn dto_has_unsigned(name: &str, types: &[TypeDef]) -> bool {
    let mut seen = BTreeSet::from([name.to_string()]);
    let mut pending = VecDeque::from([name.to_string()]);
    while let Some(current) = pending.pop_front() {
        let Some(type_def) = find(&current, types) else {
            continue;
        };
        for field in crate::codegen::shared::binding_fields(&type_def.fields) {
            if carries_unsigned(&field.ty) {
                return true;
            }
            if let Some(next) = referenced_dto(&field.ty)
                && seen.insert(next.to_string())
            {
                pending.push_back(next.to_string());
            }
        }
    }
    false
}

/// Distinct DTO names that snake-case alike (`HTTPConfig`, `HttpConfig`) get a numbered suffix,
/// ordered by exact name, so each type has its own helper in every function.
fn helper_name(type_name: &str, types: &[TypeDef]) -> String {
    let snake = type_name.to_snake_case();
    let mut alike: Vec<&str> = types
        .iter()
        .map(|candidate| candidate.name.as_str())
        .filter(|candidate| candidate.to_snake_case() == snake)
        .collect();
    alike.sort_unstable();
    alike.dedup();
    match alike.iter().position(|candidate| *candidate == type_name) {
        Some(index) if index > 0 => format!("__alef_check_{snake}_{index}"),
        _ => format!("__alef_check_{snake}"),
    }
}

/// Append the helpers `param`'s DTO type needs (once per function) and the calls that run them.
pub(super) fn append_unsigned_field_checks(bindings: &mut Vec<String>, param: &ParamDef, types: &[TypeDef]) {
    let Some((type_name, many, type_optional)) = dto_parameter_shape(&param.ty) else {
        return;
    };
    if !dto_has_unsigned(type_name, types) {
        return;
    }
    append_helpers(bindings, type_name, types);
    let helper = helper_name(type_name, types);
    let name = &param.name;
    let optional = param.optional || type_optional;
    bindings.push(match (many, optional) {
        (true, true) => {
            format!("    if let Some(values) = &{name} {{ for item in values {{ {helper}(item)?; }} }}")
        }
        (true, false) => format!("    for item in &{name} {{ {helper}(item)?; }}"),
        (false, true) => format!("    if let Some(item) = &{name} {{ {helper}(item)?; }}"),
        (false, false) => format!("    {helper}(&{name})?;"),
    });
}

fn append_helpers(bindings: &mut Vec<String>, root: &str, types: &[TypeDef]) {
    let mut seen = BTreeSet::from([root.to_string()]);
    let mut pending = VecDeque::from([root.to_string()]);
    while let Some(current) = pending.pop_front() {
        let Some(type_def) = find(&current, types) else {
            continue;
        };
        let mut counter = 0usize;
        let mut checks = Vec::new();
        for field in crate::codegen::shared::binding_fields(&type_def.fields) {
            let expr = format!("item.{}", field.name);
            let is_copy = unsigned_primitive(&field.ty).is_some();
            let field_ty = if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
                std::borrow::Cow::Owned(TypeRef::Optional(Box::new(field.ty.clone())))
            } else {
                std::borrow::Cow::Borrowed(&field.ty)
            };
            let context = FieldContext {
                owner: &type_def.name,
                field: &field.name,
                types,
            };
            checks.extend(value_checks(&context, &field_ty, &expr, !is_copy, &mut counter));
            if let Some(next) = referenced_dto(&field.ty)
                && dto_has_unsigned(next, types)
                && seen.insert(next.to_string())
            {
                pending.push_back(next.to_string());
            }
        }
        let helper = format!(
            "    fn {}(item: &{}) -> Result<(), String> {{ {} Ok(()) }}",
            helper_name(&type_def.name, types),
            type_def.name,
            checks.join(" ")
        );
        if !bindings.contains(&helper) {
            bindings.push(helper);
        }
    }
}

struct FieldContext<'a> {
    owner: &'a str,
    field: &'a str,
    types: &'a [TypeDef],
}

fn value_checks(
    context: &FieldContext<'_>,
    ty: &TypeRef,
    expr: &str,
    is_ref: bool,
    counter: &mut usize,
) -> Vec<String> {
    match ty {
        TypeRef::Primitive(prim) if unsigned_primitive(ty).is_some() => {
            let target = primitive_name(prim);
            let deref_expr = if is_ref { format!("*{expr}") } else { expr.to_string() };
            let FieldContext { owner, field, .. } = context;
            vec![format!(
                "{target}::try_from({deref_expr}).map_err(|_| \"{owner}.{field} is outside the valid {target} range\".to_string())?;"
            )]
        }
        TypeRef::Optional(inner) => {
            let name = next_counter_name("value", counter);
            let inner_checks = value_checks(context, inner, &name, is_ref, counter);
            if inner_checks.is_empty() {
                return Vec::new();
            }
            let body = inner_checks.join(" ");
            let source = if is_ref {
                format!("{expr}.as_ref()")
            } else {
                expr.to_string()
            };
            vec![format!("if let Some({name}) = {source} {{ {body} }}")]
        }
        TypeRef::Vec(inner) | TypeRef::Map(_, inner) => {
            let item_name = next_counter_name("item", counter);
            let item_checks = value_checks(context, inner, &item_name, true, counter);
            if item_checks.is_empty() {
                return Vec::new();
            }
            let iter = if matches!(ty, TypeRef::Map(..)) {
                "values"
            } else {
                "iter"
            };
            vec![format!(
                "for {item_name} in {expr}.{iter}() {{ {} }}",
                item_checks.join(" ")
            )]
        }
        TypeRef::Named(name) if find(name, context.types).is_some() && dto_has_unsigned(name, context.types) => {
            // A field expression is a place; loop and `if let` bindings are already references.
            let borrow = if expr.starts_with("item.") { "&" } else { "" };
            vec![format!("{}({borrow}{expr})?;", helper_name(name, context.types))]
        }
        _ => Vec::new(),
    }
}

fn next_counter_name(prefix: &str, counter: &mut usize) -> String {
    *counter += 1;
    if *counter == 1 {
        prefix.to_string()
    } else {
        format!("{prefix}_{}", *counter)
    }
}
