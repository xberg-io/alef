use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RConfig {
    /// Per-dependency version overrides for the manifests alef regenerates for this
    /// language. Keys are ecosystem-qualified (`cargo:pyo3`, `pypi:pyrefly`, `maven:junit`,
    /// `hex:credo`, `gem:rspec`, `cran:rextendr`) and are listed, with the literal each one
    /// defaults to, by `alef::core::managed_versions`. An unknown key is rejected outright
    /// rather than ignored: silently dropping an override is the exact failure this table
    /// exists to prevent.
    #[serde(default)]
    pub dependency_versions: BTreeMap<String, String>,
    pub package_name: Option<String>,
    #[serde(default)]
    pub features: Option<Vec<String>>,
    /// Whether the generated R Rust crate should enable the core crate's default features.
    /// Defaults to true. Set to false with an explicit `features` list for curated targets
    /// such as `wasm-target`.
    #[serde(default)]
    pub default_features: Option<bool>,
    /// Override the serde rename_all strategy for JSON field names (e.g. "camelCase", "snake_case").
    /// When set, this takes priority over the IR type-level serde_rename_all.
    #[serde(default)]
    pub serde_rename_all: Option<String>,
    /// Functions to exclude from R binding generation.
    #[serde(default)]
    pub exclude_functions: Vec<String>,
    /// Types to exclude from R binding generation.
    #[serde(default)]
    pub exclude_types: Vec<String>,
    /// Per-field name remapping for this language. Key is `TypeName.field_name`, value is the
    /// desired binding field name. Applied after automatic keyword escaping.
    #[serde(default)]
    pub rename_fields: HashMap<String, String>,
    /// Prefix wrapper for default tool invocations. When set, prepends this string to default
    /// commands across all pipelines (lint, test, build, etc.).
    #[serde(default)]
    pub run_wrapper: Option<String>,
    /// Extra paths to append to default lint commands (format, check, typecheck).
    #[serde(default)]
    pub extra_lint_paths: Vec<String>,
    /// Extra Makefile fragments injected before `PKG_LIBS` in `Makevars`/`Makevars.in`.
    /// Each entry becomes its own line (e.g. `HEIF_LIBS = $(shell pkg-config --libs libheif)`).
    /// Useful for system libraries dynamically linked by Rust deps that R's `R CMD INSTALL`
    /// must also link against.
    #[serde(default)]
    pub extra_makevars_prelude: Vec<String>,
    /// Extra tokens appended to the `PKG_LIBS` variable in `Makevars`/`Makevars.in`,
    /// after the staticlib link. Combined with `extra_makevars_prelude` to inject
    /// downstream-managed link flags (e.g. `$(HEIF_LIBS)`).
    #[serde(default)]
    pub extra_pkg_libs: Vec<String>,
    /// Callback-only borrowed string-map accessors, keyed by visitor context type.
    ///
    /// With `[crates.r.visitor_context_accessors]` the context list gains a function element
    /// (`ctx$attributes()`) that reads the borrowed core context during the visitor callback,
    /// instead of copying the map into the list on every callback. A visitor that never calls it
    /// never builds the map. A context that does not opt in keeps the copied element.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub visitor_context_accessors: BTreeMap<String, String>,
    /// Generate tests for the hand-written R layer of the binding, run with
    /// `Rscript tools/alef_wrappers.R` in the R package directory. Defaults to `false`.
    #[serde(default)]
    pub wrapper_tests: bool,
}
