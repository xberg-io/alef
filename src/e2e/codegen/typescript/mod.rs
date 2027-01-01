//! TypeScript e2e test generator using vitest.

#[cfg(test)]
mod assertion_wildcard_element_tests;
mod assertions;
pub(crate) mod config;
#[cfg(test)]
mod emit_test_backend_tests;
mod field_refusal;
#[cfg(test)]
mod is_true_tests;
mod json;
#[cfg(test)]
mod not_error_sibling_assertion_tests;
#[cfg(test)]
mod npmrc_marker_tests;
mod stub_authored;
pub(crate) mod test_file;
#[cfg(test)]
mod undeclared_key_refusal_tests;
mod visitors;
#[cfg(test)]
mod wasm_trait_bridge_stub_tests;

use crate::e2e::config::E2eConfig;
use crate::scaffold::version_floor;

use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::e2e::fixture::{Fixture, FixtureGroup};
use anyhow::Result;
use std::path::PathBuf;

use super::E2eCodegen;
use crate::codegen::generators::trait_bridge::to_camel_case;
use config::{render_file_setup, render_global_setup, render_package_json, render_tsconfig, render_vitest_config};
pub use test_file::render_test_file;
use test_file::resolve_node_function_name;

/// TypeScript e2e code generator.
pub struct TypeScriptCodegen;

impl E2eCodegen for TypeScriptCodegen {
    fn generate(
        &self,
        groups: &[FixtureGroup],
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
        functions: &[crate::core::ir::FunctionDef],
        errors: &[crate::core::ir::ErrorDef],
    ) -> Result<Vec<GeneratedFile>> {
        let output_base = PathBuf::from(e2e_config.effective_output()).join(self.language_name());
        let tests_base = output_base.join("tests");

        let mut files = Vec::new();

        // Resolve call config with overrides — use "node" key (Language::Node).
        let call = &e2e_config.call;
        let overrides = call.overrides.get("node");
        let module_path = overrides
            .and_then(|o| o.module.as_ref())
            .cloned()
            .unwrap_or_else(|| call.module.clone());
        let function_name = overrides.and_then(|o| o.function.as_ref()).cloned().unwrap_or_else(|| {
            let default_cc = e2e_config.resolve_call(None);
            resolve_node_function_name(default_cc)
        });
        let client_factory = overrides.and_then(|o| o.client_factory.as_deref());

        // Resolve package config.
        let node_pkg = e2e_config.resolve_package("node");
        let pkg_path = node_pkg
            .as_ref()
            .and_then(|p| p.path.as_ref())
            .cloned()
            .unwrap_or_else(|| "../../packages/node".to_string());
        let pkg_name = node_pkg
            .as_ref()
            .and_then(|p| p.name.as_ref())
            .cloned()
            .unwrap_or_else(|| module_path.clone());
        let pkg_version = node_pkg
            .as_ref()
            .and_then(|p| p.version.as_ref())
            .cloned()
            .or_else(|| config.resolved_version())
            .unwrap_or_else(|| "0.1.0".to_string());

        let has_http_fixtures = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());

        // Server-pattern app_harness.mjs (spinning up the SUT as an HTTP server)
        // is emitted by a consumer extension via Extension::emit_e2e —
        // server-pattern e2e is not generic, so alef does not generate it.

        let file_input_scan = super::file_inputs::FileInputScan::new(type_defs, enums);
        let calls: Vec<Fixture> = groups
            .iter()
            .flat_map(|g| g.fixtures.iter())
            .flat_map(super::with_follow_up_steps)
            .collect();
        let has_file_fixtures = calls.iter().any(|f| {
            let cc = e2e_config.resolve_call_for_fixture(
                f.call.as_deref(),
                &f.id,
                &f.resolved_category(),
                &f.tags,
                &f.input,
            );
            file_input_scan.fixture_uses_test_documents(f, cc)
        });

