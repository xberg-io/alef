//! Repair flutter_rust_bridge-generated Rust for optional trait-bridge callbacks.
//!
//! FRB 2.13 does not understand `Option<impl Fn(...) -> DartFnFuture<T>>` on the Rust side of a
//! function parameter even though its Dart side generates nullable function parameters and a
//! matching `sse_encode_opt_box_autoadd_DartFn_...` encoder. It emits the placeholder type
//! `DART_FN_RUST_API_TYPE_NOT_USED` in the wire decoder and duplicate placeholder `SseDecode` /
//! `SseEncode` impls, so the generated crate does not compile.
//!
//! The fix rewrites each placeholder decode to decode `Option<DartOpaque>` and map the present
//! callback through the already-generated `decode_DartFn_<signature>` helper, then drops the
//! placeholder impl blocks. The callback signature is read from the factory function in `lib.rs`
//! so the rewrite is tied to the declaration rather than to a spelling in the generated output.

use std::collections::HashMap;

use quote::ToTokens;
use syn::{FnArg, Item};

const PLACEHOLDER: &str = "DART_FN_RUST_API_TYPE_NOT_USED";

/// Rewrite FRB's broken `Option<impl Fn(...) -> DartFnFuture<...>>` wire decoders using the
/// callback signatures declared in `lib_rs_source`.
pub fn repair_optional_dart_fn_callbacks(lib_rs_source: &str, frb_generated_source: &str) -> String {
    if !frb_generated_source.contains(PLACEHOLDER) {
        return frb_generated_source.to_string();
    }
    let declarations = parse_optional_callback_declarations(lib_rs_source);
    if declarations.is_empty() {
        return frb_generated_source.to_string();
    }
    let decoders = parse_decode_helpers(frb_generated_source);
    let lines = rewrite_wire_lines(frb_generated_source, &declarations, &decoders);
    remove_placeholder_impls(&lines)
}

/// `factory function -> parameter name -> (normalized parameter list, normalized return type)`.
fn parse_optional_callback_declarations(lib_rs_source: &str) -> HashMap<String, HashMap<String, (String, String)>> {
    let Ok(file) = syn::parse_file(lib_rs_source) else {
        return HashMap::new();
    };
    let mut out: HashMap<String, HashMap<String, (String, String)>> = HashMap::new();
    for item in file.items {
        let Item::Fn(function) = item else {
            continue;
        };
        let factory = function.sig.ident.to_string();
        for input in function.sig.inputs {
            let FnArg::Typed(typed) = input else {
                continue;
            };
            let syn::Pat::Ident(ident) = &*typed.pat else {
                continue;
            };
            let type_text = typed.ty.to_token_stream().to_string();
            if let Some((params, ret)) = parse_optional_fn_type(&type_text) {
                out.entry(factory.clone())
                    .or_default()
                    .insert(ident.ident.to_string(), (params, ret));
            }
        }
    }
    out
}

/// Pull `params` and `ret` out of `Option<impl Fn(params) -> DartFnFuture<ret> + ...>`.
fn parse_optional_fn_type(type_text: &str) -> Option<(String, String)> {
    let normalized = normalize_type(type_text);
    let inner = normalized.strip_prefix("Option<")?.strip_suffix('>')?;
    parse_impl_fn_type(inner)
}

/// Pull `params` and `ret` out of `implFn(params)->DartFnFuture<ret>...`.
fn parse_impl_fn_type(normalized: &str) -> Option<(String, String)> {
    let after = normalized.strip_prefix("implFn(")?;
    let close_paren = matching_close(after, '(', ')')?;
    let params = normalize_type(&after[..close_paren]);
    let tail = &after[close_paren + 1..];
    let tail = tail
        .strip_prefix("->DartFnFuture<")
        .or_else(|| tail.strip_prefix("->flutter_rust_bridge::DartFnFuture<"))?;
    let close_angle = matching_close(tail, '<', '>')?;
    let ret = normalize_type(&tail[..close_angle]);
    Some((params, ret))
}

