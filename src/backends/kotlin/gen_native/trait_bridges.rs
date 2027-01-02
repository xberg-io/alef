//! Trait bridges of the Kotlin/Native targets: a Kotlin interface per trait, and a
//! `<Trait>Bridge` object that fills the C vtable with static callbacks and registers it.
//!
//! The callback signatures mirror `backends::ffi::trait_bridge::vtable`: both ask the same helpers
//! what crosses as a value, what as text and what through an out-parameter. Structured values cross
//! as JSON text, as they do in the vtable. A Rust-defaulted method is an interface of its own, so
//! that a host which does not implement it leaves the slot empty and keeps the Rust default. ~keep

use std::borrow::Cow;
use std::collections::HashSet;

use crate::backends::ffi::trait_bridge::{returns_byte_buffer, returns_through_out_result, vtable_struct_name};
use crate::backends::kotlin::gen_bindings::{to_lower_camel, to_pascal_case};
use crate::backends::kotlin::template_env;
use crate::backends::kotlin_android::trait_bridge::{CLEAR_METHOD, REGISTER_METHOD, UNREGISTER_METHOD};
use crate::codegen::c_consumer;
use crate::codegen::generators::trait_bridge::{
    bridge_targets_language, is_delegate_forwardable_defaulted_method, optional_scalar_trait_type, own_vtable_methods,
    writeback_param,
};
use crate::core::config::{Language, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::ir::{MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

/// One trait bridge the FFI crate exports a registration function for.
pub(crate) struct Bridge<'a> {
    /// Borrowed unless the C ABI spells a parameter differently than extraction does.
    pub(crate) trait_def: Cow<'a, TypeDef>,
    pub(crate) config: &'a TraitBridgeConfig,
}

impl<'a> Bridge<'a> {
    pub(crate) fn interface_name(&self) -> String {
        format!("I{}", self.trait_def.name)
    }

    pub(crate) fn object_name(&self) -> String {
        format!("{}Bridge", self.trait_def.name)
    }

    /// The interface a host adds to provide the Rust-defaulted `method`.
    pub(crate) fn optional_interface_name(&self, method: &MethodDef) -> String {
        format!("{}{}", self.interface_name(), to_pascal_case(&method.name))
    }

    /// The trait methods with a vtable slot, in slot order.
    pub(crate) fn methods(&self) -> Vec<&MethodDef> {
        own_vtable_methods(&self.trait_def, &self.config.ffi_skip_methods)
    }

    pub(crate) fn is_optional(&self, method: &MethodDef) -> bool {
        is_delegate_forwardable_defaulted_method(&self.trait_def, method)
    }

    pub(crate) fn has_lifecycle(&self) -> bool {
        self.config.super_trait.is_some()
    }

    /// The parameter list `register` takes after the implementation.
    pub(crate) fn register_params(&self) -> String {
        let name = if self.has_lifecycle() { "" } else { ", name: String" };
        format!("impl: {}{name}", self.interface_name())
    }
}

/// The bridges Kotlin/Native can register: those the FFI crate exports to Kotlin.
pub(crate) fn bridges<'a>(types: &'a [TypeDef], config: &'a ResolvedCrateConfig) -> Vec<Bridge<'a>> {
    config
        .trait_bridges_for(Language::Kotlin)
        .filter(|bridge| bridge.register_fn.is_some() && bridge.registry_getter.is_some())
        .filter(|bridge| bridge_targets_language(bridge, &["kotlin"]))
        .filter(|bridge| crate::backends::ffi::trait_bridge::targets_ffi(bridge))
        .filter_map(|bridge| {
            let trait_def = types.iter().find(|ty| ty.is_trait && ty.name == bridge.trait_name)?;
            Some(Bridge {
                trait_def: optional_scalar_trait_type(trait_def),
                config: bridge,
            })
        })
        .collect()
}

/// The free functions `bridges` replace: the C ABI gives them a different signature.
pub(crate) fn managed_functions<'a>(bridges: &[Bridge<'a>]) -> HashSet<&'a str> {
    bridges
        .iter()
        .flat_map(|bridge| {
            let config = bridge.config;
            [&config.register_fn, &config.unregister_fn, &config.clear_fn]
        })
        .filter_map(Option::as_deref)
        .collect()
}