        // `harness_extras` deps support the alef-generated e2e harness code under
        // `e2e/{lang}/tests/` (Local dep mode). Registry mode emits the published-package
        // test_apps at `test_apps/{lang}/` whose tests only import the under-test package
        // and never need harness-specific dev deps. Injecting harness_extras here drags
        // unused native deps (e.g. upstream `tree-sitter`) into pnpm install, which can
        // break on newer Node SDKs that the unrelated native build doesn't support yet.
        let extras = match e2e_config.dep_mode {
            crate::e2e::config::DependencyMode::Local => e2e_config.harness_extras.get(self.language_name()),
            crate::e2e::config::DependencyMode::Registry => None,
        };
        let package_json_path = output_base.join("package.json");
        let package_json = render_package_json(
            &pkg_name,
            &pkg_path,
            &pkg_version,
            e2e_config.dep_mode,
            has_http_fixtures,
            extras,
        );
        files.push(GeneratedFile {
            content: version_floor::floor_e2e_package_json(&package_json, config, &package_json_path, extras),
            path: package_json_path,
            generated_header: false,
        });

        files.push(GeneratedFile {
            path: output_base.join("tsconfig.json"),
            content: render_tsconfig(),
            generated_header: false,
        });

        // Emit an `.npmrc` that disables frozen-lockfile for the e2e install.
        // A napi binding declares its platform binaries as optionalDependencies
        // pinned to the exact (not-yet-published) release version, so before that
        // version is on the registry a frozen `pnpm install` cannot resolve them
        // and fails with ERR_PNPM_OUTDATED_LOCKFILE — and pnpm refuses to add the
        // unresolvable optional specifiers to the lockfile, so it can never be
        // pre-satisfied. pnpm defaults frozen-lockfile to true in CI, so opt out
        // here; the e2e project is a disposable test harness, not a
        // reproducibility gate. pnpm reads `.npmrc` from the install cwd
        // (`cd e2e/<lang> && pnpm install`), so this scopes the override to e2e.
        files.push(GeneratedFile {
            path: output_base.join(".npmrc"),
            content: format!("; {}\n; frozen-lockfile is disabled: the under-test napi package pins platform optionalDependencies to the unpublished release version.\nfrozen-lockfile=false\n", crate::core::hash::STANDARD_HEADER_LINE),
            generated_header: false,
        });

        // Emit a sealed `pnpm-workspace.yaml` ONLY in Registry mode to isolate
        // the test app's devDependencies (vitest, etc.) from the outer workspace.
        // Without it, pnpm hoists/dedupes transitive deps against any parent
        // workspace and `vitest` ends up uninstalled locally, breaking e2e tests.
        //
        // In Local mode, the test app depends on the binding via `workspace:*`,
        // which MUST resolve through the consumer's root pnpm workspace. Emitting
        // the sealed marker would shadow the root and cause `pnpm install` to fail:
        // `ERR_PNPM_NO_MATCHING_VERSION_INSIDE_WORKSPACE`.
        //
        // For cleanup: if in Local mode, explicitly tell cleanup to remove any
        // stale pnpm-workspace.yaml (with or without alef header). This handles
        // the migration from Registry to Local mode, even if prior Registry-mode
        // emissions lacked the generated header.
        let workspace_yaml_path = output_base.join("pnpm-workspace.yaml");
        if e2e_config.dep_mode == crate::e2e::config::DependencyMode::Registry {
            // Registry mode: emit with generated header for proper cleanup tracking.
            //
            // Also emit `minimumReleaseAgeExclude` pinning the just-published
            // package version so pnpm 11.3+'s supply-chain freshness gate does
            // not reject installation of the package under test. The gate
            // rejects packages younger than the configured minimum release age
            // (default 24h); the sealed `packages: []` workspace root does not
            // inherit any outer `minimumReleaseAge: 0` override, so without this
            // allowlist `pnpm install` fails with a policy rejection on freshly
            // published `@xberg-io/*` releases. Symmetric with the wasm codegen.
            let workspace_yaml_content = {
                let mut content = String::from("packages: []\nallowBuilds:\n  esbuild: true\n  tree-sitter: true\n");
                use std::fmt::Write as _;
                // A napi binding fans out into per-platform optionalDependencies
                // (`<pkg>-darwin-arm64`, `<pkg>-linux-x64-gnu`, ...), each
                // published in the same release burst as the main package, so
                // pinning a single `pkg@version` is insufficient — every sibling
                // platform package would still trip the freshness gate. Exempt
                // the whole first-party scope (`@scope/*`) instead, which covers
                // the main package and all its platform siblings while keeping
                // the freshness gate active for every third-party dependency.
                // Fall back to the exact package name when it is unscoped.
                let exclude_pattern = match pkg_name.split_once('/') {
                    Some((scope, _)) if scope.starts_with('@') => format!("{scope}/*"),
                    _ => pkg_name.clone(),
                };
                let _ = write!(content, "minimumReleaseAgeExclude:\n  - '{exclude_pattern}'\n");
                content
            };
            files.push(GeneratedFile {
                path: workspace_yaml_path.clone(),
                content: workspace_yaml_content,
                generated_header: true,
            });
        } else {
            // Local mode: explicitly emit a cleanup marker to remove the file if
            // it exists, even without an alef header. This handles stale files
            // from prior Registry-mode runs or manual creation.
            if workspace_yaml_path.exists() {
                std::fs::remove_file(&workspace_yaml_path)
                    .map_err(|e| anyhow::anyhow!("Failed to remove stale pnpm-workspace.yaml: {}", e))?;
            }
        }

