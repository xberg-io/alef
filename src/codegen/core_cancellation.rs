//! Calls of the functions named in `[crates.core_cancellation]`, in generated Rust bindings.
//!
//! Every backend spells the call of a function as its core path followed by the arguments, from a
//! dozen emitters. Each such call is replaced by a macro that calls the per-call entry point with a
//! token of its own and cancels that token if the call's future is dropped before it returns, which
//! is what every host cancellation does.

use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, FunctionDef};
use anyhow::Context;
use regex::{Captures, Regex};

#[derive(serde::Serialize)]
struct Call {
    macro_name: String,
    entry: String,
    cfg: Option<String>,
}

/// Route the configured calls of `source` through the core token. `excluded` names the functions
/// the language does not export.
pub(crate) fn apply(
    source: &mut String,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    excluded: impl Fn(&str) -> bool,
) -> anyhow::Result<()> {
    let Some(cancellation) = &config.core_cancellation else {
        return Ok(());
    };
    for path in [&cancellation.token, &cancellation.options] {
        rust_path(path)?;
    }
    syn::parse_str::<syn::Ident>(&cancellation.attach).with_context(|| {
        format!(
            "core_cancellation.attach `{}` is not a method name",
            cancellation.attach
        )
    })?;

    let core_import = config.core_import_name();
    let mut calls = Vec::new();
    for (name, entry) in &cancellation.functions {
        rust_path(entry)?;
        let function = exported_async_function(api, name)?;
        if excluded(name) {
            continue;
        }
        let macro_name = format!("alef_core_cancel_{name}");
        let core_path = crate::codegen::handle_locks::core_function_path(function, &core_import);
        anyhow::ensure!(
            replace_calls(source, &core_path, &macro_name)? > 0,
            "core_cancellation.functions.{name}: the generated binding never calls `{core_path}`, so \
             cancelling it would not reach the core token"
        );
        calls.push(Call {
            macro_name,
            entry: entry.clone(),
            cfg: function.cfg.clone(),
        });
    }
    if calls.is_empty() {
        return Ok(());
    }
    let support = crate::codegen::template_env::render(
        "generators/core_cancellation.rs.jinja",
        crate::alef_context! {
            token => cancellation.token.as_str(),
            options => cancellation.options.as_str(),
            attach => cancellation.attach.as_str(),
            calls,
        },
    );
    // A `macro_rules!` is visible only below its definition, and inner attributes come first.
    let start = after_inner_attributes(source);
    source.insert_str(start, &support);
    Ok(())
}

fn rust_path(path: &str) -> anyhow::Result<()> {
    syn::parse_str::<syn::Path>(path)
        .map(drop)
        .with_context(|| format!("core_cancellation: `{path}` is not a Rust path"))
}

fn exported_async_function<'a>(api: &'a ApiSurface, name: &str) -> anyhow::Result<&'a FunctionDef> {
    let function = api
        .functions
        .iter()
        .find(|function| function.name == name && !function.binding_excluded)
        .with_context(|| format!("core_cancellation.functions.{name}: no exported function has this name"))?;
    anyhow::ensure!(
        function.is_async,
        "core_cancellation.functions.{name}: only an async function can be cancelled"
    );
    Ok(function)
}

/// Replace every call of `core_path` outside comments, returning how many there were.
fn replace_calls(source: &mut String, core_path: &str, macro_name: &str) -> anyhow::Result<usize> {
    // A body rewritten through `syn` arrives token-spaced.
    let path = core_path
        .split("::")
        .map(regex::escape)
        .collect::<Vec<_>>()
        .join(r"\s*::\s*");
    let call = Regex::new(&format!(r"(^|[^\w:]){path}\s*\(")).context("building the core call pattern")?;
    let mut count = 0;
    let replaced: String = source
        .split_inclusive('\n')
        .map(|line| {
            if line.trim_start().starts_with("//") {
                return line.to_string();
            }
            call.replace_all(line, |captures: &Captures<'_>| {
                count += 1;
                format!("{}{macro_name}!(", &captures[1])
            })
            .into_owned()
        })
        .collect();
    *source = replaced;
    Ok(count)
}

/// The offset just past the file's leading comments and inner attributes.
fn after_inner_attributes(source: &str) -> usize {
    let mut offset = 0;
    let mut end = 0;
    let mut open_brackets = 0_i32;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        offset += line.len();
        let attribute = open_brackets > 0 || text.starts_with("#![");
        if attribute {
            open_brackets += text.matches('[').count() as i32 - text.matches(']').count() as i32;
        } else if !(text.is_empty() || text.starts_with("//")) {
            break;
        }
        end = offset;
    }
    end
}

#[cfg(test)]
mod tests;
