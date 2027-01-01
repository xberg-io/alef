//! Service-API codegen for the PHP (ext-php-rs) backend.
//!
//! Generates two outputs per [`ServiceDef`]:
//!
//! 1. **`service.rs`** — Rust ext-php-rs glue that wraps each registered PHP
//!    callable as `Arc<dyn <HandlerContractDef::trait_name>>` via a blocking
//!    callback bridge (PHP is single-threaded per request), builds the core
//!    service via the owner type's registration and run entrypoints, and exposes
//!    a `#[php_function]` entry point.
//!
//! 2. **`service.php`** — An idiomatic PHP class mirroring the service's
//!    constructor, configurator methods, and registration methods, with a
//!    `run(...)` method that delegates to the native extension.
//!
//! All names are derived entirely from the [`ApiSurface`] IR — no transport-
//! or domain-specific assumptions are made anywhere in this module.

mod helpers;
mod php;
mod rust;
mod type_mapping;

#[cfg(test)]
mod busy_tests;
#[cfg(test)]
mod tests;

use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;
use std::path::PathBuf;

pub(super) use php::gen_service_php;
pub(super) use rust::gen_service_rs;

/// `Owner.method` keys of the registrations and entrypoints. `service.rs` serves these; the class
/// method the binding pass would write cannot take a handler or consume the owner.
pub(super) fn service_method_keys(api: &ApiSurface) -> impl Iterator<Item = String> + '_ {
    api.services.iter().flat_map(|service| {
        let registrations = service.registrations.iter().map(|registration| &registration.method);
        let entrypoints = service.entrypoints.iter().map(|entrypoint| &entrypoint.method);
        registrations
            .chain(entrypoints)
            .map(|method| format!("{}.{method}", service.name))
    })
}

pub(super) fn reject_unsafe_handler_bridges(
    api: &ApiSurface,
    allow_service_handler_callbacks: bool,
) -> anyhow::Result<()> {
    if allow_service_handler_callbacks {
        return Ok(());
    }
    if let Some(service) = api.services.iter().find(|service| !service.registrations.is_empty()) {
        anyhow::bail!(
            "PHP service `{}` is disabled because its handler registrations retain request-bound Zend callables behind Send + Sync Rust trait objects; remove PHP from the crate's languages, remove the service handler registrations, or set `[crates.php] allow_service_handler_callbacks = true` after guaranteeing originating-thread dispatch",
            service.name
        );
    }
    Ok(())
}

/// Generate all service-API files for the PHP backend.
///
/// Returns up to two `GeneratedFile`s per non-empty service list:
/// - `{output_dir}/service.rs`   — Rust ext-php-rs glue
/// - `{php_pkg}/Service.php`     — idiomatic PHP class
pub fn generate(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    if api.services.is_empty() {
        return Ok(vec![]);
    }

    use crate::core::config::resolve_output_dir;

    let output_dir = resolve_output_dir(config.output_paths.get("php"), &config.name, "crates/{name}-php/src/");

    let service_rs = gen_service_rs(api, config);

    let namespace = crate::backends::php::naming::php_autoload_namespace(config);
    let service_php = gen_service_php(api, &namespace);

    let output_base = config
        .php
        .as_ref()
        .and_then(|p| p.stubs.as_ref())
        .map(|s| PathBuf::from(&s.output))
        .unwrap_or_else(|| {
            let package_name = config.name.replace('-', "_");
            let default_dir = format!("packages/php/{}", package_name);
            PathBuf::from(resolve_output_dir(
                config.output_paths.get("php"),
                &config.name,
                &default_dir,
            ))
        });

    Ok(vec![
        GeneratedFile {
            path: PathBuf::from(&output_dir).join("service.rs"),
            content: service_rs,
            generated_header: true,
        },
        GeneratedFile {
            path: output_base.join("Service.php"),
            content: service_php,
            generated_header: true,
        },
    ])
}
