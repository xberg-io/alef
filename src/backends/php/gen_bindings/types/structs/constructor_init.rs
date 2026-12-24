//! Field initialisers for the `#[php(constructor)] pub fn new(...)` a PHP-mirrored struct gets.
//!
//! Split out of `structs.rs` so the rule deciding what a field the constructor *cannot accept as
//! a parameter* is initialised with lives in one place, next to the tests that pin it.

use std::borrow::Cow;

use ahash::{AHashMap, AHashSet};

use super::php_field_can_be_constructor_param;
use crate::core::ir::{DefaultValue, FieldDef, TypeDef, TypeRef};

pub(crate) fn php_binding_keeps_field(field: &FieldDef, never_skip_cfg_field_names: &[String]) -> bool {
    !field.binding_excluded && (field.cfg.is_none() || never_skip_cfg_field_names.contains(&field.name))
}

fn php_binding_keeps_carried_field(field: &FieldDef, never_skip_cfg_field_names: &[String]) -> bool {
    php_binding_keeps_field(field, never_skip_cfg_field_names)
        || crate::codegen::skipped_fields::is_carried_skipped_field(field)
}

pub(crate) fn php_binding_type<'a>(typ: &'a TypeDef, never_skip_cfg_field_names: &[String]) -> Cow<'a, TypeDef> {
    if typ
        .fields
        .iter()
        .all(|field| php_binding_keeps_carried_field(field, never_skip_cfg_field_names))
    {
        return Cow::Borrowed(typ);
    }
    let mut binding_type = typ.clone();
    binding_type
        .fields
        .retain(|field| php_binding_keeps_carried_field(field, never_skip_cfg_field_names));
    Cow::Owned(binding_type)
}

/// Starting point for the local the generated constructor binds the core type's `Default` to, so
/// a constructor that omits several fields reads them all off one delegating call instead of one
/// call per field. Only a starting point: [`core_defaults_local`] lengthens it until it cannot
/// collide, because a consumer crate's identifiers are adversarial input and no fixed prefix is a
/// guarantee. ~keep
const CORE_DEFAULTS_BASE: &str = "__alef_core_defaults";

/// Every identifier that is, or could become, a binding in the generated constructor's scope,
/// excluding the names minted for positional fields (see [`php_constructor_param_name`]).
///
/// Deliberately a superset of what any single constructor shape emits — the raw field name (used
/// by the shorthand initialiser), the PHP parameter name, and the `*_core` / `*_core_result`
/// locals the `Vec<Named>` let-binding template introduces — computed for *every* field rather
/// than only the ones this shape turns into parameters. Narrowing it to the exact emitted set
/// would re-couple the reservation to the parameter filter, so a later change to that filter
/// could reintroduce a collision without touching this function. ~keep
fn declared_constructor_identifiers(typ: &TypeDef) -> AHashSet<String> {
    let mut reserved = AHashSet::new();
    for field in typ.fields.iter().filter(|f| !f.binding_excluded) {
        let php_param_name = crate::codegen::naming::to_php_name(&field.name);
        reserved.insert(format!("{php_param_name}_core_result"));
        reserved.insert(format!("{php_param_name}_core"));
        reserved.insert(php_param_name);
        reserved.insert(field.name.clone());
    }
    reserved
}

/// The index a positional (tuple-struct) field's IR name encodes, or `None` for a named field.
///
/// The extractor spells a tuple struct's unnamed field `_0` (`_1`, … in variants), a placeholder
/// for the position rather than a Rust field name. `to_php_name` strips the underscore and leaves
/// a bare index, so the constructor must not pass the IR name through it. ~keep
fn positional_field_index(name: &str) -> Option<usize> {
    name.strip_prefix('_').unwrap_or(name).parse().ok()
}

