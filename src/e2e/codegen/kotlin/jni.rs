//! The suite of a desktop `ffi_style = "jni"` binding.
//!
//! That binding declares the surface of the Android AAR (the `<Trait>Bridge` objects, Kotlin data
//! classes and the facade object), so its tests render like `kotlin_android` ones, from the
//! `kotlin` configuration.

use crate::core::config::{KotlinFfiStyle, Language, ResolvedCrateConfig};
use crate::e2e::config::{CallConfig, E2eConfig};

/// The override key the Android renderer reads.
const ANDROID: &str = "kotlin_android";

/// Whether the `kotlin` backend emits the JNI binding.
pub(super) fn is_jni_binding(config: &ResolvedCrateConfig) -> bool {
    config.kotlin_ffi_style() == KotlinFfiStyle::Jni
        && config.kotlin.as_ref().and_then(|kotlin| kotlin.mode.as_deref()) != Some("kmp")
}

/// `e2e_config` with the `kotlin` overrides where the Android renderer reads them, and every
/// trait-bridge call pointed at the `<Trait>Bridge` object that replaces it.
pub(super) fn adapted(e2e_config: &E2eConfig, config: &ResolvedCrateConfig) -> E2eConfig {
    let mut adapted = e2e_config.clone();
    adapt_call(&mut adapted.call, config);
    for call in adapted.calls.values_mut() {
        adapt_call(call, config);
    }
    adapted
}

fn adapt_call(call: &mut CallConfig, config: &ResolvedCrateConfig) {
    if let Some(kotlin) = call.overrides.get("kotlin").cloned() {
        call.overrides.insert(ANDROID.to_string(), kotlin);
    }
    let Some((class, function)) = bridge_target(call, config) else {
        return;
    };
    let target = call.overrides.entry(ANDROID.to_string()).or_default();
    target.class = Some(class);
    target.function = Some(function.to_string());
}

/// The bridge object and method that stand for `call`, when it registers, unregisters or clears
/// backends.
fn bridge_target(call: &CallConfig, config: &ResolvedCrateConfig) -> Option<(String, &'static str)> {
    use crate::backends::kotlin_android::naming::bridge_object_name;
    use crate::backends::kotlin_android::trait_bridge::{CLEAR_METHOD, REGISTER_METHOD, UNREGISTER_METHOD};

    let name = call.core_lookup_name("kotlin");
    config.trait_bridges_for(Language::Kotlin).find_map(|bridge| {
        let registers = call
            .args
            .iter()
            .any(|arg| arg.arg_type == "test_backend" && arg.trait_name.as_ref() == Some(&bridge.trait_name));
        let method = if registers {
            REGISTER_METHOD
        } else if bridge.unregister_fn.as_deref() == Some(name.as_deref()?) {
            UNREGISTER_METHOD
        } else if bridge.clear_fn.as_deref() == Some(name.as_deref()?) {
            CLEAR_METHOD
        } else {
            return None;
        };
        Some((bridge_object_name(&bridge.trait_name), method))
    })
}
