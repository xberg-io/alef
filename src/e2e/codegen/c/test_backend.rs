//! The C stub of a trait bridge in a test file: callbacks and a vtable at file scope, and the
//! unregistration that follows the test.

use std::fmt::Write as _;

use serde_json::Value;

use super::effective_c_prefix;
use super::trait_bridge_snippet::{Callback, method_callback};
use crate::codegen::naming::{abi_symbol, pascal_to_snake, to_class_name};
use crate::core::config::{Language, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::ir::{EnumDef, MethodDef, TypeDef, TypeRef};
use crate::e2e::config::E2eConfig;
use crate::e2e::escape::{escape_c, sanitize_ident};
use crate::e2e::fixture::Fixture;

/// What every stub of one test file is rendered from.
pub(super) struct Stubs<'a> {
    pub(super) e2e_config: &'a E2eConfig,
    pub(super) config: &'a ResolvedCrateConfig,
    pub(super) type_defs: &'a [TypeDef],
    pub(super) enums: &'a [EnumDef],
}

/// The vtable a fixture's `test_backend` argument points at.
pub(super) fn vtable_name(fixture_id: &str) -> String {
    format!("alef_{}_vtable", sanitize_ident(fixture_id))
}

/// The id the stub of a fixture's `step`th call takes its symbols from: every call of a fixture
/// shares its id, and the stubs are all at file scope. 0 is the main call.
pub(super) fn stub_id(fixture_id: &str, step: usize) -> String {
    match step {
        0 => fixture_id.to_string(),
        step => format!("{fixture_id}_then{step}"),
    }
}

/// The name the stub registers under: `input.backend.name`, `input.name`, or `test-backend`.
pub(super) fn backend_name(fixture: &Fixture) -> String {
    fixture
        .input
        .get("backend")
        .and_then(|backend| backend.get("name"))
        .or_else(|| fixture.input.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("test-backend")
        .to_string()
}

const STRING_HELPERS: &str = r#"static char *alef_copy_callback_string(const char *value) {
    size_t length = strlen(value) + 1;
    char *copy = malloc(length);
    if (copy != NULL) {
        memcpy(copy, value, length);
    }
    return copy;
}

static void alef_release_callback_string(char *value) {
    free(value);
}
"#;

impl<'a> Stubs<'a> {
    pub(super) fn new(
        e2e_config: &'a E2eConfig,
        config: &'a ResolvedCrateConfig,
        type_defs: &'a [TypeDef],
        enums: &'a [EnumDef],
    ) -> Self {
        Self {
            e2e_config,
            config,
            type_defs,
            enums,
        }
    }

    /// Render each fixture's test with its follow-up calls into `out`, and the stubs they
    /// register at `includes_offset`.
    pub(super) fn render_tests(
        &self,
        out: &mut String,
        includes_offset: usize,
        fixtures: &[&Fixture],
        render_call: &impl Fn(&mut String, &Fixture) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let mut definitions = String::new();
        for (i, fixture) in fixtures.iter().enumerate() {
            render_call(out, fixture)?;
            super::follow_up::append(out, fixture, render_call)?;
            self.append(out, &mut definitions, fixture)?;
            if i + 1 < fixtures.len() {
                out.push('\n');
            }
        }
        out.insert_str(includes_offset, &definitions);
        Ok(())
    }

    /// Add the file-scope stub of `fixture`'s calls to `definitions`, and unregister what they
    /// register after the test function already rendered for the fixture in `out`.
    ///
    /// The function becomes a `static` one its replacement calls: a failed `assert` returns from
    /// it, and the unregistration still follows. ~keep
    fn append(&self, out: &mut String, definitions: &mut String, fixture: &Fixture) -> anyhow::Result<()> {
        let mut unregister = String::new();
        let calls = crate::e2e::codegen::follow_up::with_follow_up_steps(fixture);
        for (step, mut call_fixture) in calls.enumerate() {
            let call = self.e2e_config.resolve_call_for_fixture(
                call_fixture.call.as_deref(),
                &call_fixture.id,
                &call_fixture.resolved_category(),
                &call_fixture.tags,
                &call_fixture.input,
            );
            let prefix = effective_c_prefix(call, self.config);
            let args = call_fixture.resolved_args(call).to_vec();
            call_fixture.id = stub_id(&fixture.id, step);
            for arg in &args {
                if arg.arg_type != "test_backend" {
                    continue;
                }
                let Some(bridge) = self
                    .config
                    .trait_bridges_for(Language::Ffi)
                    .find(|bridge| Some(&bridge.trait_name) == arg.trait_name.as_ref())
                else {
                    continue;
                };
                let vtable = vtable_name(&call_fixture.id);
                if definitions.contains(&format!(" {vtable} = {{")) {
                    continue;
                }
                if !definitions.contains("alef_copy_callback_string(const char") {
                    definitions.push_str(STRING_HELPERS);
                }
                definitions.push_str(&self.definition(bridge, &call_fixture, &prefix));
                if bridge.unregister_fn.is_some() {
                    let symbol = abi_symbol(&prefix, &format!("unregister_{}", pascal_to_snake(&bridge.trait_name)));
                    let free = abi_symbol(&prefix, "free_string");
                    let name = escape_c(&backend_name(&call_fixture));
                    let _ = writeln!(unregister, "    {{");
                    let _ = writeln!(unregister, "        char *error = NULL;");
                    let _ = writeln!(unregister, "        (void){symbol}(\"{name}\", &error);");
                    let _ = writeln!(unregister, "        {free}(error);");
                    let _ = writeln!(unregister, "    }}");
                }
            }
        }
        if unregister.is_empty() {
            return Ok(());
        }
        let fn_name = sanitize_ident(&fixture.id);
        let declaration = format!("void test_{fn_name}(void) {{");
        let start = out.rfind(&declaration).ok_or_else(|| {
            anyhow::anyhow!(
                "C e2e generator: fixture `{}` registers a backend but rendered no test function",
                fixture.id
            )
        })?;
        out.replace_range(
            start..start + declaration.len(),
            &format!("static void alef_run_{fn_name}(void) {{"),
        );
        let _ = writeln!(out, "\nvoid test_{fn_name}(void) {{");
        let _ = writeln!(out, "    alef_run_{fn_name}();");
        out.push_str(&unregister);
        let _ = writeln!(out, "}}");
        Ok(())
    }

