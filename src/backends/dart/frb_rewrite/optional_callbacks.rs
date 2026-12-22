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
    let params = params.strip_suffix(',').unwrap_or(&params).to_string();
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
    drop_wrap_trailing_commas(&compact.replace("crate::", ""))
}

/// Drop the trailing comma rustfmt adds when it wraps a delimited list, keeping the comma of a
/// singleton tuple `(T,)`, which is part of the type.
fn drop_wrap_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut keep = vec![true; chars.len()];
    let mut open_stack: Vec<usize> = Vec::new();
    let mut commas: Vec<usize> = Vec::new();
    for (index, &ch) in chars.iter().enumerate() {
        match ch {
            '(' | '<' | '[' => {
                open_stack.push(index);
                commas.push(0);
            }
            ',' => {
                if let Some(count) = commas.last_mut() {
                    *count += 1;
                }
            }
            ')' | '>' | ']' => {
                let top_level_commas = commas.pop().unwrap_or(0);
                let opened = open_stack.pop();
                let trailing = index > 0 && chars[index - 1] == ',';
                let singleton_tuple = ch == ')' && top_level_commas == 1 && opened.is_some_and(|o| chars[o] == '(');
                if trailing && !singleton_tuple {
                    keep[index - 1] = false;
                }
            }
            _ => {}
        }
    }
    chars
        .into_iter()
        .zip(keep)
        .filter_map(|(ch, kept)| kept.then_some(ch))
        .collect()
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

/// Repair FRB-generated Dart `sse_decode_*DartFn*` codec methods whose bodies call plain
/// `sse_decode_DartFn_*` helpers FRB never emits (observed for `Option<impl Fn(...) ->
/// DartFnFuture<...>>` trait-bridge factory parameters with FRB 2.13). The Dart side only
/// encodes Dart callbacks to Rust; Rust never sends a Dart callback back. Keep the method signatures so
/// the platform implementations stay satisfied, but replace the unreachable bodies with an
/// explicit `UnimplementedError` instead of calls to undefined methods.
pub fn repair_undefined_dart_fn_decoders(source: &str) -> String {
    if !source.contains("DartFn") || !source.contains("sse_decode_") {
        return source.to_string();
    }
    let lines: Vec<&str> = source.lines().collect();
    let mut blocks: Vec<DartFnDecodeMethod<'_>> = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        if let Some(name) = dart_fn_decode_method_name(lines[index]) {
            let Some((body_open, end)) = dart_method_body(&lines, index) else {
                index += 1;
                continue;
            };
            let start = dart_method_start(&lines, index);
            let references = dart_fn_decode_references(&lines[index..end], name);
            blocks.push(DartFnDecodeMethod {
                name,
                start,
                body_open,
                end,
                references,
            });
            index = end;
            continue;
        }
        index += 1;
    }
    if blocks.is_empty() {
        return source.to_string();
    }
    let candidate_names: std::collections::HashSet<&str> = blocks.iter().map(|block| block.name).collect();
    let mut replacements: Vec<(usize, usize, String)> = blocks
        .iter()
        .filter(|block| {
            block.references.iter().any(|reference| {
                !candidate_names.contains(reference.as_str()) && !dart_method_defined(&lines, reference)
            })
        })
        .map(|block| {
            let method_indent: String = lines[block.start].chars().take_while(|ch| ch.is_whitespace()).collect();
            let body_indent = format!("{method_indent}  ");
            let replacement = format!(
                "{body_indent}throw UnimplementedError(\n\
                 {body_indent}  'Dart callback decoders are not generated by flutter_rust_bridge',\n\
                 {body_indent});\n"
            );
            (block.body_open + 1, block.end - 1, replacement)
        })
        .collect();
    if replacements.is_empty() {
        return source.to_string();
    }
    replacements.sort_unstable_by_key(|(start, _, _)| *start);
    let mut out = String::with_capacity(source.len());
    let mut line_index = 0usize;
    let mut replacement_index = 0usize;
    while line_index < lines.len() {
        if replacement_index < replacements.len() && line_index == replacements[replacement_index].0 {
            out.push_str(&replacements[replacement_index].2);
            line_index = replacements[replacement_index].1;
            replacement_index += 1;
            continue;
        }
        out.push_str(lines[line_index]);
        out.push('\n');
        line_index += 1;
    }
    if !source.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    out
}

