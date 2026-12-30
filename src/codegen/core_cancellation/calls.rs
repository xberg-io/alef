//! Calls of a core function in generated Rust, read as tokens so that string literals, comments
//! and doc attributes are never taken for code.

use anyhow::Context;
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::ToTokens;
use std::ops::Range;
use syn::visit::Visit;

/// A path written in the source, such as `::a::b`.
struct PathTokens {
    segments: Vec<String>,
    range: Range<usize>,
    /// Whether an argument list follows it directly.
    called: bool,
}

/// Replace every direct call of `core_path` with a call of `macro_name!`, returning how many there
/// were.
pub(super) fn replace(source: &mut String, core_path: &str, macro_name: &str) -> anyhow::Result<usize> {
    let expected: Vec<&str> = core_path.split("::").collect();
    let calls: Vec<Range<usize>> = paths(tokenize(source)?)
        .into_iter()
        .filter(|path| path.called && path.segments == expected)
        .map(|path| path.range)
        .collect();
    for range in calls.iter().rev() {
        source.replace_range(range.clone(), &format!("{macro_name}!"));
    }
    Ok(calls.len())
}

/// A way `source` still names the function `name` of the core crate: a path to it, or an import.
///
/// A member of a type that shares the name, such as `core::Reader::name`, is not the function.
pub(super) fn remaining(source: &str, core_import: &str, name: &str) -> anyhow::Result<Option<String>> {
    let file = syn::parse_file(source).context("parsing generated bindings for calls without the core token")?;
    let mut imports = Imports {
        core_import,
        name,
        found: None,
    };
    imports.visit_file(&file);
    let path = paths(file.to_token_stream()).into_iter().find(|path| {
        let [first, .., owner, last] = path.segments.as_slice() else {
            return matches!(path.segments.as_slice(), [first, last] if first == core_import && last == name);
        };
        first == core_import && last == name && !owner.starts_with(char::is_uppercase)
    });
    Ok(path.map(|path| path.segments.join("::")).or(imports.found))
}

fn tokenize(source: &str) -> anyhow::Result<TokenStream> {
    source
        .parse()
        .map_err(|error: proc_macro2::LexError| anyhow::anyhow!("reading generated bindings: {error}"))
}

fn paths(tokens: TokenStream) -> Vec<PathTokens> {
    let mut found = Vec::new();
    collect(tokens, &mut found);
    found
}

fn collect(tokens: TokenStream, found: &mut Vec<PathTokens>) {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let colons = |at: usize| {
        matches!(
            (tokens.get(at), tokens.get(at + 1)),
            (Some(TokenTree::Punct(first)), Some(TokenTree::Punct(second)))
                if first.as_char() == ':' && second.as_char() == ':'
        )
    };
    let mut at = 0;
    while at < tokens.len() {
        let start = at;
        let first = if colons(at) { at + 2 } else { at };
        match tokens.get(first) {
            Some(TokenTree::Ident(ident)) => {
                let mut segments = vec![ident.to_string()];
                let mut end = ident.span().byte_range().end;
                at = first + 1;
                while colons(at)
                    && let Some(TokenTree::Ident(next)) = tokens.get(at + 2)
                {
                    segments.push(next.to_string());
                    end = next.span().byte_range().end;
                    at += 3;
                }
                found.push(PathTokens {
                    segments,
                    range: tokens[start].span().byte_range().start..end,
                    called: matches!(
                        tokens.get(at),
                        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis
                    ),
                });
            }
            Some(TokenTree::Group(group)) => {
                collect(group.stream(), found);
                at = first + 1;
            }
            _ => at = first + 1,
        }
    }
}

/// Finds a `use` that brings the function into scope, where it could be called by a bare name.
struct Imports<'a> {
    core_import: &'a str,
    name: &'a str,
    found: Option<String>,
}

impl Imports<'_> {
    fn walk(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.walk(&path.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Group(group) => group.items.iter().for_each(|item| self.walk(item, prefix)),
            syn::UseTree::Name(leaf) => self.leaf(&leaf.ident, prefix),
            syn::UseTree::Rename(leaf) => self.leaf(&leaf.ident, prefix),
            syn::UseTree::Glob(_) => {}
        }
    }

    fn leaf(&mut self, ident: &syn::Ident, prefix: &[String]) {
        if prefix.first().is_some_and(|first| first == self.core_import) && ident == self.name {
            self.found = Some(format!("use {}::{ident}", prefix.join("::")));
        }
    }
}

impl<'ast> Visit<'ast> for Imports<'_> {
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.walk(&item.tree, &mut Vec::new());
    }
}