/// True for the IR name of a positional (tuple-struct) field: `_0`, `_1`, …
///
/// The extractor gives a tuple struct's unnamed field the position as its name. That name is a
/// legal PHP property name (`$_0`), but `to_php_name` cannot produce it: lower-camel casing drops
/// the leading underscore and leaves the bare index `0`. ~keep
pub(crate) fn is_positional_field_name(name: &str) -> bool {
    positional_field_index(name).is_some()
}

/// The PHP property name a struct field is exposed under.
///
/// Named fields keep the `to_php_name` casing every property and stub already uses. A positional
/// field is exposed under the mirror struct's raw `_0`: that is the name `#[php(prop)]` and the
/// getter-backed stub must both use, and it is a legal PHP property name, unlike the bare `0`
/// `to_php_name` yields (#1086). ~keep
pub(crate) fn php_property_name(field: &FieldDef) -> String {
    if is_positional_field_name(&field.name) {
        return field.name.clone();
    }
    crate::codegen::naming::to_php_name(&field.name)
}

/// PHP parameter names for `typ`'s positional fields, keyed by their IR field name.
///
/// A positional field has no host name to reuse, so it gets a deterministic one derived from its
/// position — `value` for the first, `value{index}` for the rest — which is a valid identifier in
/// both the generated Rust and the PHP stub. `declared` supplies the names already spoken for by
/// named fields and generated locals; a numeric suffix resolves a collision with any of them. The
/// allocation walks `typ.fields` in declaration order so the result never depends on hash order,
/// and each chosen name joins the taken set so two positional fields cannot land on the same one.
/// The suffix is digits rather than `_` because the caller's `to_php_name` round-trip drops a
/// trailing underscore and would silently reintroduce the collision. ~keep
fn positional_param_names<'a>(typ: &'a TypeDef, declared: &AHashSet<String>) -> AHashMap<&'a str, String> {
    let mut taken = declared.clone();
    let mut names = AHashMap::new();
    for field in &typ.fields {
        let Some(index) = positional_field_index(&field.name) else {
            continue;
        };
        let base = if index == 0 {
            "value".to_string()
        } else {
            format!("value{index}")
        };
        let mut candidate = base.clone();
        let mut suffix = 2;
        while taken.contains(candidate.as_str()) {
            candidate = format!("{base}{suffix}");
            suffix += 1;
        }
        taken.insert(candidate.clone());
        names.insert(field.name.as_str(), candidate);
    }
    names
}

/// The PHP parameter name for one constructor field.
///
/// Named fields keep `to_php_name`, unchanged. A positional field gets a generated name because
/// its IR name is an index: emitting it verbatim produced `fn new(0: &Child)`, which is not a Rust
/// identifier, so the generated extension crate did not compile (#1082). ~keep
pub(crate) fn php_constructor_param_name(typ: &TypeDef, field: &FieldDef) -> String {
    if positional_field_index(&field.name).is_none() {
        return crate::codegen::naming::to_php_name(&field.name);
    }
    let declared = declared_constructor_identifiers(typ);
    positional_param_names(typ, &declared)
        .remove(field.name.as_str())
        .expect("every positional field is assigned a constructor parameter name")
}

/// [`declared_constructor_identifiers`] plus the names minted for positional fields, so
/// [`core_defaults_local`] cannot shadow a generated parameter either.
fn reserved_constructor_identifiers(typ: &TypeDef) -> AHashSet<String> {
    let mut reserved = declared_constructor_identifiers(typ);
    let generated = positional_param_names(typ, &reserved);
    reserved.extend(generated.into_values());
    reserved
}

/// The name of the local holding `<Self as Default>::default()`, chosen so it cannot shadow any
/// parameter or local in the generated constructor.
///
/// A fixed name would be a convention, not a guarantee: if a consumer field or parameter ever
/// spelled it, the `let` would shadow the parameter and `Self { .. }` would bind the wrong value
/// at the wrong type — silently, because the shadowed binding still type-checks whenever the
/// types happen to agree. Appending `_` terminates because the reserved set is finite. ~keep
pub(super) fn core_defaults_local(typ: &TypeDef) -> String {
    let reserved = reserved_constructor_identifiers(typ);
    let mut local = CORE_DEFAULTS_BASE.to_string();
    while reserved.contains(local.as_str()) {
        local.push('_');
    }
    local
}

