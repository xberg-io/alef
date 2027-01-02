//! The JVM `actual object` of the Multiplatform layout: it calls the Java facade.
//!
//! The common source set declares its own enums, so they are converted to and from the facade's
//! by serde wire value. Every other supported type is the same on both sides. ~keep

use std::collections::BTreeSet;

use crate::backends::java::gen_bindings::trait_bridge_naming as java_naming;
use crate::backends::kotlin::gen_bindings::to_lower_camel;
use crate::backends::kotlin::gen_native::trait_bridges::{Bridge, param_type};
use crate::backends::kotlin::gen_native::{Records, ReturnKind, classify_return, enum_variants, peel};
use crate::backends::kotlin::template_env;
use crate::backends::kotlin_android::trait_bridge::{CLEAR_METHOD, REGISTER_METHOD, UNREGISTER_METHOD};
use crate::core::ir::{EnumDef, FunctionDef, MethodDef, ParamDef, TypeRef};

/// The call into the facade, converting the enums on the way in and out.
pub(super) fn call(f: &FunctionDef, enums: &[EnumDef], bridge: &str) -> String {
    let args: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            let name = to_lower_camel(&p.name);
            let (ty, wrapped) = peel(&p.ty);
            match ty {
                TypeRef::Named(_) if wrapped || p.optional => format!("{name}?.toJava()"),
                TypeRef::Named(_) => format!("{name}.toJava()"),
                _ => name,
            }
        })
        .collect();
    let call = format!("{bridge}.{}({})", to_lower_camel(&f.name), args.join(", "));
    let Ok(ret) = classify_return(&f.return_type, enums, &Records::default()) else {
        return call;
    };
    match ret.kind {
        ReturnKind::Enum(en) if ret.optional => format!("{call}.orElse(null)?.let(::{})", from_java_name(&en.name)),
        ReturnKind::Enum(en) => format!("{}({call})", from_java_name(&en.name)),
        _ if ret.optional => format!("{call}.orElse(null)"),
        _ => call,
    }
}

fn from_java_name(enum_name: &str) -> String {
    format!("{}FromJava", to_lower_camel(enum_name))
}

/// The private converters for every enum `functions` pass or return.
pub(super) fn enum_helpers(functions: &[&FunctionDef], enums: &[EnumDef], java_package: &str) -> String {
    let mut taken = BTreeSet::new();
    let mut returned = BTreeSet::new();
    for f in functions {
        for p in &f.params {
            if let (TypeRef::Named(name), _) = peel(&p.ty) {
                taken.insert(name.as_str());
            }
        }
        if let (TypeRef::Named(name), _) = peel(&f.return_type) {
            returned.insert(name.as_str());
        }
    }

    let mut out = String::new();
    for en in enums.iter().filter(|en| taken.contains(en.name.as_str())) {
        out.push_str(&format!(
            "private fun {name}.toJava(): {java_package}.{name} = {java_package}.{name}.fromValue(\n    \
             when (this) {{\n",
            name = en.name,
        ));
        for (entry, wire) in enum_variants(en) {
            out.push_str(&format!("        {}.{entry} -> \"{wire}\"\n", en.name));
        }
        out.push_str("    },\n)\n\n");
    }
    for en in enums.iter().filter(|en| returned.contains(en.name.as_str())) {
        out.push_str(&format!(
            "private fun {from}(value: {java_package}.{name}): {name} = when (value.value) {{\n",
            from = from_java_name(&en.name),
            name = en.name,
        ));
        for (entry, wire) in enum_variants(en) {
            out.push_str(&format!("    \"{wire}\" -> {}.{entry}\n", en.name));
        }
        out.push_str(&format!(
            "    else -> throw IllegalStateException(\"unknown {} value: ${{value.value}}\")\n}}\n\n",
            en.name
        ));
    }
    out
}

