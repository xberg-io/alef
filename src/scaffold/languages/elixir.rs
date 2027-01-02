use crate::core::backend::GeneratedFile;
use crate::core::config::{AdapterPattern, BridgeBinding, Language, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use crate::scaffold::dependency_versions::ManagedVersions;
use crate::{
    scaffold::capitalize_first, scaffold::cargo_package_header, scaffold::detect_workspace_inheritance_for_crate,
    scaffold::render_extra_deps, scaffold::scaffold_meta,
};
use heck::{ToPascalCase, ToSnakeCase};
use std::path::PathBuf;

/// The Elixir native crate's directory (relative to the project root), e.g.
/// `packages/elixir/native/my_lib_nif`.
///
/// Single source of truth for that formula: `scaffold_elixir_cargo` writes the crate's
/// Cargo.toml here, and a caller wanting to read that manifest back (e.g.
/// `RustlerBackend::generate_bindings`, cross-checking it against
/// `codegen::cfg::collect_cfg_features`) must derive the exact same path rather than
/// re-deriving it from an unrelated path such as `alef build`'s own `lib.rs` output directory --
/// which a `[crates.output] elixir = "..."` override can point somewhere this formula's `nif_name`
/// segment does not appear under at all. ~keep
pub(crate) fn elixir_native_crate_dir(config: &ResolvedCrateConfig) -> String {
    let nif_name = config.elixir_nif_crate_name();
    let pkg_dir = config.package_dir(Language::Elixir);
    format!("{pkg_dir}/native/{nif_name}")
}

fn exact_cargo_version_or_requirement(value: &str) -> String {
    if semver::Version::parse(value.trim()).is_ok() {
        format!("={value}")
    } else {
        value.to_owned()
    }
}

pub(crate) fn scaffold_elixir_cargo(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<Vec<GeneratedFile>> {
    let versions = ManagedVersions::new(config, Language::Elixir);
    let meta = scaffold_meta(config);
    let nif_name = config.elixir_nif_crate_name();
    let version = &api.version;
    let core_crate_dir = config.core_crate_dir();
    let native_crate_dir = elixir_native_crate_dir(config);
    let ws = detect_workspace_inheritance_for_crate(config.workspace_root.as_deref(), &native_crate_dir);
    let cargo_filters = crate::scaffold::cargo_package_file_filters(config);
    let pkg_header = cargo_package_header(&nif_name, version, "2024", &meta, &ws, cargo_filters);

    let extra_deps = render_extra_deps(config, Language::Elixir);
    let has_async = api.functions.iter().any(|f| !f.binding_excluded && f.is_async)
        || api.types.iter().any(|t| t.methods.iter().any(|m| m.is_async));
    let has_trait_bridges = config.trait_bridges_for(Language::Elixir).next().is_some();
    let mut uses_async_trait = false;
    for bridge in config.trait_bridges_for(Language::Elixir) {
        use crate::backends::rustler::trait_bridge::{active_bridge_trait, gen_trait_bridge};
        if let Some(trait_type) = active_bridge_trait(bridge, api) {
            let output = gen_trait_bridge(
                trait_type,
                bridge,
                &config.core_import_name(),
                &config.error_type_name(),
                &config.trait_bridge_error_constructor_without_source(&bridge.trait_name),
                api,
            )?;
            // A trait with no async method imports the macro without writing the attribute. ~keep
            if output.imports.iter().any(|import| import.starts_with("async_trait::"))
                || output.code.contains("#[async_trait::async_trait")
            {
                uses_async_trait = true;
                break;
            }
        }
    }
    let has_streaming = config
        .adapters
        .iter()
        .any(|a| matches!(a.pattern, AdapterPattern::Streaming));
    let needs_ahash = api
        .functions
        .iter()
        .any(|f| !f.binding_excluded && f.params.iter().any(|p| p.map_is_ahash));
    let lib_path_line = if let Some(elixir_out) = config.explicit_output.elixir.as_ref() {
        let output_dir = elixir_out.to_string_lossy();
        if output_dir.contains("/native/") {
            String::new()
        } else {
            let native_depth = std::path::Path::new(&native_crate_dir).components().count();
            let output_path = output_dir.trim_end_matches('/');
            let lib_path = format!(
                "{}{}{}",
                "../".repeat(native_depth),
                output_path.trim_start_matches('/'),
                "/lib.rs"
            );
            format!("path = \"{lib_path}\"\n")
        }
    } else {
        String::new()
    };

    let excluded_default_features: std::collections::HashSet<&str> = config
        .elixir
        .as_ref()
        .map(|c| c.excluded_default_features.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let features_str =
        crate::scaffold::core_dep_features_excluding(config, Language::Elixir, &excluded_default_features);
    let core_overrides = config
        .elixir
        .as_ref()
        .map(|c| c.target_dep_overrides.as_slice())
        .unwrap_or(&[]);
    // ~keep Exact defaults constrain Brotli's allocator dependencies without an invalid
    // version-only `[patch.crates-io]` entry. Explicit Cargo requirement overrides opt out
    // of that exact constraint; bare full versions retain the existing pin semantics.
    let resolution_pin_block = format!(
        "alloc-no-stdlib = \"{}\"\nalloc-stdlib = \"{}\"\nbrotli-decompressor = \"{}\"",
        exact_cargo_version_or_requirement(versions.get("cargo:alloc-no-stdlib")),
        exact_cargo_version_or_requirement(versions.get("cargo:alloc-stdlib")),
        exact_cargo_version_or_requirement(versions.get("cargo:brotli-decompressor")),
    );
    // Merge the cfg(false) resolution pins with any core target override blocks so every
    // `[target.'cfg(...)'.dependencies]` table is emitted in cargo-sort's alphabetical
    // predicate order on every path that writes the manifest. ~keep
    let (core_dep_line, core_target_blocks) = crate::scaffold::render_core_dep_with_overrides_and_extra_target_blocks(
        &config.name,
        &format!("../../../../crates/{core_crate_dir}"),
        &features_str,
        version,
        core_overrides,
        vec![("false".to_string(), resolution_pin_block)],
    );
    let mut dep_lines: Vec<String> = vec![
        format!("rustler = \"{}\"", versions.get("cargo:rustler")),
        format!(
            "serde = {{ version = \"{}\", features = [\"derive\"] }}",
            versions.get("cargo:serde")
        ),
        format!("serde_json = \"{}\"", versions.get("cargo:serde_json")),
    ];
    if needs_ahash {
        dep_lines.push(format!("ahash = \"{}\"", versions.get("cargo:ahash")));
    }
    if uses_async_trait {
        dep_lines.push(format!("async-trait = \"{}\"", versions.get("cargo:async-trait")));
    }
    if has_trait_bridges {
        dep_lines.push(format!("tracing = \"{}\"", versions.get("cargo:tracing")));
    }
    if has_async || has_trait_bridges || has_streaming || !api.services.is_empty() {
        dep_lines.push(format!(
            "tokio = {{ version = \"{}\", features = [\"rt-multi-thread\", \"sync\"] }}",
            versions.get("cargo:tokio")
        ));
    }
    if has_streaming && !dep_lines.iter().any(|l| l.starts_with("futures-util")) {
        dep_lines.push(format!("futures-util = \"{}\"", versions.get("cargo:futures-util")));
    }
    if !config.components.is_empty() {
        let alef_version = env!("CARGO_PKG_VERSION");
        for (name, dependency) in [
            ("alef-component-abi", format!("alef-component-abi = \"{alef_version}\"")),
            (
                "alef-component-runtime",
                format!("alef-component-runtime = \"{alef_version}\""),
            ),
            ("directories", "directories = \"6\"".to_owned()),
        ] {
            let configured = dep_lines.iter().map(String::as_str).chain(extra_deps.lines());
            if !crate::scaffold::cargo_dependency_declared(configured, name) {
                dep_lines.push(dependency);
            }
        }
    }
    for line in extra_deps.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty()
            && !dep_lines
                .iter()
                .any(|l| l.starts_with(trimmed.split('=').next().unwrap_or("")))
        {
            dep_lines.push(trimmed.to_owned());
        }
    }
    if !core_dep_line.is_empty() {
        dep_lines.push(core_dep_line);
    }
    crate::scaffold::sort_dependency_lines(&mut dep_lines);
    let deps_section = dep_lines.join("\n");
    let core_target_blocks_section = if core_target_blocks.is_empty() {
        String::new()
    } else if deps_section.is_empty() {
        format!("\n{core_target_blocks}")
    } else {
        format!("\n\n{core_target_blocks}")
    };

    let mut machete_ignored: Vec<&str> = Vec::new();
    if has_async || has_trait_bridges || has_streaming {
        machete_ignored.push("tokio");
    }
    if uses_async_trait {
        machete_ignored.push("async-trait");
    }
    if has_trait_bridges {
        machete_ignored.push("tracing");
    }
    if has_streaming {
        machete_ignored.push("futures-util");
    }
    if needs_ahash {
        machete_ignored.push("ahash");
    }
    machete_ignored.push("alloc-no-stdlib");
    machete_ignored.push("alloc-stdlib");
    machete_ignored.push("brotli-decompressor");
    let machete_section = if machete_ignored.is_empty() {
        String::new()
    } else {
        let ignored_list = machete_ignored
            .iter()
            .map(|d| format!("\"{d}\""))
            .collect::<Vec<_>>()
            .join(", ");
        format!("[package.metadata.cargo-machete]\nignored = [{ignored_list}]\n\n")
    };

    // Collect every upstream feature name referenced via `#[cfg(feature = "X")]` in the
    let referenced_features = crate::codegen::cfg::native_wrapper_default_features_for_config(api, config);

    // No `[crates.elixir] nif_features` override -> mirror the core crate's own declared
    // `[features] default = [...]` list rather than any alef-side guess at feature identity.
    // A consumer whose core crate declares no defaults simply forwards none. ~keep
    let base_features: std::collections::BTreeSet<String> =
        match config.elixir.as_ref().and_then(|c| c.nif_features.clone()) {
            Some(nif_features) => nif_features.into_iter().collect(),
            None => crate::scaffold::core_feature_closure(config, &[]).1,
        };
    let mut always_features: std::collections::BTreeSet<String> = base_features;
    always_features.extend(referenced_features.clone());
    // A config-only `excluded_default_features` name (gates no `#[cfg(feature = ...)]`, not
    // listed in `nif_features`, and not a canonical default present in the core crate's
    // manifest) must still get a forwarding entry below -- alef-task #374, regression in
    // `cargo_excluded_features_tests`. ~keep
    always_features.extend(excluded_default_features.iter().map(|name| (*name).to_string()));

    // features to the core crate. Without this, #[cfg(feature = "X")] arms fail
    //
    // A name in `excluded_default_features` is still declared below (so `cargo build --features
    // <name>` keeps working) but dropped from `default`, matching
    // `RubyConfig::excluded_default_features`. ~keep
    let features_table = {
        let lines = crate::codegen::cfg::cfg_default_and_forwarding_lines(
            &always_features,
            &config.name,
            &excluded_default_features,
        );
        format!("[features]\n{}\n\n", lines.join("\n"))
    };

    let check_cfg_block = {
        let csv = always_features
            .iter()
            .map(|f| format!("\"{f}\""))
            .collect::<Vec<_>>()
            .join(", ");
        // The `unexpected_cfgs` line stays a hand-written literal rather than routing
        // through `CargoLintsConfig::render` -- Cargo allows only one `[lints.rust]`
        // table per manifest, so a configured `[crates.cargo_lints.rust]` entry has
        // to become an extra sibling line under this same header, not a second one. ~keep
        let mut rust_lines = vec![format!(
            "unexpected_cfgs = {{ level = \"warn\", check-cfg = ['cfg(feature, values({csv}))'] }}"
        )];
        rust_lines.extend(config.cargo_lints.extra_rust_lines(&["unexpected_cfgs"]));
        let clippy_block = crate::scaffold::cargo_lints_clippy_block_with_rationale(config);
        let clippy_section = if clippy_block.is_empty() {
            String::new()
        } else {
            format!("\n\n{clippy_block}")
        };
        format!(
            "\n[lints.rust]\n{}{clippy_section}\n\n{}\n",
            rust_lines.join("\n"),
            config.cargo_lints.cargo_block()
        )
    };

    let content = format!(
        r#"{pkg_header}

{machete_section}[workspace]

[lib]
name = "{nif_name}"
{lib_path_line}
crate-type = ["cdylib"]

{features_table}[dependencies]
{deps_section}{core_target_blocks_section}{check_cfg_block}
"#,
        pkg_header = pkg_header,
        machete_section = machete_section,
        nif_name = nif_name,
        lib_path_line = lib_path_line,
        features_table = features_table,
        check_cfg_block = check_cfg_block,
        deps_section = deps_section,
        core_target_blocks_section = core_target_blocks_section,
    );

    Ok(vec![GeneratedFile {
        path: PathBuf::from(format!("{native_crate_dir}/Cargo.toml")),
        content,
        generated_header: true,
    }])
}

pub(crate) fn scaffold_elixir(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    let versions = ManagedVersions::new(config, Language::Elixir);
    let meta = scaffold_meta(config);
    let app_name = config.elixir_app_name();
    let nif_name = config.elixir_nif_crate_name();
    let version = &api.version;
    let pkg_dir = config.package_dir(Language::Elixir);
    let nif_targets = elixir_nif_targets(config).join(" ");

    let jason_dep = format!("\n      {{:jason, \"{jason}\"}},", jason = versions.get("hex:jason"));

    let external_elixir_src: Option<String> = config.explicit_output.elixir.as_ref().and_then(|elixir_out| {
        let elixir_out_str = elixir_out.to_string_lossy();
        let expected_lib = format!("{pkg_dir}/lib");
        if elixir_out_str.starts_with(&expected_lib) {
            return None;
        }
        let out = elixir_out_str.trim_matches('/');
        if let Some(inside) = out.strip_prefix(&format!("{pkg_dir}/")) {
            return Some(inside.to_string());
        }
        let pkg_depth = std::path::Path::new(&pkg_dir).components().count();
        Some(format!("{}{out}", "../".repeat(pkg_depth)))
    });

    let elixirc_paths_line = match external_elixir_src.as_deref() {
        Some(outside) if outside.starts_with("../") => {
            format!("\n      elixirc_paths: [\"lib\", Path.expand(\"{outside}\", __DIR__)],")
        }
        // Mix cannot find the sources of an absolute path that lies inside the project. ~keep
        Some(inside) => format!("\n      elixirc_paths: [\"lib\", \"{inside}\"],"),
        None => String::new(),
    };

    let nif_targets_list: Vec<&str> = nif_targets.split_whitespace().collect();
    let last_idx = nif_targets_list.len().saturating_sub(1);
    let targets_lines = nif_targets_list
        .iter()
        .enumerate()
        .map(|(idx, target)| {
            if idx == last_idx {
                format!("            \"{target}\"")
            } else {
                format!("            \"{target}\",")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let rustler_crates_block = format!(
        "rustler_crates: [\n        {nif_atom}: [\n          mode: :release,\n          targets: [\n{targets_lines}\n          ]\n        ]\n      ],",
        nif_atom = config.elixir_nif_crate_name(),
    );

    let lib_has_files_on_disk = {
        let lib_dir_rel = format!("{pkg_dir}/lib");
        let lib_dir = if let Some(ws_root) = config.workspace_root.as_deref() {
            ws_root.join(&lib_dir_rel)
        } else {
            PathBuf::from(&lib_dir_rel)
        };
        fn has_any_ex_file(dir: &std::path::Path) -> bool {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return false;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if has_any_ex_file(&path) {
                        return true;
                    }
                } else if path.extension().is_some_and(|e| e == "ex") {
                    return true;
                }
            }
            false
        }
        has_any_ex_file(&lib_dir)
    };
    let lib_populated = lib_has_files_on_disk
        || config
            .trait_bridges_for(Language::Elixir)
            .any(|b| b.bind_via != BridgeBinding::OptionsField);

    let mut files_entries: Vec<String> = vec![
        ".formatter.exs".into(),
        "mix.exs".into(),
        "README*".into(),
        "checksum-*.exs".into(),
        format!("native/{nif_name}/Cargo.toml"),
        format!("native/{nif_name}/Cargo.lock"),
    ];

    if let Some(ws_root) = config.workspace_root.as_deref() {
        let native_src_dir_rel = format!("{pkg_dir}/native/{nif_name}/src");
        let native_src_dir = ws_root.join(&native_src_dir_rel);
        if native_src_dir.exists() {
            files_entries.push(format!("native/{nif_name}/src"));
        } else if let Some(relative) = external_elixir_src.as_deref() {
            files_entries.push(relative.to_string());
        } else if !lib_populated {
            files_entries.push("lib".to_string());
        }
    } else if let Some(relative) = external_elixir_src.as_deref() {
        files_entries.push(relative.to_string());
    }

    let native_crate_dir_rel = format!("{pkg_dir}/native/{nif_name}");
    let build_rs_path = if let Some(ws_root) = config.workspace_root.as_deref() {
        ws_root.join(&native_crate_dir_rel).join("build.rs")
    } else {
        PathBuf::from(&native_crate_dir_rel).join("build.rs")
    };
    if build_rs_path.exists() {
        files_entries.push(format!("native/{nif_name}/build.rs"));
    }
    if lib_populated {
        files_entries.insert(0, "lib".into());
    }
    files_entries.extend(crate::scaffold::license::license_file_names(config));
    let files_line = files_entries.join(" ");

    const FILES_LINE_WRAP_OVERHEAD: usize = 17;
    const FORMATTER_LINE_LENGTH: usize = 140;
    let files_keyword = if files_line.len() + FILES_LINE_WRAP_OVERHEAD > FORMATTER_LINE_LENGTH {
        format!("\n        ~w({files_line})")
    } else {
        format!(" ~w({files_line})")
    };
    let links_line = meta
        .configured_repository
        .as_deref()
        .map(|repository| format!("links: %{{\"GitHub\" => \"{repository}\"}},"))
        .unwrap_or_default();
    let license = meta.license.as_deref().ok_or_else(|| {
        anyhow::anyhow!(
            "Elixir scaffold requires package metadata license; set package_metadata.license or scaffold.license"
        )
    })?;
    let maintainers = meta
        .authors
        .iter()
        .map(|author| serde_json::to_string(author).expect("maintainer serializes"))
        .collect::<Vec<_>>()
        .join(", ");
    let maintainers_line = if maintainers.is_empty() {
        String::new()
    } else {
        format!("maintainers: [{maintainers}],\n      ")
    };

    let content = format!(
        r#"{version_notice}
defmodule {module}.MixProject do
  use Mix.Project

  def project do
    [
      app: :{app_name},
      version: "{version}",
      elixir: "{elixir_requirement}",{elixirc_paths}
      {rustler_crates_block}
      description: "{description}",
      package: package(),
      deps: deps()
    ]
  end

  defp package do
    [
      licenses: ["{license}"],
      {maintainers_line}{links}
      files:{files_keyword}
    ]
  end

  defp deps do
    [{jason_dep}
      {{:rustler, "{rustler_hex}", runtime: false}},
      {{:rustler_precompiled, "{rustler_precompiled}"}},
      {{:credo, "{credo}", only: [:dev, :test], runtime: false}},
      {{:ex_doc, "{ex_doc}", only: :dev, runtime: false}}
    ]
  end
end
"#,
        version_notice = crate::scaffold::dependency_versions::override_notice_hash(Language::Elixir),
        module = app_name.to_pascal_case(),
        app_name = app_name,
        version = version,
        elixirc_paths = elixirc_paths_line,
        elixir_requirement = crate::core::template_versions::toolchain::ELIXIR_REQUIREMENT,
        rustler_crates_block = rustler_crates_block,
        files_keyword = files_keyword,
        jason_dep = jason_dep,
        description = meta.description,
        license = license,
        maintainers_line = maintainers_line,
        links = links_line,
        rustler_hex = versions.get("hex:rustler"),
        rustler_precompiled = versions.get("hex:rustler_precompiled"),
        credo = versions.get("hex:credo"),
        ex_doc = versions.get("hex:ex_doc"),
    );

    let formatter_content = r#"[
  import_deps: [:rustler],
  inputs: ["{mix,.formatter}.exs", "{config,lib,test}/**/*.{ex,exs}"],
  line_length: 140
]
"#;

    let mut files = vec![
        GeneratedFile {
            path: PathBuf::from(format!("{pkg_dir}/mix.exs")),
            content,
            generated_header: true,
        },
        GeneratedFile {
            path: PathBuf::from(format!("{pkg_dir}/.formatter.exs")),
            content: formatter_content.to_string(),
            generated_header: false,
        },
        GeneratedFile {
            path: PathBuf::from(format!("{pkg_dir}/.credo.exs")),
            content: r#"%{
  configs: [
    %{
      name: "default",
      strict: true,
      parse_timeout: 5000,
      files: %{
        included: [
          "lib/",
          "src/",
          "test/",
          "web/",
          "apps/*/lib/",
          "apps/*/src/",
          "apps/*/test/",
          "apps/*/web/"
        ],
        excluded: [
          ~r"/_build/",
          ~r"/deps/",
          ~r"/node_modules/"
        ]
      },
      checks: %{
        enabled: [
          {Credo.Check.Refactor.CyclomaticComplexity, max_complexity: 16}
        ]
      }
    }
  ]
}
"#
            .to_string(),
            generated_header: false,
        },
    ];

    for bridge_cfg in config.trait_bridges_for(Language::Elixir) {
        if bridge_cfg.bind_via == BridgeBinding::OptionsField {
            continue;
        }
        let trait_name_snake = bridge_cfg.trait_name.to_snake_case();
        let trait_name_camel = capitalize_first(&bridge_cfg.trait_name);
        let module_name = format!("{}{}Bridge", app_name.to_pascal_case(), trait_name_camel);
        let native_mod = format!("{}.Native", app_name.to_pascal_case());

        let bridge_content = format!(
            r#"defmodule {module_name} do
  @moduledoc """
  GenServer bridge for {trait_name} implementation in {app_name}.

  Handles incoming trait method calls from Rust and dispatches them to an implementation module.
  """

  use GenServer

  require Logger

  @doc """
  Start a GenServer linked to the current process.

  impl_module should be a module that implements the {trait_name} trait methods.
  """
  def start_link(impl_module) do
    GenServer.start_link(__MODULE__, impl_module, name: __MODULE__)
  end

  @impl GenServer
  def init(impl_module) do
    {{:ok, impl_module}}
  end

  @doc """
  Handle an incoming trait call message.

  Message format: {{:trait_call, method_atom, args, reply_id}}

  `args` arrives as a native Erlang map (no JSON decode); the reply stays JSON.

  Each call runs in its own process, so a callback that calls back into the same
  plugin is served instead of waiting on itself. Callbacks may run concurrently.
  """
  @impl GenServer
  def handle_info({{:trait_call, method, args, reply_id}}, impl_module) do
    {{:ok, _pid}} = Task.start(fn -> dispatch(impl_module, method, args, reply_id) end)
    {{:noreply, impl_module}}
  end

  defp dispatch(impl_module, method, args, reply_id) do
    method_name = to_string(method)
    ordered_args = ordered_args(impl_module, method_name, args)

    # Dispatch to the implementation module
    result = apply(impl_module, String.to_existing_atom(method_name), ordered_args)

    # Send result back to Rust
    {native_mod}.complete_trait_call(reply_id, Jason.encode!(result))
  catch
    kind, reason ->
      message = Exception.format_banner(kind, reason, __STACKTRACE__)
      Logger.error("Error calling #{{inspect(impl_module)}}.#{{method}}: #{{message}}")
      {native_mod}.fail_trait_call(reply_id, message)
  end

  defp ordered_args(impl_module, method_name, args) when is_map(args) do
    if function_exported?(impl_module, :__alef_arg_order__, 1) do
      impl_module.__alef_arg_order__(method_name)
      |> Enum.map(&Map.fetch!(args, &1))
    else
      args
      |> Map.keys()
      |> Enum.sort()
      |> Enum.map(&Map.fetch!(args, &1))
    end
  end

  defp ordered_args(_impl_module, _method_name, args) when is_list(args), do: args

  @doc """
  Register an implementation module, starting a GenServer to handle trait calls.
  """
  def register(impl_module) do
    plugin_name = impl_module.name()
    {{:ok, pid}} = start_link(impl_module)

    # Names of the functions the implementation module exports. Rust-defaulted
    # trait methods outside this list keep their Rust default behavior instead
    # of being dispatched to the module.
    implemented_methods =
      impl_module.__info__(:functions)
      |> Enum.map(fn {{name, _arity}} -> Atom.to_string(name) end)
      |> Enum.uniq()

    {native_mod}.register_{trait_name_snake}(pid, plugin_name, implemented_methods)
  end
end
"#,
            module_name = module_name,
            trait_name = bridge_cfg.trait_name,
            app_name = app_name,
            trait_name_snake = trait_name_snake,
            native_mod = native_mod,
        );

        let bridge_path = PathBuf::from(format!("{pkg_dir}/lib/{app_name}/{trait_name_snake}_bridge.ex"));
        files.push(GeneratedFile {
            path: bridge_path,
            content: bridge_content,
            generated_header: true,
        });
    }

    Ok(files)
}

fn elixir_nif_targets(config: &ResolvedCrateConfig) -> Vec<String> {
    config
        .elixir
        .as_ref()
        .filter(|elixir| !elixir.nif_targets.is_empty())
        .map(|elixir| elixir.nif_targets.clone())
        .unwrap_or_else(|| {
            crate::core::config::languages::DEFAULT_NIF_TARGETS
                .into_iter()
                .map(str::to_string)
                .collect()
        })
}

#[cfg(test)]
mod cargo_excluded_features_tests {
    use super::*;
    use crate::core::config::NewAlefConfig;

    /// Regression for alef-task #374: an `excluded_default_features` name that gates no item in
    /// the extracted API surface (e.g. a Cargo-only feature that only affects a dependency's
    /// `build.rs` linking, such as `libheif-sys` via `heic`) is never discovered by
    /// `crate::codegen::cfg::collect_cfg_features`, which walks `#[cfg(feature = "X")]`
    /// attributes on IR nodes. `always_features` unions that discovery set with `base_features`
    /// (canonical defaults intersected with the core crate's real `Cargo.toml`, or an explicit
    /// `nif_features` override), but a name that is neither cfg-discoverable, nor listed in
    /// `nif_features`, nor a canonical default present in the core crate's manifest never reaches
    /// `always_features` at all -- breaking `mix compile --force` with `--features <name>`-style
    /// opt-in, exactly the escape hatch `excluded_default_features` documents as always
    /// available. Deliberately picks `heic` (not one of the hardcoded canonical defaults
    /// `download`/`serde`/`config`) and configures no `nif_features`, so `base_features` cannot
    /// smuggle it in either. `get_core_crate_features` also finds no real `Cargo.toml` on disk for
    /// this fixture's `workspace_root`, so it contributes nothing here.
    #[test]
    fn scaffold_elixir_cargo_forwards_excluded_feature_not_referenced_by_any_cfg_attribute() {
        let cfg: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["elixir"]
[[crates]]
name = "sample-lib"
sources = []
[crates.elixir]
excluded_default_features = ["heic"]
"#,
        )
        .expect("valid config");
        let config = cfg.resolve().expect("resolve").remove(0);
        let api = ApiSurface {
            crate_name: "sample-lib".to_string(),
            version: "1.0.0".to_string(),
            ..Default::default()
        };

        let files = scaffold_elixir_cargo(&api, &config).expect("scaffold_elixir_cargo ok");
        let cargo_toml = &files
            .iter()
            .find(|f| f.path.to_string_lossy().ends_with("Cargo.toml"))
            .expect("Cargo.toml emitted")
            .content;

        assert!(
            cargo_toml.contains(r#"heic = ["sample-lib/heic"]"#),
            "a config-only excluded_default_features name (not referenced by any \
             #[cfg(feature = ...)] in the API surface, not in `nif_features`, and not a canonical \
             default present in the core crate's manifest) must still get a forwarding entry so \
             opting back in keeps working:\n{cargo_toml}"
        );
        let default_line = cargo_toml
            .lines()
            .find(|line| line.starts_with("default = ["))
            .expect("default array present");
        assert!(
            !default_line.contains("heic"),
            "default = [...] must NOT contain excluded `heic`; got: {default_line}"
        );
    }
}

#[cfg(test)]
mod path_safety_tests {
    use super::*;
    use crate::core::config::{NewAlefConfig, TraitBridgeConfig};

    #[test]
    fn elixir_trait_bridge_sink_fires_with_a_contained_app_path() {
        let parsed: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["elixir"]
[[crates]]
name = "sample-core"
sources = []
[crates.elixir]
app_name = "safe_app"
[crates.scaffold]
license = "MIT"
"#,
        )
        .expect("valid config");
        let mut config = parsed.resolve().expect("resolve").remove(0);
        config.replace_trait_bridges(vec![TraitBridgeConfig {
            trait_name: "Backend".into(),
            ..TraitBridgeConfig::default()
        }]);

        let files = scaffold_elixir(&ApiSurface::default(), &config).expect("Elixir scaffold renders");
        let bridge = files
            .iter()
            .find(|file| file.path.to_string_lossy().ends_with("safe_app/backend_bridge.ex"))
            .expect("the conditional trait-bridge sink must fire");
        crate::core::config::output::validate_output_path(&bridge.path).expect("trait-bridge path remains contained");
    }

    /// The bridge dispatched inline, so a callback calling back into the same plugin queued a
    /// message behind itself and timed out.
    #[test]
    fn elixir_trait_bridge_dispatches_each_call_outside_the_genserver() {
        let parsed: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["elixir"]
[[crates]]
name = "sample-core"
sources = []
[crates.scaffold]
license = "MIT"
"#,
        )
        .expect("valid config");
        let mut config = parsed.resolve().expect("resolve").remove(0);
        config.replace_trait_bridges(vec![TraitBridgeConfig {
            trait_name: "Backend".into(),
            ..TraitBridgeConfig::default()
        }]);

        let files = scaffold_elixir(&ApiSurface::default(), &config).expect("Elixir scaffold renders");
        let bridge = files
            .iter()
            .find(|file| file.path.ends_with("backend_bridge.ex"))
            .expect("trait bridge file");

        assert!(
            bridge
                .content
                .contains("Task.start(fn -> dispatch(impl_module, method, args, reply_id) end)"),
            "{}",
            bridge.content
        );
        assert!(
            bridge
                .content
                .contains(r#"Error calling #{inspect(impl_module)}.#{method}"#),
            "{}",
            bridge.content
        );
    }
}