/// Match a closing delimiter inside `text` (which starts just after the opening delimiter).
fn matching_close(text: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 1usize;
    for (index, ch) in text.char_indices() {
        if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

fn normalize_type(text: &str) -> String {
    let compact: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact.replace("crate::", "")
}

/// Map `(params, ret)` back to the generated `decode_DartFn_<suffix>` helper name.
fn parse_decode_helpers(frb_generated_source: &str) -> HashMap<(String, String), String> {
    let mut out = HashMap::new();
    let mut rest = frb_generated_source;
    while let Some(start) = rest.find("fn decode_DartFn_") {
        let after = &rest[start + "fn ".len()..];
        let Some(paren) = after.find('(') else {
            break;
        };
        let name = after[..paren].to_string();
        let after_params = &after[paren..];
        let Some(arrow) = after_params.find(") -> ") else {
            rest = &after[paren + 1..];
            continue;
        };
        let return_part = &after_params[arrow + ") -> ".len()..];
        let body_start = return_part.find('{').unwrap_or(return_part.len());
        let return_text = return_part[..body_start].trim();
        if let Some((params, ret)) = parse_impl_fn_type(&normalize_type(return_text)) {
            out.insert((params, ret), name.clone());
        }
        rest = &after_params[arrow + ") -> ".len()..];
    }
    out
}

fn rewrite_wire_lines(
    source: &str,
    declarations: &HashMap<String, HashMap<String, (String, String)>>,
    decoders: &HashMap<(String, String), String>,
) -> Vec<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut out = Vec::new();
    let mut current_factory: Option<String> = None;
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        if let Some(factory) = wire_factory_name(line) {
            current_factory = Some(factory);
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("let api_") && trimmed.contains('=') {
            let mut end = index;
            let mut combined = line.to_string();
            while !combined.contains(';') && end + 1 < lines.len() {
                end += 1;
                combined.push(' ');
                combined.push_str(lines[end].trim());
            }
            if combined.contains(PLACEHOLDER)
                && let Some(replacement) =
                    replacement_for_line(&combined, current_factory.as_deref(), declarations, decoders)
            {
                out.extend(replacement.lines().map(str::to_string));
                index = end + 1;
                continue;
            }
        }
        out.push(line.to_string());
        index += 1;
    }
    out
}

fn wire_factory_name(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix("fn wire__crate__")?;
    let factory = rest.split('(').next()?;
    factory.strip_suffix("_impl").map(str::to_string)
}

fn replacement_for_line(
    line: &str,
    factory: Option<&str>,
    declarations: &HashMap<String, HashMap<String, (String, String)>>,
    decoders: &HashMap<(String, String), String>,
) -> Option<String> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix("let ")?;
    let variable = rest.split(" = ").next()?;
    let param = variable.strip_prefix("api_")?;
    let (params, ret) = factory
        .and_then(|name| declarations.get(name))
        .and_then(|params| params.get(param))?;
    let decoder = decoders.get(&(params.clone(), ret.clone()))?;
    let indent = &line[..line.len() - trimmed.len()];
    Some(format!(
        "{indent}let {variable} = if <bool>::sse_decode(&mut deserializer) {{\n\
         {indent}    let __alef_opaque = <flutter_rust_bridge::DartOpaque>::sse_decode(&mut deserializer);\n\
         {indent}    Some({decoder}(__alef_opaque))\n\
         {indent}}} else {{\n\
         {indent}    None\n\
         {indent}}};"
    ))
}

fn remove_placeholder_impls(lines: &[String]) -> String {
    let mut out = Vec::with_capacity(lines.len());
    let mut skipping = false;
    let mut depth = 0i32;
    for line in lines {
        let trimmed = line.trim_start();
        if !skipping
            && (trimmed.starts_with("impl SseDecode for Option<DART_FN_RUST_API_TYPE_NOT_USED> {")
                || trimmed.starts_with("impl SseEncode for Option<DART_FN_RUST_API_TYPE_NOT_USED> {"))
        {
            skipping = true;
            depth = 0;
        }
        if skipping {
            depth += line.chars().filter(|&ch| ch == '{').count() as i32;
            depth -= line.chars().filter(|&ch| ch == '}').count() as i32;
            if depth <= 0 {
                skipping = false;
            }
            continue;
        }
        out.push(line.clone());
    }
    let mut result = out.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIB_RS: &str = r#"
pub struct Callbacks;
pub fn create_renderer_dart_impl(
    name: String,
    capabilities: Option<impl Fn(String) -> DartFnFuture<i64> + Send + Sync + 'static>,
) -> RendererDartImpl {
    todo!()
}
"#;

    const FRB_GENERATED_RS: &str = r#"fn decode_DartFn_Inputs_String_Output_i_64_AnyhowException(
    dart_opaque: flutter_rust_bridge::DartOpaque,
) -> impl Fn(crate::String) -> flutter_rust_bridge::DartFnFuture<i64> {
    todo!()
}

fn wire__crate__create_renderer_dart_impl_impl(
    port_: i64,
) {
    let api_name = <String>::sse_decode(&mut deserializer);
    let api_capabilities = <Option<DART_FN_RUST_API_TYPE_NOT_USED>>::sse_decode(&mut deserializer);
}

impl SseDecode for Option<DART_FN_RUST_API_TYPE_NOT_USED> {
    fn sse_decode(deserializer: &mut SseDeserializer) -> Self {
        if (<bool>::sse_decode(deserializer)) {
            return Some(<DART_FN_RUST_API_TYPE_NOT_USED>::sse_decode(deserializer));
        } else {
            return None;
        }
    }
}
"#;

    #[test]
    fn rewrites_optional_callback_decode_to_opaque_and_decode_helper() {
        let out = repair_optional_dart_fn_callbacks(LIB_RS, FRB_GENERATED_RS);
        assert!(!out.contains(PLACEHOLDER), "placeholder must be gone:\n{out}");
        assert!(
            out.contains("let api_capabilities = if <bool>::sse_decode(&mut deserializer) {"),
            "{out}"
        );
        assert!(
            out.contains("Some(decode_DartFn_Inputs_String_Output_i_64_AnyhowException(__alef_opaque))"),
            "{out}"
        );
        assert!(!out.contains("impl SseDecode for Option<DART_FN"), "{out}");
        assert!(
            out.contains("let api_name = <String>::sse_decode"),
            "unrelated decode must stay:\n{out}"
        );
    }

    #[test]
    fn leaves_sources_without_optional_callbacks_unchanged() {
        let source = "fn decode_DartFn_Inputs__Output_bool_AnyhowException() {}\n";
        assert_eq!(repair_optional_dart_fn_callbacks(LIB_RS, source), source);
    }
}
