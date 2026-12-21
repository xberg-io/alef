//! Lossless storage for the structs a carried field names.
//!
//! A mirror struct keeps a duration in milliseconds, a path as a lossy string and one `Option`
//! layer. A carried value of such a struct is stored as the mirror struct plus the exact value of
//! each field the mirror would narrow, in the shapes carried fields already use.
//!
//! Enum payloads and map values are not covered: they keep the ordinary mirror conversion.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::mirror_carried::{core_shape, decode, encode, stored_type};
use crate::codegen::skipped_fields::{carried_skipped_fields, is_carried_skipped_field};
use crate::core::ir::{ApiSurface, CoreWrapper, FieldDef, TypeDef, TypeRef};

const STORAGE_PREFIX: &str = "AlefCarried";

/// The structs that need a storage struct.
pub(super) struct LosslessStorage<'a> {
    source_crate_name: &'a str,
    types: Vec<&'a TypeDef>,
    /// Storage struct name of each struct in `types`.
    names: BTreeMap<&'a str, String>,
}

impl<'a> LosslessStorage<'a> {
    pub(super) fn new(api: &'a ApiSurface, exclude_types: &HashSet<String>, source_crate_name: &'a str) -> Self {
        let mirrored: Vec<&TypeDef> = api
            .types
            .iter()
            .filter(|ty| !exclude_types.contains(&ty.name) && !ty.is_trait && !ty.binding_excluded)
            .collect();
        let lossy = lossy_structs(&mirrored);

        let mut pending: Vec<&TypeRef> = mirrored
            .iter()
            .flat_map(|ty| carried_skipped_fields(ty))
            .map(|field| &field.ty)
            .collect();
        let mut reached = BTreeSet::new();
        let mut types = Vec::new();
        while let Some(type_ref) = pending.pop() {
            let Some(name) = named_leaf(type_ref) else { continue };
            let Some(ty) = mirrored.iter().find(|ty| ty.name == name) else {
                continue;
            };
            if lossy.contains(name) && reached.insert(name) {
                pending.extend(lossy_fields(ty, &lossy).map(|field| &field.ty));
                types.push(*ty);
            }
        }
        types.sort_by(|a, b| a.name.cmp(&b.name));
        let names = storage_names(api, &types);
        Self {
            source_crate_name,
            types,
            names,
        }
    }

    /// `api` with every carried field naming its storage struct instead of the mirror struct.
    pub(super) fn redirect(&self, api: &ApiSurface) -> ApiSurface {
        let mut api = api.clone();
        for ty in &mut api.types {
            for field in &mut ty.fields {
                if is_carried_skipped_field(field) {
                    field.ty = self.storage_ref(&field.ty);
                }
            }
        }
        api
    }

    fn storage_ref(&self, ty: &TypeRef) -> TypeRef {
        match ty {
            TypeRef::Optional(inner) => TypeRef::Optional(Box::new(self.storage_ref(inner))),
            TypeRef::Vec(inner) => TypeRef::Vec(Box::new(self.storage_ref(inner))),
            TypeRef::Named(name) => TypeRef::Named(self.names.get(name.as_str()).unwrap_or(name).clone()),
            other => other.clone(),
        }
    }

    /// Whether a storage struct holds a path, which needs the path codec.
    pub(super) fn carries_path(&self) -> bool {
        let lossy = lossy_structs(&self.types);
        self.types
            .iter()
            .flat_map(|ty| lossy_fields(ty, &lossy))
            .any(|field| has_path(&field.ty))
    }

