//! Carry the value of a binding-skipped public field through mirroring bindings.
//!
//! A public core field marked `#[cfg_attr(alef, alef(skip))]` or `#[doc(hidden)]` stays off the
//! binding surface, but rebuilding the core struct from a binding previously filled that field
//! with `Default::default()`, losing its value on every core -> binding -> core round trip
//! (alef#1127). The generated binding struct keeps a private, non-exported field holding the
//! value in the **core** field's own Rust type (`Option<core::T>`), filled by `From<core>` and
//! moved back by `From<binding>`.
//!
//! Storing the core value directly means no binding-side conversion or representation repair is
//! needed for carried fields: backends with special field representations (NAPI's validated
//! integer wrappers or JSON bridges, WASM's `JsValue` tagged-enum fields, Dart's mirror types)
//! simply move the core value in and out.
//!
//! Only fields proven safe to store this way are carried. A field is eligible when it is an
//! explicit user-facing skip (`alef(skip)` / `doc(hidden)`), not sanitized or cfg-gated, its
//! declared Rust shape is modeled by the IR (primitives, known scalar leaves, `Option`, vectors
//! of built-in scalars, or a plain named path — never a hidden `Mutex`/`Rc`/reference/array or
//! generic wrapper), has no `Cow`/`Arc`/`Bytes`/`Box` core wrapper, and its core type is
//! cloneable (the binding struct derives `Clone`) and nameable. Anything else keeps the previous
//! `Default::default()` behavior, so unsupported internal types (e.g. `Mutex<T>`,
//! `Cursor<Bytes>`, trait objects, non-`Clone` or opaque named types, `cfg` fields) never
//! produce uncompilable private storage.

use std::collections::HashMap;

use crate::core::ir::{
    ApiSurface, CoreWrapper, FieldDef, NewtypeContainer, NewtypeConversion, NewtypeWrapper, TypeDef, TypeRef,
};

/// Explicit user-facing skips whose value is carried through the binding type.
///
/// Other `binding_excluded` reasons (a global field exclusion, an unrepresentable trait object,
/// a transparent-string carrier) keep their previous defaulting behavior.
#[must_use]
pub fn is_carried_skipped_field(field: &FieldDef) -> bool {
    field.binding_excluded
        && field
            .carried_core_eligible
            .unwrap_or_else(|| field_local_carry_shape_is_safe(field))
        && !field.sanitized
        && field.cfg.is_none()
        && matches!(
            field.binding_exclusion_reason.as_deref(),
            Some("alef(skip)" | "doc(hidden)")
        )
}

/// Field-local fallback for hand-built IR without a whole-surface evaluation.
///
/// Real extraction records `Some(...)` above; this keeps simple manually constructed fixtures
/// carrying while rejecting shapes the core type cannot reconstruct or likely internal wrappers.
fn field_local_carry_shape_is_safe(field: &FieldDef) -> bool {
    if field.core_wrapper != CoreWrapper::None || field.vec_inner_core_wrapper != CoreWrapper::None || field.is_boxed {
        return false;
    }
    if let Some(wrapper) = field.newtype_wrapper.as_deref() {
        return NewtypeWrapper::decode(wrapper).is_ok_and(|decoded| match decoded {
            NewtypeWrapper::Tuple(path) => !path.is_empty(),
            NewtypeWrapper::Explicit(paths) => !paths.is_empty(),
        });
    }
    fn modeled(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Primitive(_)
            | TypeRef::String
            | TypeRef::Char
            | TypeRef::Bytes
            | TypeRef::Path
            | TypeRef::Unit
            | TypeRef::Json
            | TypeRef::Duration => true,
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => modeled(inner),
            TypeRef::Map(_, _) => false,
            TypeRef::Named(name) => {
                let base = name.split('<').next().unwrap_or(name);
                !name.starts_with('(')
                    && !matches!(
                        base,
                        "Mutex"
                            | "RwLock"
                            | "Rc"
                            | "Arc"
                            | "RefCell"
                            | "Cell"
                            | "Cursor"
                            | "Box"
                            | "Cow"
                            | "Bytes"
                            | "HashMap"
                            | "BTreeMap"
                            | "HashSet"
                            | "BTreeSet"
                    )
            }
        }
    }
    modeled(&field.ty)
}