struct DartFnDecodeMethod<'a> {
    name: &'a str,
    start: usize,
    body_open: usize,
    end: usize,
    references: Vec<String>,
}

fn dart_fn_decode_method_name(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let paren = trimmed.find('(')?;
    let name = trimmed[..paren].trim();
    if !name.starts_with("sse_decode_")
        || !name.contains("DartFn")
        || !name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return None;
    }
    Some(name)
}

/// Return the line index containing the opening `{` and the exclusive line index after the
/// method's closing brace.
fn dart_method_body(lines: &[&str], declaration_line: usize) -> Option<(usize, usize)> {
    let mut depth = 0i32;
    let mut body_open = None;
    for (line_index, line) in lines.iter().enumerate().skip(declaration_line) {
        let opens = line.chars().filter(|&ch| ch == '{').count() as i32;
        let closes = line.chars().filter(|&ch| ch == '}').count() as i32;
        if body_open.is_none() {
            if opens > 0 {
                body_open = Some(line_index);
                depth = opens - closes;
                if depth <= 0 {
                    return Some((line_index, line_index + 1));
                }
            } else if line.trim_end().ends_with(';') {
                return None;
            }
            continue;
        }
        depth += opens - closes;
        if depth <= 0 {
            return Some((body_open?, line_index + 1));
        }
    }
    None
}

fn dart_method_start(lines: &[&str], declaration_line: usize) -> usize {
    let mut start = declaration_line;
    while start > 0 {
        let previous = lines[start - 1].trim();
        if previous.is_empty()
            || previous.ends_with(';')
            || previous.ends_with('}')
            || previous.ends_with('{')
            || previous.starts_with("//")
        {
            break;
        }
        start -= 1;
    }
    start
}

fn dart_fn_decode_references(lines: &[&str], own_name: &str) -> Vec<String> {
    let mut references = Vec::new();
    for line in lines {
        let mut token = String::new();
        for ch in line.chars().chain(std::iter::once(' ')) {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                token.push(ch);
                continue;
            }
            if !token.is_empty() {
                if token.starts_with("sse_decode_") && token.contains("DartFn") && token != own_name {
                    references.push(token.clone());
                }
                token.clear();
            }
        }
    }
    references.sort_unstable();
    references.dedup();
    references
}

fn dart_method_defined(lines: &[&str], name: &str) -> bool {
    lines.iter().any(|line| {
        line.trim_start()
            .strip_prefix(name)
            .is_some_and(|rest| rest.trim_start().starts_with('('))
    })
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
    fn rewrites_callback_whose_decode_helper_rustfmt_wrapped_with_trailing_comma() {
        let lib = "pub fn create_visitor_dart_impl(\n    visit: Option<impl Fn(String, Option<String>) -> DartFnFuture<i64> + Send + Sync + 'static>,\n) -> VisitorDartImpl {\n    todo!()\n}\n";
        let frb = r#"fn decode_DartFn_Inputs_String_Option_String_Output_i_64_AnyhowException(
    dart_opaque: flutter_rust_bridge::DartOpaque,
) -> impl Fn(
    String,
    Option<String>,
) -> flutter_rust_bridge::DartFnFuture<i64> {
    todo!()
}

fn wire__crate__create_visitor_dart_impl_impl(
    port_: i64,
) {
    let api_visit = <Option<DART_FN_RUST_API_TYPE_NOT_USED>>::sse_decode(&mut deserializer);
}
"#;
        let out = repair_optional_dart_fn_callbacks(lib, frb);
        assert!(!out.contains(PLACEHOLDER), "placeholder must be gone:\n{out}");
        assert!(
            out.contains("Some(decode_DartFn_Inputs_String_Option_String_Output_i_64_AnyhowException(__alef_opaque))"),
            "{out}"
        );
    }

    #[test]
    fn normalizes_nested_wrapped_trailing_commas_but_keeps_singleton_tuples() {
        assert_eq!(normalize_type("(\n String,\n i64,\n)"), "(String,i64)");
        assert_eq!(normalize_type("Vec<(\n String,\n i64,\n),\n>"), "Vec<(String,i64)>");
        assert_eq!(normalize_type("(String,)"), "(String,)");
    }

    #[test]
    fn rewrites_callback_with_wrapped_nested_tuple_parameter() {
        let lib = "pub fn create_visitor_dart_impl(\n    visit: Option<impl Fn((String, i64)) -> DartFnFuture<i64> + Send + Sync + 'static>,\n) -> VisitorDartImpl {\n    todo!()\n}\n";
        let frb = r#"fn decode_DartFn_Inputs_Tuple_Output_i_64_AnyhowException(
    dart_opaque: flutter_rust_bridge::DartOpaque,
) -> impl Fn(
    (
        String,
        i64,
    ),
) -> flutter_rust_bridge::DartFnFuture<i64> {
    todo!()
}