/// The `Self { .. }` initialiser list for the named constructor, plus the statement it needs
/// when at least one omitted field is recovered from the core type's `Default`.
///
/// `Debug` is required, not decorative: the refusal tests assert with `expect_err`, whose Ok arm
/// formats the success value into the panic message. Both fields are plain generated-source
/// text, so there is nothing sensitive or large to leak into a failure report. ~keep
#[derive(Debug)]
pub(crate) struct ConstructorInit {
    /// Emitted immediately before `Self { .. }`. Empty when no field needed the recovery, so a
    /// constructor that does not use the local never binds it (and never trips `unused_variables`).
    pub(crate) prelude: String,
    /// Comma-joined `a, b: b_php, c: <core-defaults local>.c`.
    pub(crate) field_inits: String,
}

/// Where a constructor-omitted field's value comes from.
///
/// Every variant is a value alef can defend. `Default::default()` — the unconditional answer this
/// replaced — is defensible only under [`OmittedInit::TypeZero`], where the IR states the default
/// *is* the field type's own zero. Everywhere else it invents a value the source crate never
/// wrote, and the invention is not cosmetic: for an allow-list field the invented value is an
/// empty allow-list, which is the fail-*open* direction (nothing is on the list, so nothing is
/// checked against it). A deny-list fabricated empty fails open too, by denying nothing. Neither
/// is recoverable at runtime, because the caller has no way to see that a value was invented.
/// Anything this enum cannot account for fails generation instead. ~keep
#[derive(Debug, PartialEq, Eq)]
enum OmittedInit {
    /// `DefaultValue::Empty` / `DefaultValue::None`: the IR asserts the default is exactly this
    /// type's zero, so the target-language zero is exact rather than a guess.
    TypeZero,
    /// Read back off `<Self as Default>::default()`, which for a type with a core `Default` is
    /// the delegating impl (see [`classify_omitted_field`]).
    FromCoreDefault,
}

/// How a diagnostic names the type that owns an unrenderable field: the full Rust path when the
/// IR carries one, so the reader is sent to the definition rather than to a bare short name.
fn owning_type_path(typ: &TypeDef) -> &str {
    if typ.rust_path.is_empty() {
        &typ.name
    } else {
        &typ.rust_path
    }
}

