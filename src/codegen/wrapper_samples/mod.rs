//! Sample JSON values of the IR's wire types, for the generated binding-wrapper tests
//! (`[crates.<lang>] wrapper_tests`).
//!
//! A suite decodes each sample with the binding's own codec (or passes it through the native
//! library), encodes it again and compares, so a wrapper that loses or renames a field fails.
//! Every value is non-default, so a dropped field cannot be refilled by a default.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value, json};

use crate::codegen::naming::{serde_wire_name, wire_variant_value};
use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeDef, TypeRef};

#[cfg(test)]
mod tests;

/// Beyond this depth optional values are left out and containers stay empty, which ends recursion.
const MAX_DEPTH: usize = 4;

/// One wire value of one type.
pub(crate) struct Sample {
    /// The IR name of the type.
    pub type_name: String,
    /// `Type`, or `Type.Variant` for an enum.
    pub label: String,
    pub json: String,
}

pub(crate) struct Samples {
    pub cases: Vec<Sample>,
    /// Types no case covers, each with the reason.
    pub not_covered: BTreeMap<String, String>,
}

/// The cases of every serializable value type of `api`.
///
/// `skips` maps a type name to the reason it is not checked; a name that is no type of `api` is a
/// typo or a leftover and fails, naming `table`.
pub(crate) fn samples(api: &ApiSurface, skips: &BTreeMap<String, String>, table: &str) -> anyhow::Result<Samples> {
    for name in skips.keys() {
        anyhow::ensure!(
            api.types.iter().any(|t| &t.name == name) || api.enums.iter().any(|e| &e.name == name),
            "[{table}] names `{name}`, which is no type of the API"
        );
    }
    let mut out = Samples {
        cases: Vec::new(),
        not_covered: skips.clone(),
    };
    let types = api
        .types
        .iter()
        .filter(|t| !t.is_opaque && !t.is_trait && !t.binding_excluded);
    for typ in types.filter(|t| !skips.contains_key(&t.name)) {
        match struct_value(api, typ, 0) {
            Ok(value) => out.cases.push(case(&typ.name, typ.name.clone(), &value)),
            Err(reason) => {
                out.not_covered.insert(typ.name.clone(), reason);
            }
        }
    }
    for en in api
        .enums
        .iter()
        .filter(|e| !e.binding_excluded && !skips.contains_key(&e.name))
    {
        let values: Result<Vec<_>, String> = en
            .variants
            .iter()
            .filter(|variant| !variant.binding_excluded)
            .map(|variant| Ok((variant, variant_value(api, en, variant, 0)?)))
            .collect();
        match values {
            Ok(values) => out.cases.extend(
                values
                    .into_iter()
                    .map(|(variant, value)| case(&en.name, format!("{}.{}", en.name, variant.name), &value)),
            ),
            Err(reason) => {
                out.not_covered.insert(en.name.clone(), reason);
            }
        }
    }
    Ok(out)
}

/// `name`, or `name` with the first number that no earlier test took: `Shape.Line` and `ShapeLine`
/// read the same as an identifier.
pub(crate) fn unique_name(name: String, used: &mut HashSet<String>) -> String {
    let mut candidate = name.clone();
    let mut number = 1;
    while !used.insert(candidate.clone()) {
        number += 1;
        candidate = format!("{name}{number}");
    }
    candidate
}

fn case(type_name: &str, label: String, value: &Value) -> Sample {
    Sample {
        type_name: type_name.to_string(),
        label,
        json: value.to_string(),
    }
}

fn struct_value(api: &ApiSurface, typ: &TypeDef, depth: usize) -> Result<Value, String> {
    if !typ.has_serde {
        return Err("it has no serde derives".into());
    }
    if typ.serde_container_conversion != Default::default() {
        return Err("serde converts it through another type".into());
    }
    if typ.has_stripped_cfg_fields {
        return Err("a feature gate removes fields from it".into());
    }
    if typ.fields.first().is_some_and(|field| field.name == "_0") {
        return Err("tuple structs have no sample".into());
    }
    fields_value(api, &typ.fields, typ.serde_rename_all.as_deref(), depth).map(Value::Object)
}

fn fields_value(
    api: &ApiSurface,
    fields: &[FieldDef],
    rename_all: Option<&str>,
    depth: usize,
) -> Result<Map<String, Value>, String> {
    let mut object = Map::new();
    for field in fields.iter().filter(|field| !field.serde_skip) {
        let unsupported = [
            (field.serde_flatten, "is flattened"),
            (field.serde_with.is_some(), "uses `serde(with)`"),
            (field.binding_excluded, "is excluded from the binding"),
            (field.sanitized, "has a type the binding replaces"),
            (field.cfg.is_some(), "is feature gated"),
        ];
        if let Some((_, why)) = unsupported.iter().find(|(applies, _)| *applies) {
            return Err(format!("field `{}` {why}", field.name));
        }
        let optional = field.optional || matches!(field.ty, TypeRef::Optional(_));
        if optional && depth >= MAX_DEPTH {
            continue;
        }
        let ty = match &field.ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            ty => ty,
        };
        let value = value(api, ty, &field.name, depth).map_err(|why| format!("field `{}`: {why}", field.name))?;
        object.insert(
            serde_wire_name(&field.name, field.serde_rename.as_deref(), rename_all),
            value,
        );
    }
    Ok(object)
}

