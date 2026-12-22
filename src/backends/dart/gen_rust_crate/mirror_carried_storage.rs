//! Lossless storage for the structs a carried field names.
//!
//! A mirror struct keeps a duration in milliseconds, a path as a lossy string and one `Option`
//! layer. A carried value of such a struct is stored as the mirror struct plus the exact value of
//! each field the mirror would narrow, in the shapes carried fields already use. A map with such
//! values is stored as a list of pairs, and an enum with such a payload as a storage enum.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::mirror_carried::{core_shape, decode, encode, stored_type};
use crate::codegen::skipped_fields::{carried_skipped_fields, is_carried_skipped_field};
use crate::core::ir::{ApiSurface, CoreWrapper, EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};

const STORAGE_PREFIX: &str = "AlefCarried";

/// The structs and enums that need a storage type.
pub(super) struct LosslessStorage<'a> {
    source_crate_name: &'a str,
    types: Vec<&'a TypeDef>,
    enums: Vec<&'a EnumDef>,
    /// Storage type name of each struct in `types` and enum in `enums`.
    names: BTreeMap<&'a str, String>,
}

impl<'a> LosslessStorage<'a> {
    pub(super) fn new(api: &'a ApiSurface, exclude_types: &HashSet<String>, source_crate_name: &'a str) -> Self {
        let mirrored: Vec<&TypeDef> = api
            .types
            .iter()
            .filter(|ty| !exclude_types.contains(&ty.name) && !ty.is_trait && !ty.binding_excluded)
            .collect();
        let enums: Vec<&EnumDef> = api
            .enums
            .iter()
            .filter(|def| !exclude_types.contains(&def.name) && is_storable_enum(def))
            .collect();
        let lossy = lossy_names(&mirrored, &enums);

        let mut pending: Vec<&TypeRef> = mirrored
            .iter()
            .flat_map(|ty| carried_skipped_fields(ty))
            .map(|field| &field.ty)
            .collect();
        let mut reached = BTreeSet::new();
        let mut types = Vec::new();
        let mut stored_enums = Vec::new();
        while let Some(type_ref) = pending.pop() {
            if let TypeRef::Map(key, value) = leaf(type_ref) {
                pending.extend([key.as_ref(), value.as_ref()]);
                continue;
            }
            let TypeRef::Named(name) = leaf(type_ref) else {
                continue;
            };
            if !lossy.contains(name.as_str()) || !reached.insert(name.as_str()) {
                continue;
            }
            if let Some(ty) = mirrored.iter().find(|ty| ty.name == *name) {
                pending.extend(lossy_fields(ty, &lossy).map(|field| &field.ty));
                types.push(*ty);
            } else if let Some(def) = enums.iter().find(|def| def.name == *name) {
                pending.extend(variant_fields(def).map(|field| &field.ty));
                stored_enums.push(*def);
            }
        }
        types.sort_by(|a, b| a.name.cmp(&b.name));
        stored_enums.sort_by(|a, b| a.name.cmp(&b.name));
        let names = storage_names(
            api,
            types
                .iter()
                .map(|ty| ty.name.as_str())
                .chain(stored_enums.iter().map(|def| def.name.as_str())),
        );
        Self {
            source_crate_name,
            types,
            enums: stored_enums,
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
            TypeRef::Map(key, value) => {
                TypeRef::Map(Box::new(self.storage_ref(key)), Box::new(self.storage_ref(value)))
            }
            TypeRef::Named(name) => TypeRef::Named(self.names.get(name.as_str()).unwrap_or(name).clone()),
            other => other.clone(),
        }
    }

    fn core_path(&self, rust_path: &str, name: &str) -> String {
        if rust_path.is_empty() {
            format!("{}::{name}", self.source_crate_name)
        } else {
            rust_path.replace('-', "_")
        }
    }

    /// Whether a storage type holds a path, which needs the path codec.
    pub(super) fn carries_path(&self) -> bool {
        let lossy = lossy_names(&self.types, &self.enums);
        self.types
            .iter()
            .flat_map(|ty| lossy_fields(ty, &lossy))
            .chain(self.enums.iter().flat_map(|def| variant_fields(def)))
            .any(|field| has_path(&field.ty))
    }

