//! How values cross a callback: arguments become `callbacks::Arg` on the calling thread, and the
//! returned PHP value is decoded on the request thread. Both are owned, so they can cross threads.

use crate::core::ir::{MethodDef, ParamDef, PrimitiveType, TypeRef};
use std::collections::{HashMap, HashSet};

const ARG: &str = "crate::callbacks::Arg";

/// Whether `ty` is a string, a primitive, or a list of those, which PHP holds natively.
pub(super) fn is_php_native(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::String | TypeRef::Primitive(_) => true,
        TypeRef::Vec(inner) => is_php_native(inner),
        _ => false,
    }
}

/// What a bridge knows about the types its methods take and return.
pub(super) struct Marshal<'a> {
    pub type_paths: &'a HashMap<String, String>,
    /// Structs PHP receives as the binding's own objects.
    pub struct_params: &'a HashSet<String>,
    /// Structs PHP may return as the binding's own objects.
    pub struct_returns: &'a HashSet<String>,
    /// The visitor context type, which PHP receives as an associative array.
    pub context_type: Option<&'a str>,
}

impl Marshal<'_> {
    /// The `Arg` expression for one parameter.
    pub(super) fn arg(&self, param: &ParamDef) -> String {
        let name = param.name.as_str();
        match (&param.ty, param.optional) {
            (TypeRef::Optional(inner), _) => self.optional_arg(name, inner, param.is_ref),
            (ty, true) => self.optional_arg(name, ty, param.is_ref),
            (ty, false) => self.value_arg(name, ty, param.is_ref),
        }
    }

    fn optional_arg(&self, name: &str, ty: &TypeRef, is_ref: bool) -> String {
        let inner = self.value_arg("value", ty, is_ref);
        format!("{name}.map_or({ARG}::Null, |value| {inner})")
    }

    /// `name` is a `T`, or a borrow of one when `is_ref`.
    fn value_arg(&self, name: &str, ty: &TypeRef, is_ref: bool) -> String {
        let deref = if is_ref { "*" } else { "" };
        match ty {
            TypeRef::String | TypeRef::Char => format!("{ARG}::Str({name}.to_string())"),
            TypeRef::Path => format!("{ARG}::Str({name}.to_string_lossy().into_owned())"),
            TypeRef::Bytes => format!("{ARG}::Bytes({name}.to_vec())"),
            TypeRef::Primitive(primitive) => primitive_arg(&format!("{deref}{name}"), primitive),
            TypeRef::Duration => {
                format!("{ARG}::Int(i64::try_from({name}.as_millis()).unwrap_or(i64::MAX))")
            }
            TypeRef::Named(type_name) if self.context_type == Some(type_name.as_str()) => {
                format!("{ARG}::Json(serde_json::to_string(&{name}).unwrap_or_default())")
            }
            TypeRef::Named(type_name) if self.struct_params.contains(type_name) => {
                let value = if is_ref {
                    format!("(*{name}).clone()")
                } else {
                    format!("{name}.clone()")
                };
                format!(
                    "{{ let owned = {value}; {ARG}::Native(Box::new(move || ext_php_rs::convert::IntoZval::into_zval(\
                     ext_php_rs::types::ZendClassObject::new({type_name}::from(owned)), false).unwrap_or_default())) }}"
                )
            }
            TypeRef::Named(_) => format!("{ARG}::Str(serde_json::to_string(&{name}).unwrap_or_default())"),
            TypeRef::Vec(inner) if is_php_native(inner) => {
                let item = self.value_arg("item", inner, true);
                format!("{ARG}::List({name}.iter().map(|item| {item}).collect())")
            }
            _ => format!("{ARG}::Json(serde_json::to_string(&{name}).unwrap_or_default())"),
        }
    }

    /// The closure decoding what a method returned, `None` for a value that does not fit.
    pub(super) fn decode(&self, method: &MethodDef) -> String {
        if matches!(method.return_type, TypeRef::Unit) {
            return "|_| Some(())".to_string();
        }
        let decode = self.decode_value(&method.return_type);
        format!(
            "|value: &ext_php_rs::types::Zval| -> Option<{}> {{ {decode} }}",
            self.rust_type(&method.return_type)
        )
    }

    fn rust_type(&self, ty: &TypeRef) -> String {
        match ty {
            TypeRef::Named(name) => self
                .type_paths
                .get(name)
                .map_or_else(|| name.clone(), |path| path.replace('-', "_")),
            TypeRef::Optional(inner) => format!("Option<{}>", self.rust_type(inner)),
            TypeRef::Vec(inner) => format!("Vec<{}>", self.rust_type(inner)),
            other => crate::codegen::generators::trait_bridge::format_type_ref(other, self.type_paths),
        }
    }

    fn decode_value(&self, ty: &TypeRef) -> String {
        match ty {
            TypeRef::Primitive(PrimitiveType::Bool) => {
                "value.bool().or_else(|| value.long().map(|number| number != 0))".to_string()
            }
            TypeRef::Primitive(PrimitiveType::F32) => {
                "value.double().or_else(|| value.long().map(|n| n as f64)).map(|n| n as f32)".to_string()
            }
            TypeRef::Primitive(PrimitiveType::F64) => {
                "value.double().or_else(|| value.long().map(|n| n as f64))".to_string()
            }
            TypeRef::Primitive(_) => "value.long().and_then(|number| number.try_into().ok())".to_string(),
            TypeRef::Bytes => "value.zend_str().map(|bytes| bytes.as_bytes().to_vec().into())".to_string(),
            TypeRef::Optional(inner) => {
                let some = self.decode_value(inner);
                format!("if value.is_null() {{ Some(None) }} else {{ {{ {some} }}.map(Some) }}")
            }
            TypeRef::Named(name) if self.struct_returns.contains(name) => format!(
                "<ext_php_rs::types::ClassRef<{name}> as ext_php_rs::convert::FromZval>::from_zval(value)\
                 .map(|object| (*object).clone().into())\
                 .or_else(|| crate::callbacks::decode_json(value))"
            ),
            ty if is_php_native(ty) => format!(
                "<{} as ext_php_rs::convert::FromZval>::from_zval(value)",
                self.rust_type(ty)
            ),
            _ => "crate::callbacks::decode_json(value)".to_string(),
        }
    }
}

fn primitive_arg(value: &str, primitive: &PrimitiveType) -> String {
    match primitive {
        PrimitiveType::Bool => format!("{ARG}::Bool({value})"),
        PrimitiveType::F32 => format!("{ARG}::Float(f64::from({value}))"),
        PrimitiveType::F64 => format!("{ARG}::Float({value})"),
        PrimitiveType::U64 | PrimitiveType::Usize | PrimitiveType::Isize => {
            format!("i64::try_from({value}).map_or({ARG}::Float({value} as f64), {ARG}::Int)")
        }
        PrimitiveType::I64 => format!("{ARG}::Int({value})"),
        _ => format!("{ARG}::Int(i64::from({value}))"),
    }
}
