use super::constructors::gen_constructor_with_renames;
use super::instance::gen_method;
use super::static_methods::gen_static_method;
use crate::codegen::generators::{AdapterBodies, RustBindingConfig};
use crate::codegen::shared::partition_methods;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{MethodDef, TypeDef};
use ahash::AHashSet;

/// Generate a full methods impl block (non-opaque types).
pub fn gen_impl_block(
    typ: &TypeDef,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
    adapter_bodies: &AdapterBodies,
    opaque_types: &AHashSet<String>,
) -> String {
    gen_impl_block_with_renames(typ, mapper, cfg, adapter_bodies, opaque_types, None)
}

fn should_emit_method(
    typ: &TypeDef,
    m: &MethodDef,
    cfg: &RustBindingConfig,
    adapter_bodies: &AdapterBodies,
    opaque_types: &AHashSet<String>,
) -> bool {
    let has_adapter = adapter_bodies.contains_key(&format!("{}.{}", typ.name, m.name));
    if m.sanitized && !has_adapter {
        return false;
    }
    !(cfg.skip_methods_when_not_delegatable
        && !has_adapter
        && !crate::codegen::shared::can_auto_delegate(m, opaque_types))
}

/// Whether [`gen_impl_block_with_renames`] gives the struct a `#[new]` constructor built from its
/// fields. A static `new` is emitted as `#[staticmethod] pub fn new(...)`, which leaves no room for one.
pub(crate) fn has_field_constructor(typ: &TypeDef) -> bool {
    !typ.fields.is_empty()
        && !typ
            .methods
            .iter()
            .any(|method| method.is_static && method.name == "new")
}

/// Like `gen_impl_block` but with field renames for keyword escaping in the constructor.
pub fn gen_impl_block_with_renames(
    typ: &TypeDef,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
    adapter_bodies: &AdapterBodies,
    opaque_types: &AHashSet<String>,
    field_renames: Option<&std::collections::HashMap<String, String>>,
) -> String {
    let (instance, statics) = partition_methods(&typ.methods);
    let has_emittable_instance = instance
        .iter()
        .any(|m| !m.sanitized || adapter_bodies.contains_key(&format!("{}.{}", typ.name, m.name)));
    let has_emittable_statics = statics
        .iter()
        .any(|m| !m.sanitized || adapter_bodies.contains_key(&format!("{}.{}", typ.name, m.name)));
    if !has_emittable_instance && !has_emittable_statics && typ.fields.is_empty() {
        return String::new();
    }

    let prefixed_name = format!("{}{}", cfg.type_name_prefix, typ.name);
    let mut out = String::with_capacity(2048);

    if has_field_constructor(typ) && !cfg.skip_impl_constructor {
        out.push_str(&gen_constructor_with_renames(typ, mapper, cfg, field_renames));
        out.push_str("\n\n");
    }

    let empty_mutex_types: AHashSet<String> = AHashSet::new();
    for m in &instance {
        if !should_emit_method(typ, m, cfg, adapter_bodies, opaque_types) {
            continue;
        }
        out.push_str(&gen_method(
            m,
            mapper,
            cfg,
            typ,
            false,
            opaque_types,
            &empty_mutex_types,
            adapter_bodies,
        ));
        out.push_str("\n\n");
    }

    for m in &statics {
        if !should_emit_method(typ, m, cfg, adapter_bodies, opaque_types) {
            continue;
        }
        let block = gen_static_method(m, mapper, cfg, typ, adapter_bodies, opaque_types, &empty_mutex_types);
        let renamed = (cfg.method_block_attr == Some("pymethods"))
            .then(|| super::python_static_export_name(typ, &m.name, field_renames))
            .flatten();
        match renamed {
            Some(name) => {
                let keyword_attr = super::python_export_name_attr(&m.name, cfg);
                out.push_str(&format!("    #[pyo3(name = \"{name}\")]\n"));
                out.push_str(block.strip_prefix(&keyword_attr).unwrap_or(&block));
            }
            None => out.push_str(&block),
        }
        out.push_str("\n\n");
    }

    let trimmed = out.trim_end();
    let content = trimmed.to_string();

    crate::codegen::template_env::render(
        "generators/methods/impl_block.jinja",
        crate::alef_context! {
            block_attr => cfg.method_block_attr,
            prefixed_name => prefixed_name,
            content => content,
        },
    )
}