        // globalSetup spawns the mock-server binary and exposes its URL via
        // MOCK_SERVER_URL. Required whenever any fixture's call uses the mock
        // server — either via http blocks (real HTTP test fixtures), via
        // mock_response/mock_responses (function-call tests that build their
        // own URLs against MOCK_SERVER_URL), or because a client_factory is
        // wired to point at the mock server's `/fixtures/<id>` prefix.
        let any_needs_mock_server = calls.iter().any(|f| super::fixture_uses_mock_server(f, e2e_config));
        let needs_global_setup = client_factory.is_some() || has_http_fixtures || any_needs_mock_server;

        files.push(GeneratedFile {
            path: output_base.join("vitest.config.ts"),
            content: render_vitest_config(needs_global_setup, has_file_fixtures),
            generated_header: true,
        });

        // The server-pattern globalSetup (which spawns app_harness) is emitted by
        // a consumer extension. alef emits only the client/mock-server
        // globalSetup; when a server harness is configured the extension owns both
        // app_harness.mjs and its globalSetup.ts.
        let use_server_pattern = has_http_fixtures && !e2e_config.harness.imports.is_empty();
        if needs_global_setup && !use_server_pattern {
            files.push(GeneratedFile {
                path: output_base.join("globalSetup.ts"),
                content: render_global_setup(false, &e2e_config.alt_host),
                generated_header: true,
            });
        }

        if has_file_fixtures {
            files.push(GeneratedFile {
                path: output_base.join("setup.ts"),
                content: render_file_setup(&e2e_config.test_documents_dir),
                generated_header: true,
            });
        }

        let options_type = overrides.and_then(|o| o.options_type.clone());

        for group in groups {
            let active: Vec<_> = group
                .fixtures
                .iter()
                .filter(|fixture| is_node_fixture_runnable(fixture, e2e_config))
                .collect();

            if active.is_empty() {
                continue;
            }

            let category = crate::e2e::escape::sanitize_filename(&group.category);
            // Vitest runs each file in a process of its own, so a file is enough to isolate.
            let (isolated, shared): (Vec<_>, Vec<_>) = active.into_iter().partition(|fixture| {
                crate::e2e::codegen::registry_isolation::clears_a_registry(
                    fixture,
                    e2e_config,
                    config,
                    crate::core::config::Language::Node,
                    "node",
                )
            });
            for (filename, fixtures) in [
                (format!("{category}.test.ts"), shared),
                (format!("{category}_isolated.test.ts"), isolated),
            ] {
                if fixtures.is_empty() {
                    continue;
                }
                let content = render_test_file(
                    "node",
                    &group.category,
                    &fixtures,
                    &module_path,
                    &pkg_name,
                    &function_name,
                    &e2e_config.call.args,
                    options_type.as_deref(),
                    client_factory,
                    e2e_config,
                    type_defs,
                    enums,
                    functions,
                    "",
                    config,
                    errors,
                );
                files.push(GeneratedFile {
                    path: tests_base.join(filename),
                    content,
                    generated_header: true,
                });
            }
        }