/// Whether every carried skipped field of `typ` can round-trip through a JSON string via
/// `serde_json` without assuming `Serialize`/`Deserialize` on an arbitrary named core type.
#[must_use]
pub fn carried_fields_are_json_roundtrippable(typ: &TypeDef) -> bool {
    let mut fields = carried_skipped_fields(typ).peekable();
    fields.peek().is_some()
        && fields.all(|field| field.newtype_wrapper.is_none() && type_ref_is_json_roundtrippable(&field.ty))
}

fn type_ref_is_json_roundtrippable(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_)
        | TypeRef::String
        | TypeRef::Char
        | TypeRef::Bytes
        | TypeRef::Path
        | TypeRef::Unit
        | TypeRef::Json
        | TypeRef::Duration => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => type_ref_is_json_roundtrippable(inner),
        TypeRef::Map(_, _) | TypeRef::Named(_) => false,
    }
}

/// The carried skipped fields of `typ`. A single-field tuple newtype has no mirror struct to hold
/// private storage, and a lifetime-carrying owner could need a borrowed core field type, so both
/// keep their previous behavior.
pub fn carried_skipped_fields(typ: &TypeDef) -> impl Iterator<Item = &FieldDef> {
    let is_newtype = typ.fields.len() == 1 && typ.fields[0].name == "_0";
    let owner_carriable = !is_newtype && !typ.has_lifetime_params;
    typ.fields
        .iter()
        .filter(move |field| owner_carriable && is_carried_skipped_field(field))
}

/// The private binding-struct field that stores a skipped field's core value.
#[must_use]
pub fn carried_field_name(field_name: &str) -> String {
    format!("__alef_carried_{field_name}")
}

type NewtypeContainerPaths = Vec<(String, Vec<NewtypeContainer>)>;

struct CoreTypeContext<'a> {
    core_import: &'a str,
    type_paths: Option<&'a HashMap<String, String>>,
    source_crate_remaps: &'a [(&'a str, &'a str)],
    direct_type_path: Option<&'a str>,
}

impl CoreTypeContext<'_> {
    fn named_path(&self, name: &str) -> String {
        let path = self
            .type_paths
            .and_then(|paths| paths.get(name))
            .cloned()
            .or_else(|| self.direct_type_path.map(str::to_string))
            .unwrap_or_else(|| format!("{}::{name}", self.core_import));
        crate::codegen::conversions::apply_crate_remaps(&path, self.source_crate_remaps)
    }

    fn remap_path(&self, path: &str) -> String {
        crate::codegen::conversions::apply_crate_remaps(&path.replace('-', "_"), self.source_crate_remaps)
    }
}

/// The exact core Rust type of a carried skipped field, as spelled from the binding crate.
///
/// The result includes both the field's `optional` marker and any `TypeRef::Optional` layer, plus
/// resolved transparent newtype wrappers, so storing it in the binding struct is type-identical
/// to the core field. `type_paths` (when available) resolves named types in nested modules.
#[must_use]
pub fn carried_core_type(
    field: &FieldDef,
    core_import: &str,
    type_paths: Option<&HashMap<String, String>>,
    source_crate_remaps: &[(&str, &str)],
) -> String {
    let direct_type_path = match &field.ty {
        TypeRef::Named(name) => field
            .type_rust_path
            .as_deref()
            .filter(|path| path.rsplit("::").next() == Some(name.as_str())),
        _ => None,
    };
    let ctx = CoreTypeContext {
        core_import,
        type_paths,
        source_crate_remaps,
        direct_type_path,
    };

    if let Some(wrapper) = field.newtype_wrapper.as_deref()
        && let Ok(decoded) = NewtypeWrapper::decode(wrapper)
    {
        match decoded {
            NewtypeWrapper::Tuple(path) => {
                return build_legacy_newtype_type(&field.ty, field.optional, &ctx.remap_path(&path), &ctx);
            }
            NewtypeWrapper::Explicit(paths) => {
                let wrapper_paths: NewtypeContainerPaths = paths
                    .into_iter()
                    .map(|metadata| (metadata.rust_path, metadata.containers))
                    .collect();
                if let Some(built) = build_explicit_newtype_type(&field.ty, field.optional, &wrapper_paths, &ctx) {
                    return built;
                }
            }
        }
    }

    plain_core_type(&field.ty, field.optional, &ctx)
}

