use super::bridge_error::result_type;
use super::default_construction::EnumKinds;
use super::extern_block::{constructor_fields, constructor_rejects, emits_constructor};
use super::type_bridge::constructor_param_type;
use crate::backends::swift::naming::{constructor_history_symbol, swift_rust_shim_ident};
use crate::core::ir::{FieldDef, TypeDef};
use heck::ToSnakeCase;
use std::collections::HashSet;

pub(super) struct ConstructorSignature<'a> {
    pub rust_name: String,
    pub fields: Vec<&'a FieldDef>,
    is_initializer: bool,
    swift_name: Option<&'static str>,
}

pub(super) fn signatures<'a>(owner: &'a TypeDef, fields: &[&'a FieldDef]) -> Vec<ConstructorSignature<'a>> {
    let has_legacy = !owner.legacy_constructor_fields().is_empty();
    let mut signatures = Vec::new();
    if has_legacy {
        signatures.push(ConstructorSignature {
            rust_name: "new".into(),
            fields: recorded_fields(owner.legacy_constructor_fields(), fields),
            is_initializer: true,
            swift_name: None,
        });
    }
    let recorded = owner
        .constructor_history()
        .iter()
        .map(|signature| recorded_fields(signature, fields));
    let mut distinct: Vec<Vec<&'a FieldDef>> = Vec::new();
    for candidate in recorded.chain(std::iter::once(fields.to_vec())) {
        // Excluding a field from Swift alone can reduce a recorded signature to a later one, and
        // declaring both would redeclare the initializer.
        if !distinct.iter().any(|seen| {
            seen.iter()
                .map(|field| &field.name)
                .eq(candidate.iter().map(|field| &field.name))
        }) {
            distinct.push(candidate);
        }
    }
    for (index, fields) in distinct.into_iter().enumerate() {
        let base = if has_legacy { "new_with_fields" } else { "new" };
        signatures.push(ConstructorSignature {
            rust_name: if index == 0 {
                base.into()
            } else {
                constructor_history_symbol(index)
            },
            fields,
            is_initializer: !has_legacy,
            swift_name: (has_legacy && index != 0).then_some("new_with_fields"),
        });
    }
    signatures
}

pub(super) fn validate(owner: &TypeDef, fields: &[&FieldDef]) -> anyhow::Result<()> {
    for name in owner
        .legacy_constructor_fields()
        .iter()
        .chain(owner.constructor_history().iter().flatten())
    {
        anyhow::ensure!(
            fields.iter().any(|field| field.name == *name),
            "Swift legacy constructor field {}.{name} is not exposed",
            owner.name
        );
    }
    for index in 1..=owner.constructor_history().len() {
        let symbol = constructor_history_symbol(index);
        let method_collision = owner
            .methods
            .iter()
            .any(|method| swift_rust_shim_ident(&method.name.to_snake_case()) == symbol);
        let field_collision = owner
            .fields
            .iter()
            .any(|field| swift_rust_shim_ident(&field.name.to_snake_case()) == symbol);
        anyhow::ensure!(
            !method_collision && !field_collision,
            "Swift DTO {} constructor history symbol `{symbol}` conflicts with an emitted method or getter",
            owner.name
        );
    }
    Ok(())
}

fn recorded_fields<'a>(signature: &[String], fields: &[&'a FieldDef]) -> Vec<&'a FieldDef> {
    signature
        .iter()
        .map(|name| {
            *fields
                .iter()
                .find(|field| &field.name == name)
                .expect("validated Swift constructor history field")
        })
        .collect()
}

pub(super) fn emit_externs(
    owner: &TypeDef,
    exclude_fields: &HashSet<String>,
    configured_features: &HashSet<&str>,
    enum_kinds: EnumKinds<'_, '_>,
) -> String {
    let mut output = String::new();
    // The wrapper gets no `impl` block for a type without fields, so nothing may be declared.
    if owner.fields.is_empty() {
        return output;
    }
    let fields = constructor_fields(owner, exclude_fields, configured_features);
    for signature in signatures(owner, &fields) {
        // Gate each signature on its own fields, exactly as the wrapper `fn` is gated: a field
        // that blocks the canonical constructor must not remove the recorded ones.
        let mut sliced = owner.clone();
        sliced.fields = signature.fields.iter().map(|field| (*field).clone()).collect();
        if !emits_constructor(&sliced, exclude_fields, configured_features, enum_kinds) {
            continue;
        }
        let parameters = signature
            .fields
            .iter()
            .map(|field| {
                let ty = constructor_param_type(field);
                let name = swift_rust_shim_ident(&field.name.to_snake_case());
                format!("{name}: {ty}")
            })
            .collect::<Vec<_>>();
        // swift-bridge 0.1.59 emits an initializer that does not compile for a `Result`, so a
        // constructor that can reject its input is a throwing static function instead. ~keep
        let rejects = constructor_rejects(&signature.fields);
        let is_initializer = signature.is_initializer && !rejects;
        // Swift calls it `new`, as it does without a history, whatever its Rust symbol is. ~keep
        let swift_name = signature
            .swift_name
            .or((rejects && signature.is_initializer).then_some("new"));
        if is_initializer {
            output.push_str(&crate::backends::swift::template_env::render(
                "extern_init_attr.jinja",
                crate::alef_context! {},
            ));
        }
        let return_type = if rejects {
            result_type(&owner.name)
        } else {
            owner.name.clone()
        };
        output.push_str(&crate::backends::swift::template_env::render(
            "extern_fn_new.jinja",
            crate::alef_context! {
                params => parameters.join(", "), return_type => return_type,
                constructor_name => signature.rust_name,
                associated_type => if is_initializer { None } else { Some(&owner.name) },
                swift_name => swift_name,
            },
        ));
    }
    output
}
