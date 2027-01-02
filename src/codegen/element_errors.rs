//! Turns the panic of a failed argument conversion into an error of the host language.
//!
//! The call arguments are expressions, which cannot leave their function with an error, so the
//! conversions panic. This pass finds each function holding such a panic, checks the parameter
//! before anything is converted and returns the host's error, which leaves the panic unreachable.

use proc_macro2::{TokenStream, TokenTree};
use std::ops::Range;
use syn::visit::Visit;

/// The panic message of a character conversion, after the parameter name.
pub(crate) const NOT_ONE_CHARACTER: &str = "must be a single character";
/// The panic message of a JSON conversion, after the parameter name.
pub(crate) const NOT_JSON: &str = "is not valid JSON";

/// Opens the comment inside a conversion's `panic!(..)` naming the way from the parameter to the
/// text: `i` into an option or a list, `k` into the keys of a map and `v` into its values.
pub(crate) const AT: &str = "/*alef:";

/// The host whose error a generated function returns.
#[derive(Clone, Copy)]
pub(crate) enum Host {
    Python,
    Ruby,
    /// JavaScript, which takes a thrown value without a `Result` in the signature.
    Wasm,
}

const REQUIRE_CHARS: &str = r#"
fn alef_require_chars<'a>(name: &str, texts: impl IntoIterator<Item = &'a String>) -> Result<(), String> {
    if texts.into_iter().all(|text| text.chars().count() == 1) {
        Ok(())
    } else {
        Err(format!("`{name}` must be a single character"))
    }
}
"#;

const REQUIRE_JSON: &str = r#"
fn alef_require_json<'a>(name: &str, texts: impl IntoIterator<Item = &'a String>) -> Result<(), String> {
    texts.into_iter().try_for_each(|text| {
        serde_json::from_str::<serde_json::Value>(text)
            .map(drop)
            .map_err(|error| format!("`{name}` is not valid JSON: {error}"))
    })
}
"#;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Character,
    Json,
}

struct Failure {
    name: String,
    kind: Kind,
    /// The way from the parameter to the text, see [`AT`].
    at: String,
    /// The whole `panic!(..)` and the tokens between its parentheses.
    panic: Range<usize>,
    arguments: Range<usize>,
    /// The index of the top-level statement holding the panic.
    statement: usize,
}

struct Panics<'a> {
    content: &'a str,
    found: Vec<Failure>,
    statement: usize,
}

impl<'ast> Visit<'ast> for Panics<'_> {
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        if node.path.is_ident("panic")
            && let Some(TokenTree::Literal(literal)) = node.tokens.clone().into_iter().next()
            && let Some((name, kind)) = failure_of(&literal.to_string())
        {
            let delimiter = match &node.delimiter {
                syn::MacroDelimiter::Paren(paren) => paren.span,
                syn::MacroDelimiter::Brace(brace) => brace.span,
                syn::MacroDelimiter::Bracket(bracket) => bracket.span,
            };
            let path_start = node.path.segments[0].ident.span().byte_range().start;
            let arguments = delimiter.open().byte_range().end..delimiter.close().byte_range().start;
            let at = self.content[arguments.clone()]
                .strip_prefix(AT)
                .and_then(|rest| rest.split_once("*/"))
                .map_or_else(String::new, |(at, _)| at.to_string());
            self.found.push(Failure {
                at,
                name,
                kind,
                panic: path_start..delimiter.close().byte_range().end,
                arguments,
                statement: self.statement,
            });
        }
    }

    fn visit_expr_macro(&mut self, node: &'ast syn::ExprMacro) {
        self.visit_macro(&node.mac);
    }
}

/// The parameter and kind a panic message names, if it is a conversion's.
fn failure_of(literal: &str) -> Option<(String, Kind)> {
    let (name, rest) = literal.strip_prefix("\"`")?.split_once("` ")?;
    let kind = if rest.starts_with(NOT_ONE_CHARACTER) {
        Kind::Character
    } else if rest.starts_with(NOT_JSON) {
        Kind::Json
    } else {
        return None;
    };
    Some((name.to_string(), kind))
}

#[derive(Default)]
struct Functions {
    host_edits: Vec<(Range<usize>, String)>,
    kinds: Vec<Kind>,
}

struct Rewrite<'a> {
    content: &'a str,
    host: Host,
    functions: &'a mut Functions,
}

impl<'ast> Visit<'ast> for Rewrite<'_> {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.rewrite(&node.sig, &node.block);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.rewrite(&node.sig, &node.block);
    }
}

