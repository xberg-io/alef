//! Intel macOS (`x86_64-apple-darwin`) is not a supported target (ADR 0044). A configuration that
//! still names it is rejected, or warned about where the entry has no effect on the output.

use super::new_config::ResolveError;
use super::resolved::ResolvedCrateConfig;

#[cfg(test)]
#[path = "intel_macos_tests.rs"]
mod tests;

/// The removed Rust target triple.
pub(crate) const INTEL_MACOS_TRIPLE: &str = "x86_64-apple-darwin";

/// The removed `[targets]` key.
pub(crate) const INTEL_MACOS_TARGET_KEY: &str = "mac_intel";

/// Whether `value` is the Rust triple or an ecosystem's platform label for Intel macOS.
pub(crate) fn is_intel_macos(value: &str) -> bool {
    matches!(
        value,
        INTEL_MACOS_TRIPLE | "darwin-x64" | "osx-x64" | "macos-x86_64" | "macos-x64" | "x86_64-darwin" | "x86_64-macos"
    )
}

/// The explanation every rejection carries.
pub(crate) const UNSUPPORTED: &str =
    "Intel macOS (x86_64) is not supported; only Apple Silicon (aarch64-apple-darwin) macOS builds are published";

/// Reject a `[targets] mac_intel = true`, and drop a `false` one with a warning.
pub(crate) fn take_target_toggle(
    crate_name: &str,
    targets: &mut std::collections::BTreeMap<String, bool>,
) -> Result<(), ResolveError> {
    match targets.remove(INTEL_MACOS_TARGET_KEY) {
        Some(true) => Err(ResolveError::InvalidConfig(format!(
            "crate `{crate_name}`: `[targets] {INTEL_MACOS_TARGET_KEY} = true`: {UNSUPPORTED}. Delete the key"
        ))),
        Some(false) => {
            tracing::warn!(
                "crate `{crate_name}`: `[targets] {INTEL_MACOS_TARGET_KEY}` has no effect because {UNSUPPORTED}; \
                 delete the key"
            );
            Ok(())
        }
        None => Ok(()),
    }
}

/// Reject settings that would make alef build, publish or depend on an Intel macOS artifact.
pub(crate) fn enforce(config: &ResolvedCrateConfig) -> Result<(), ResolveError> {
    for setting in ineffective_settings(config) {
        tracing::warn!(
            "crate `{}`: {setting} has no effect because {UNSUPPORTED}; delete it",
            config.name
        );
    }
    let rejected = rejected_settings(config);
    if rejected.is_empty() {
        return Ok(());
    }
    Err(ResolveError::InvalidConfig(format!(
        "crate `{}`: {UNSUPPORTED}. Remove it from: {}",
        config.name,
        rejected.join(", ")
    )))
}

fn rejected_settings(config: &ResolvedCrateConfig) -> Vec<String> {
    let mut found = Vec::new();
    let mut check = |setting: String, value: &str| {
        if is_intel_macos(value) {
            found.push(format!("{setting} (`{value}`)"));
        }
    };

    if let Some(elixir) = &config.elixir {
        for target in &elixir.nif_targets {
            check("elixir.nif_targets".to_string(), target);
        }
    }
    for component in &config.components {
        for target in component.targets.iter().flatten() {
            check(format!("components.{}.targets", component.name), target);
        }
        for target in &component.bundled_on {
            check(format!("components.{}.bundled_on", component.name), target);
        }
    }
    if let Some(publish) = &config.publish {
        let mut languages: Vec<_> = publish.languages.iter().collect();
        languages.sort_by_key(|(name, _)| name.as_str());
        for (name, language) in languages {
            for platform in language.npm_subpackage_platforms.iter().flatten() {
                check(format!("publish.languages.{name}.npm_subpackage_platforms"), platform);
            }
            if let Some(rid) = &language.csharp_rid {
                check(format!("publish.languages.{name}.csharp_rid"), rid);
            }
            if let Some(classifier) = &language.jni_classifier {
                check(format!("publish.languages.{name}.jni_classifier"), classifier);
            }
        }
    }
    if let Some(e2e) = &config.e2e {
        for (table, packages) in [
            ("e2e.packages", &e2e.packages),
            ("e2e.registry.packages", &e2e.registry.packages),
        ] {
            let mut packages: Vec<_> = packages.iter().collect();
            packages.sort_by_key(|(name, _)| name.as_str());
            for (name, package) in packages {
                for platform in package.platform_hashes.keys() {
                    check(format!("{table}.{name}.platform_hashes"), platform);
                }
            }
        }
    }
    found
}

/// Settings that name Intel macOS but cannot put it into any output.
fn ineffective_settings(config: &ResolvedCrateConfig) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(node) = &config.node
        && node.exclude_platforms.iter().any(|platform| is_intel_macos(platform))
    {
        found.push("the Intel entry in `node.exclude_platforms`".to_string());
    }

    macro_rules! overrides {
        ($($setting:literal => $language:ident . $field:ident),+ $(,)?) => {$(
            for entry in config.$language.iter().flat_map(|language| &language.$field) {
                if cfg_selects_intel_macos(&entry.cfg) {
                    found.push(format!("the `{}` entry with cfg `{}`", $setting, entry.cfg));
                }
            }
        )+};
    }
    overrides!(
        "dart.target_dep_overrides" => dart.target_dep_overrides,
        "elixir.target_dep_overrides" => elixir.target_dep_overrides,
        "ffi.target_dep_overrides" => ffi.target_dep_overrides,
        "jni.target_dep_overrides" => jni.target_dep_overrides,
        "node.target_dep_overrides" => node.target_dep_overrides,
        "php.target_dep_overrides" => php.target_dep_overrides,
        "python.target_dep_overrides" => python.target_dep_overrides,
        "ruby.target_dep_overrides" => ruby.target_dep_overrides,
        "swift.target_dep_overrides" => swift.target_dep_overrides,
        "swift.ffi_target_dep_overrides" => swift.ffi_target_dep_overrides,
    );
    found
}

/// Only the unambiguous spellings: a `not(..)` expression may well exclude Intel macOS.
fn cfg_selects_intel_macos(cfg: &str) -> bool {
    let cfg: String = cfg.chars().filter(|c| !c.is_whitespace()).collect();
    cfg == INTEL_MACOS_TRIPLE
        || (!cfg.contains("not(") && cfg.contains(r#"target_os="macos""#) && cfg.contains(r#"target_arch="x86_64""#))
}