/// Decide where a constructor-omitted field's value comes from, or fail generation.
///
/// `<Self as Default>::default()` is safe to read here because PHP emits a *delegating* `Default`
/// impl for every serde-mirrored type whose core type has one (`gen_php_struct` sets
/// `emit_delegating_default_impl` from `typ.has_default`, and PHP passes no
/// `emit_delegating_default_for_types` allow-list, so the impl is always the delegating one).
/// That impl is `<core::T as Default>::default().into()`, so reading a field off it needs no
/// per-field core-to-binding conversion — the whole struct has already been converted.
///
/// `DefaultValue::Unresolved` normally never reaches here: `unreadable_field_default_diagnostics`
/// (`cli::pipeline::generate::validation`) already fails the whole run for it. It does reach here
/// for a crate that suppresses that code, and the delegating read is the right answer then too —
/// alef could not *spell* the value, but the compiled `Default` impl still produces it. ~keep
///
/// `field.optional` is deliberately NOT an exemption. `None` for an omitted `Option` looks
/// principled — it is what an empty `Option` looks like anyway — but the generated stub promises
/// callers only that such a field is "not settable via the constructor" and says nothing about
/// its value, so `None` is a claim no part of the source crate made. The sibling PHP constructor
/// (`codegen::config_gen::php::gen_php_kwargs_constructor`) never invents it either: for an
/// optional field it passes the caller's own `Option` straight through. The one place alef does
/// map optional to `None` (`gen_struct_default_impl`) is guarded by `has_default`, which is the
/// branch above. An omitted `Option` with no `Default` anywhere is the same fabrication as an
/// empty allow-list, wearing a type that makes it look like absence. ~keep
///
/// Nor does alef fall back to `Default::default()` when the type has no `Default` impl: the
/// invented empty value — empty allow-list, empty deny-list, zero limit, null policy — is the
/// fail-open direction for a security control. Hence the bail rather than a synthesised value. ~keep
fn classify_omitted_field(typ: &TypeDef, field: &FieldDef) -> anyhow::Result<OmittedInit> {
    if matches!(field.typed_default, Some(DefaultValue::Empty | DefaultValue::None)) {
        return Ok(OmittedInit::TypeZero);
    }
    if typ.has_default {
        return Ok(OmittedInit::FromCoreDefault);
    }
    anyhow::bail!(
        "php backend: cannot initialise `{type_path}.{field_name}` in the generated \
         `#[php(constructor)] new(...)`: the field's type is not representable as a PHP constructor \
         parameter, and `{type_name}` has no `Default` impl to read the value from. Fix one of:\n  \
         - add `#[derive(Default)]` or `impl Default for {type_name}`;\n  \
         - mark the field `#[alef(skip)]` if PHP callers must never set it;\n  \
         - give the field a PHP-representable type so it becomes a real constructor parameter.",
        type_path = owning_type_path(typ),
        type_name = typ.name,
        field_name = field.name,
    )
}

/// True for a field type that `gen_php_function_params` (`helpers/params.rs`) renders as a
/// by-reference `#[php_class]` parameter — a bare `Named` (or `Optional<Named>`) type that is
/// neither an enum (moved as an owned PHP `string`) nor opaque (bridged separately). Such a
/// param is a *reference* to the caller's already-constructed mirror object, so the field
/// initialiser must `.clone()` it rather than move it. ~keep
fn is_named_struct_by_ref(ty: &TypeRef, enum_names: &AHashSet<String>, opaque_types: &AHashSet<String>) -> bool {
    match ty {
        TypeRef::Named(name) => !enum_names.contains(name.as_str()) && !opaque_types.contains(name.as_str()),
        TypeRef::Optional(inner) => is_named_struct_by_ref(inner, enum_names, opaque_types),
        _ => false,
    }
}

fn bare_serde_default_field_init(
    owner_name: &str,
    field: &FieldDef,
    php_param_name: &str,
    enum_names: &AHashSet<String>,
    parameter_is_optional: bool,
) -> Option<String> {
    if !field.has_bare_serde_enum_default() || !parameter_is_optional {
        return None;
    }
    if matches!(&field.ty, TypeRef::Named(name) if enum_names.contains(name.as_str())) {
        let default_fn = crate::backends::php::gen_bindings::serde_defaults::default_fn_ident(owner_name, &field.name);
        return Some(format!(
            "{}: {php_param_name}.unwrap_or_else(crate::serde_defaults::{default_fn})",
            field.name
        ));
    }
    None
}