/// The `actual` `<Trait>Bridge` objects. Each hands the Java bridge a proxy of its `I<Trait>`, so
/// the Kotlin side does not restate the Java signatures.
pub(super) fn bridges(bridges: &[Bridge<'_>], java_package: &str) -> String {
    if bridges.is_empty() {
        return String::new();
    }
    let mut out: String = bridges.iter().map(|bridge| object(bridge, java_package)).collect();
    out.push_str(&template_env::render(
        "trait_bridge_jvm_runtime.jinja",
        crate::alef_context! {},
    ));
    out
}

fn object(bridge: &Bridge<'_>, java_package: &str) -> String {
    let pascal = java_naming::trait_pascal(&bridge.trait_def.name);
    let mut arms = Vec::new();
    let mut arm = |name: &str, body: String| arms.push(crate::alef_context! { name => name, body => body });
    if bridge.has_lifecycle() {
        for name in ["name", "version"] {
            arm(name, format!("impl.{name}()"));
        }
        for name in ["initialize", "shutdown"] {
            arm(name, format!("impl.{name}().let {{ null }}"));
        }
    }
    let methods = bridge.methods();
    for method in &methods {
        arm(&method.name, call_arm(bridge, method));
    }
    let has_optional_methods = methods.iter().any(|method| method.has_default_impl);
    if has_optional_methods {
        let provided: String = methods
            .iter()
            .filter(|method| bridge.is_optional(method))
            .map(|method| {
                format!(
                    "\"{}\" -> impl is {}; ",
                    method.name,
                    bridge.optional_interface_name(method)
                )
            })
            .collect();
        arm("provides", format!("when (args[0]) {{ {provided}else -> true }}"));
    }
    template_env::render(
        "trait_bridge_jvm.jinja",
        crate::alef_context! {
            trait_name => &bridge.trait_def.name,
            object => bridge.object_name(),
            interface => bridge.interface_name(),
            adapter => format!("adapt{}", bridge.trait_def.name),
            java_bridge => format!("{java_package}.{}", java_naming::bridge_class_name(&pascal)),
            java_interface => format!("{java_package}.I{pascal}"),
            java_register => java_naming::register_method_name(&pascal),
            java_unregister => bridge.config.unregister_fn.as_ref()
                .map(|_| java_naming::unregister_method_name(&pascal)),
            java_clear => bridge.config.clear_fn.as_deref().map(java_naming::clear_method_name),
            register_method => REGISTER_METHOD,
            unregister_method => UNREGISTER_METHOD,
            clear_method => CLEAR_METHOD,
            register_params => bridge.register_params(),
            name_arg => if bridge.has_lifecycle() { "" } else { ", name" },
            has_optional_methods => has_optional_methods,
            arms => arms,
        },
    )
}

/// The body of the proxy's branch for `method`.
fn call_arm(bridge: &Bridge<'_>, method: &MethodDef) -> String {
    let args: Vec<String> = method
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| argument(param, index))
        .collect();
    let host = if bridge.is_optional(method) {
        format!("(impl as {})", bridge.optional_interface_name(method))
    } else {
        "impl".to_string()
    };
    let call = format!("{host}.{}({})", to_lower_camel(&method.name), args.join(", "));
    let writes_back = crate::codegen::generators::trait_bridge::writeback_param(method, &Default::default()).is_some();
    let returns = match &method.return_type {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    match returns {
        TypeRef::Unit if writes_back => format!("alefBridgeRead({call}, method)"),
        TypeRef::Unit => format!("{call}.let {{ null }}"),
        TypeRef::Named(_) | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) => {
            format!("alefBridgeRead({call}, method)")
        }
        _ => format!("alefBridgeConvert({call}, method)"),
    }
}

/// The Java argument at `index` as the type the common interface takes.
fn argument(param: &ParamDef, index: usize) -> String {
    let host = param_type(param);
    let (base, optional) = host
        .strip_suffix('?')
        .map_or((host.as_str(), false), |base| (base, true));
    let value = format!("args[{index}]");
    let nullable = if optional { "?" } else { "" };
    match base {
        "String" if optional => format!("{value}?.let(::alefBridgeText)"),
        "String" => format!("alefBridgeText({value})"),
        "ByteArray" | "Boolean" => format!("{value} as {base}{nullable}"),
        _ => format!("({value} as Number{nullable}){nullable}.to{base}()"),
    }
}
