//! The JVM `actual object` of the Multiplatform layout: it calls the Java facade.
//!
//! The common source set declares its own enums, so they are converted to and from the facade's
//! by serde wire value. Every other supported type is the same on both sides. ~keep

use std::collections::BTreeSet;

use crate::backends::kotlin::gen_bindings::to_lower_camel;
use crate::backends::kotlin::gen_native::{Records, ReturnKind, classify_return, enum_variants, peel};
use crate::core::ir::{EnumDef, FunctionDef, TypeRef};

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
