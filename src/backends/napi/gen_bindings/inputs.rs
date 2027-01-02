//! Fallible NAPI input coercions, kept outside shared conversion policy.

use super::containers::ContainerContext;
use crate::codegen::secret_errors::{secret_type_in, value_message};
use crate::core::ir::{ParamDef, TypeRef};
use quote::ToTokens;
use syn::parse::Parser;

#[cfg(test)]
mod tests;

pub(in crate::backends::napi) const INVALID_ARG: &str =
    ".map_err(|error| napi::Error::new(napi::Status::InvalidArg, format!(\"invalid JSON input: {error}\")))";

pub(super) fn invalid_arg(core: &str) -> String {
    invalid_arg_with_error(core, "error")
}

pub(super) fn invalid_serde_arg(core: &str) -> String {
    invalid_arg_with_error(core, "error: serde_json::Error")
}

/// [`INVALID_ARG`] for an input that decodes into `core`.
pub(in crate::backends::napi) fn invalid_input(core: &str) -> String {
    match secret_type_in(core) {
        Some(_) => invalid_arg(core),
        None => INVALID_ARG.to_string(),
    }
}

fn invalid_arg_with_error(core: &str, error: &str) -> String {
    if secret_type_in(core).is_some() {
        let message = value_message(core);
        let binder = error.replacen("error", "_", 1);
        return format!(".map_err(|{binder}| napi::Error::new(napi::Status::InvalidArg, {message:?}))");
    }
    let message = format!("invalid JSON for {core}: {{error}}");
    format!(".map_err(|{error}| napi::Error::new(napi::Status::InvalidArg, format!({message:?})))")
}

fn binding_identifier(local: &syn::Local) -> Option<&syn::Ident> {
    let pattern = match &local.pat {
        syn::Pat::Type(typed) => typed.pat.as_ref(),
        other => other,
    };
    match pattern {
        syn::Pat::Ident(ident) => Some(&ident.ident),
        _ => None,
    }
}

fn input_binding_name(block: &syn::Block, parameter: &ParamDef) -> String {
    let owned = format!("{}_owned", parameter.name);
    if block.stmts.iter().any(|statement| {
        matches!(statement, syn::Stmt::Local(local) if binding_identifier(local).is_some_and(|name| name == &owned))
    }) {
        owned
    } else {
        format!("{}_core", parameter.name)
    }
}

pub(in crate::backends::napi) fn has_inputs(context: Option<&ContainerContext>, params: &[ParamDef]) -> bool {
    context.is_some_and(|context| {
        params.iter().any(|parameter| {
            crate::codegen::str_slices::str_slice_argument(parameter, &parameter.name).is_none()
                && context.rejects_argument(&parameter.ty)
        })
    })
}

/// Whether any parameter needs a binding-side conversion, including the validating integer
/// wrappers that never fail. Distinct from [`has_inputs`], which decides whether the generated
/// function must return `napi::Result`.
/// A string or character slice is lent from the binding's own vector by the shared call-argument
/// path, which this conversion would replace.
fn parameter_needs_conversion(context: &ContainerContext, parameter: &ParamDef) -> bool {
    crate::codegen::str_slices::str_slice_argument(parameter, &parameter.name).is_none()
        && context.needs_input_conversion(&parameter.ty)
}

fn has_input_conversions(context: Option<&ContainerContext>, params: &[ParamDef]) -> bool {
    context.is_some_and(|context| {
        params
            .iter()
            .any(|parameter| parameter_needs_conversion(context, parameter))
    })
}

pub(in crate::backends::napi) fn prepare_bindings(
    generated: String,
    context: Option<&ContainerContext>,
    params: &[ParamDef],
    signature: &[ParamDef],
    required_unwrapped: bool,
) -> String {
    bind_inputs(
        generated,
        context,
        params,
        signature,
        required_unwrapped,
        input_binding_name,
        false,
    )
}

/// Convert fallible inputs ahead of an adapter body. The body comes from a shared adapter
/// template that reads each parameter by its own name (`req.into()`), so the converted value
/// shadows the parameter: the template's `.into()` is then the identity conversion.
pub(in crate::backends::napi) fn prepare_adapter_bindings(
    generated: String,
    context: Option<&ContainerContext>,
    params: &[ParamDef],
) -> String {
    bind_inputs(
        generated,
        context,
        params,
        params,
        true,
        |_, parameter| parameter.name.clone(),
        true,
    )
}