        Ok(files)
    }

    fn render_snippet_body(
        &self,
        fixture: &Fixture,
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
    ) -> Result<String> {
        Ok(test_file::render_node_snippet_body(
            fixture,
            e2e_config,
            config,
            type_defs,
            enums,
            &[],
        ))
    }

    forward_snippet_rendering!(
        |fixture, e2e_config, config, session| Ok(test_file::render_node_in_session(
            fixture, e2e_config, config, session
        ))
    );

    fn renders_client_config(&self) -> bool {
        true
    }

    fn language_name(&self) -> &'static str {
        "node"
    }
}

fn is_node_fixture_runnable(fixture: &Fixture, e2e_config: &E2eConfig) -> bool {
    if !super::fixture_inclusion(fixture, "node", e2e_config).is_included() {
        return false;
    }

    if let Some(http) = &fixture.http {
        return http.expected_response.status_code != 101;
    }

    super::declares_assertions(fixture)
}

/// Emit a TypeScript/Node/WASM test backend stub for a trait-bridge fixture.
///
/// Generates a duck-typed TypeScript class `_TestStub_<fixture_id>` whose methods
/// return sensible default values via `Promise.resolve(...)` for async methods and
/// plain values for sync ones. When `super_trait` is set, a `name()` method is
/// emitted returning the fixture's name string extracted from `fixture.input`.
///
/// TypeScript/NAPI-RS bridges use duck typing — the class just needs to provide
/// the right methods that the NAPI-RS bridge's `register<Trait>` function can call.
///
/// The `language` parameter distinguishes `"node"` / `"typescript"` / `"wasm"` so
/// the emitter can use the correct `register` call convention (camelCase for JS).
///
/// `wasm_type_prefix` is the wasm-bindgen class prefix (e.g. `"Wasm"`) and must be
/// `""` for every non-wasm caller. Every enum a stub method references — in its
/// return-type annotation and in the JSON-quoted-variant cast the bridge boundary
/// requires — is a wasm-bindgen-emitted class under that prefix, exactly like every
/// other wasm type (see `gen_struct`/`gen_opaque_struct` in
/// `backends/wasm/gen_bindings/types.rs`); a bare `ProcessingStage` names nothing the
/// wasm package exports. napi-rs does not prefix its types, so node keeps the bare
/// name unchanged. ~keep
///
/// The returned `arg_expr` is `new _TestStub_<fixture_id>()`.
pub fn emit_test_backend(
    trait_bridge: &crate::core::config::TraitBridgeConfig,
    methods: &[&crate::core::ir::MethodDef],
    fixture: &Fixture,
    enums: &[crate::core::ir::EnumDef],
    type_defs: &[crate::core::ir::TypeDef],
    wasm_type_prefix: &str,
) -> super::TestBackendEmission {
    use crate::codegen::defaults::language_defaults;
    use crate::e2e::escape::{escape_js, sanitize_ident};
    use std::fmt::Write as FmtWrite;

    let stub_name = format!("_TestStub_{}", sanitize_ident(&fixture.id));
    let backend_name = extract_backend_name_from_input(&fixture.input, &fixture.id);
    let defaults = language_defaults("typescript");

    // Extract the backend input block if present (e.g., fixture.input.backend).
    // Used to populate method defaults like dimensions(), backend name, etc.
    let backend_input = fixture.input.get("backend").and_then(|v| v.as_object());

    let mut setup = String::new();
    let mut type_imports: Vec<String> = Vec::new();

    let _ = writeln!(setup, "class {stub_name} {{");

    // name()/version()/initialize()/shutdown() from the Plugin super-trait, if configured.
    // The napi-rs trait bridge builds a `ThreadsafeFunction` for all three synthetic
    // lifecycle methods unconditionally in its constructor (see
    // `NapiBridgeGenerator::tsfn_methods`/`plugin_lifecycle_methods`), so a stub missing
    // any of them throws `Object property '<name>' type mismatch ... received Undefined`
    // the moment `register_<trait>` is called, before the fixture's own methods run. ~keep
    if trait_bridge.super_trait.is_some() {
        let escaped = escape_js(&backend_name);
        let _ = writeln!(setup, "  name(): string {{ return \"{escaped}\"; }}");
        let _ = writeln!(setup, "  version(): string {{ return \"0.0.0\"; }}");
        let _ = writeln!(setup, "  initialize(): void {{ return undefined; }}");
        let _ = writeln!(setup, "  shutdown(): void {{ return undefined; }}");
    }

    // Emit all methods the high-level binding interface may call. Methods with
    // Rust default impls are optional in user code, but generated e2e stubs
    // provide no-op/default implementations for lifecycle probes.
    for method in methods {
        // Skip Plugin lifecycle methods if we already emitted them above.
        if trait_bridge.super_trait.is_some()
            && matches!(method.name.as_str(), "name" | "version" | "initialize" | "shutdown")
        {
            continue;
        }
        emit_ts_stub_method(
            &mut setup,
            method,
            &*defaults,
            backend_input,
            &stub_authored::Bridge {
                enums,
                types: type_defs,
                wasm_type_prefix,
            },
            &mut type_imports,
        );
    }

    // Emit dispose() method for cleanup. The test cleanup code calls dispose()
    // on trait bridge stubs to signal test teardown. This is a no-op in test stubs.
    let _ = writeln!(setup, "  async dispose(): Promise<void> {{ return undefined; }}");

    let _ = writeln!(setup, "}}");

    let arg_expr = format!("new {stub_name}()");

    super::TestBackendEmission {
        setup_block: setup,
        arg_expr,
        type_imports,
        teardown_block: String::new(),
    }
}

