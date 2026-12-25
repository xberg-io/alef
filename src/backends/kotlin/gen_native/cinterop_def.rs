//! Emit the cinterop `.def` file for a Kotlin/Native project.

use crate::core::config::ResolvedCrateConfig;

/// The Kotlin package cinterop puts the C declarations in. A crate name may hold hyphens.
pub(crate) fn package_name(config: &ResolvedCrateConfig) -> String {
    config.name.replace('-', "_")
}

/// Generate the contents of the `<crate>.def` cinterop definition file.
///
/// `headerFilter` matches header paths, not symbols. The C23 dialect makes cbindgen's error code
/// header declare one `enum` type; before C23 it declares an `enum` and a `typedef` of the same
/// name, which cinterop rejects. The include and library directories are machine paths, so the
/// Gradle build supplies them. ~keep
pub(crate) fn emit_def_file(config: &ResolvedCrateConfig) -> String {
    let header = config.ffi_header_name();
    let lib_name = config.ffi_lib_name();
    let package = package_name(config);

    format!(
        "headers = {header}\nheaderFilter = {header}\npackage = {package}\ncompilerOpts = -std=c2x\n\
         linkerOpts = -l{lib_name}\n"
    )
}
