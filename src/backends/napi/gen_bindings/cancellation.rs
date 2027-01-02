//! `AbortSignal` cancellation of async exports.
//!
//! napi's own `AbortSignal` is not `Send`, so an `async fn` export cannot take it, and it only
//! cancels `AsyncTask` work that has not started. Instead every async export gets a hidden sibling
//! that takes an `AlefCancellation` after the same parameters and drops the export's future when
//! `cancel()` is called. `binding.cjs` calls the sibling when the caller passes a signal, so the
//! export itself, and every call without a signal, stays as it was.

use super::type_stubs::native_exports::{napi_options, string_option};
use crate::codegen::naming::to_node_name;
use crate::core::config::{AdapterConfig, AdapterPattern};
use anyhow::Context;
use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::{BTreeMap, HashMap, HashSet};
use syn::ext::IdentExt;
use syn::{Attribute, FnArg, ImplItem, Item, Meta, Pat, ReturnType, Signature, Type, Visibility};

/// Native names starting with this are plumbing for `binding.cjs`, never part of the public API.
pub(super) const HIDDEN_PREFIX: &str = "__alef";
const SIBLING_PREFIX: &str = "__alefCancellable_";
const SIGNAL_PARAM: &str = "signal?: AbortSignal | undefined | null";
const SHIM_TABLE: &str = "const CANCELLABLE = {};";

/// Append a cancellable sibling for every exported `async fn` of the generated bindings.
///
/// `dispose` releases a bridge and gets none. A streaming adapter's sibling also hands the
/// cancellation to the task that forwards the stream. `prefix` is the Rust name prefix of the binding classes.
///
/// `shared` says another module of the crate has siblings that need the support items written here.
pub(super) fn append_exports(
    source: &mut String,
    adapters: &[AdapterConfig],
    prefix: &str,
    shared: bool,
) -> anyhow::Result<()> {
    if !source.contains("async fn") && !shared {
        return Ok(());
    }
    // A streaming adapter is a method of its owner class and a free function of the same name.
    let streams: HashSet<(Option<String>, &str)> = adapters
        .iter()
        .filter(|adapter| matches!(adapter.pattern, AdapterPattern::Streaming))
        .flat_map(|adapter| {
            let class = adapter.owner_type.as_ref().map(|owner| format!("{prefix}{owner}"));
            [(class, adapter.name.as_str()), (None, adapter.name.as_str())]
        })
        .collect();
    // Decisions read the syntax tree: a body rewritten through `syn` arrives token-spaced, so a text
    // match on it misses. ~keep
    let module = parse(source)?;
    let run_local = module
        .items
        .iter()
        .any(|item| matches!(item, Item::Fn(function) if function.sig.ident == "alef_run_local"));
    let siblings = siblings(&module, &streams)?;
    if siblings.items.is_empty() && !run_local && !shared {
        return Ok(());
    }
    // Declared for whatever refers to it: a stream body reading the cancellation, or a sibling setting it. ~keep
    let forwards_streams = mentions(module.to_token_stream(), "alef_stream_cancellation") || siblings.scopes_streams;
    let support = crate::backends::napi::template_env::render(
        "cancellation.rs.jinja",
        crate::alef_context! { run_local, forwards_streams },
    );
    for item in std::iter::once(support).chain(siblings.items) {
        source.push('\n');
        source.push_str(&item);
    }
    Ok(())
}

/// Append the siblings of the exports of a module beside the bindings, which holds the support items.
pub(super) fn append_service_exports(source: &mut String) -> anyhow::Result<()> {
    let siblings = siblings(&parse(source)?, &HashSet::new())?.items;
    if siblings.is_empty() {
        return Ok(());
    }
    source.push_str("\nuse crate::{AlefCancellation, alef_boxed, alef_cancellable};\n");
    for item in siblings {
        source.push('\n');
        source.push_str(&item);
    }
    Ok(())
}

fn parse(source: &str) -> anyhow::Result<syn::File> {
    syn::parse_file(source).context("parsing generated NAPI bindings for cancellable exports")
}