impl Rewrite<'_> {
    fn rewrite(&mut self, signature: &syn::Signature, block: &syn::Block) {
        let mut panics = Panics {
            content: self.content,
            found: Vec::new(),
            statement: 0,
        };
        for (index, statement) in block.stmts.iter().enumerate() {
            panics.statement = index;
            panics.visit_stmt(statement);
        }
        if panics.found.is_empty() {
            return;
        }
        let edits = &mut self.functions.host_edits;
        if matches!(self.host, Host::Wasm) {
            for failure in panics.found {
                edits.push((
                    failure.panic.start..failure.arguments.start,
                    "wasm_bindgen::throw_str(&format!(".to_string(),
                ));
                edits.push((failure.arguments.end..failure.panic.end, "))".to_string()));
            }
            return;
        }

        let parameters: Vec<String> = signature
            .inputs
            .iter()
            .filter_map(|input| match input {
                syn::FnArg::Typed(typed) => match typed.pat.as_ref() {
                    syn::Pat::Ident(pattern) => Some(pattern.ident.to_string()),
                    _ => None,
                },
                syn::FnArg::Receiver(_) => None,
            })
            .collect();
        let error = match self.host {
            Host::Python => "pyo3::exceptions::PyValueError::new_err",
            _ => "alef_argument_error",
        };
        let body_start = block.brace_token.span.open().byte_range().end;
        let body_end = block.brace_token.span.close().byte_range().start;

        let returns_result = match &signature.output {
            syn::ReturnType::Type(_, ty) => matches!(
                ty.as_ref(),
                syn::Type::Path(path)
                    if path.path.segments.last().is_some_and(|last| last.ident == "Result" || last.ident == "PyResult")
            ),
            syn::ReturnType::Default => false,
        };
        if !returns_result {
            let wrap = |ty: &str| match self.host {
                Host::Python => format!("pyo3::PyResult<{ty}>"),
                _ => format!("Result<{ty}, magnus::Error>"),
            };
            match &signature.output {
                syn::ReturnType::Type(_, ty) => {
                    let range = type_range(ty);
                    // The type's own text is kept, and wrapped around. ~keep
                    let (before, after) = wrap("\0")
                        .split_once('\0')
                        .map_or_else(Default::default, |(a, b)| (a.to_string(), b.to_string()));
                    edits.push((range.start..range.start, before));
                    edits.push((range.end..range.end, after));
                }
                syn::ReturnType::Default => {
                    let end = signature.paren_token.span.close().byte_range().end;
                    edits.push((end..end, format!(" -> {}", wrap("()"))));
                }
            }
        }

        let mut checks: Vec<&Failure> = Vec::new();
        for failure in &panics.found {
            let same =
                |check: &&Failure| check.name == failure.name && check.kind == failure.kind && check.at == failure.at;
            if !checks.iter().any(same) {
                checks.push(failure);
            }
        }
        let mut at_start = String::new();
        if !returns_result {
            at_start.push_str("Ok({");
        }
        for &Failure {
            ref name,
            kind,
            ref at,
            statement,
            ..
        } in checks
        {
            let require = match kind {
                Kind::Character => "alef_require_chars",
                Kind::Json => "alef_require_json",
            };
            let texts = texts_at(name, at);
            let check = format!("\n    {require}(\"{name}\", {texts}).map_err({error})?;\n    ");
            if !self.functions.kinds.contains(&kind) {
                self.functions.kinds.push(kind);
            }
            // A local the body declares is only in scope from its own statement on. ~keep
            if parameters.contains(name) || statement == 0 {
                at_start.push_str(&check);
            } else {
                let start = statement_start(&block.stmts[statement]);
                self.functions.host_edits.push((start..start, check));
            }
        }
        self.functions.host_edits.push((body_start..body_start, at_start));
        if !returns_result {
            self.functions.host_edits.push((body_end..body_end, "})\n".to_string()));
        }
    }
}

/// The texts of the parameter `name` reached by the way `at`.
fn texts_at(name: &str, at: &str) -> String {
    let steps: String = at
        .chars()
        .map(|step| match step {
            'k' => ".flat_map(|value| value.keys())",
            'v' => ".flat_map(|value| value.values())",
            _ => ".flat_map(|value| value.iter())",
        })
        .collect();
    format!("std::iter::once(&{name}){steps}")
}

fn tokens_range(tokens: TokenStream) -> Range<usize> {
    let mut ranges = tokens.into_iter().map(|token| token.span().byte_range());
    let first = ranges.next().unwrap_or_default();
    let end = ranges.last().map_or(first.end, |last| last.end);
    first.start..end
}

fn type_range(ty: &syn::Type) -> Range<usize> {
    tokens_range(quote::ToTokens::to_token_stream(ty))
}

fn statement_start(statement: &syn::Stmt) -> usize {
    tokens_range(quote::ToTokens::to_token_stream(statement)).start
}

/// Rewrites every function of `content` that holds a conversion panic to report it to `host`.
pub(crate) fn report_to_host(content: &mut String, host: Host) -> anyhow::Result<()> {
    if !content.contains(NOT_ONE_CHARACTER) && !content.contains(NOT_JSON) {
        return Ok(());
    }
    let file =
        syn::parse_file(content).map_err(|error| anyhow::anyhow!("generated binding does not parse: {error}"))?;
    let mut functions = Functions::default();
    Rewrite {
        content,
        host,
        functions: &mut functions,
    }
    .visit_file(&file);

    // Stable, so that two insertions at one place keep the order they were made in. ~keep
    functions.host_edits.sort_by_key(|(range, _)| range.start);
    for (range, text) in functions.host_edits.into_iter().rev() {
        content.replace_range(range, &text);
    }
    if functions.kinds.is_empty() {
        return Ok(());
    }
    if functions.kinds.contains(&Kind::Character) {
        content.push_str(REQUIRE_CHARS);
    }
    if functions.kinds.contains(&Kind::Json) {
        content.push_str(REQUIRE_JSON);
    }
    if matches!(host, Host::Ruby) {
        content.push_str(
            "\nfn alef_argument_error(message: String) -> magnus::Error {\n    \
             magnus::Error::new(unsafe { magnus::Ruby::get_unchecked() }.exception_arg_error(), message)\n}\n",
        );
    }
    Ok(())
}