/// Format a single TypeScript stub method.
///
/// Async methods return `Promise.resolve(<default>)`. Sync methods return the
/// default value directly. All parameters are elided with `_p0`, `_p1`, ...
/// prefixes (TypeScript allows unused parameters when prefixed with `_`).
///
/// Method defaults are extracted from fixture.input.backend first, then fall
/// back to language defaults. For numeric types that would emit 0, emit 1
/// instead (downstream validation rejects 0 for counts like dimensions()).
fn emit_ts_stub_method(
    out: &mut String,
    method: &crate::core::ir::MethodDef,
    defaults: &dyn crate::codegen::defaults::LanguageDefaults,
    backend_input: Option<&serde_json::Map<String, serde_json::Value>>,
    bridge: &stub_authored::Bridge<'_>,
    type_imports: &mut Vec<String>,
) {
    let (enums, wasm_type_prefix) = (bridge.enums, bridge.wasm_type_prefix);
    use crate::e2e::escape::escape_js;
    use std::fmt::Write as FmtWrite;

    // Build parameter list: `_p0?: unknown, _p1?: unknown, ...`
    let params: Vec<String> = method
        .params
        .iter()
        .enumerate()
        .map(|(i, _)| format!("_p{i}?: unknown"))
        .collect();
    let params_str = params.join(", ");

    // Named types in e2e stubs must return JSON-serialisable strings: the NAPI-RS
    // bridge calls the JS method, coerces the return value to a string via
    // `coerce_to_string()`, then parses it as JSON into the Rust type.  Returning
    // `new TypeName()` would produce a JS object whose `.toString()` yields
    // `"[object Object]"` — not valid JSON — causing a deserialization error in the
    // bridge.  Return the string literal `"{}"` instead; it round-trips cleanly
    // through `serde_json` as an empty object.
    //
    // For numeric types in test backends, use 1 instead of 0 to satisfy validation
    // constraints (e.g., EmbeddingBackend::dimensions() must return > 0).
    //
    // Named enum returns are a special case: the bridge parses the coerced string
    // via `serde_json::from_str`, so the JS value must be the *JSON-quoted* variant
    // name (e.g. the JS string `"Early"`, quotes included) — a bare `Early` is not
    // valid JSON and fails to parse. The `as unknown as <Enum>` cast satisfies the
    // enum-typed return annotation (a plain string literal is not assignable to a
    // nominal TS enum type) while keeping the emitted runtime value untouched.
    let default_val = match &method.return_type {
        crate::core::ir::TypeRef::Unit => "undefined".to_string(),
        crate::core::ir::TypeRef::Named(name) if enums.iter().any(|e| &e.name == name) => {
            let prefixed_name = format!("{wasm_type_prefix}{name}");
            if !type_imports.contains(&prefixed_name) {
                type_imports.push(prefixed_name.clone());
            }
            let enum_def = enums.iter().find(|e| &e.name == name).expect("checked above");
            match enum_def.variants.first() {
                Some(variant) => format!("\"\\\"{}\\\"\" as unknown as {prefixed_name}", variant.name),
                // Enum with no variants (shouldn't happen in practice): still cast, since
                // `ts_stub_return_type` names this same enum regardless of variant count. ~keep
                None => format!("\"{{}}\" as unknown as {prefixed_name}"),
            }
        }
        // A non-enum Named type (a plain struct such as `ExtractedDocument`) still returns
        // the JSON-round-tripping `"{}"` string at runtime for the same coercion reason as
        // the enum case above, but the stub's OWN declared return type now names that real
        // struct (see `ts_stub_return_type`) rather than falling back to `string` — so the
        // body needs the same `as unknown as <Type>` cast the enum arm already uses, or the
        // literal's `string` type stops being assignable to its own method's declared
        // return type. Registering the import here (not just in `ts_stub_return_type`,
        // which has no `type_imports` to write to) is what makes the cast target resolve. ~keep
        crate::core::ir::TypeRef::Named(name) => {
            let prefixed_name = format!("{wasm_type_prefix}{name}");
            if !type_imports.contains(&prefixed_name) {
                type_imports.push(prefixed_name.clone());
            }
            format!("\"{{}}\" as unknown as {prefixed_name}")
        }
        crate::core::ir::TypeRef::String | crate::core::ir::TypeRef::Char | crate::core::ir::TypeRef::Path => {
            fixture_backend_value(backend_input, &method.name)
                .and_then(|val| val.as_str())
                .map(|s| format!("\"{}\"", escape_js(s)))
                .unwrap_or_else(|| defaults.emit_default(&method.return_type))
        }
        crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => {
            fixture_backend_value(backend_input, &method.name)
                .and_then(|val| val.as_bool())
                .map(|b| b.to_string())
                .unwrap_or_else(|| "false".to_string())
        }
        crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::F32)
        | crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::F64) => {
            fixture_backend_value(backend_input, &method.name)
                .and_then(|val| val.as_f64())
                .map(|n| n.to_string())
                .unwrap_or_else(|| "0.0".to_string())
        }
        crate::core::ir::TypeRef::Primitive(_) => {
            // Try to extract fixture value first, then fall back to 1 instead of 0
            if let Some(val) = fixture_backend_value(backend_input, &method.name) {
                // Emit the fixture value directly (primitives, numbers, etc.)
                match val {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::Bool(b) => b.to_string(),
                    _ => {
                        // Complex types: fall back to 1 for numeric
                        "1".to_string()
                    }
                }
            } else {
                // No fixture value: emit 1 instead of 0
                "1".to_string()
            }
        }
        other => defaults.emit_default(other),
    };
    let return_type = ts_stub_return_type(&method.return_type, enums, wasm_type_prefix);
    if let Some(name) = stub_authored::named_leaf(&method.return_type) {
        let prefixed_name = format!("{wasm_type_prefix}{name}");
        if !type_imports.contains(&prefixed_name) {
            type_imports.push(prefixed_name);
        }
    }
    let authored = fixture_backend_value(backend_input, &method.name)
        .and_then(|value| bridge.authored(value, &method.return_type, &return_type));
    let body = match authored
        .map(Ok)
        .or_else(|| bridge.default(&method.return_type, &return_type))
        .unwrap_or(Ok(default_val))
    {
        Ok(value) => format!("return {value};"),
        Err(reason) => {
            let message = format!("author input.backend.{}: {reason}", method.name);
            tracing::warn!("a TypeScript stub throws until the fixture does so: {message}");
            format!("throw new Error(\"{}\");", escape_js(&message))
        }
    };

    if method.is_async {
        let _ = writeln!(
            out,
            "  async {name}({params_str}): Promise<{return_type}> {{ {body} }}",
            name = to_camel_case(&method.name)
        );
    } else {
        let _ = writeln!(
            out,
            "  {name}({params_str}): {return_type} {{ {body} }}",
            name = to_camel_case(&method.name)
        );
    }
}