fn plain_core_type(ty: &TypeRef, outer_optional: bool, ctx: &CoreTypeContext<'_>) -> String {
    let inner = core_type_ref(ty, ctx);
    if outer_optional {
        format!("Option<{inner}>")
    } else {
        inner
    }
}

fn core_type_ref(ty: &TypeRef, ctx: &CoreTypeContext<'_>) -> String {
    match ty {
        TypeRef::Primitive(primitive) => primitive.rust_source_display().to_string(),
        TypeRef::String => "String".to_string(),
        TypeRef::Char => "char".to_string(),
        TypeRef::Bytes => "Vec<u8>".to_string(),
        TypeRef::Optional(inner) => format!("Option<{}>", core_type_ref(inner, ctx)),
        TypeRef::Vec(inner) => format!("Vec<{}>", core_type_ref(inner, ctx)),
        TypeRef::Map(key, value) => format!(
            "std::collections::HashMap<{}, {}>",
            core_type_ref(key, ctx),
            core_type_ref(value, ctx)
        ),
        TypeRef::Named(name) => ctx.named_path(name),
        TypeRef::Path => "std::path::PathBuf".to_string(),
        TypeRef::Unit => "()".to_string(),
        TypeRef::Json => "serde_json::Value".to_string(),
        TypeRef::Duration => "std::time::Duration".to_string(),
    }
}

fn build_legacy_newtype_type(
    ty: &TypeRef,
    outer_optional: bool,
    wrapper_path: &str,
    ctx: &CoreTypeContext<'_>,
) -> String {
    if outer_optional {
        return format!("Option<{}>", build_legacy_newtype_type(ty, false, wrapper_path, ctx));
    }
    match ty {
        TypeRef::Optional(inner) => format!("Option<{}>", build_legacy_newtype_type(inner, false, wrapper_path, ctx)),
        TypeRef::Vec(inner) => format!("Vec<{}>", build_legacy_newtype_type(inner, false, wrapper_path, ctx)),
        _ => wrapper_path.to_string(),
    }
}

fn strip_container(
    paths: &[(String, Vec<NewtypeContainer>)],
    container: NewtypeContainer,
) -> Option<NewtypeContainerPaths> {
    if paths.is_empty() {
        return Some(Vec::new());
    }
    let mut stripped = Vec::with_capacity(paths.len());
    for (path, containers) in paths {
        let (first, rest) = containers.split_first()?;
        if *first != container {
            return None;
        }
        stripped.push((path.clone(), rest.to_vec()));
    }
    Some(stripped)
}

fn split_map_container_paths(
    paths: &[(String, Vec<NewtypeContainer>)],
) -> Option<(NewtypeContainerPaths, NewtypeContainerPaths)> {
    if paths.is_empty() {
        return Some((Vec::new(), Vec::new()));
    }
    let mut key_paths = Vec::new();
    let mut value_paths = Vec::new();
    for (path, containers) in paths {
        let (first, rest) = containers.split_first()?;
        let stripped = (path.clone(), rest.to_vec());
        match first {
            NewtypeContainer::MapKey => key_paths.push(stripped),
            NewtypeContainer::MapValue => value_paths.push(stripped),
            _ => return None,
        }
    }
    Some((key_paths, value_paths))
}

fn build_explicit_newtype_type(
    ty: &TypeRef,
    outer_optional: bool,
    paths: &[(String, Vec<NewtypeContainer>)],
    ctx: &CoreTypeContext<'_>,
) -> Option<String> {
    if paths.iter().any(|(_, containers)| containers.is_empty()) {
        return if paths.len() == 1 {
            Some(ctx.remap_path(&paths[0].0))
        } else {
            None
        };
    }
    if outer_optional {
        let child = strip_container(paths, NewtypeContainer::Optional)?;
        let inner = build_explicit_newtype_type(ty, false, &child, ctx)?;
        return Some(format!("Option<{inner}>"));
    }
    match ty {
        TypeRef::Optional(inner) => {
            let child = strip_container(paths, NewtypeContainer::Optional)?;
            let built = build_explicit_newtype_type(inner, false, &child, ctx)?;
            Some(format!("Option<{built}>"))
        }
        TypeRef::Vec(inner) => {
            let child = strip_container(paths, NewtypeContainer::Vec)?;
            let built = build_explicit_newtype_type(inner, false, &child, ctx)?;
            Some(format!("Vec<{built}>"))
        }
        TypeRef::Map(key, value) => {
            let (key_paths, value_paths) = split_map_container_paths(paths)?;
            let key_ty = build_explicit_newtype_type(key, false, &key_paths, ctx)?;
            let value_ty = build_explicit_newtype_type(value, false, &value_paths, ctx)?;
            Some(format!("std::collections::HashMap<{key_ty}, {value_ty}>"))
        }
        _ if paths.is_empty() => Some(core_type_ref(ty, ctx)),
        _ => None,
    }
}