fn value(api: &ApiSurface, ty: &TypeRef, name: &str, depth: usize) -> Result<Value, String> {
    let deep = depth >= MAX_DEPTH;
    Ok(match ty {
        TypeRef::Primitive(PrimitiveType::Bool) => json!(true),
        TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => json!(0.5),
        TypeRef::Primitive(_) => json!(7),
        TypeRef::String => json!(format!("alef-{name}")),
        TypeRef::Char => json!("a"),
        TypeRef::Bytes => json!([1, 2, 3]),
        TypeRef::Path => json!("alef/path"),
        TypeRef::Json => json!({"alef": 1}),
        TypeRef::Optional(inner) if !deep => value(api, inner, name, depth + 1)?,
        TypeRef::Optional(_) => Value::Null,
        TypeRef::Vec(_) if deep => json!([]),
        TypeRef::Vec(inner) => json!([value(api, inner, name, depth + 1)?]),
        TypeRef::Map(key, _) if !matches!(**key, TypeRef::String) => return Err("a map without string keys".into()),
        TypeRef::Map(..) if deep => json!({}),
        TypeRef::Map(_, element) => json!({"alef-key": value(api, element, name, depth + 1)?}),
        TypeRef::Named(named) => named_value(api, named, depth + 1)?,
        TypeRef::Duration => return Err("the wire form of a duration differs between bindings".into()),
        TypeRef::Unit => return Err("a unit value".into()),
    })
}

fn named_value(api: &ApiSurface, name: &str, depth: usize) -> Result<Value, String> {
    // Only a non-optional cycle gets this deep.
    if depth > MAX_DEPTH * 2 {
        return Err(format!("`{name}` recurses"));
    }
    if let Some(typ) = api.types.iter().find(|t| t.name == name) {
        if typ.is_opaque || typ.is_trait {
            return Err(format!("`{name}` is an opaque handle or a trait"));
        }
        return struct_value(api, typ, depth);
    }
    let en = api
        .enums
        .iter()
        .find(|e| e.name == name)
        .ok_or_else(|| format!("`{name}` is not in the API"))?;
    let variant = en
        .variants
        .iter()
        .find(|variant| !variant.binding_excluded)
        .ok_or_else(|| format!("`{name}` has no variant"))?;
    variant_value(api, en, variant, depth)
}

fn variant_value(api: &ApiSurface, en: &EnumDef, variant: &EnumVariant, depth: usize) -> Result<Value, String> {
    if !en.has_serde {
        return Err("it has no serde derives".into());
    }
    if variant.cfg.is_some() {
        return Err(format!("variant `{}` is feature gated", variant.name));
    }
    let repr = serde_enum_repr(en);
    if repr == SerdeEnumRepr::Untagged || variant.serde_untagged {
        return Err("untagged enums have no sample".into());
    }
    let wire = wire_variant_value(
        &variant.name,
        variant.serde_rename.as_deref(),
        en.serde_rename_all.as_deref(),
    );
    let tuple = variant.fields.first().is_some_and(|field| field.name == "_0");
    let payload = match variant.fields.as_slice() {
        [] => None,
        [field] if tuple => Some(value(api, &field.ty, "_0", depth)?),
        fields if tuple => Some(Value::Array(
            fields
                .iter()
                .map(|field| value(api, &field.ty, &field.name, depth))
                .collect::<Result<_, _>>()?,
        )),
        fields => Some(Value::Object(fields_value(
            api,
            fields,
            en.rename_all_fields.as_deref(),
            depth,
        )?)),
    };
    Ok(match (repr, payload) {
        (SerdeEnumRepr::External, None) => json!(wire),
        (SerdeEnumRepr::External, Some(payload)) => Value::Object(Map::from_iter([(wire, payload)])),
        (SerdeEnumRepr::Internal { tag }, payload) => {
            let mut object = match payload {
                None => Map::new(),
                Some(Value::Object(object)) => object,
                Some(_) => return Err(format!("variant `{}` has no object payload", variant.name)),
            };
            object.insert(tag, json!(wire));
            Value::Object(object)
        }
        (SerdeEnumRepr::Adjacent { tag, content }, payload) => {
            let mut object = Map::from_iter([(tag, json!(wire))]);
            if let Some(payload) = payload {
                object.insert(content, payload);
            }
            Value::Object(object)
        }
        (SerdeEnumRepr::Untagged, _) => return Err("untagged enums have no sample".into()),
    })
}