fn fixture_backend_value<'a>(
    backend_input: Option<&'a serde_json::Map<String, serde_json::Value>>,
    method_name: &str,
) -> Option<&'a serde_json::Value> {
    backend_input
        .and_then(|b| b.get(&method_name.to_lowercase()))
        .or_else(|| backend_input.and_then(|b| b.get(&to_camel_case(method_name))))
}

fn ts_stub_return_type(
    return_type: &crate::core::ir::TypeRef,
    enums: &[crate::core::ir::EnumDef],
    wasm_type_prefix: &str,
) -> String {
    match return_type {
        crate::core::ir::TypeRef::Unit => "void".to_string(),
        crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => "boolean".to_string(),
        crate::core::ir::TypeRef::Primitive(_) => "number".to_string(),
        // The NAPI declarations spell a duration as a number; WASM hands it over as JSON text. ~keep
        crate::core::ir::TypeRef::Duration if wasm_type_prefix.is_empty() => "number".to_string(),
        // Duck-typed trait-bridge stubs must declare a TS return type matching the
        // real napi-rs interface (e.g. `EmbeddingBackend.embed(): Promise<Array<
        // Array<number>>>`). The stub body already emits `[]` for list-typed
        // methods (see `default_val` above); falling through to the bare
        // `"string"` default below mismatched that `[]` against its own
        // declared return type (TS2322: `never[]` not assignable to `string`).
        crate::core::ir::TypeRef::Vec(inner) => {
            format!("Array<{}>", ts_stub_return_type(inner, enums, wasm_type_prefix))
        }
        crate::core::ir::TypeRef::Optional(inner) => ts_stub_return_type(inner, enums, wasm_type_prefix),
        // A Named type -- enum or plain struct -- gets its own real name as the annotation
        // instead of falling through to the generic `string` default: the real napi-rs
        // interface this stub implements (e.g. `OcrBackend.processImage(): Promise<
        // ExtractedDocument>`) never declares a bare `string` return for a struct-typed
        // method, and a stub whose declared type disagrees with the interface it is passed
        // to fails to typecheck regardless of what its body returns. The annotation must
        // name what the package actually exports: prefixed for wasm, bare for node (see
        // `emit_test_backend`'s `wasm_type_prefix` doc). ~keep
        crate::core::ir::TypeRef::Named(name) => format!("{wasm_type_prefix}{name}"),
        _ => "string".to_string(),
    }
}

