use super::dispatch::{gen_plugin_trampolines, gen_trampoline};
use super::helpers::{
    c_callback_return_type, c_trampoline_signature, method_with_excluded_substituted, optional_provider_name,
};
use super::registration::{gen_clear_fn, gen_unregistration_fn};
use super::wrapper::{gen_bridge_wrapper, gen_interface_method};
use crate::backends::go::c_symbols;
use crate::codegen::generators::trait_bridge::is_delegate_forwardable_defaulted_method;
use crate::core::config::{Language, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::{ApiSurface, TypeDef};
use heck::ToPascalCase;
use std::collections::HashSet;

/// Generate Go trait bridge interface, CGo callback trampolines, and registration functions.
///
/// # CGo callback strategy
///
/// CGo does not allow passing Go function values as C function pointers. The generated
/// code uses `cgo.Handle` to store the Go object and look it up in trampolines:
///
/// - A `//export go{Trait}{Method}` function receives `user_data unsafe.Pointer`.
/// - Inside the trampoline, `user_data` is converted to a `cgo.Handle` and dereferenced
///   to retrieve the Go object.
/// - The object's method is called, and the result is marshalled back to C.
/// - A static C helper in the CGo preamble constructs the vtable struct with trampoline
///   function pointers — this is valid because CGo compiles the preamble together with
///   the Go file that carries the `//export` declarations.
///
/// # Registration
///
/// `Register{Trait}(impl {Trait}) error` builds the C vtable, calls the C registration
/// function, and returns any error. The handle remains valid for the lifetime of the
/// plugin; a corresponding `Unregister{Trait}(name string) error` removes it.
///
/// Generate the complete trait_bridges.go file content for all configured trait bridges.
///
/// `pkg_name`: Go package name (e.g., `"sample_core"`).
/// `ffi_prefix`: C function prefix (e.g., `"sample_core"`).
/// `ffi_header`: C header filename (e.g., `"sample_core.h"`).
/// `ffi_crate_dir`: path from go output dir to the FFI crate dir.
/// `to_root`: relative path from go output dir to the repo root.
#[allow(clippy::too_many_arguments)]
pub fn gen_trait_bridges_file(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    pkg_name: &str,
    ffi_prefix: &str,
    ffi_header: &str,
    ffi_crate_dir: &str,
    to_root: &str,
) -> String {
    let mut out = String::with_capacity(16_384);

    // public binding surface (typically via `#[cfg_attr(alef, alef(skip))]` or
    let excluded_named_types: HashSet<&str> = api
        .excluded_type_paths
        .keys()
        .map(|s| s.as_str())
        .chain(api.types.iter().filter(|t| t.binding_excluded).map(|t| t.name.as_str()))
        .collect();

    out.push_str(&hash::header(CommentStyle::DoubleSlash));
    // NOTE: package_and_cgo.jinja already emits "package {name}\n\n/*\n#cgo..."
    out.push_str(&crate::backends::go::template_env::render(
        "package_and_cgo.jinja",
        crate::alef_context! {
            pkg_name => pkg_name,
            to_root => to_root,
            ffi_crate_dir => ffi_crate_dir,
            ffi_header => ffi_header,
        },
    ));
    out.push('\n');

    for bridge_cfg in config.trait_bridges_for(Language::Go) {
        if let Some(trait_def) = api.types.iter().find(|t| t.name == bridge_cfg.trait_name) {
            let pascal = bridge_cfg.trait_name.to_pascal_case();
            for method in trait_def
                .methods
                .iter()
                .filter(|m| !bridge_cfg.ffi_skip_methods.contains(&m.name))
            {
                let export_name = format!("go{}{}", pascal, method.name.to_pascal_case());
                let method_substituted = method_with_excluded_substituted(method, &excluded_named_types);
                let writeback = crate::codegen::generators::trait_bridge::writeback_param(
                    method,
                    &std::collections::HashSet::new(),
                );
                let c_sig =
                    c_trampoline_signature(&export_name, &method_substituted, writeback.map(|wb| wb.name.as_str()));
                let c_return_type = c_callback_return_type(&method_substituted);
                out.push_str(&crate::backends::go::template_env::render(
                    "extern_trampoline_decl.jinja",
                    crate::alef_context! {
                        export_name => export_name,
                        c_sig => c_sig,
                        c_return_type => c_return_type,
                    },
                ));
            }
            out.push_str(&crate::backends::go::template_env::render(
                "plugin_trampoline_decl.jinja",
                crate::alef_context! {
                    pascal => pascal.clone(),
                    method => "Name",
                },
            ));
            out.push_str(&crate::backends::go::template_env::render(
                "plugin_trampoline_decl.jinja",
                crate::alef_context! {
                    pascal => pascal.clone(),
                    method => "Version",
                },
            ));
            out.push_str(&crate::backends::go::template_env::render(
                "plugin_trampoline_decl.jinja",
                crate::alef_context! {
                    pascal => pascal.clone(),
                    method => "Initialize",
                },
            ));
            out.push_str(&crate::backends::go::template_env::render(
                "plugin_trampoline_decl.jinja",
                crate::alef_context! {
                    pascal => pascal.clone(),
                    method => "Shutdown",
                },
            ));
            out.push_str(&crate::backends::go::template_env::render(
                "plugin_free_user_data_extern.jinja",
                crate::alef_context! {
                    pascal => &pascal,
                },
            ));
        }
    }

    for bridge_cfg in config.trait_bridges_for(Language::Go) {
        if api.types.iter().any(|t| t.name == bridge_cfg.trait_name)
            && let Some(trait_def) = api.types.iter().find(|t| t.name == bridge_cfg.trait_name)
        {
            let trait_pascal = trait_def.name.to_pascal_case();
            let vtable_constructor = c_symbols::go_vtable_constructor_symbol(ffi_prefix, &trait_def.name);
            // Ask the FFI authority for the Rust struct spelling rather than re-deriving it from
            // `crate_name` — the FFI backend names the `#[repr(C)]` struct from `ffi_prefix`, and
            // the two inputs diverge whenever `[ffi] prefix` is configured (alef#525). cbindgen
            // then prepends its `[export] prefix` (the shouty-snake FFI prefix) verbatim to that
            // already-prefix-cased name, so the C header declares both segments — dropping either
            // one yields a cgo reference to a struct the header never defines. ~keep
            let c_vtable_struct = format!(
                "{}{}",
                crate::codegen::c_consumer::export_type_prefix(ffi_prefix),
                crate::backends::ffi::trait_bridge::vtable_struct_name(ffi_prefix, &trait_def.name)
            );
            let vtable_methods: Vec<_> = trait_def
                .methods
                .iter()
                .filter(|m| !bridge_cfg.ffi_skip_methods.contains(&m.name))
                .collect();
            let method_slots: Vec<minijinja::Value> = vtable_methods
                .iter()
                .map(|method| {
                    let field_name = heck::AsSnakeCase(&method.name).to_string();
                    let pascal_name = method.name.to_pascal_case();
                    crate::alef_context! {
                        field_name,
                        pascal_name,
                        has_default => is_delegate_forwardable_defaulted_method(trait_def, method),
                    }
                })
                .collect();
            let optional_params: Vec<String> = vtable_methods
                .iter()
                .filter(|method| is_delegate_forwardable_defaulted_method(trait_def, method))
                .map(|method| format!("int has_{}", heck::AsSnakeCase(&method.name)))
                .collect();
            let ctor_params = if optional_params.is_empty() {
                "void".to_string()
            } else {
                optional_params.join(", ")
            };

            out.push_str(&crate::backends::go::template_env::render(
                "vtable_constructor_helper.jinja",
                crate::alef_context! {
                    c_vtable_struct => &c_vtable_struct,
                    method_slots => method_slots,
                    ctor_params => &ctor_params,
                    trait_pascal => &trait_pascal,
                    vtable_constructor => &vtable_constructor,
                },
            ));
        }
    }

    out.push_str("*/\n");
    out.push_str("import \"C\"\n");
    out.push('\n');

    out.push_str("import (\n");
    out.push_str("\t\"encoding/json\"\n");
    out.push_str("\t\"fmt\"\n");
    out.push_str("\t\"os\"\n");
    out.push_str("\t\"runtime/cgo\"\n");
    out.push_str("\t\"sync\"\n");
    out.push_str("\t\"unsafe\"\n");
    out.push_str(")\n");
    out.push('\n');

    let has_trait_bridges = config
        .trait_bridges_for(Language::Go)
        .any(|cfg| api.types.iter().any(|t| t.name == cfg.trait_name));

    if has_trait_bridges {
        out.push_str("// handleRegistry tracks cgo.Handles by name to ensure proper cleanup on unregister.\n");
        out.push_str("// Without this, unregistered plugins can cause use-after-free crashes when Rust\n");
        out.push_str("// still holds vtable pointers and tries to invoke callbacks on deleted handles.\n");
        out.push_str("type handleRegistry struct {\n");
        out.push_str("\tmu      sync.Mutex\n");
        out.push_str("\thandles map[string]cgo.Handle\n");
        out.push_str("}\n");
        out.push('\n');

        out.push_str("var (\n");
        for bridge_cfg in config.trait_bridges_for(Language::Go) {
            if api.types.iter().any(|t| t.name == bridge_cfg.trait_name) {
                let trait_snake = super::helpers::registry_var_stem(&bridge_cfg.trait_name);
                out.push_str(&crate::backends::go::template_env::render(
                    "handle_registry_var.jinja",
                    crate::alef_context! {
                        trait_snake => &trait_snake,
                    },
                ));
            }
        }
        out.push_str(")\n");
        out.push('\n');

        out.push_str("// store adds a handle to the registry, keyed by name.\n");
        out.push_str("func (reg *handleRegistry) store(name string, handle cgo.Handle) {\n");
        out.push_str("\treg.mu.Lock()\n");
        out.push_str("\tdefer reg.mu.Unlock()\n");
        out.push_str("\tif old, ok := reg.handles[name]; ok {\n");
        out.push_str("\t\told.Delete()\n");
        out.push_str("\t}\n");
        out.push_str("\treg.handles[name] = handle\n");
        out.push_str("}\n");
        out.push('\n');

        out.push_str("// delete removes and deletes a handle from the registry by name.\n");
        out.push_str("func (reg *handleRegistry) delete(name string) {\n");
        out.push_str("\treg.mu.Lock()\n");
        out.push_str("\tdefer reg.mu.Unlock()\n");
        out.push_str("\tif handle, ok := reg.handles[name]; ok {\n");
        out.push_str("\t\tdelete(reg.handles, name)\n");
        out.push_str("\t\thandle.Delete()\n");
        out.push_str("\t}\n");
        out.push_str("}\n");
        out.push('\n');

        out.push_str("// clear removes and deletes all handles from the registry.\n");
        out.push_str("func (reg *handleRegistry) clear() {\n");
        out.push_str("\treg.mu.Lock()\n");
        out.push_str("\tdefer reg.mu.Unlock()\n");
        out.push_str("\tfor _, handle := range reg.handles {\n");
        out.push_str("\t\thandle.Delete()\n");
        out.push_str("\t}\n");
        out.push_str("\treg.handles = make(map[string]cgo.Handle)\n");
        out.push_str("}\n");
        out.push('\n');
    }

    for bridge_cfg in config.trait_bridges_for(Language::Go) {
        if let Some(trait_def) = api.types.iter().find(|t| t.name == bridge_cfg.trait_name) {
            let trait_snake = heck::AsSnakeCase(&trait_def.name).to_string();
            gen_trait_bridge(
                &mut out,
                trait_def,
                bridge_cfg,
                ffi_prefix,
                &excluded_named_types,
                &trait_snake,
            );
            out.push('\n');
        }
    }

    // Go rejects an unused import, and only some method signatures marshal through JSON.
    if !out.contains("json.") {
        out = out.replace("\t\"encoding/json\"\n", "");
    }
    out
}

/// The C symbol `Register{Trait}` calls across the ABI.
///
/// The FFI backend names this symbol from the bridge's configured `register_fn`, appended to the
/// prefix verbatim — it does *not* derive it from the trait name. Go composed
/// `{prefix}_register_{trait_snake}` instead, which links against nothing whenever `register_fn`
/// spells anything else. When no `register_fn` is configured the FFI backend exports no
/// registration block at all; Go still emits its `Register{Trait}` wrapper, so the trait-derived
/// spelling is kept for that case rather than silently emitting an empty symbol name. ~keep
fn register_symbol(bridge_cfg: &TraitBridgeConfig, ffi_prefix: &str, trait_name: &str) -> String {
    match bridge_cfg.register_fn.as_deref() {
        Some(register_fn) => c_symbols::trait_register_symbol(ffi_prefix, register_fn),
        None => c_symbols::trait_register_symbol(ffi_prefix, &format!("register_{}", heck::AsSnakeCase(trait_name))),
    }
}

/// Generate one trait bridge: interface, trampolines, registration/unregistration functions.
pub(super) fn gen_trait_bridge(
    out: &mut String,
    trait_def: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    ffi_prefix: &str,
    excluded_named_types: &HashSet<&str>,
    #[allow(unused_variables)] trait_snake: &str,
) {
    let trait_name = &trait_def.name;
    let trait_snake = super::helpers::registry_var_stem(trait_name);
    let trait_pascal = trait_name.to_pascal_case();

    out.push_str(&crate::backends::go::template_env::render(
        "trait_interface_header.jinja",
        crate::alef_context! {
            name => trait_name,
        },
    ));

    out.push_str(&crate::backends::go::template_env::render(
        "plugin_method_signature.jinja",
        crate::alef_context! {
            doc => "Name returns the plugin name.",
            method => "Name",
            return_type => "string",
        },
    ));

    out.push_str(&crate::backends::go::template_env::render(
        "plugin_method_signature.jinja",
        crate::alef_context! {
            doc => "Version returns the plugin version.",
            method => "Version",
            return_type => "string",
        },
    ));

    out.push_str(&crate::backends::go::template_env::render(
        "plugin_method_signature.jinja",
        crate::alef_context! {
            doc => "Initialize is called when the plugin is loaded.",
            method => "Initialize",
            return_type => "error",
        },
    ));

    out.push_str(&crate::backends::go::template_env::render(
        "plugin_method_signature.jinja",
        crate::alef_context! {
            doc => "Shutdown is called when the plugin is unloaded.",
            method => "Shutdown",
            return_type => "error",
        },
    ));

    for method in trait_def.methods.iter().filter(|m| {
        !bridge_cfg.ffi_skip_methods.contains(&m.name) && !is_delegate_forwardable_defaulted_method(trait_def, m)
    }) {
        let method_substituted = method_with_excluded_substituted(method, excluded_named_types);
        let writeback =
            crate::codegen::generators::trait_bridge::writeback_param(method, &std::collections::HashSet::new());
        gen_interface_method(out, &method_substituted, writeback.map(|wb| wb.name.as_str()));
    }

    out.push_str("}\n");
    out.push('\n');

    for method in trait_def.methods.iter().filter(|m| {
        !bridge_cfg.ffi_skip_methods.contains(&m.name) && is_delegate_forwardable_defaulted_method(trait_def, m)
    }) {
        let method_substituted = method_with_excluded_substituted(method, excluded_named_types);
        let writeback =
            crate::codegen::generators::trait_bridge::writeback_param(method, &std::collections::HashSet::new());
        let provider_name = optional_provider_name(&trait_pascal, method);
        out.push_str(&crate::backends::go::template_env::render(
            "trait_optional_interface_header.jinja",
            crate::alef_context! {
                name => &provider_name,
                trait_name => trait_name,
                method => &method.name,
            },
        ));
        gen_interface_method(out, &method_substituted, writeback.map(|wb| wb.name.as_str()));
        out.push_str("}\n\n");
    }

    gen_bridge_wrapper(
        out,
        trait_def,
        trait_name,
        &bridge_cfg.ffi_skip_methods,
        excluded_named_types,
    );

    for method in trait_def
        .methods
        .iter()
        .filter(|m| !bridge_cfg.ffi_skip_methods.contains(&m.name))
    {
        let export_name = format!("go{}{}", trait_pascal, method.name.to_pascal_case());
        out.push_str(&crate::backends::go::template_env::render(
            "export_marker.jinja",
            crate::alef_context! {
                name => &export_name,
            },
        ));
        let method_substituted = method_with_excluded_substituted(method, excluded_named_types);
        let writeback =
            crate::codegen::generators::trait_bridge::writeback_param(method, &std::collections::HashSet::new());
        gen_trampoline(
            out,
            trait_name,
            &trait_pascal,
            &method_substituted,
            writeback.map(|wb| wb.name.as_str()),
            is_delegate_forwardable_defaulted_method(trait_def, method),
        );
    }

    gen_plugin_trampolines(out, trait_name, &trait_pascal);

    out.push_str(&crate::backends::go::template_env::render(
        "register_function_header.jinja",
        crate::alef_context! {
            name => trait_name,
            register_fn => super::registration_surface::register_fn_name(trait_name),
        },
    ));

    let export_names: Vec<String> = trait_def
        .methods
        .iter()
        .filter(|m| !bridge_cfg.ffi_skip_methods.contains(&m.name))
        .map(|m| format!("go{}{}", trait_pascal, m.name.to_pascal_case()))
        .collect();

    let mut flag_decls = String::new();
    let mut ctor_args = Vec::new();
    for method in trait_def.methods.iter().filter(|m| {
        !bridge_cfg.ffi_skip_methods.contains(&m.name) && is_delegate_forwardable_defaulted_method(trait_def, m)
    }) {
        let go_flag = format!("has{}", method.name.to_pascal_case());
        let provider = optional_provider_name(&trait_pascal, method);
        flag_decls.push_str(&format!(
            "\t{go_flag} := 0\n\tif _, ok := impl.({provider}); ok {{\n\t\t{go_flag} = 1\n\t}}\n"
        ));
        ctor_args.push(format!("C.int({go_flag})"));
    }

    let vtable_constructor = c_symbols::go_vtable_constructor_symbol(ffi_prefix, trait_name);
    out.push_str(&crate::backends::go::template_env::render(
        "vtable_allocation_via_c_helper.jinja",
        crate::alef_context! {
            export_names => export_names,
            vtable_constructor => &vtable_constructor,
            flag_decls => &flag_decls,
            ctor_args => ctor_args.join(", "),
        },
    ));

    out.push_str(&crate::backends::go::template_env::render(
        "register_c_call.jinja",
        crate::alef_context! {
            c_function => register_symbol(bridge_cfg, ffi_prefix, trait_name),
            free_string_fn => c_symbols::free_string_symbol(ffi_prefix),
            trait_name => trait_name,
            trait_snake => trait_snake,
        },
    ));
    out.push_str("}\n");
    out.push('\n');

    out.push_str(&crate::backends::go::template_env::render(
        "unregister_function_header.jinja",
        crate::alef_context! {
            name => trait_name,
            unregister_fn => super::registration_surface::unregister_fn_name(trait_name),
        },
    ));

    out.push_str(&crate::backends::go::template_env::render(
        "unregister_c_call.jinja",
        crate::alef_context! {
            c_function => c_symbols::trait_unregister_symbol(ffi_prefix, trait_name),
            free_string_fn => c_symbols::free_string_symbol(ffi_prefix),
            trait_name => trait_name,
            trait_snake => trait_snake,
        },
    ));
    out.push_str("}\n");

    let unregister_block = gen_unregistration_fn(bridge_cfg, ffi_prefix, trait_name);
    if !unregister_block.is_empty() {
        out.push('\n');
        out.push_str(&unregister_block);
    }

    let clear_block = gen_clear_fn(bridge_cfg, ffi_prefix, trait_name);
    if !clear_block.is_empty() {
        out.push('\n');
        out.push_str(&clear_block);
    }
}