fn bind_inputs(
    generated: String,
    context: Option<&ContainerContext>,
    params: &[ParamDef],
    signature: &[ParamDef],
    required_unwrapped: bool,
    binding_name: impl Fn(&syn::Block, &ParamDef) -> String,
    annotate_core_type: bool,
) -> String {
    let Some(context) = context.filter(|context| has_input_conversions(Some(context), params)) else {
        return generated;
    };
    let mut block: syn::Block =
        syn::parse_str(&format!("{{{generated}}}")).expect("generated input bindings must parse");
    for (parameter, declared) in params.iter().zip(signature) {
        if !parameter_needs_conversion(context, parameter) {
            continue;
        }
        let name = binding_name(&block, parameter);
        let optional_default = declared.optional && !parameter.optional && !required_unwrapped;
        let expression = context.input_expression(parameter, optional_default);
        let mut found = false;
        for statement in &mut block.stmts {
            let syn::Stmt::Local(local) = statement else {
                continue;
            };
            if binding_identifier(local).is_some_and(|identifier| identifier == &name) {
                assert!(!found, "duplicate generated input binding {name}");
                *local.init.as_mut().expect("input binding must have a value").expr =
                    syn::parse_str(&expression).expect("fallible input expression must parse");
                found = true;
            }
        }
        if !found {
            let mutable = if parameter.is_mut { "mut " } else { "" };
            // A borrowed list is collected before the borrow, so its type is not the slice. ~keep
            let annotation = match &parameter.ty {
                TypeRef::Vec(_) if parameter.is_ref && parameter.optional => ": Option<Vec<_>>".to_string(),
                TypeRef::Vec(_) if parameter.is_ref => ": Vec<_>".to_string(),
                _ => annotate_core_type
                    .then(|| context.core_input_type(parameter))
                    .flatten()
                    .map(|ty| format!(": {ty}"))
                    .unwrap_or_default(),
            };
            let added: syn::Block = syn::parse_str(&format!("{{let {mutable}{name}{annotation} = {expression};}}"))
                .expect("fallible input binding must parse");
            block.stmts.splice(0..0, added.stmts);
        }
    }
    block
        .stmts
        .iter()
        .map(|statement| statement.to_token_stream().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

pub(in crate::backends::napi) fn call_args(
    generated: String,
    context: Option<&ContainerContext>,
    params: &[ParamDef],
) -> String {
    let Some(context) = context.filter(|context| has_input_conversions(Some(context), params)) else {
        return generated;
    };
    let arguments = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
        .parse_str(&generated)
        .expect("generated call arguments must parse");
    assert_eq!(
        arguments.len(),
        params.len(),
        "input coercion must examine every actual call argument"
    );
    arguments
        .iter()
        .zip(params)
        .map(|(argument, parameter)| {
            let original = argument.to_token_stream().to_string();
            if !parameter_needs_conversion(context, parameter) {
                return original;
            }
            let core = format!("{}_core", parameter.name);
            if original
                .split(|character: char| !character.is_alphanumeric() && character != '_')
                .any(|word| word == core)
            {
                return original;
            }
            if parameter.optional && parameter.is_ref && matches!(parameter.ty, TypeRef::Vec(_)) {
                let borrow = if parameter.is_mut { "as_deref_mut" } else { "as_deref" };
                return format!("{core}.{borrow}()");
            }
            match (parameter.optional, parameter.is_ref, parameter.is_mut) {
                (true, true, true) => format!("{core}.as_mut()"),
                (true, true, false) => format!("{core}.as_ref()"),
                (false, true, true) => format!("&mut {core}"),
                (false, true, false) => format!("&{core}"),
                _ => core,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(in crate::backends::napi) fn wrap_body(body: String, has_inputs: bool, already_fallible: bool) -> String {
    if has_inputs && !already_fallible {
        format!("Ok({{ {body} }})")
    } else {
        body
    }
}

pub(in crate::backends::napi) fn binding_type(context: Option<&ContainerContext>, ty: &TypeRef) -> TypeRef {
    context.map_or_else(|| ty.clone(), |context| context.binding_type_ref(ty))
}

// ~keep The return type names `serde_json::Error` rather than `Self::Error`: `Self` is the core
// enum, and a variant called `Error` makes `Self::Error` ambiguous (ambiguous_associated_items).
pub(super) fn serde_try_from_impl(binding: &str, core: &str, expression: &str) -> String {
    let error = invalid_arg(core);
    format!(
        "impl TryFrom<{binding}> for {core} {{\n    type Error = serde_json::Error;\n    fn try_from(val: {binding}) -> std::result::Result<Self, serde_json::Error> {{\n        {expression}\n    }}\n}}\n\
         impl {binding} {{\n    fn try_into_core(self) -> napi::Result<{core}> {{\n        <{core} as TryFrom<Self>>::try_from(self){error}\n    }}\n}}\n"
    )
}

/// [`serde_try_from_impl`] for a JSON wrapper, which also carries why its core value could not be
/// serialized.
pub(super) fn wrapper_try_from_impl(binding: &str, core: &str, expression: &str) -> String {
    let expression = format!(
        "match val.1 {{\n            Some(reason) => Err(serde::de::Error::custom(reason)),\n            \
         None => {expression},\n        }}"
    );
    serde_try_from_impl(binding, core, &expression)
}

pub(in crate::backends::napi) fn fallible_callback_return(expression: &str, failure: &str) -> String {
    format!("let __result = match {expression} {{ Ok(value) => value, Err(e) => {{ {failure} }} }};")
}