/// Extract a backend name string from the fixture input JSON.
fn extract_backend_name_from_input(input: &serde_json::Value, fallback: &str) -> String {
    if let Some(obj) = input.as_object() {
        if let Some(s) = obj.get("name").and_then(|v| v.as_str()) {
            return s.to_string();
        }
        for v in obj.values() {
            if let Some(inner) = v.as_object()
                && let Some(s) = inner.get("name").and_then(|v| v.as_str())
            {
                return s.to_string();
            }
        }
        for v in obj.values() {
            if let Some(s) = v.as_str() {
                return s.to_string();
            }
        }
    }
    fallback.to_string()
}

/// Build a minimal `MethodDef` for tests.
#[cfg(test)]
fn test_method(
    name: &str,
    return_type: crate::core::ir::TypeRef,
    is_async: bool,
    has_default_impl: bool,
) -> crate::core::ir::MethodDef {
    crate::core::ir::MethodDef {
        name: name.to_string(),
        params: Vec::new(),
        return_type,
        original_return_type: None,
        is_async,
        is_static: false,
        error_type: None,
        doc: String::new(),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        cfg: None,
        sanitized: false,
        trait_source: None,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_name_is_node() {
        let codegen = TypeScriptCodegen;
        assert_eq!(codegen.language_name(), "node");
    }

    #[test]
    fn generate_empty_groups_produces_config_files_only() {
        use crate::core::config::NewAlefConfig;
        let cfg: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["node"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"
[crates.e2e.call]
function = "process"
module = "my-lib"
result_var = "result"
"#,
        )
        .unwrap();
        let mut e2e = cfg.crates[0].e2e.clone().unwrap();
        e2e.dep_mode = crate::e2e::config::DependencyMode::Registry;
        let resolved = cfg.resolve().unwrap().remove(0);
        let codegen = TypeScriptCodegen;
        let files = codegen.generate(&[], &e2e, &resolved, &[], &[], &[], &[]).unwrap();
        // package.json, tsconfig.json, vitest.config.ts, pnpm-workspace.yaml
        assert!(files.len() >= 3, "got {} files", files.len());

        // The node test app must emit its own pnpm-workspace.yaml in Registry
        // mode so that `pnpm install` does not sweep it into an outer
        // workspace and skip installing its devDependencies (vitest) locally.
        let workspace = files
            .iter()
            .find(|f| f.path.ends_with("pnpm-workspace.yaml"))
            .expect("node codegen in Registry mode must emit pnpm-workspace.yaml for install isolation");
        assert!(
            workspace.content.contains("packages:"),
            "pnpm-workspace.yaml must declare an isolated workspace root, got: {}",
            workspace.content
        );

        // The node e2e app must disable frozen-lockfile: a napi binding pins its
        // platform binaries as optionalDependencies to the unpublished release
        // version, which a frozen `pnpm install` cannot resolve pre-publish.
        let npmrc = files
            .iter()
            .find(|f| f.path.ends_with(".npmrc"))
            .expect("node codegen must emit .npmrc to disable frozen-lockfile for the e2e install");
        assert!(
            npmrc.content.contains("frozen-lockfile=false"),
            "e2e .npmrc must set frozen-lockfile=false, got: {}",
            npmrc.content
        );
    }

    #[test]
    fn local_mode_does_not_emit_pnpm_workspace_yaml() {
        use crate::core::config::NewAlefConfig;
        let cfg: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["node"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"
[crates.e2e.call]
function = "process"
module = "my-lib"
result_var = "result"
"#,
        )
        .unwrap();
        // Default dep_mode is Local (not Registry)
        let e2e = cfg.crates[0].e2e.clone().unwrap();
        assert_eq!(e2e.dep_mode, crate::e2e::config::DependencyMode::Local);
        let resolved = cfg.resolve().unwrap().remove(0);
        let codegen = TypeScriptCodegen;
        let files = codegen.generate(&[], &e2e, &resolved, &[], &[], &[], &[]).unwrap();

        // In Local mode, pnpm-workspace.yaml must NOT be emitted. The root
        // workspace will handle e2e/node naturally, and workspace:* deps will
        // resolve correctly through the parent workspace.
        let workspace = files.iter().find(|f| f.path.ends_with("pnpm-workspace.yaml"));
        assert!(
            workspace.is_none(),
            "Local mode must NOT emit pnpm-workspace.yaml; found: {:?}",
            workspace
        );
    }
}
