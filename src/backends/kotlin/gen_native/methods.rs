//! Methods of opaque types and codable structs, as Kotlin extension functions.
//!
//! An opaque type wraps the handle the FFI crate holds. A struct is a Kotlin value, so a method on
//! it builds a handle for the call and frees it: one that mutates its receiver is refused. ~keep

use super::codec::Records;
use super::{Callable, Crate, Receiver, emit_wrapper};
use crate::backends::kotlin::gen_bindings::to_lower_camel;
use crate::codegen::c_consumer::{self, field_accessor::FieldAccessors};
use crate::core::config::{AdapterConfig, AdapterPattern};
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ReceiverKind, TypeDef};

/// Members every Kotlin class already has: an extension of the same name would never be called.
const TAKEN: [&str; 4] = ["copy", "equals", "hashCode", "toString"];

/// The generated extension functions, the signatures they marshal and the companions they need.
#[derive(Default)]
pub(super) struct Methods {
    pub(super) code: String,
    pub(super) signatures: Vec<FunctionDef>,
    /// Structs the receivers are built from.
    pub(super) receivers: Vec<String>,
    /// Types with a static method, whose class needs a companion object.
    pub(super) statics: std::collections::BTreeSet<String>,
}

pub(super) fn emit(
    api: &ApiSurface,
    excluded: &[String],
    adapters: &[AdapterConfig],
    accessors: &FieldAccessors,
    target: Crate<'_>,
) -> Methods {
    let mut methods = Methods::default();
    for ty in api
        .types
        .iter()
        .filter(|ty| !ty.is_trait && !excluded.contains(&ty.name))
    {
        let opaque = target.records.is_opaque(&ty.name);
        if !opaque && target.records.get(&ty.name).is_none() {
            continue;
        }
        for method in ty.methods.iter().filter(|m| !m.sanitized && !m.binding_excluded) {
            let symbol = c_consumer::method_symbol(target.prefix, &ty.name, &method.name);
            // A streaming adapter's export has another signature.
            let streams = adapters.iter().any(|adapter| {
                matches!(adapter.pattern, AdapterPattern::Streaming)
                    && adapter.owner_type.as_deref() == Some(ty.name.as_str())
                    && adapter.name == method.name
            });
            if streams || !target.records.exports(&symbol) {
                continue;
            }
            let emitted = if accessors.takes_symbol_of(ty, &method.name) {
                Err("its C symbol is the field accessor".to_owned())
            } else {
                emit_one(ty, method, symbol, opaque, target, &mut methods)
            };
            if let Err(reason) = emitted {
                tracing::warn!(type_name = %ty.name, method = %method.name, %reason, "method omitted");
                methods.code.push_str(&format!(
                    "// `{}.{}` is not generated: {reason}.\n\n",
                    ty.name, method.name
                ));
            }
        }
    }
    methods
}

fn emit_one(
    ty: &TypeDef,
    method: &MethodDef,
    symbol: String,
    opaque: bool,
    target: Crate<'_>,
    methods: &mut Methods,
) -> Result<(), String> {
    let name = to_lower_camel(&method.name);
    if TAKEN.contains(&name.as_str()) || (opaque && name == "close") {
        return Err("its name is already a member of the class".to_owned());
    }
    let receiver = receiver(ty, method, opaque, target.records)?;
    let signature = FunctionDef {
        name: method.name.clone(),
        params: method.params.clone(),
        return_type: method.return_type.clone(),
        is_async: method.is_async,
        error_type: method.error_type.clone(),
        doc: method.doc.clone(),
        ..FunctionDef::default()
    };
    let companion = if method.receiver.is_none() { "Companion." } else { "" };
    let presence = target.records.exports(&c_consumer::result_presence_symbol(&symbol));
    let mut block = String::new();
    emit_wrapper(
        Callable {
            f: &signature,
            modifiers: String::new(),
            name: format!("{}.{companion}{name}", ty.name),
            c_fn: symbol,
            receiver,
            presence,
        },
        target,
        &mut block,
    )?;
    // The wrapper is indented for an object body; these are top-level declarations.
    for line in block.lines() {
        methods.code.push_str(line.strip_prefix("    ").unwrap_or(line));
        methods.code.push('\n');
    }
    methods.code.push('\n');
    if method.receiver.is_none() {
        methods.statics.insert(ty.name.clone());
    } else if !opaque {
        methods.receivers.push(ty.name.clone());
    }
    methods.signatures.push(signature);
    Ok(())
}

/// The first C argument of an instance method, and the statements managing its handle.
fn receiver(ty: &TypeDef, method: &MethodDef, opaque: bool, records: &Records<'_>) -> Result<Option<Receiver>, String> {
    let Some(kind) = method.receiver.as_ref() else {
        return Ok(None);
    };
    if opaque {
        return Ok(Some(Receiver {
            arg: "_self.handle".to_owned(),
            handle: None,
        }));
    }
    if *kind == ReceiverKind::RefMut {
        return Err("it mutates its receiver, which a copy would lose".to_owned());
    }
    if !records.get(&ty.name).is_some_and(|record| record.from_json) {
        return Err("its receiver cannot be built".to_owned());
    }
    let setup = format!(
        "val _receiver = alefHandle(_self.alefEncode(), {{ {}(it) }})",
        records.symbol(&ty.name, "from_json")
    );
    let free = format!("if (_receiver != 0uL) {}(_receiver)", records.symbol(&ty.name, "free"));
    Ok(Some(Receiver {
        arg: "_receiver".to_owned(),
        handle: Some((setup, free)),
    }))
}