/// The host type of a callback parameter: the vtable's scalar, else its text.
pub(crate) fn param_type(param: &ParamDef) -> String {
    let (ty, wrapped) = match &param.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    let optional = param.optional || wrapped;
    let base = match ty {
        TypeRef::Primitive(primitive) => host_primitive(primitive),
        TypeRef::Duration => "Long",
        TypeRef::Bytes => "ByteArray",
        _ => "String",
    };
    if optional { format!("{base}?") } else { base.to_string() }
}

/// The host return type of a method; a `&mut` DTO it updates is returned as its new JSON.
pub(crate) fn return_type(method: &MethodDef) -> String {
    if writeback(method).is_some() {
        return "String?".to_string();
    }
    result_type(&method.return_type)
}

fn result_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Unit => "Unit".to_string(),
        TypeRef::Primitive(primitive) => host_primitive(primitive).to_string(),
        TypeRef::Duration => "Long".to_string(),
        TypeRef::Bytes => "ByteArray".to_string(),
        TypeRef::Optional(inner) => format!("{}?", result_type(inner)),
        _ => "String".to_string(),
    }
}

fn writeback(method: &MethodDef) -> Option<&ParamDef> {
    writeback_param(method, &HashSet::new())
}

fn host_primitive(primitive: &PrimitiveType) -> &'static str {
    match primitive {
        PrimitiveType::Bool => "Boolean",
        PrimitiveType::U8 | PrimitiveType::I8 => "Byte",
        PrimitiveType::U16 | PrimitiveType::I16 => "Short",
        PrimitiveType::U32 | PrimitiveType::I32 => "Int",
        PrimitiveType::U64 | PrimitiveType::I64 | PrimitiveType::Usize | PrimitiveType::Isize => "Long",
        PrimitiveType::F32 => "Float",
        PrimitiveType::F64 => "Double",
    }
}

/// The cinterop type of a scalar the vtable passes by value.
fn c_primitive(primitive: &PrimitiveType) -> &'static str {
    match primitive {
        PrimitiveType::Bool | PrimitiveType::I32 => "Int",
        PrimitiveType::U8 => "UByte",
        PrimitiveType::U16 => "UShort",
        PrimitiveType::U32 => "UInt",
        PrimitiveType::U64 | PrimitiveType::Usize => "ULong",
        PrimitiveType::I8 => "Byte",
        PrimitiveType::I16 => "Short",
        PrimitiveType::I64 | PrimitiveType::Isize => "Long",
        PrimitiveType::F32 => "Float",
        PrimitiveType::F64 => "Double",
    }
}

fn is_unsigned(primitive: &PrimitiveType) -> bool {
    matches!(
        primitive,
        PrimitiveType::U8 | PrimitiveType::U16 | PrimitiveType::U32 | PrimitiveType::U64 | PrimitiveType::Usize
    )
}

/// `value`, a host scalar, as the C scalar.
fn to_c(ty: &TypeRef, value: &str) -> String {
    match ty {
        TypeRef::Primitive(PrimitiveType::Bool) => format!("if ({value}) 1 else 0"),
        TypeRef::Primitive(primitive) if is_unsigned(primitive) => format!("{value}.to{}()", c_primitive(primitive)),
        TypeRef::Duration => format!("{value}.toULong()"),
        _ => value.to_string(),
    }
}

/// `value`, a C scalar, as the host scalar.
fn from_c(ty: &TypeRef, value: &str) -> String {
    match ty {
        TypeRef::Primitive(PrimitiveType::Bool) => format!("{value} != 0"),
        TypeRef::Primitive(primitive) if is_unsigned(primitive) => {
            format!("{value}.to{}()", host_primitive(primitive))
        }
        TypeRef::Duration => format!("{value}.toLong()"),
        _ => value.to_string(),
    }
}

/// `text`, the nullable pointer of an argument the vtable passes as text, as the host value.
fn decode_text(param: &ParamDef, name: &str) -> String {
    let (ty, wrapped) = match &param.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    let optional = param.optional || wrapped;
    let parse = match ty {
        TypeRef::Primitive(PrimitiveType::Bool) => Some("toBooleanStrict"),
        TypeRef::Primitive(primitive) => Some(match host_primitive(primitive) {
            "Byte" if is_unsigned(primitive) => "toUByte().toByte",
            "Short" if is_unsigned(primitive) => "toUShort().toShort",
            "Int" if is_unsigned(primitive) => "toUInt().toInt",
            "Long" if is_unsigned(primitive) => "toULong().toLong",
            "Byte" => "toByte",
            "Short" => "toShort",
            "Int" => "toInt",
            "Long" => "toLong",
            "Float" => "toFloat",
            _ => "toDouble",
        }),
        TypeRef::Duration => Some("toLong"),
        _ => None,
    };
    let access = if optional { "?." } else { "!!." };
    let text = format!("{name}{access}toKString()");
    match parse {
        // An unsigned value is parsed in two calls, both of which must skip an absent value.
        Some(parse) if optional => format!("{text}?.{}()", parse.replace("().", "()?.")),
        Some(parse) => format!("{text}.{parse}()"),
        None => text,
    }
}