    /// Append the storage types. `emitted` is the source so far: a storage struct converts back
    /// to the core struct only where its mirror struct does.
    pub(super) fn emit(&self, emitted: &mut String) {
        let lossy = lossy_names(&self.types, &self.enums);
        for ty in &self.types {
            let name = &ty.name;
            let storage = &self.names[name.as_str()];
            let core_ty = self.core_path(&ty.rust_path, name);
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
            let restores_core = self.restores_core(name, emitted, &mut HashSet::new());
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
        for def in &self.enums {
            let restores_core = self.restores_core(&def.name, emitted, &mut HashSet::new());
            self.emit_enum(def, restores_core, emitted);
        }
    }

    /// Whether the storage type of `name` can convert back to the core type: the mirror types its
    /// conversion calls `.into()` on must convert back themselves, which an output-only API does
    /// not emit. `emitted` is the source so far.
    fn restores_core<'n>(&'n self, name: &'n str, emitted: &str, visiting: &mut HashSet<&'n str>) -> bool {
        if !visiting.insert(name) {
            return true;
        }
        let converts = |reached: &str, visiting: &mut HashSet<&'n str>| match self.names.get_key_value(reached) {
            Some((stored, _)) => self.restores_core(stored, emitted, visiting),
            None => emitted.contains(&format!("impl From<{reached}> for ")),
        };
        if let Some(def) = self.enums.iter().find(|def| def.name == name) {
            return variant_fields(def)
                .flat_map(|field| named_leaves(&core_shape(field)))
                .all(|reached| converts(&reached, visiting));
        }
        let lossy = lossy_names(&self.types, &self.enums);
        self.types.iter().find(|ty| ty.name == name).is_some_and(|ty| {
            emitted.contains(&format!("impl From<{name}> for "))
                && lossy_fields(ty, &lossy)
                    .flat_map(|field| named_leaves(&core_shape(field)))
                    .all(|reached| converts(&reached, visiting))
        })
    }

    fn emit_enum(&self, def: &EnumDef, restores_core: bool, emitted: &mut String) {
        let storage = &self.names[def.name.as_str()];
        let core_ty = self.core_path(&def.rust_path, &def.name);
        let mut declarations = String::new();
        let mut reads = String::new();
        let mut writes = String::new();
        for variant in &def.variants {
            let name = &variant.name;
            let shapes: Vec<TypeRef> = variant
                .fields
                .iter()
                .map(|field| self.storage_ref(&core_shape(field)))
                .collect();
            let bindings: Vec<String> = variant.fields.iter().map(|field| field.name.clone()).collect();
            let types: Vec<String> = shapes.iter().map(stored_type).collect();
            let encoded: Vec<String> = bindings
                .iter()
                .zip(&shapes)
                .map(|(binding, shape)| encode(binding, shape, None).unwrap_or_else(|| binding.clone()))
                .collect();
            let decoded: Vec<String> = bindings
                .iter()
                .zip(&shapes)
                .map(|(binding, shape)| decode(binding, shape, None).unwrap_or_else(|| binding.clone()))
                .collect();
            let pattern = variant_body(variant, &bindings);
            declarations.push_str(&format!("    {name}{},\n", variant_body(variant, &types)));
            reads.push_str(&format!(
                "            {core_ty}::{name}{pattern} => Self::{name}{},\n",
                variant_body(variant, &encoded)
            ));
            writes.push_str(&format!(
                "            {storage}::{name}{pattern} => Self::{name}{},\n",
                variant_body(variant, &decoded)
            ));
        }
        emitted.push_str(&format!(
            "\npub enum {storage} {{\n{declarations}}}\n\n\
             impl From<{core_ty}> for {storage} {{\n    fn from(v: {core_ty}) -> Self {{\n        \
             match v {{\n{reads}        }}\n    }}\n}}\n"
        ));
        if restores_core {
            emitted.push_str(&format!(
                "\nimpl From<{storage}> for {core_ty} {{\n    fn from(v: {storage}) -> Self {{\n        \
                 match v {{\n{writes}        }}\n    }}\n}}\n"
            ));
        }
    }
}

/// The body of a variant (declaration, pattern or constructor) over one item per field.
fn variant_body(variant: &EnumVariant, items: &[String]) -> String {
    if variant.fields.is_empty() {
        return String::new();
    }
    if variant.is_tuple {
        return format!("({})", items.join(", "));
    }
    let named: Vec<String> = variant
        .fields
        .iter()
        .zip(items)
        .map(|(field, item)| {
            if *item == field.name {
                item.clone()
            } else {
                format!("{}: {item}", field.name)
            }
        })
        .collect();
    format!(" {{ {} }}", named.join(", "))
}

