use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ParamDef, TypeRef};
use heck::ToLowerCamelCase;
use std::collections::BTreeSet;

use crate::backends::dart::ident::dart_safe_ident;
use crate::backends::dart::type_map::{DartMapper, dart_typed_list_for};

pub(super) fn render_type(ty: &TypeRef, imports: &mut BTreeSet<String>) -> String {
    match ty {
        TypeRef::Bytes => {
            imports.insert("import 'dart:typed_data';".to_string());
            DartMapper.map_type(ty)
        }
        TypeRef::Optional(inner) => {
            format!("{}?", render_type(inner, imports))
        }
        TypeRef::Vec(inner) => {
            if let Some(typed) = dart_typed_list_for(inner) {
                let library = if typed == "Uint64List" {
                    "package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart"
                } else {
                    "dart:typed_data"
                };
                imports.insert(format!("import '{library}';"));
                typed.to_string()
            } else {
                format!("List<{}>", render_type(inner, imports))
            }
        }
        TypeRef::Map(k, v) => {
            format!("Map<{}, {}>", render_type(k, imports), render_type(v, imports))
        }
        _ => DartMapper.map_type(ty),
    }
}

pub(super) fn format_param(p: &ParamDef, imports: &mut BTreeSet<String>) -> String {
    let base = match crate::backends::dart::trait_methods::boxed_trait_param_name(p) {
        Some(trait_name) => format!("{trait_name}DartImpl"),
        None => render_type(&p.ty, imports),
    };
    let ty_str = if p.optional { format!("{base}?") } else { base };
    format!("{ty_str} {}", dart_safe_ident(&p.name.to_lower_camel_case()))
}