struct TypeCarryInfo {
    is_clone: bool,
    is_opaque: bool,
    is_trait: bool,
    binding_excluded: bool,
    has_lifetime_params: bool,
    has_default: bool,
    has_cfg: bool,
}

struct EnumCarryInfo {
    is_clone: bool,
    binding_excluded: bool,
    has_default: bool,
    has_cfg: bool,
}

/// Mark every field eligible to carry its core value through private binding storage.
///
/// Runs after extraction/sanitization when the whole surface is available, so named field types
/// can be checked for `Clone`, opacity, visibility, and default requirements. Only explicit
/// `alef(skip)` / `doc(hidden)` fields are considered.
pub fn mark_carried_core_eligibility(api: &mut ApiSurface) {
    let types: HashMap<String, TypeCarryInfo> = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait)
        .map(|typ| {
            (
                typ.name.clone(),
                TypeCarryInfo {
                    is_clone: typ.is_clone,
                    is_opaque: typ.is_opaque,
                    is_trait: typ.is_trait,
                    binding_excluded: typ.binding_excluded,
                    has_lifetime_params: typ.has_lifetime_params,
                    has_default: typ.has_default,
                    has_cfg: typ.cfg.is_some(),
                },
            )
        })
        .collect();
    let enums: HashMap<String, EnumCarryInfo> = api
        .enums
        .iter()
        .map(|enum_def| {
            (
                enum_def.name.clone(),
                EnumCarryInfo {
                    is_clone: enum_def.is_clone,
                    binding_excluded: enum_def.binding_excluded,
                    has_default: enum_def.has_default,
                    has_cfg: enum_def.cfg.is_some(),
                },
            )
        })
        .collect();

    for typ in &mut api.types {
        let owner_has_default = typ.has_default;
        for field in &mut typ.fields {
            field.carried_core_eligible = Some(field_carry_is_safe(field, owner_has_default, &types, &enums));
        }
    }
}

fn field_carry_is_safe(
    field: &FieldDef,
    owner_has_default: bool,
    types: &HashMap<String, TypeCarryInfo>,
    enums: &HashMap<String, EnumCarryInfo>,
) -> bool {
    if !field.binding_excluded
        || field.sanitized
        || field.cfg.is_some()
        || !matches!(
            field.binding_exclusion_reason.as_deref(),
            Some("alef(skip)" | "doc(hidden)")
        )
        || field.core_wrapper != CoreWrapper::None
        || field.vec_inner_core_wrapper != CoreWrapper::None
        || field.is_boxed
    {
        return false;
    }
    if let Some(wrapper) = field.newtype_wrapper.as_deref() {
        let Ok(decoded) = NewtypeWrapper::decode(wrapper) else {
            return false;
        };
        let NewtypeWrapper::Explicit(paths) = decoded else {
            // A legacy tuple newtype does not record `Clone`, so it cannot be proven safe.
            return false;
        };
        if paths.is_empty() {
            return false;
        }
        let all_clone_explicit_string = paths.iter().all(|metadata| {
            matches!(
                &metadata.conversion,
                NewtypeConversion::TransparentString {
                    wrapper_is_clone: Some(true),
                    ..
                }
            ) && metadata
                .containers
                .iter()
                .all(|container| matches!(container, NewtypeContainer::Optional | NewtypeContainer::Vec))
        });
        if !all_clone_explicit_string {
            return false;
        }
        let wrapper_paths: Vec<(String, Vec<NewtypeContainer>)> = paths
            .into_iter()
            .map(|metadata| (metadata.rust_path, metadata.containers))
            .collect();
        let ctx = CoreTypeContext {
            core_import: "",
            type_paths: None,
            source_crate_remaps: &[],
            direct_type_path: None,
        };
        return build_explicit_newtype_type(&field.ty, field.optional, &wrapper_paths, &ctx).is_some();
    }
    field.core_field_wrapper_modeled && type_ref_carry_is_safe(&field.ty, !owner_has_default, types, enums)
}