/// The initialiser for a field the constructor *does* accept as a parameter, keyed off the same
/// param-name convention `gen_php_function_params` establishes for the parameter list.
///
/// `Vec<Named>` DOES have a `{param}_core` arm here, unlike a stale version of this comment used
/// to claim: `php_field_can_be_constructor_param`'s `Vec` arm now accepts a plain (non-opaque,
/// non-enum) struct element too, not only an opaque or enum one, so the two conditions this
/// comment used to call "mutually exclusive" are not. The sibling constructor in `structs.rs`
/// already emits the `{param}_core` let-binding (`php_vec_named_struct_let_binding.jinja`) for
/// every representable `Vec<Named>` field before this function runs; this arm only has to
/// reference the local it created, by the SAME `{php_param_name}_core` name.
pub(super) fn representable_field_init(
    owner_name: &str,
    field: &FieldDef,
    php_param_name: &str,
    enum_names: &AHashSet<String>,
    opaque_types: &AHashSet<String>,
    parameter_is_optional: bool,
) -> String {
    if let Some(init) =
        bare_serde_default_field_init(owner_name, field, php_param_name, enum_names, parameter_is_optional)
    {
        return init;
    }
    let is_bytes = matches!(&field.ty, TypeRef::Bytes)
        || matches!(&field.ty, TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Bytes));
    if is_bytes {
        if field.optional {
            return format!("{}: {php_param_name}.map(|b| b.0)", field.name);
        }
        return format!("{}: {php_param_name}.0", field.name);
    }
    // Symmetric with the Json GETTER (`ty_is_or_wraps_json` in `types.rs`), which returns a
    // serialized JSON `String` because `serde_json::Value` has no ext-php-rs `FromZval` impl: the
    // constructor takes the SAME `String` shape (`gen_php_function_params`'s `Json` arm) and
    // decodes it back with `serde_json::from_str`. A malformed string is refused with `?` rather
    // than silently defaulted to `Value::Null` -- fabricating a value the PHP caller's own input
    // never specified is exactly what the no-fabrication check exists to prevent, and unlike an
    // OMITTED field (which never runs this function at all) this value came from the caller, not
    // from alef inventing one, so `?`-propagating the real parse error is the honest outcome, not
    // an over-refusal. `?` type-checks here because `php_field_can_be_constructor_param`'s `Json`
    // arm makes `param_conversion_is_fallible` true for this field, which
    // `gen_struct_methods_impl` (`structs.rs`) reads to wrap the constructor in `PhpResult<Self>`
    // instead of the ordinarily-infallible bare `Self`. ~keep
    if matches!(&field.ty, TypeRef::Json) {
        if field.optional {
            return format!(
                "{}: {php_param_name}.map(|s| serde_json::from_str(&s)).transpose().map_err(|e|                  PhpException::from_message(e.to_string()))?",
                field.name
            );
        }
        return format!(
            "{}: serde_json::from_str(&{php_param_name}).map_err(|e| PhpException::from_message(e.to_string()))?",
            field.name
        );
    }
    if let TypeRef::Vec(inner) = &field.ty
        && let TypeRef::Named(name) = inner.as_ref()
        && !enum_names.contains(name.as_str())
        && !opaque_types.contains(name.as_str())
    {
        return format!("{}: {php_param_name}_core", field.name);
    }
    if crate::backends::php::gen_bindings::helpers::nested_vec_plain_struct_name(&field.ty, opaque_types, enum_names)
        .is_some()
    {
        return format!("{}: {php_param_name}_core", field.name);
    }
    if is_named_struct_by_ref(&field.ty, enum_names, opaque_types) {
        if field.optional {
            // `.cloned()`, not `.map(|v| v.clone())` — same value on `Option<&T>`, but the
            // longer form trips `clippy::map_clone` in the CONSUMER crate this lands in, not in
            // alef. ~keep
            return format!("{}: {php_param_name}.cloned()", field.name);
        }
        if parameter_is_optional {
            return format!("{}: {php_param_name}.cloned().unwrap_or_default()", field.name);
        }
        return format!("{}: {php_param_name}.clone()", field.name);
    }
    if field.name == php_param_name {
        field.name.clone()
    } else {
        format!("{}: {php_param_name}", field.name)
    }
}