fn wire__crate__create_visitor_dart_impl_impl(
    port_: i64,
) {
    let api_visit = <Option<DART_FN_RUST_API_TYPE_NOT_USED>>::sse_decode(&mut deserializer);
}
"#;
        let out = repair_optional_dart_fn_callbacks(lib, frb);
        assert!(!out.contains(PLACEHOLDER), "placeholder must be gone:\n{out}");
    }

    #[test]
    fn leaves_sources_without_optional_callbacks_unchanged() {
        let source = "fn decode_DartFn_Inputs__Output_bool_AnyhowException() {}\n";
        assert_eq!(repair_optional_dart_fn_callbacks(LIB_RS, source), source);
    }

    const FRB_GENERATED_DART: &str = r#"class RustLibApiImpl {
  @protected
  String sse_decode_String(SseDeserializer deserializer) {
    return '';
  }

  @protected
  FutureOr<bool> Function(String)? sse_decode_keep_me(
    SseDeserializer deserializer,
  ) {
    return null;
  }

  @protected
  FutureOr<bool> Function(String)
  sse_decode_box_autoadd_DartFn_Inputs_String_Output_bool_AnyhowException(
    SseDeserializer deserializer,
  ) {
    // Codec=Sse (Serialization based), see doc to use other codecs
    return (sse_decode_DartFn_Inputs_String_Output_bool_AnyhowException(
      deserializer,
    ));
  }

  @protected
  FutureOr<bool> Function(String)?
  sse_decode_opt_box_autoadd_DartFn_Inputs_String_Output_bool_AnyhowException(
    SseDeserializer deserializer,
  ) {
    // Codec=Sse (Serialization based), see doc to use other codecs

    if (sse_decode_bool(deserializer)) {
      return (sse_decode_box_autoadd_DartFn_Inputs_String_Output_bool_AnyhowException(
        deserializer,
      ));
    } else {
      return null;
    }
  }
}
"#;

    #[test]
    fn stubs_undefined_dart_fn_boxed_decoder_bodies() {
        let out = repair_undefined_dart_fn_decoders(FRB_GENERATED_DART);
        assert!(
            !out.contains("sse_decode_DartFn_"),
            "undefined call must be gone:\n{out}"
        );
        assert!(
            out.contains("sse_decode_box_autoadd_DartFn_Inputs_String_Output_bool_AnyhowException("),
            "signature must stay for the platform interface:\n{out}"
        );
        assert!(
            out.contains("sse_decode_opt_box_autoadd_DartFn_Inputs_String_Output_bool_AnyhowException("),
            "optional wrapper must stay:\n{out}"
        );
        assert!(
            out.contains("throw UnimplementedError("),
            "body must fail explicitly:\n{out}"
        );
        assert!(
            out.contains("sse_decode_String("),
            "unrelated decoders must stay:\n{out}"
        );
        assert!(
            out.contains("sse_decode_keep_me("),
            "unrelated methods must stay:\n{out}"
        );
        assert!(out.ends_with('\n'), "trailing newline must stay:\n{out}");
    }

    #[test]
    fn leaves_defined_dart_fn_decoders_untouched() {
        let source = FRB_GENERATED_DART.replace(
            "  @protected\n  FutureOr<bool> Function(String)\n  sse_decode_box_autoadd_DartFn",
            "  @protected\n  FutureOr<bool> Function(String)\n  sse_decode_DartFn_Inputs_String_Output_bool_AnyhowException(\n    SseDeserializer deserializer,\n  ) {\n    throw UnimplementedError();\n  }\n\n  @protected\n  FutureOr<bool> Function(String)\n  sse_decode_box_autoadd_DartFn",
        );
        assert_eq!(repair_undefined_dart_fn_decoders(&source), source);
    }
}