    /// The callbacks and the vtable of one stub.
    fn definition(&self, bridge: &TraitBridgeConfig, fixture: &Fixture, prefix: &str) -> String {
        let id = sanitize_ident(&fixture.id);
        let mut callbacks = Vec::new();
        if bridge.super_trait.is_some() {
            callbacks.extend(super::trait_bridge_snippet::super_callbacks(&backend_name(fixture)));
        }
        let trait_def = self.type_defs.iter().find(|t| t.name == bridge.trait_name);
        for method in trait_def.into_iter().flat_map(|t| &t.methods) {
            let lifecycle = bridge.super_trait.is_some()
                && (method.trait_source.is_some()
                    || matches!(method.name.as_str(), "name" | "version" | "initialize" | "shutdown"));
            let authored = crate::e2e::codegen::stub_returns::authored(fixture, &method.name).is_some();
            if lifecycle || bridge.ffi_skip_methods.contains(&method.name) || method.has_default_impl && !authored {
                continue;
            }
            callbacks.push(self.callback(method, fixture));
        }

        let mut out = String::new();
        let mut fields = String::new();
        for callback in &callbacks {
            let name = format!("alef_{id}_{}", callback.name.trim_start_matches("sample_"));
            let body = callback
                .return_value
                .replace("sample_copy_string", "alef_copy_callback_string");
            let _ = writeln!(out, "static {} {name}({}) {{", callback.return_type, callback.params);
            for initializer in &callback.initializers {
                let _ = writeln!(out, "    {initializer}");
            }
            let _ = writeln!(out, "    {body}");
            let _ = writeln!(out, "}}\n");
            let _ = writeln!(fields, "    .{} = {name},", callback.field);
        }
        let vtable_type = format!("{}{}VTable", to_class_name(prefix), bridge.trait_name);
        let _ = writeln!(out, "static const {vtable_type} {} = {{", vtable_name(&fixture.id));
        let _ = writeln!(out, "    .struct_size = sizeof({vtable_type}),");
        out.push_str(&fields);
        let _ = writeln!(out, "    .free_string = alef_release_callback_string,");
        let _ = writeln!(out, "}};\n");
        out
    }

    /// One method's callback, returning what `input.backend.<method>` authors or a trivial
    /// default, and reporting a failure that names the missing value otherwise.
    fn callback(&self, method: &MethodDef, fixture: &Fixture) -> Callback {
        let mut callback = method_callback(method);
        let authored = crate::e2e::codegen::stub_returns::authored(fixture, &method.name);
        if method.return_type == TypeRef::Unit {
            return callback;
        }
        // A duration returned as itself counts milliseconds on the C ABI.
        let bare = match &method.return_type {
            TypeRef::Optional(inner) => inner.as_ref(),
            ty => ty,
        };
        let value = match authored {
            Some(value) if *bare == TypeRef::Duration => Ok(value.clone()),
            _ => crate::e2e::codegen::stub_returns::wire::value(fixture, method, self.type_defs, self.enums),
        };
        let value = match value {
            Ok(value) => value,
            Err(reason) => {
                callback.return_value = format!(
                    "*out_error = alef_copy_callback_string(\"{}\");\n    return 1;",
                    escape_c(&reason)
                );
                return callback;
            }
        };
        callback.return_value = return_statements(&callback.params, &method.return_type, &value);
        callback
    }
}

/// The statements that hand `value` back through the callback's out-parameters or return.
fn return_statements(params: &str, ty: &TypeRef, value: &Value) -> String {
    let status = "return 0;";
    if value.is_null() {
        return status.to_string();
    }
    let as_is = matches!(ty, TypeRef::String | TypeRef::Char | TypeRef::Path)
        || crate::backends::ffi::trait_bridge::returns_byte_buffer(ty);
    let text = match value {
        Value::String(text) if as_is => text.clone(),
        other => other.to_string(),
    };
    let literal = escape_c(&text);
    if params.contains("size_t * out_result_len") {
        format!(
            "*out_result = (uint8_t *)alef_copy_callback_string(\"{literal}\");\n    *out_result_len = {};\n    {status}",
            text.len()
        )
    } else if params.contains("char ** out_result") {
        format!("*out_result = alef_copy_callback_string(\"{literal}\");\n    return *out_result == NULL ? -1 : 0;")
    } else {
        match value {
            Value::Bool(flag) => format!("return {};", u8::from(*flag)),
            other => format!("return {other};"),
        }
    }
}
