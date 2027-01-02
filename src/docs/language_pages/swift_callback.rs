//! A Swift trait bridge method is documented as the protocol requirement a host type implements,
//! whose types and effects differ from the Rust method it bridges.

use crate::backends::swift::gen_bindings::callback_signature::SwiftCallback;
use crate::core::config::Language;
use crate::core::ir::{ApiSurface, MethodDef};
use crate::docs::descriptions::generate_param_description;
use crate::docs::doc_cleaning::{
    clean_doc_in_api, clean_doc_inline_in_api, demote_headings_to_start_at, extract_param_docs,
};
use crate::docs::examples::{MethodExampleOverride, render_method_example_with_override};
use crate::docs::formatting::escape_table_cell;
use crate::docs::naming::lang_code_fence;
use crate::docs::template_env;
use heck::ToLowerCamelCase;

use super::function_render::{push_errors, push_version_annotation};

pub(super) fn render_swift_callback(
    method: &MethodDef,
    trait_name: &str,
    callback: &SwiftCallback,
    api: &ApiSurface,
    ffi_prefix: &str,
    crate_name: &str,
) -> String {
    let lang = Language::Swift;
    let mut out = template_env::render(
        "heading.jinja",
        crate::alef_context! { marker => "######", title => format!("{}()", callback.name) },
    );
    push_version_annotation(&mut out, &method.version);

    let doc = clean_doc_in_api(&method.doc, lang, api, Some(trait_name), ffi_prefix);
    let doc = demote_headings_to_start_at(&doc, 6);
    if !doc.is_empty() {
        out.push_str(&doc);
        out.push_str("\n\n");
    }

    out.push_str("**Signature:**\n\n");
    out.push_str(&template_env::render(
        "code_block.jinja",
        crate::alef_context! { lang_code => lang_code_fence(lang), body => callback.signature() },
    ));
    out.push('\n');

    let binding = if callback.return_type == "Void" {
        ""
    } else {
        "let result = "
    };
    let effect = if callback.throws { "try " } else { "" };
    let call = callback.call(&trait_name.to_lower_camel_case());
    let example = MethodExampleOverride {
        body: format!("{binding}{effect}{call}"),
    };
    out.push_str(&render_method_example_with_override(
        method,
        trait_name,
        lang,
        ffi_prefix,
        Some(&example),
        api,
    ));

    if !callback.params.is_empty() {
        let param_docs = extract_param_docs(&method.doc);
        out.push_str("**Parameters:**\n\n");
        out.push_str("| Name | Type | Required | Description |\n");
        out.push_str("|------|------|----------|-------------|\n");
        for (param, (name, ty)) in method.params.iter().zip(&callback.params) {
            let description = param_docs
                .get(param.name.as_str())
                .map(|text| clean_doc_inline_in_api(text, lang, api, None, ffi_prefix))
                .unwrap_or_else(|| generate_param_description(&param.name, &param.ty));
            out.push_str(&template_env::render(
                "param_row.jinja",
                // A protocol requirement has no default arguments.
                crate::alef_context! {
                    name => escape_table_cell(name),
                    ty => escape_table_cell(ty),
                    required => "Yes",
                    doc => escape_table_cell(&description),
                },
            ));
        }
        out.push('\n');
    }

    if callback.return_type == "Void" {
        out.push_str("**Returns:** No return value.\n\n");
    } else {
        out.push_str(&template_env::render(
            "returns.jinja",
            crate::alef_context! { ty => &callback.return_type },
        ));
        out.push('\n');
    }
    if callback.throws {
        push_errors(
            &mut out,
            method.error_type.as_deref(),
            &method.return_type,
            lang,
            crate_name,
        );
    }
    out
}