fn type_ref_carry_is_safe(
    ty: &TypeRef,
    require_named_default: bool,
    types: &HashMap<String, TypeCarryInfo>,
    enums: &HashMap<String, EnumCarryInfo>,
) -> bool {
    match ty {
        TypeRef::Primitive(_)
        | TypeRef::String
        | TypeRef::Char
        | TypeRef::Bytes
        | TypeRef::Path
        | TypeRef::Unit
        | TypeRef::Json
        | TypeRef::Duration => true,
        // Option and Vec are Clone and Default for every element type; element type still needs
        // Clone for the binding struct's Clone derive, but Default is unconditional at this layer.
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => type_ref_carry_is_safe(inner, false, types, enums),
        TypeRef::Map(_, _) => false,
        TypeRef::Named(name) => {
            if let Some(enum_def) = enums.get(name) {
                return enum_def.is_clone
                    && !enum_def.binding_excluded
                    && !enum_def.has_cfg
                    && (!require_named_default || enum_def.has_default);
            }
            let Some(info) = types.get(name) else {
                return false;
            };
            info.is_clone
                && !info.is_opaque
                && !info.is_trait
                && !info.binding_excluded
                && !info.has_lifetime_params
                && !info.has_cfg
                && (!require_named_default || info.has_default)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::conversions::{
        ConversionConfig, gen_from_binding_ref_to_core_cfg, gen_from_binding_to_core_cfg, gen_from_core_to_binding_cfg,
    };
    use crate::core::ir::NewtypeWrapperMetadata;
    use ahash::AHashSet;

    fn skipped_field(name: &str, ty: TypeRef, modeled: bool) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            binding_excluded: true,
            binding_exclusion_reason: Some("alef(skip)".to_string()),
            core_field_wrapper_modeled: modeled,
            ..FieldDef::default()
        }
    }

    #[test]
    fn eligibility_carries_supported_fields_and_rejects_unsafe_shapes() {
        let mut parent = TypeDef {
            name: "Parent".to_string(),
            rust_path: "sample_core::Parent".to_string(),
            is_clone: true,
            has_default: false,
            fields: vec![
                skipped_field("good", TypeRef::String, true),
                skipped_field("good_named", TypeRef::Named("Cloneable".into()), true),
                skipped_field(
                    "unmodeled",
                    TypeRef::Primitive(crate::core::ir::PrimitiveType::U64),
                    false,
                ),
                skipped_field("nonclone", TypeRef::Named("NotClone".into()), true),
                skipped_field("opaque", TypeRef::Named("Opaque".into()), true),
                {
                    let mut field = skipped_field("arc_wrapped", TypeRef::String, true);
                    field.core_wrapper = CoreWrapper::Arc;
                    field
                },
                {
                    let mut field = skipped_field("gated", TypeRef::String, true);
                    field.cfg = Some("feature = \"extra\"".to_string());
                    field
                },
                skipped_field(
                    "mapped",
                    TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                    true,
                ),
            ],
            ..TypeDef::default()
        };
        let cloneable = TypeDef {
            name: "Cloneable".to_string(),
            is_clone: true,
            has_default: true,
            ..TypeDef::default()
        };
        let not_clone = TypeDef {
            name: "NotClone".to_string(),
            is_clone: false,
            has_default: true,
            ..TypeDef::default()
        };
        let opaque = TypeDef {
            name: "Opaque".to_string(),
            is_clone: true,
            is_opaque: true,
            has_default: true,
            ..TypeDef::default()
        };
        let mut api = ApiSurface {
            types: vec![parent.clone(), cloneable, not_clone, opaque],
            ..ApiSurface::default()
        };
        mark_carried_core_eligibility(&mut api);
        parent = api.types[0].clone();

        let carried: Vec<&str> = carried_skipped_fields(&parent)
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(carried, vec!["good", "good_named"]);

        let from_core =
            gen_from_core_to_binding_cfg(&parent, "sample_core", &AHashSet::new(), &ConversionConfig::default());
        assert!(
            from_core.contains("__alef_carried_good: Some(val.good.clone())"),
            "{from_core}"
        );
        assert!(
            from_core.contains("__alef_carried_good_named: Some(val.good_named.clone())"),
            "{from_core}"
        );
        for unsupported in ["unmodeled", "nonclone", "opaque", "arc_wrapped", "gated", "mapped"] {
            assert!(
                !from_core.contains(&format!("__alef_carried_{unsupported}")),
                "unsupported skipped field `{unsupported}` must not get private storage:\n{from_core}"
            );
        }
        syn::parse_file(&from_core).expect("core-to-binding conversion must be valid Rust");

        let to_core = gen_from_binding_to_core_cfg(&parent, "sample_core", &ConversionConfig::default());
        assert!(
            to_core.contains(
                "if let Some(__alef_carried_value) = val.__alef_carried_good { __result.good = __alef_carried_value; }"
            ),
            "{to_core}"
        );
        for unsupported in ["unmodeled", "nonclone", "opaque", "arc_wrapped", "gated", "mapped"] {
            assert!(
                !to_core.contains(&format!("__alef_carried_{unsupported}")),
                "unsupported skipped field `{unsupported}` must keep Default::default() fallback:\n{to_core}"
            );
            assert!(
                to_core.contains(&format!("{unsupported}: Default::default()")),
                "unsupported skipped field `{unsupported}` must still initialize the core field:\n{to_core}"
            );
        }
        syn::parse_file(&to_core).expect("binding-to-core conversion must be valid Rust");

        let parent_with_default = TypeDef {
            has_default: true,
            ..parent.clone()
        };
        let by_ref =
            gen_from_binding_ref_to_core_cfg(&parent_with_default, "sample_core", &ConversionConfig::default())
                .expect("by-ref conversion is expressible for this shape");
        assert!(
            by_ref.contains(
                "if let Some(__alef_carried_value) = val.__alef_carried_good.clone() { __result.good = __alef_carried_value; }"
            ),
            "borrowed conversion must clone the carried core value:\n{by_ref}"
        );
    }

    #[test]
    fn hand_built_ir_fallback_carries_simple_fields_and_rejects_internal_wrappers() {
        let simple = FieldDef {
            name: "simple".to_string(),
            ty: TypeRef::String,
            binding_excluded: true,
            binding_exclusion_reason: Some("alef(skip)".to_string()),
            ..FieldDef::default()
        };
        assert!(is_carried_skipped_field(&simple));

        let mut mutex = simple.clone();
        mutex.ty = TypeRef::Named("Mutex".to_string());
        assert!(!is_carried_skipped_field(&mutex));

        let mut arc = simple.clone();
        arc.core_wrapper = CoreWrapper::Arc;
        assert!(!is_carried_skipped_field(&arc));

        let mut boxed = simple.clone();
        boxed.is_boxed = true;
        assert!(!is_carried_skipped_field(&boxed));
    }

    #[test]
    fn explicit_newtype_wrapper_core_type_is_reconstructed_from_metadata() {
        let field = FieldDef {
            name: "credential".to_string(),
            ty: TypeRef::String,
            newtype_wrapper: Some(NewtypeWrapper::encode_explicit(&[
                NewtypeWrapperMetadata::transparent_string(
                    "sample_core::Credential",
                    "from_secret",
                    "expose_secret",
                    Vec::new(),
                ),
            ])),
            ..FieldDef::default()
        };
        assert_eq!(
            carried_core_type(&field, "sample_core", None, &[]),
            "sample_core::Credential"
        );

        let optional = FieldDef {
            optional: true,
            newtype_wrapper: Some(NewtypeWrapper::encode_explicit(&[
                NewtypeWrapperMetadata::transparent_string(
                    "sample_core::Credential",
                    "from_secret",
                    "expose_secret",
                    vec![NewtypeContainer::Optional],
                ),
            ])),
            ..field
        };
        assert_eq!(
            carried_core_type(&optional, "sample_core", None, &[]),
            "Option<sample_core::Credential>"
        );
    }
}