/// The JSON or text of `value` that a callback writes to `out_result`, `null` for no value.
fn encode_text(ty: &TypeRef, value: &str) -> String {
    let scalar = |ty: &TypeRef, value: &str| match ty {
        TypeRef::Primitive(primitive) if is_unsigned(primitive) => {
            Some(format!("{value}.to{}().toString()", c_primitive(primitive)))
        }
        TypeRef::Primitive(_) => Some(format!("{value}.toString()")),
        TypeRef::Duration => Some(format!("{value}.toULong().toString()")),
        _ => None,
    };
    match ty {
        TypeRef::Optional(inner) => {
            // The bridge parses an optional result as JSON, so a plain string is quoted.
            let encoded = match inner.as_ref() {
                TypeRef::String | TypeRef::Char | TypeRef::Path => "alefBridgeQuote(it)".to_string(),
                other => scalar(other, "it").unwrap_or_else(|| "it".to_string()),
            };
            format!("{value}?.let {{ {encoded} }}")
        }
        other => scalar(other, value).unwrap_or_else(|| value.to_string()),
    }
}

/// The name of the top-level function behind the `slot` of `bridge`.
fn callback_name(bridge: &Bridge<'_>, slot: &str) -> String {
    format!("alef{}{}", bridge.trait_def.name, to_pascal_case(slot))
}

/// The public interfaces of `bridge`.
pub(crate) fn emit_interfaces(bridge: &Bridge<'_>) -> String {
    let signature = |method: &MethodDef| {
        let params = method
            .params
            .iter()
            .map(|param| format!("{}: {}", to_lower_camel(&param.name), param_type(param)))
            .collect::<Vec<_>>()
            .join(", ");
        let returns = match return_type(method).as_str() {
            "Unit" => String::new(),
            other => format!(": {other}"),
        };
        format!("fun {}({params}){returns}", to_lower_camel(&method.name))
    };
    let (optional, required): (Vec<_>, Vec<_>) = bridge.methods().into_iter().partition(|m| bridge.is_optional(m));
    let optional: Vec<minijinja::Value> = optional
        .into_iter()
        .map(|method| {
            crate::alef_context! {
                rust_name => &method.name,
                interface => bridge.optional_interface_name(method),
                signature => signature(method),
            }
        })
        .collect();
    template_env::render(
        "trait_bridge_interface.jinja",
        crate::alef_context! {
            trait_name => &bridge.trait_def.name,
            interface => bridge.interface_name(),
            lifecycle => bridge.has_lifecycle(),
            required => required.into_iter().map(signature).collect::<Vec<_>>(),
            optional => optional,
        },
    )
}

/// The members every `<Trait>Bridge` declares: `(name, parameters)`.
pub(crate) fn object_members(bridge: &Bridge<'_>) -> Vec<(&'static str, String)> {
    let mut members = vec![(REGISTER_METHOD, bridge.register_params())];
    if bridge.config.unregister_fn.is_some() {
        members.push((UNREGISTER_METHOD, "name: String".to_string()));
    }
    if bridge.config.clear_fn.is_some() {
        members.push((CLEAR_METHOD, String::new()));
    }
    members
}

/// The `expect` declaration of `bridge`'s `<Trait>Bridge` object.
pub(crate) fn emit_expect(bridge: &Bridge<'_>) -> String {
    let members: Vec<minijinja::Value> = object_members(bridge)
        .into_iter()
        .map(|(name, params)| crate::alef_context! { name => name, params => params })
        .collect();
    template_env::render(
        "trait_bridge_expect.jinja",
        crate::alef_context! {
            trait_name => &bridge.trait_def.name,
            object => bridge.object_name(),
            members => members,
        },
    )
}