/// Build the `Self { .. }` initialiser list for the named constructor.
///
/// Fails when any omitted field's value is unknowable — see [`classify_omitted_field`].
pub(crate) fn gen_constructor_field_inits(
    typ: &TypeDef,
    enum_names: &AHashSet<String>,
    opaque_types: &AHashSet<String>,
    untagged_data_enum_names: &AHashSet<String>,
    never_skip_cfg_field_names: &[String],
    optional_field_names: &AHashSet<&str>,
) -> anyhow::Result<ConstructorInit> {
    let core_defaults = core_defaults_local(typ);
    let mut field_inits: Vec<String> = Vec::new();
    let mut needs_core_defaults = false;

    for field in typ
        .fields
        .iter()
        .filter(|field| php_binding_keeps_field(field, never_skip_cfg_field_names))
    {
        if field.cfg.is_some() {
            field_inits.push(format!("{}: Default::default()", field.name));
            continue;
        }
        if php_field_can_be_constructor_param(&field.ty, enum_names, opaque_types, untagged_data_enum_names) {
            let php_param_name = php_constructor_param_name(typ, field);
            if let Some(init) = constructor_extension_init(typ, field, &php_param_name, enum_names, opaque_types) {
                field_inits.push(init);
                continue;
            }
            if crate::codegen::private_accessors::is_private_accessor_field(typ, field) && !field.optional {
                field_inits.push(format!("{}: {php_param_name}.unwrap_or_default()", field.name));
                continue;
            }
            field_inits.push(representable_field_init(
                &typ.name,
                field,
                &php_param_name,
                enum_names,
                opaque_types,
                optional_field_names.contains(field.name.as_str()),
            ));
            continue;
        }
        match classify_omitted_field(typ, field)? {
            OmittedInit::TypeZero => field_inits.push(format!("{}: Default::default()", field.name)),
            OmittedInit::FromCoreDefault => {
                needs_core_defaults = true;
                field_inits.push(format!("{}: {core_defaults}.{}", field.name, field.name));
            }
        }
    }

    field_inits.extend(carried_constructor_inits(typ));

    let prelude = if needs_core_defaults {
        crate::backends::php::template_env::render(
            "php_core_defaults_let_binding.jinja",
            crate::alef_context! { binding => core_defaults.as_str() },
        )
    } else {
        String::new()
    };

    Ok(ConstructorInit {
        prelude,
        field_inits: field_inits.join(", "),
    })
}

/// Initializers for the private storage fields carrying skipped public core fields.
fn carried_constructor_inits(typ: &TypeDef) -> Vec<String> {
    crate::codegen::skipped_fields::carried_skipped_fields(typ)
        .map(|field| {
            format!(
                "{}: ::core::default::Default::default()",
                crate::codegen::skipped_fields::carried_field_name(&field.name)
            )
        })
        .collect()
}

fn constructor_extension_init(
    typ: &TypeDef,
    field: &FieldDef,
    parameter: &str,
    enum_names: &AHashSet<String>,
    opaque_types: &AHashSet<String>,
) -> Option<String> {
    let default = typ.constructor_extension_value(field)?;
    let mut provided = field.clone();
    provided.optional = true;
    let assignment = representable_field_init(&typ.name, &provided, parameter, enum_names, opaque_types, true);
    let supplied = assignment
        .split_once(": ")
        .map_or(assignment.as_str(), |(_, expression)| expression);
    let fallback = match default {
        DefaultValue::BoolLiteral(value) if !field.optional && !matches!(field.ty, TypeRef::Optional(_)) => {
            value.to_string()
        }
        DefaultValue::Empty
            if !field.optional && matches!(field.ty, TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)) =>
        {
            "false".into()
        }
        _ => format!("Self::default().{}", field.name),
    };
    Some(crate::backends::php::template_env::render(
        "php_constructor_extension_init.jinja",
        crate::alef_context! { field => &field.name, parameter => supplied, default => fallback,
            optional => field.optional || matches!(field.ty, TypeRef::Optional(_))
                || (typ.has_default && matches!(field.ty, TypeRef::Duration)),
            lazy => !matches!(default, DefaultValue::BoolLiteral(_)) && !matches!(field.ty, TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)) },
    ).trim_end().to_string())
}

#[cfg(test)]
#[path = "constructor_init/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "constructor_init/runtime_oracle.rs"]
mod runtime_oracle;
