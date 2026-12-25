//! Reject a free function that shares its C symbol with a different wrapper.
//!
//! Symbols are spelled `{prefix}_{name}` for free functions and `{prefix}_{type}_{member}` for
//! methods and field accessors, so a free function `settings_level` and the accessor of
//! `Settings.level` share one. Every binding backend derives these names independently, so
//! renaming one side here would leave them calling the other; generation fails instead. ~keep

use std::collections::{BTreeMap, BTreeSet};

use quote::ToTokens;

/// The names of the functions `lib_rs` defines at its top level; none when it does not parse.
pub(super) fn function_names(lib_rs: &str) -> BTreeSet<String> {
    let Ok(file) = syn::parse_file(lib_rs) else {
        return BTreeSet::new();
    };
    file.items
        .into_iter()
        .filter_map(|item| match item {
            syn::Item::Fn(function) => Some(function.sig.ident.to_string()),
            _ => None,
        })
        .collect()
}

/// Fails when a free function's symbol is defined more often than there are free functions of that
/// name, under the same `cfg` attributes: another wrapper took it.
///
/// `free_symbols` holds one entry per free function. Same-named functions under different `cfg`s are
/// alternates and are left to the compiler, as is source this parser rejects.
pub(super) fn ensure_unique_exports(lib_rs: &str, free_symbols: &[String]) -> anyhow::Result<()> {
    let Ok(file) = syn::parse_file(lib_rs) else {
        return Ok(());
    };
    let mut definitions = BTreeMap::new();
    let mut duplicates = BTreeSet::new();
    for item in file.items {
        let syn::Item::Fn(function) = item else {
            continue;
        };
        let name = function.sig.ident.to_string();
        let free_functions = free_symbols.iter().filter(|symbol| **symbol == name).count();
        if free_functions == 0 {
            continue;
        }
        let cfg: String = function
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("cfg"))
            .map(|attr| attr.to_token_stream().to_string())
            .collect();
        let count = definitions.entry((name.clone(), cfg)).or_insert(0);
        *count += 1;
        if *count > free_functions {
            duplicates.insert(name);
        }
    }
    anyhow::ensure!(
        duplicates.is_empty(),
        "the FFI crate would define these C symbols twice: {}. A free function shares its name with a \
         field accessor, method or lifecycle function of a type. Rename one of them, or list the free \
         function in `[crates.ffi] exclude_functions`.",
        duplicates.into_iter().collect::<Vec<_>>().join(", ")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ensure_unique_exports;

    fn free() -> [String; 1] {
        ["demo_settings_level".to_owned()]
    }

    #[test]
    fn should_reject_a_free_symbol_another_wrapper_also_defines() {
        let source = "fn demo_settings_level() -> u32 { 1 }\nfn demo_settings_level() -> u32 { 2 }\n";

        let error = ensure_unique_exports(source, &free()).expect_err("a duplicate must be rejected");

        assert!(error.to_string().contains("demo_settings_level"), "{error}");
    }

    #[test]
    fn should_accept_same_name_under_different_cfgs() {
        let source = "#[cfg(unix)]\nfn demo_settings_level() {}\n#[cfg(not(unix))]\nfn demo_settings_level() {}\n";

        assert!(ensure_unique_exports(source, &free()).is_ok());
    }
}
