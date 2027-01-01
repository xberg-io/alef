//! Binding enums that mirror a core enum with host-owned, feature-gated variants.
//!
//! Each gated variant carries the core variant's `#[cfg(...)]`, so a build without the feature has no
//! such variant and the host's own parser rejects its value.

use crate::core::ir::{EnumDef, EnumVariant};

/// The `cfg` a mirror of `variant` is declared and matched under. A foreign crate's gate names a
/// feature the binding crate does not declare, so only a host-owned gate is repeated.
pub(crate) fn host_variant_cfg(variant: &EnumVariant, is_host_enum: bool) -> Option<&str> {
    variant.cfg.as_deref().filter(|_| is_host_enum)
}

/// [`host_variant_cfg`] of the variant of `enum_def` named `name`.
pub(crate) fn host_variant_cfg_of<'a>(enum_def: &'a EnumDef, name: &str, core_import: &str) -> Option<&'a str> {
    let is_host_enum = crate::codegen::cfg::is_host_owned_rust_path(core_import, &enum_def.rust_path);
    enum_def
        .variants
        .iter()
        .find(|variant| variant.name == name)
        .and_then(|variant| host_variant_cfg(variant, is_host_enum))
}

/// Rewrite each keyword default `None => Enum::Variant }` that names a gated variant, so a build
/// without its feature takes the enum's own default.
pub(crate) fn gate_variant_defaults(mut code: String, enums: &[EnumDef], core_import: &str) -> String {
    for enum_def in enums {
        for variant in &enum_def.variants {
            let Some(cfg) = host_variant_cfg_of(enum_def, &variant.name, core_import) else {
                continue;
            };
            let value = format!("{}::{}", enum_def.name, variant.name);
            let fallback = format!("{}::default()", enum_def.name);
            code = code.replace(
                &format!("None => {value} }}"),
                &format!("None => {{ #[cfg({cfg})] let value = {value}; #[cfg(not({cfg}))] let value = {fallback}; value }} }}"),
            );
        }
    }
    code
}

/// `#[cfg(..)] ` for `cfg`, or nothing.
pub(crate) fn cfg_prefix(cfg: Option<&str>) -> String {
    cfg.map(|cfg| format!("#[cfg({cfg})] ")).unwrap_or_default()
}

/// The `cfg` of each variant's turn as the default: the first candidate that is compiled in wins.
/// `candidates` is in order of preference and pairs each with its own `cfg`.
pub(crate) fn default_cascade<T: Copy>(candidates: &[(T, Option<&str>)]) -> Vec<(T, Option<String>)> {
    let mut cascade = Vec::new();
    let mut earlier: Vec<&str> = Vec::new();
    for &(candidate, own) in candidates {
        let guard = match (own, earlier.as_slice()) {
            (own, []) => own.map(str::to_string),
            (None, earlier) => Some(format!("not(any({}))", earlier.join(", "))),
            (Some(own), earlier) => Some(format!("all({own}, not(any({})))", earlier.join(", "))),
        };
        cascade.push((candidate, guard));
        let Some(own) = own else { break };
        earlier.push(own);
    }
    cascade
}

/// An enum declaration for an attribute macro such as `#[napi(string_enum)]`, which names every
/// variant it is given: rustc hands it the item with the variants' `#[cfg]`s still in place. A chain
/// of `macro_rules!`, one step per variant, drops the disabled variants before the macro sees them.
///
/// `id` is unique among the crate's enums, `header` is everything up to the opening brace, and each
/// variant is its `cfg` and its declaration, ending in a comma.
pub(crate) fn declare_for_attribute_macro(id: &str, header: &str, variants: &[(Option<&str>, String)]) -> String {
    if variants.iter().all(|(cfg, _)| cfg.is_none()) {
        let body: Vec<&str> = variants.iter().map(|(_, text)| text.as_str()).collect();
        return format!("{header} {{\n{}\n}}", body.join("\n"));
    }
    let steps: Vec<minijinja::Value> = variants
        .iter()
        .enumerate()
        .rev()
        .map(|(index, (cfg, text))| {
            let next = if index + 1 == variants.len() {
                format!("__alef_{id}_declare")
            } else {
                format!("__alef_{id}_variant_{}", index + 1)
            };
            crate::alef_context! { index => index, next => next, cfg => cfg, text => text }
        })
        .collect();
    crate::codegen::template_env::render(
        "generators/enums/cfg_variant_chain.jinja",
        crate::alef_context! { id => id, header => header, steps => steps },
    )
}