    /// Append the storage structs. `emitted` is the source so far: a storage struct converts back
    /// to the core struct only where its mirror struct does.
    pub(super) fn emit(&self, emitted: &mut String) {
        let lossy = lossy_structs(&self.types);
        for ty in &self.types {
            let name = &ty.name;
            let storage = &self.names[name.as_str()];
            let core_ty = if ty.rust_path.is_empty() {
                format!("{}::{name}", self.source_crate_name)
            } else {
                ty.rust_path.replace('-', "_")
            };
            let mut declarations = format!("    pub mirror: {name},\n");
            let mut reads = String::new();
            let mut writes = String::new();
            for field in lossy_fields(ty, &lossy) {
                let field_name = &field.name;
                let shape = self.storage_ref(&core_shape(field));
                let owned = format!("Clone::clone(&v.{field_name})");
                let encoded = encode(&owned, &shape, None).unwrap_or(owned);
                // `exact_r#type` is not an identifier; the prefixed name needs no escaping. ~keep
                let exact_name = field_name.strip_prefix("r#").unwrap_or(field_name);
                let exact = format!("v.exact_{exact_name}");
                let decoded = decode(&exact, &shape, None).unwrap_or(exact);
                declarations.push_str(&format!("    pub exact_{exact_name}: {},\n", stored_type(&shape)));
                reads.push_str(&format!("            exact_{exact_name}: {encoded},\n"));
                writes.push_str(&format!("        __result.{field_name} = {decoded};\n"));
            }
            let restores_core = emitted.contains(&format!("impl From<{name}> for "));
            emitted.push_str(&format!(
                "\npub struct {storage} {{\n{declarations}}}\n\n\
                 impl From<{core_ty}> for {storage} {{\n    fn from(v: {core_ty}) -> Self {{\n        \
                 Self {{\n{reads}            mirror: {name}::from(v),\n        }}\n    }}\n}}\n"
            ));
            if restores_core {
                emitted.push_str(&format!(
                    "\nimpl From<{storage}> for {core_ty} {{\n    fn from(v: {storage}) -> Self {{\n        \
                     let mut __result: {core_ty} = v.mirror.into();\n{writes}        __result\n    }}\n}}\n"
                ));
            }
        }
    }
}

/// `AlefCarried{Name}`, numbered past any source or earlier storage name that already holds it.
fn storage_names<'a>(api: &ApiSurface, types: &[&'a TypeDef]) -> BTreeMap<&'a str, String> {
    let mut taken: HashSet<String> = api
        .types
        .iter()
        .map(|ty| &ty.name)
        .chain(api.enums.iter().map(|en| &en.name))
        .chain(api.errors.iter().map(|error| &error.name))
        .chain(api.excluded_type_paths.keys())
        .cloned()
        .collect();
    let mut names = BTreeMap::new();
    for ty in types {
        let base = format!("{STORAGE_PREFIX}{}", ty.name);
        let mut name = base.clone();
        let mut suffix = 1;
        while !taken.insert(name.clone()) {
            suffix += 1;
            name = format!("{base}{suffix}");
        }
        names.insert(ty.name.as_str(), name);
    }
    names
}

pub(super) fn has_path(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Path => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => has_path(inner),
        _ => false,
    }
}

fn named_leaf(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => named_leaf(inner),
        _ => None,
    }
}

/// Names of the structs whose mirror narrows a value, directly or through another such struct.
fn lossy_structs<'a>(mirrored: &[&'a TypeDef]) -> HashSet<&'a str> {
    let mut lossy = HashSet::new();
    loop {
        let before = lossy.len();
        for ty in mirrored {
            let assignable = !ty.is_opaque && !ty.has_private_fields && !ty.has_lifetime_params && ty.cfg.is_none();
            if assignable && lossy_fields(ty, &lossy).next().is_some() {
                lossy.insert(ty.name.as_str());
            }
        }
        if lossy.len() == before {
            return lossy;
        }
    }
}

/// The plainly declared fields of `ty` that its mirror struct cannot hold exactly.
fn lossy_fields<'a>(ty: &'a TypeDef, lossy: &'a HashSet<&str>) -> impl Iterator<Item = &'a FieldDef> {
    fn narrows(ty: &TypeRef, lossy: &HashSet<&str>) -> bool {
        match ty {
            TypeRef::Duration | TypeRef::Path => true,
            TypeRef::Optional(inner) => matches!(**inner, TypeRef::Optional(_)) || narrows(inner, lossy),
            TypeRef::Vec(inner) => narrows(inner, lossy),
            TypeRef::Named(name) => lossy.contains(name.as_str()),
            _ => false,
        }
    }
    ty.fields.iter().filter(move |field| {
        !field.binding_excluded
            && !field.sanitized
            && field.cfg.is_none()
            && field.core_wrapper == CoreWrapper::None
            && field.vec_inner_core_wrapper == CoreWrapper::None
            && !field.is_boxed
            && field.newtype_wrapper.is_none()
            && narrows(&core_shape(field), lossy)
    })
}