/// The `<Trait>Bridge` objects of `bridges` and the callbacks behind them. `modifier` is empty, or
/// `actual` for a Multiplatform target.
pub(crate) fn emit_objects(bridges: &[Bridge<'_>], modifier: &str, config: &ResolvedCrateConfig) -> String {
    if bridges.is_empty() {
        return String::new();
    }
    let prefix = config.ffi_prefix();
    let mut out: String = bridges
        .iter()
        .map(|bridge| emit_object(bridge, modifier, &prefix))
        .collect();
    out.push_str(&template_env::render(
        "trait_bridge_runtime.jinja",
        crate::alef_context! {
            free_string => c_consumer::free_string_symbol(&prefix),
            quotes => bridges.iter().any(|bridge| bridge.methods().into_iter().any(quotes)),
        },
    ));
    out
}

/// Whether the callback of `method` quotes a string as JSON.
fn quotes(method: &MethodDef) -> bool {
    matches!(
        &method.return_type,
        TypeRef::Optional(inner) if matches!(**inner, TypeRef::String | TypeRef::Char | TypeRef::Path)
    )
}

fn emit_object(bridge: &Bridge<'_>, modifier: &str, prefix: &str) -> String {
    let trait_name = &bridge.trait_def.name;
    let reference = |callback: &str| format!("staticCFunction(::{callback})");
    let slot = |field: &str, value: String| crate::alef_context! { field => field, value => value };

    let mut slots = vec![
        slot("free_string", reference("alefBridgeFreeString")),
        slot("free_user_data", reference("alefBridgeFreeUserData")),
    ];
    if bridge.has_lifecycle() {
        for name in ["name", "version", "initialize", "shutdown"] {
            slots.push(slot(&format!("{name}_fn"), reference(&callback_name(bridge, name))));
        }
    }
    for method in bridge.methods() {
        let callback = reference(&callback_name(bridge, &method.name));
        let value = if bridge.is_optional(method) {
            format!(
                "if (impl is {}) {callback} else null",
                bridge.optional_interface_name(method)
            )
        } else {
            callback
        };
        slots.push(slot(&method.name, value));
    }
    let register_fn = bridge.config.register_fn.as_deref().unwrap_or_default();
    template_env::render(
        "trait_bridge_object.jinja",
        crate::alef_context! {
            trait_name => trait_name,
            object => bridge.object_name(),
            modifier => if modifier.is_empty() { String::new() } else { format!("{modifier} ") },
            register_method => REGISTER_METHOD,
            unregister_method => UNREGISTER_METHOD,
            clear_method => CLEAR_METHOD,
            register_params => bridge.register_params(),
            vtable => vtable_struct_name(prefix, trait_name),
            register_symbol => c_consumer::trait_register_symbol(prefix, register_fn),
            unregister_symbol => bridge.config.unregister_fn.as_ref()
                .map(|_| c_consumer::trait_unregister_symbol(prefix, trait_name)),
            clear_symbol => bridge.config.clear_fn.as_ref()
                .map(|_| c_consumer::trait_clear_symbol(prefix, trait_name)),
            name => if bridge.has_lifecycle() { "impl.name()" } else { "name" },
            slots => slots,
            callbacks => callbacks(bridge),
        },
    )
}

/// One top-level function behind a vtable slot.
#[derive(serde::Serialize)]
struct Callback {
    name: String,
    params: String,
    returns: &'static str,
    /// Whether the slot returns a status and has an error out-parameter.
    status: bool,
    method: String,
    fallback: &'static str,
    body: String,
}

impl Callback {
    fn status(name: String, params: &[String], body: String) -> Self {
        Self {
            name,
            params: params.join(", "),
            returns: "Int",
            status: true,
            method: String::new(),
            fallback: "",
            body,
        }
    }
}

const USER_DATA: &str = "alefUserData: COpaquePointer?";
const OUT_RESULT: &str = "alefOutResult: CPointer<CPointerVar<ByteVar>>?";
const OUT_ERROR: &str = "alefOutError: CPointer<CPointerVar<ByteVar>>?";

fn callbacks(bridge: &Bridge<'_>) -> Vec<Callback> {
    let interface = bridge.interface_name();
    // A cast binds looser than a member access, so a cast host is parenthesized.
    let host = |cast: &str| {
        let stored = format!("alefUserData!!.asStableRef<{interface}>().get()");
        if cast.is_empty() {
            stored
        } else {
            format!("({stored}{cast})")
        }
    };
    let mut callbacks = Vec::new();
    if bridge.has_lifecycle() {
        for (slot, out_name) in [("name", "alefOutName"), ("version", "alefOutVersion")] {
            let params = [
                USER_DATA.to_string(),
                format!("{out_name}: CPointer<CPointerVar<ByteVar>>?"),
                OUT_ERROR.to_string(),
            ];
            let body = format!("{out_name}!!.pointed.value = alefBridgeString({}.{slot}())", host(""));
            callbacks.push(Callback::status(callback_name(bridge, slot), &params, body));
        }
        for slot in ["initialize", "shutdown"] {
            let params = [USER_DATA.to_string(), OUT_ERROR.to_string()];
            let body = format!("{}.{slot}()", host(""));
            callbacks.push(Callback::status(callback_name(bridge, slot), &params, body));
        }
    }
    for method in bridge.methods() {
        let cast = if bridge.is_optional(method) {
            format!(" as {}", bridge.optional_interface_name(method))
        } else {
            String::new()
        };
        callbacks.push(callback(bridge, method, &host(&cast)));
    }
    callbacks
}

fn callback(bridge: &Bridge<'_>, method: &MethodDef, host: &str) -> Callback {
    let writeback = writeback(method);
    let mut params = vec![USER_DATA.to_string()];
    let mut args = Vec::new();
    for param in &method.params {
        let name = to_lower_camel(&param.name);
        match &param.ty {
            TypeRef::Primitive(primitive) => {
                params.push(format!("{name}: {}", c_primitive(primitive)));
                args.push(from_c(&param.ty, &name));
            }
            TypeRef::Duration => {
                params.push(format!("{name}: ULong"));
                args.push(from_c(&param.ty, &name));
            }
            TypeRef::Bytes => {
                params.push(format!("{name}: CPointer<UByteVar>?"));
                params.push(format!("{name}Len: ULong"));
                args.push(format!("alefBridgeBytes({name}, {name}Len)"));
            }
            _ => {
                params.push(format!("{name}: CPointer<ByteVar>?"));
                args.push(decode_text(param, &name));
            }
        }
        if writeback.is_some_and(|w| w.name == param.name) {
            params.push("alefOutValue: CPointer<CPointerVar<ByteVar>>?".to_string());
        }
    }
    let name = callback_name(bridge, &method.name);
    let call = format!("{host}.{}({})", to_lower_camel(&method.name), args.join(", "));

    let ty = &method.return_type;
    let has_error = method.error_type.is_some();
    let out_result = returns_through_out_result(ty, has_error);
    if returns_byte_buffer(ty) {
        params.push("alefOutResult: CPointer<CPointerVar<UByteVar>>?".to_string());
        params.push("alefOutResultLen: CPointer<ULongVar>?".to_string());
    } else if out_result {
        params.push(OUT_RESULT.to_string());
    }
    if out_result || has_error {
        params.push(OUT_ERROR.to_string());
        let body = if returns_byte_buffer(ty) {
            format!("alefBridgeResult({call}, alefOutResult, alefOutResultLen)")
        } else if out_result {
            format!(
                "alefOutResult!!.pointed.value = {}?.let(::alefBridgeString)",
                encode_text(ty, &format!("({call})"))
            )
        } else if writeback.is_some() {
            format!("alefOutValue!!.pointed.value = ({call})?.let(::alefBridgeString)")
        } else {
            call
        };
        return Callback::status(name, &params, body);
    }
    let (returns, body, fallback): (&'static str, String, &'static str) = match ty {
        TypeRef::Unit if writeback.is_some() => (
            "Unit",
            format!("alefOutValue!!.pointed.value = ({call})?.let(::alefBridgeString)"),
            "Unit",
        ),
        TypeRef::Unit => ("Unit", call, "Unit"),
        TypeRef::Duration => ("ULong", to_c(ty, &call), "0uL"),
        TypeRef::Primitive(primitive) => {
            let zero = match c_primitive(primitive) {
                "UByte" => "0u.toUByte()",
                "UShort" => "0u.toUShort()",
                "UInt" => "0u",
                "ULong" => "0uL",
                "Byte" => "0.toByte()",
                "Short" => "0.toShort()",
                "Long" => "0L",
                "Float" => "0f",
                "Double" => "0.0",
                _ => "0",
            };
            let value = if matches!(primitive, PrimitiveType::Bool) {
                to_c(ty, &call)
            } else {
                to_c(ty, &format!("({call})"))
            };
            (c_primitive(primitive), value, zero)
        }
        _ => ("Unit", call, "Unit"),
    };
    Callback {
        name,
        params: params.join(", "),
        returns,
        status: false,
        method: method.name.clone(),
        fallback,
        body,
    }
}
