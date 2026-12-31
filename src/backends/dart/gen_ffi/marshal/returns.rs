//! Return values the C ABI hands back in another form than the Dart value: a list or map as JSON
//! text, a struct or enum as a handle read through its `_to_json` export and bytes through three
//! out-parameters.

use crate::codegen::naming::{public_field_name, wire_field_name, wire_variant_value};
use crate::codegen::shared::binding_fields;
use crate::core::config::Language;
use crate::core::ir::{EnumDef, FieldDef, PrimitiveType, TypeDef, TypeRef};

use crate::backends::dart::template_env::render;

use super::{Marshaller, Shape, dart_string, variant_identifier};

/// How a result reaches Dart. Each expression reads the call's outcome.
pub(in super::super) enum ReturnPlan {
    /// Scalars, strings and durations, which `type_map` reads.
    Plain,
    /// A JSON string the library owns.
    Text(String),
    Handle(String),
    Bytes(String),
}

impl<'a> Marshaller<'a> {
    pub(in super::super) fn plan_return(&mut self, function: &str, ty: &TypeRef) -> anyhow::Result<ReturnPlan> {
        self.return_shape(ty).map_err(|reason| {
            anyhow::anyhow!(
                "dart:ffi backend: the return value of function `{function}` cannot be read: {reason}; add \
                 `{function}` to `[crates.dart] exclude_functions`, or use the default `frb` style"
            )
        })
    }

    fn return_shape(&mut self, ty: &TypeRef) -> Shape<ReturnPlan> {
        let mut leaf = ty;
        while let TypeRef::Optional(inner) = leaf {
            leaf = inner;
        }
        let optional = matches!(ty, TypeRef::Optional(_));
        let absent = |test: &str, value: String| {
            if optional {
                format!("{test} ? null : {value}")
            } else {
                value
            }
        };
        Ok(match leaf {
            TypeRef::Vec(_) | TypeRef::Map(_, _) => {
                self.declare_text_readers();
                let value = self.read(leaf, "_alefDecode(_alefText(_result))", 0)?;
                ReturnPlan::Text(absent("_result == nullptr", value))
            }
            TypeRef::Named(name) => {
                self.declare_take(name)?;
                ReturnPlan::Handle(absent("_result == 0", format!("_alefTake{name}(_result)")))
            }
            TypeRef::Bytes => {
                let helper = render("ffi_take_bytes.jinja", crate::alef_context! { prefix => self.prefix });
                self.declarations.insert("_alefTakeBytes".to_string(), helper);
                let value = "_alefTakeBytes(_outPtr.value, _outLen.value, _outCap.value)".to_string();
                ReturnPlan::Bytes(absent("_outPtr.value == nullptr", value))
            }
            _ => ReturnPlan::Plain,
        })
    }

    fn declare_helper(&mut self, key: &str, template: &str) {
        let helper = render(template, crate::alef_context! {});
        self.declarations.insert(key.to_string(), helper);
    }

    fn declare_text_readers(&mut self) {
        self.declare_helper("_alefText", "ffi_read_text.jinja");
        self.declare_helper("_alefDecode", "ffi_read_json.jinja");
    }

    /// Declare the function reading a returned handle of `name`. The FFI crate exports `_to_json`
    /// for serde types only, and leaves it to the type where the type claims the symbol.
    fn declare_take(&mut self, name: &str) -> Shape<()> {
        if let Some(ty) = self.api.types.iter().find(|ty| ty.name == name)
            && (name.ends_with("Update") || ty.methods.iter().any(|method| method.name == "to_json"))
        {
            return Err(format!("the C FFI exports no `_to_json` for `{name}`"));
        }
        self.declare_reader(name)?;
        self.declare_text_readers();
        self.declare_for_type("ffi_take_handle.jinja", format!("_alefTake{name}"), name);
        self.declare_for_type("ffi_handle_free.jinja", format!("_alef{name}Free"), name);
        Ok(())
    }

    /// The Dart expression reading `value`, decoded JSON, as the non-null type `ty`.
    fn read(&mut self, ty: &TypeRef, value: &str, depth: usize) -> Shape<String> {
        Ok(match ty {
            TypeRef::String | TypeRef::Char | TypeRef::Path => format!("{value} as String"),
            TypeRef::Json => format!("_alefJson({value})"),
            TypeRef::Bytes => format!("Uint8List.fromList(({value} as List).cast<int>())"),
            TypeRef::Duration => {
                self.declare_helper("_alefReadDuration", "ffi_read_duration.jinja");
                format!("_alefReadDuration({value})")
            }
            TypeRef::Primitive(PrimitiveType::Bool) => format!("{value} as bool"),
            TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => format!("({value} as num).toDouble()"),
            TypeRef::Primitive(PrimitiveType::U64 | PrimitiveType::Usize) => {
                self.declare_helper("_alefReadBigInt", "ffi_read_big_int.jinja");
                format!("_alefReadBigInt({value})")
            }
            TypeRef::Primitive(_) => format!("{value} as int"),
            TypeRef::Optional(inner) => {
                let binding = format!("v{depth}");
                let read = self.read(inner, &binding, depth + 1)?;
                format!("switch ({value}) {{ null => null, final {binding} => {read} }}")
            }
            TypeRef::Vec(inner) => {
                let binding = format!("x{depth}");
                let read = self.read(inner, &binding, depth + 1)?;
                format!("[for (final {binding} in {value} as List) {read}]")
            }
            TypeRef::Map(key, item) => {
                let entry = format!("e{depth}");
                let read_key = self.read_key(key, &format!("{entry}.key"), depth + 1)?;
                let read_item = self.read(item, &format!("{entry}.value"), depth + 1)?;
                format!("{{for (final {entry} in ({value} as Map<String, Object?>).entries) {read_key}: {read_item}}}")
            }
            TypeRef::Named(name) => {
                self.declare_reader(name)?;
                format!("_alefRead{name}({value})")
            }
            TypeRef::Unit => return Err("a unit value has no JSON form".to_string()),
        })
    }

