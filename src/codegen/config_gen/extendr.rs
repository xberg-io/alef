use crate::codegen::generators::reference_params::{host_value, optional_host_value};
use crate::core::ir::{TypeDef, TypeRef};

fn unwrapped(ty: &TypeRef) -> &TypeRef {
    match ty {
        TypeRef::Optional(inner) => inner,
        other => other,
    }
}

pub fn gen_extendr_kwargs_constructor(
    typ: &TypeDef,
    type_mapper: &dyn Fn(&TypeRef) -> String,
    enum_names: &ahash::AHashSet<String>,
) -> String {
    let is_named_enum = |ty: &TypeRef| -> bool { matches!(ty, TypeRef::Named(n) if enum_names.contains(n.as_str())) };
    let is_named_struct =
        |ty: &TypeRef| -> bool { matches!(ty, TypeRef::Named(n) if !enum_names.contains(n.as_str())) };
    let is_optional_named_struct = |ty: &TypeRef| -> bool {
        if let TypeRef::Optional(inner) = ty {
            is_named_struct(inner)
        } else {
            false
        }
    };
    let ty_is_optional = |ty: &TypeRef| -> bool { matches!(ty, TypeRef::Optional(_)) };
    // extendr reads no map of structs from an R value, so such a field keeps its default.
    let is_struct_map = |ty: &TypeRef| -> bool {
        let ty = match ty {
            TypeRef::Optional(inner) => inner,
            _ => ty,
        };
        matches!(ty, TypeRef::Map(_, value) if is_named_struct(value))
    };

    let emittable_fields: Vec<_> = typ
        .fields
        .iter()
        .filter(|f| {
            !f.binding_excluded
                && f.cfg.is_none()
                && !is_named_struct(&f.ty)
                && !is_optional_named_struct(&f.ty)
                && !is_struct_map(&f.ty)
        })
        .map(|field| {
            let param_type = if is_named_enum(&field.ty) {
                "Option<String>".to_string()
            } else if let Some((host, _)) = host_value(unwrapped(&field.ty), &field.name) {
                optional_host_value(host, &field.name).0
            } else if ty_is_optional(&field.ty) {
                type_mapper(&field.ty)
            } else {
                format!("Option<{}>", type_mapper(&field.ty))
            };

            crate::alef_context! {
                name => field.name.clone(),
                type => param_type,
            }
        })
        .collect();

    let has_named_enum = typ.fields.iter().any(|field| {
        !field.binding_excluded
            && field.cfg.is_none()
            && !is_named_struct(&field.ty)
            && !is_optional_named_struct(&field.ty)
            && !is_struct_map(&field.ty)
            && is_named_enum(&field.ty)
    });
    let body_assignments: Vec<_> = typ
        .fields
        .iter()
        .filter(|f| {
            !f.binding_excluded && f.cfg.is_none() && !is_named_struct(&f.ty) && !is_optional_named_struct(&f.ty) && !is_struct_map(&f.ty)
        })
        .map(|field| {
            crate::alef_context! {
                name => field.name,
                redact => crate::codegen::secret_errors::redact_value(&crate::codegen::secret_errors::named_in(&field.ty)),
                is_named_enum => is_named_enum(&field.ty),
                convert => host_value(unwrapped(&field.ty), &field.name).map(|(_, convert)| convert),
                source => host_value(unwrapped(&field.ty), &field.name)
                    .map(|(host, _)| optional_host_value(host, &field.name).1),
                optional_enum => field.optional,
                optional_value => ty_is_optional(&field.ty) || field.optional,
            }
        })
        .collect();
    crate::codegen::template_env::render(
        "config_gen/extendr_kwargs_constructor.jinja",
        crate::alef_context! {
            type_name => typ.name.clone(),
            type_name_lower => typ.name.to_lowercase(),
            params => emittable_fields,
            body_assignments => body_assignments,
            has_named_enum => has_named_enum,
        },
    )
}
