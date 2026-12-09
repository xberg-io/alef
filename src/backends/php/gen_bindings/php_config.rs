//! PHP binding configuration and its serde probe.
//!
//! Split out of `rust_bindings.rs` so that file stays within its size budget while the generated
//! getters gained shared-view caches (alef#1044).

use crate::backends::php::gen_bindings::types::is_tagged_data_enum;
use crate::codegen::generators::{AsyncPattern, RustBindingConfig};
use crate::core::config::{ResolvedCrateConfig, detect_serde_available, resolve_output_dir};
use crate::core::ir::ApiSurface;

/// Whether the generated PHP binding crate can use serde, and therefore whether `gen_php_struct`
/// puts `#[derive(serde::Serialize, serde::Deserialize)]` on the mirror structs it emits.
///
/// This is deliberately a CRATE-level question, not a per-type one. The `from_json` constructor
/// `gen_struct_methods_impl` emits is `serde_json::from_str::<Self>(..)` where `Self` is alef's own
/// generated mirror struct — never the core type — and that mirror's serde derives come from this
/// same probe. A core type that derives nothing (`TypeDef::has_serde == false`) therefore still gets
/// a working `from_json`, and a core type that derives everything still cannot have one in a crate
/// without serde. Both the runtime bindings and the PHPStan stub must key on this single value or
/// they select different constructor shapes for the same type. ~keep
pub(super) fn php_serde_available(config: &ResolvedCrateConfig) -> bool {
    detect_serde_available(&php_output_dir(config))
}

/// Whether the generated PHP crate *requires* serde, as opposed to merely having it on disk.
///
/// `gen_flat_data_enum`/`gen_flat_data_enum_methods` hardcode serde derives and `from_json` on every
/// tagged data enum with no gate at all, so one such enum forces serde on the crate no matter what
/// the manifest probe finds. Both the runtime bindings and the PHPStan stub must key on THIS value
/// rather than on `php_serde_available` alone: keying the stub on the bare probe lets it describe a
/// regular struct's constructor with the no-serde shape while the runtime — now serde-forced by the
/// enum — emits the serde shape. That is the same stub/runtime divergence bb0787c69 removed,
/// reappearing on the regular-struct axis. Deriving both from one function is what keeps them from
/// drifting; two copies of the same expression would not. ~keep
pub(super) fn php_crate_requires_serde(api: &ApiSurface, config: &ResolvedCrateConfig) -> bool {
    php_serde_available(config) || api.enums.iter().any(is_tagged_data_enum)
}

/// The generated PHP binding crate's source directory. Both the serde probe and the writer that
/// emits `lib.rs`/`config.m4` must resolve it identically: the probe reads the Cargo manifest one
/// level above the directory the writer writes into, so a second copy of the default would let
/// them disagree about which crate is being inspected. ~keep
pub(super) fn php_output_dir(config: &ResolvedCrateConfig) -> String {
    resolve_output_dir(config.output_paths.get("php"), &config.name, "crates/{name}-php/src/")
}

pub(super) fn binding_config(core_import: &str, has_serde: bool) -> RustBindingConfig<'_> {
    RustBindingConfig {
        struct_attrs: &["php_class"],
        field_attrs: &[],
        struct_derives: &["Clone"],
        method_block_attr: Some("php_impl"),
        constructor_attr: "",
        static_attr: None,
        function_attr: "#[php_function]",
        enum_attrs: &[],
        enum_derives: &[],
        needs_signature: false,
        signature_prefix: "",
        signature_suffix: "",
        core_import,
        async_pattern: AsyncPattern::TokioBlockOn,
        has_serde,
        type_name_prefix: "",
        option_duration_on_defaults: true,
        opaque_type_names: &[],
        skip_impl_constructor: false,
        cast_uints_to_i32: false,
        cast_large_ints_to_f64: false,
        named_non_opaque_params_by_ref: false,
        lossy_skip_types: &[],
        serializable_opaque_type_names: &[],
        never_skip_cfg_field_names: &[],
        emit_delegating_default_impl: true,
        skip_methods_when_not_delegatable: false,
        source_crate_remaps: &[],
        emit_delegating_default_for_types: None,
        delegate_deserialize_to_core_for_types: None,
        error_converters: None,
        type_paths: None,
        bytes_type_override: None,
        pyref_named_params: false,
        pyref_param_type_names: None,
    }
}