    /// `key`, a JSON object key and so always text, read as `ty`.
    fn read_key(&mut self, ty: &TypeRef, key: &str, depth: usize) -> Shape<String> {
        Ok(match ty {
            TypeRef::String | TypeRef::Char | TypeRef::Path => key.to_string(),
            TypeRef::Primitive(PrimitiveType::Bool) => format!("{key} == 'true'"),
            TypeRef::Primitive(PrimitiveType::U64 | PrimitiveType::Usize) => format!("BigInt.parse({key})"),
            TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => {
                return Err("a float map key has no JSON form".to_string());
            }
            TypeRef::Primitive(_) => format!("int.parse({key})"),
            TypeRef::Named(name) if self.api.enums.iter().any(|en| &en.name == name) => self.read(ty, key, depth)?,
            other => return Err(format!("a map key of type {other:?} has no JSON form")),
        })
    }

    fn declare_reader(&mut self, name: &str) -> Shape<()> {
        if self.excluded_types.contains(name) {
            return Err(format!("type `{name}` is excluded"));
        }
        let key = format!("_alefRead{name}");
        if self.declarations.contains_key(&key) {
            return Ok(());
        }
        // Reserved first, so a recursive type ends here.
        self.declarations.insert(key.clone(), String::new());
        let api = self.api;
        let reader = if let Some(en) = api.enums.iter().find(|en| en.name == name) {
            self.enum_reader(en)?
        } else if let Some(ty) = api.types.iter().find(|ty| ty.name == name) {
            self.struct_reader(ty)?
        } else {
            return Err(format!("type `{name}` is not part of the API"));
        };
        self.declarations.insert(key, reader);
        Ok(())
    }

    fn enum_reader(&mut self, en: &'a EnumDef) -> Shape<String> {
        let name = &en.name;
        let variants = self.variants(en)?;
        if !en.has_serde || en.serde_untagged || en.serde_tag.is_some() {
            return Err(format!("enum `{name}` does not serialize as its variant name"));
        }
        let arms: Vec<_> = variants
            .into_iter()
            .map(|(_, variant)| {
                let wire = wire_variant_value(
                    &variant.name,
                    variant.serde_rename.as_deref(),
                    en.serde_rename_all.as_deref(),
                );
                minijinja::context! { variant => variant_identifier(&variant.name), wire => dart_string(&wire) }
            })
            .collect();
        Ok(render("ffi_read_enum.jinja", crate::alef_context! { name, arms }))
    }

    fn struct_reader(&mut self, ty: &'a TypeDef) -> Shape<String> {
        let name = &ty.name;
        self.require_plain_struct(ty)?;
        let mut entries = Vec::new();
        for field in binding_fields(&ty.fields) {
            let renamed = self.config.resolve_field_name(Language::Dart, name, &field.name);
            let member = public_field_name(Language::Dart, &field.name, renamed.as_deref());
            let value = self.field_reader(ty, field)?;
            entries.push(minijinja::context! { member, value });
        }
        Ok(render("ffi_read_struct.jinja", crate::alef_context! { name, entries }))
    }

    fn field_reader(&mut self, ty: &TypeDef, field: &FieldDef) -> Shape<String> {
        let optional = field.optional || matches!(field.ty, TypeRef::Optional(_));
        if field.serde_skip && optional {
            return Ok("null".to_string());
        }
        if field.serde_skip || field.serde_flatten || field.serde_with.is_some() || field.sanitized {
            return Err(format!(
                "field `{}.{}` has a wire form the binding does not know",
                ty.name, field.name
            ));
        }
        let wire = wire_field_name(
            &field.name,
            field.serde_rename.as_deref(),
            ty.serde_rename_all.as_deref(),
        );
        let value = format!("json[{}]", dart_string(&wire));
        match &field.ty {
            TypeRef::Optional(_) => self.read(&field.ty, &value, 0),
            inner if field.optional => self.read(&TypeRef::Optional(Box::new(inner.clone())), &value, 0),
            // A field serde leaves out when empty. ~keep
            inner @ (TypeRef::Vec(_) | TypeRef::Map(_, _)) if field.serde_skip_serializing_if => {
                let empty = if matches!(inner, TypeRef::Vec(_)) { "[]" } else { "{}" };
                let read = self.read(inner, "v0", 1)?;
                Ok(format!("switch ({value}) {{ null => {empty}, final v0 => {read} }}"))
            }
            _ if field.serde_skip_serializing_if => Err(format!(
                "field `{}.{}` may be left out of the JSON and has no value to read in its place",
                ty.name, field.name
            )),
            inner => self.read(inner, &value, 0),
        }
    }
}