/// Whether `tokens` uses the identifier `name` anywhere, comments and string literals aside.
fn mentions(tokens: TokenStream, name: &str) -> bool {
    tokens.into_iter().any(|tree| match tree {
        TokenTree::Ident(ident) => ident == name,
        TokenTree::Group(group) => mentions(group.stream(), name),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

struct Siblings {
    items: Vec<String>,
    /// Whether any of them hands its cancellation to a stream.
    scopes_streams: bool,
}

fn siblings(module: &syn::File, streams: &HashSet<(Option<String>, &str)>) -> anyhow::Result<Siblings> {
    let mut siblings = Vec::new();
    let mut scopes_streams = false;
    for item in &module.items {
        match item {
            Item::Fn(function) => {
                if let Some(sibling) = sibling(&function.attrs, &function.vis, &function.sig, None, streams)? {
                    scopes_streams |= streams.contains(&(None, function.sig.ident.unraw().to_string().as_str()));
                    siblings.push(sibling);
                }
            }
            Item::Impl(block) if napi_options(&block.attrs)?.is_some() => {
                let owner = tokens(&block.self_ty);
                let mut methods = Vec::new();
                for item in &block.items {
                    let ImplItem::Fn(method) = item else { continue };
                    let Some(sibling) = sibling(&method.attrs, &method.vis, &method.sig, Some(&owner), streams)? else {
                        continue;
                    };
                    let name = method.sig.ident.unraw().to_string();
                    scopes_streams |= streams.contains(&(Some(owner.clone()), name.as_str()));
                    methods.push(sibling);
                }
                if !methods.is_empty() {
                    let cfg = cfg_attributes(&block.attrs);
                    siblings.push(format!("{cfg}#[napi]\nimpl {owner} {{\n{}}}\n", methods.join("\n")));
                }
            }
            _ => {}
        }
    }
    Ok(Siblings {
        items: siblings,
        scopes_streams,
    })
}

/// The sibling of one item, or `None` when the item is not a cancellable export.
fn sibling(
    attributes: &[Attribute],
    visibility: &Visibility,
    signature: &Signature,
    owner: Option<&str>,
    streams: &HashSet<(Option<String>, &str)>,
) -> anyhow::Result<Option<String>> {
    let Some(options) = napi_options(attributes)? else {
        return Ok(None);
    };
    // `ident` keeps a raw identifier's `r#` for the call; names built from it must not.
    let ident = &signature.ident;
    let name = ident.unraw().to_string();
    let special = options.iter().any(|option| {
        matches!(option, Meta::Path(path) if ["constructor", "getter", "setter", "factory"]
            .iter()
            .any(|kind| path.is_ident(kind)))
    });
    if signature.asyncness.is_none()
        || !matches!(visibility, Visibility::Public(_))
        || special
        || name == "dispose"
        || string_option(&options, "namespace").is_some()
    {
        return Ok(None);
    }
    let js_name = string_option(&options, "js_name").unwrap_or_else(|| to_node_name(&name));
    let mut params = Vec::new();
    let mut arguments = Vec::new();
    let mut receiver = None;
    for input in &signature.inputs {
        match input {
            FnArg::Receiver(this) => receiver = Some(tokens(this)),
            FnArg::Typed(param) => {
                let Pat::Ident(pattern) = param.pat.as_ref() else {
                    anyhow::bail!("async NAPI export `{name}` has a parameter without a plain name");
                };
                let argument = pattern.ident.to_string();
                params.push(format!("{argument}: {}", tokens(&param.ty)));
                arguments.push(argument);
            }
        }
    }
    // A parameter named like the free function would be called in its place.
    let shadowed = arguments.contains(&ident.to_string());
    let arguments = arguments.join(", ");
    let mut call = match (&receiver, owner) {
        (Some(_), _) => format!("self.{ident}({arguments})"),
        (None, Some(_)) => format!("Self::{ident}({arguments})"),
        (None, None) if shadowed => format!("self::{ident}({arguments})"),
        (None, None) => format!("{ident}({arguments})"),
    };
    let unsafety = tokens(&signature.safety);
    if !unsafety.is_empty() {
        call = format!("unsafe {{ {call} }}");
    }
    if streams.contains(&(owner.map(str::to_string), name.as_str())) {
        call = format!("ALEF_STREAM.scope(alef_cancellation.clone(), {call})");
    }
    let (return_type, work) = match &signature.output {
        ReturnType::Type(_, ty) if is_result(ty) => (tokens(ty), format!("{call}.await")),
        ReturnType::Type(_, ty) => (format!("napi::Result<{}>", tokens(ty)), format!("Ok({call}.await)")),
        ReturnType::Default => ("napi::Result<()>".to_string(), format!("{call}.await;\nOk(())")),
    };
    params.push("alef_cancellation: &AlefCancellation".to_string());
    if let Some(receiver) = receiver {
        params.insert(0, receiver);
    }
    let cfg = cfg_attributes(attributes);
    let unsafety = if unsafety.is_empty() {
        unsafety
    } else {
        format!("{unsafety} ")
    };
    Ok(Some(format!(
        "{cfg}#[allow(clippy::missing_errors_doc)]\n#[napi(js_name = \"{SIBLING_PREFIX}{js_name}\")]\n\
         pub async {unsafety}fn __alef_cancellable_{name}({}) -> {return_type} {{\n\
         alef_cancellable(alef_cancellation.clone(), alef_boxed(move || async move {{ {work} }})).await\n}}\n",
        params.join(", ")
    )))
}

fn is_result(ty: &Type) -> bool {
    let Type::Path(path) = ty else { return false };
    path.path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "Result")
}

fn cfg_attributes(attributes: &[Attribute]) -> String {
    attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("cfg"))
        .map(|attribute| format!("{}\n", tokens(attribute)))
        .collect()
}

/// Source text of a syntax node without the spaces `TokenStream` puts around punctuation.
fn tokens(node: &impl ToTokens) -> String {
    let mut text = node.to_token_stream().to_string();
    for (spaced, joined) in [
        (" :: ", "::"),
        (":: ", "::"),
        (" < ", "<"),
        ("< ", "<"),
        (" >", ">"),
        (" ,", ","),
        ("& ", "&"),
        ("# [", "#["),
        (" (", "("),
        ("( ", "("),
        (" )", ")"),
    ] {
        text = text.replace(spaced, joined);
    }
    text
}

#[derive(Debug, Default, serde::Serialize)]
struct Members {
    statics: BTreeMap<String, usize>,
    methods: BTreeMap<String, usize>,
}

/// The cancellable exports of the generated bindings, by JavaScript name, with the number of
/// parameters each takes before its signal.
#[derive(Debug, Default, serde::Serialize)]
pub(super) struct Exports {
    functions: BTreeMap<String, usize>,
    classes: BTreeMap<String, Members>,
    /// JavaScript names of the binding classes, which a module beside them refers to by Rust name.
    #[serde(skip)]
    class_names: HashMap<String, String>,
}

impl Exports {
    /// Read the siblings appended to `source`, and the class names a later module may refer to.
    pub(super) fn collect(&mut self, source: &str) -> anyhow::Result<()> {
        let module = syn::parse_file(source).context("parsing generated NAPI bindings for cancellable exports")?;
        for item in &module.items {
            if let Item::Struct(item) = item
                && let Some(options) = napi_options(&item.attrs)?
                && let Some(js_name) = string_option(&options, "js_name")
            {
                self.class_names.insert(item.ident.to_string(), js_name);
            }
        }
        for item in &module.items {
            match item {
                Item::Fn(function) => {
                    if let Some(name) = target_name(&function.attrs)? {
                        self.functions.insert(name, function.sig.inputs.len() - 1);
                    }
                }
                Item::Impl(block) => {
                    let ident = tokens(&block.self_ty);
                    for item in &block.items {
                        let ImplItem::Fn(method) = item else { continue };
                        let Some(name) = target_name(&method.attrs)? else {
                            continue;
                        };
                        let class = self.class_names.get(&ident).unwrap_or(&ident).clone();
                        let members = self.classes.entry(class).or_default();
                        let has_receiver = method.sig.receiver().is_some();
                        let arity = method.sig.inputs.len() - 1 - usize::from(has_receiver);
                        if has_receiver {
                            members.methods.insert(name, arity);
                        } else {
                            members.statics.insert(name, arity);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// `binding.cjs` with the table of cancellable exports filled in.
    pub(super) fn shim(&self, template: &str) -> anyhow::Result<String> {
        if self.functions.is_empty() && self.classes.is_empty() {
            return Ok(template.to_string());
        }
        anyhow::ensure!(template.contains(SHIM_TABLE), "binding.cjs lost its cancellation table");
        let table = serde_json::to_string(self).context("serializing the cancellation table")?;
        Ok(template.replace(SHIM_TABLE, &format!("const CANCELLABLE = {table};")))
    }

    /// Add the optional signal to the declaration of every cancellable export in `index.d.ts`.
    pub(super) fn declare_signals(&self, dts: &str) -> String {
        let mut class: Option<&str> = None;
        let mut declarations = String::with_capacity(dts.len());
        for line in dts.split_inclusive('\n') {
            let text = line.trim_end();
            if let Some(rest) = text.strip_prefix("export declare class ") {
                class = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next();
            } else if text == "}" {
                class = None;
            }
            if self.is_cancellable_declaration(text, class)
                && let Some(end) = line.rfind("): Promise<")
            {
                let head = &line[..end];
                let separator = if head.ends_with('(') { "" } else { ", " };
                declarations.push_str(&format!("{head}{separator}{SIGNAL_PARAM}{}", &line[end..]));
            } else {
                declarations.push_str(line);
            }
        }
        declarations
    }

    fn is_cancellable_declaration(&self, line: &str, class: Option<&str>) -> bool {
        let name_of = |declaration: &str| declaration.split_once('(').map(|(name, _)| name.to_string());
        if let Some(declaration) = line.strip_prefix("export declare function ") {
            return name_of(declaration).is_some_and(|name| self.functions.contains_key(&name));
        }
        let Some(members) = class.and_then(|class| self.classes.get(class)) else {
            return false;
        };
        let Some(member) = line.strip_prefix("  ") else {
            return false;
        };
        let (table, member) = match member.strip_prefix("static ") {
            Some(member) => (&members.statics, member),
            None => (&members.methods, member),
        };
        name_of(member).is_some_and(|name| table.contains_key(&name))
    }
}

/// The export a sibling stands in for, read from its `js_name`.
fn target_name(attributes: &[Attribute]) -> anyhow::Result<Option<String>> {
    Ok(napi_options(attributes)?
        .and_then(|options| string_option(&options, "js_name"))
        .and_then(|name| name.strip_prefix(SIBLING_PREFIX).map(str::to_string)))
}

#[cfg(test)]
mod tests;