fn variant_fields(def: &EnumDef) -> impl Iterator<Item = &FieldDef> {
    def.variants.iter().flat_map(|variant| &variant.fields)
}

fn is_plain_field(field: &FieldDef) -> bool {
    !field.binding_excluded
        && !field.sanitized
        && field.cfg.is_none()
        && field.core_wrapper == CoreWrapper::None
        && field.vec_inner_core_wrapper == CoreWrapper::None
        && !field.is_boxed
        && field.newtype_wrapper.is_none()
}

/// Whether every variant of `def` can be rebuilt from its fields. An enum with variants the
/// binding omits has no total `match`, so it keeps the mirror enum.
fn is_storable_enum(def: &EnumDef) -> bool {
    !def.binding_excluded
        && def.cfg.is_none()
        && !def.admits_variants_beyond_generated_arms()
        && def.variants.iter().all(|variant| {
            !variant.binding_excluded
                && variant.cfg.is_none()
                && !(variant.originally_had_data_fields && variant.fields.is_empty())
                && variant.fields.iter().all(is_plain_field)
        })
}

/// `AlefCarried{Name}`, numbered past any source or earlier storage name that already holds it.
fn storage_names<'a>(api: &ApiSurface, stored: impl Iterator<Item = &'a str>) -> BTreeMap<&'a str, String> {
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
    for stored_name in stored {
        let base = format!("{STORAGE_PREFIX}{stored_name}");
        let mut name = base.clone();
        let mut suffix = 1;
        while !taken.insert(name.clone()) {
            suffix += 1;
            name = format!("{base}{suffix}");
        }
        names.insert(stored_name, name);
    }
    names
}

pub(super) fn has_path(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Path => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => has_path(inner),
        TypeRef::Map(key, value) => has_path(key) || has_path(value),
        _ => false,
    }
}

/// The `Named` types a shape reaches through `Option`, `Vec` and map layers.
fn named_leaves(ty: &TypeRef) -> Vec<String> {
    match ty {
        TypeRef::Named(name) => vec![name.clone()],
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => named_leaves(inner),
        TypeRef::Map(key, value) => named_leaves(key).into_iter().chain(named_leaves(value)).collect(),
        _ => Vec::new(),
    }
}

/// The type inside every `Option` and `Vec` layer.
fn leaf(ty: &TypeRef) -> &TypeRef {
    match ty {
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => leaf(inner),
        other => other,
    }
}

/// Names of the structs and enums whose mirror narrows a value, directly or through another one.
fn lossy_names<'a>(mirrored: &[&'a TypeDef], enums: &[&'a EnumDef]) -> HashSet<&'a str> {
    let mut lossy = HashSet::new();
    loop {
        let before = lossy.len();
        for ty in mirrored {
            let assignable = !ty.is_opaque && !ty.has_private_fields && !ty.has_lifetime_params && ty.cfg.is_none();
            if assignable && lossy_fields(ty, &lossy).next().is_some() {
                lossy.insert(ty.name.as_str());
            }
        }
        for def in enums {
            if variant_fields(def).any(|field| narrows(&core_shape(field), &lossy)) {
                lossy.insert(def.name.as_str());
            }
        }
        if lossy.len() == before {
            return lossy;
        }
    }
}

fn narrows(ty: &TypeRef, lossy: &HashSet<&str>) -> bool {
    match ty {
        TypeRef::Duration | TypeRef::Path => true,
        TypeRef::Optional(inner) => matches!(**inner, TypeRef::Optional(_)) || narrows(inner, lossy),
        TypeRef::Vec(inner) => narrows(inner, lossy),
        TypeRef::Map(key, value) => narrows(key, lossy) || narrows(value, lossy),
        TypeRef::Named(name) => lossy.contains(name.as_str()),
        _ => false,
    }
}

/// The plainly declared fields of `ty` that its mirror struct cannot hold exactly.
fn lossy_fields<'a>(ty: &'a TypeDef, lossy: &'a HashSet<&str>) -> impl Iterator<Item = &'a FieldDef> {
    ty.fields
        .iter()
        .filter(move |field| is_plain_field(field) && narrows(&core_shape(field), lossy))
}
