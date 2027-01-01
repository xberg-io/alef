use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use crate::core::version::to_r_version;
use crate::scaffold::dependency_versions::ManagedVersions;
use crate::{scaffold::cargo_package_header, scaffold::render_extra_deps, scaffold::scaffold_meta};
use std::path::PathBuf;

pub(crate) fn scaffold_r(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    let versions = ManagedVersions::new(config, Language::R);
    let meta = scaffold_meta(config);
    let version = to_r_version(&api.version);
    let package_name = config.r_package_name();

    let mut description = meta.description.clone();
    if description.ends_with('.') {
        description.pop();
    }

    if meta.authors.is_empty() {
        anyhow::bail!("R scaffold requires package metadata authors; set package_metadata.authors or scaffold.authors");
    }
    let authors = meta
        .authors
        .iter()
        .map(|author| r_author(author))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let authors_r =
        crate::scaffold::template_env::render("r_authors.jinja", crate::alef_context! { authors => authors });
    let authors_r = authors_r.trim_end();
    let repository_lines = meta
        .configured_repository
        .as_deref()
        .map(|repository| format!("URL: {repository}\nBugReports: {repository}/issues"))
        .unwrap_or_default();
    let license = meta.license.as_deref().ok_or_else(|| {
        anyhow::anyhow!(
            "R scaffold requires package metadata license; set package_metadata.license or scaffold.license"
        )
    })?;

    let content = format!(
        r#"Package: {package}
Title: {title}
Version: {version}
{authors}
Description: {description}
    Rust bindings generated with extendr.
{repository_lines}
License: {license}
Depends: R (>= {r_min})
Imports: jsonlite
Suggests:
    testthat (>= 3.3.2),
    withr,
    roxygen2
SystemRequirements: Cargo (Rust's package manager), rustc (>= {rust_min})
Config/rextendr/version: {rextendr}
Encoding: UTF-8
Roxygen: list(markdown = TRUE)
RoxygenNote: 7.3.3
Config/testthat/edition: 3
"#,
        package = package_name,
        title = meta.description,
        version = version,
        authors = authors_r,
        description = description,
        repository_lines = repository_lines,
        license = crate::scaffold::license::to_r_license(license),
        rextendr = versions.get("cran:rextendr"),
        r_min = crate::core::template_versions::toolchain::R_MIN_VERSION,
        rust_min = crate::scaffold::rust_msrv::r_rust_min_version(config)?,
    );

    Ok(vec![GeneratedFile {
        path: PathBuf::from("packages/r/DESCRIPTION"),
        content,
        generated_header: true,
    }])
}

fn r_author(author: &str) -> anyhow::Result<minijinja::Value> {
    let (name, email) = crate::scaffold::parse_author(author);
    let email = email.trim();
    let (given, family) = if email.is_empty() {
        (name, None)
    } else {
        name.rsplit_once(' ')
            .map_or((name, None), |(given, family)| (given, Some(family)))
    };
    let given = serde_json::to_string(given)?;
    let family = family.map(serde_json::to_string).transpose()?;
    let email = if email.is_empty() {
        None
    } else {
        Some(serde_json::to_string(email)?)
    };
    Ok(crate::alef_context! { given => given, family => family, email => email })
}

pub(crate) fn scaffold_r_cargo(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    let versions = ManagedVersions::new(config, Language::R);
    let meta = scaffold_meta(config);
    let version = &api.version;
    let core_crate_dir = config.core_crate_dir();
    let ws = crate::scaffold::WorkspacePackageInheritance::default();
    let cargo_filters = crate::scaffold::cargo_package_file_filters(config);
    let pkg_header = cargo_package_header(
        &format!("{core_crate_dir}-r"),
        version,
        "2024",
        &meta,
        &ws,
        cargo_filters,
    );

    let has_async = api.functions.iter().any(|f| !f.binding_excluded && f.is_async)
        || api.types.iter().any(|t| t.methods.iter().any(|m| m.is_async))
        || !api.services.is_empty();
    let has_trait_bridges = config.trait_bridges_for(Language::R).next().is_some();
    let has_async_trait_bridges = config.trait_bridges_for(Language::R).any(|bridge| {
        api.types
            .iter()
            .any(|ty| ty.is_trait && ty.name == bridge.trait_name && ty.methods.iter().any(|method| method.is_async))
    });

    let configured_features = config.features_for_language(Language::R);
    let core_default_features = config.r.as_ref().and_then(|r| r.default_features).unwrap_or(true);
    let features_str = if configured_features.is_empty() {
        String::new()
    } else if core_default_features {
        let quoted: Vec<String> = configured_features.iter().map(|f| format!("\"{f}\"")).collect();
        format!(", features = [{}]", quoted.join(", "))
    } else {
        let quoted: Vec<String> = configured_features.iter().map(|f| format!("\"{f}\"")).collect();
        format!(", default-features = false, features = [{}]", quoted.join(", "))
    };
    let mut dep_lines: Vec<String> = vec![
        crate::scaffold::render_core_dep(
            &config.name,
            &format!("../../../../crates/{core_crate_dir}"),
            &features_str,
            version,
        ),
        format!("extendr-api = \"{}\"", versions.get("cargo:extendr-api")),
        format!(
            "serde = {{ version = \"{}\", features = [\"derive\"] }}",
            versions.get("cargo:serde")
        ),
        format!("serde_json = \"{}\"", versions.get("cargo:serde_json")),
    ];
    if has_async {
        dep_lines.push(format!(
            "tokio = {{ version = \"{}\", features = [\"rt-multi-thread\"] }}",
            versions.get("cargo:tokio")
        ));
    }
    if has_async_trait_bridges {
        dep_lines.push(format!("async-trait = \"{}\"", versions.get("cargo:async-trait")));
    }
    if has_trait_bridges {
        dep_lines.push(format!("tracing = \"{}\"", versions.get("cargo:tracing")));
    }
    let extra_deps = render_extra_deps(config, Language::R);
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
    dep_lines.extend(extra_deps.lines().map(ToOwned::to_owned));
    crate::scaffold::sort_dependency_lines(&mut dep_lines);
    let deps_section = dep_lines.join("\n");

    // Collect every feature name referenced by a `#[cfg(feature = "X")]` attribute
    // `#[cfg(feature = "X")]` gates produce `error: unexpected cfg condition value: X`
    let mut cfg_features = crate::codegen::cfg::collect_cfg_features(api);
    // A configured component's features gate implementation types the downloaded producer
    // cdylib compiles, not anything this binding wraps; see
    // `codegen::cfg::native_wrapper_default_features_for_config`. ~keep
    let component_features = crate::codegen::cfg::component_core_features(config);
    cfg_features.retain(|name| !component_features.contains(name));
    let features_block = if cfg_features.is_empty() {
        String::new()
    } else {
        let mut lines: Vec<String> = Vec::with_capacity(cfg_features.len() + 1);
        if configured_features.is_empty() || core_default_features {
            let default_list: Vec<String> = cfg_features.iter().map(|name| format!("\"{name}\"")).collect();
            lines.push(format!("default = [{}]", default_list.join(", ")));
        }
        for name in &cfg_features {
            lines.push(format!(
                r#"{name} = ["{core_dep_key}/{name}"]"#,
                core_dep_key = config.name
            ));
        }
        format!("\n[features]\n{}\n", lines.join("\n"))
    };

    let machete_block = if has_async_trait_bridges {
        "[package.metadata.cargo-machete]\nignored = [\"async-trait\", \"tracing\"]\n\n".to_string()
    } else if has_trait_bridges {
        "[package.metadata.cargo-machete]\nignored = [\"tracing\"]\n\n".to_string()
    } else {
        String::new()
    };

    let lints_section = crate::scaffold::cargo_lints_section(config);
    let cargo_content = format!(
        r#"{pkg_header}

{machete_block}[lib]
crate-type = ["staticlib", "lib"]
{features_block}
[dependencies]
{deps_section}
{lints_section}"#,
        pkg_header = pkg_header,
        lints_section = lints_section,
        machete_block = machete_block,
        deps_section = deps_section,
        features_block = features_block,
    );

    let r_package_name = config.r_package_name();
    let lib_name = r_package_name.replace('-', "_");
    let rust_lib_name = format!("{}_r", core_crate_dir).replace('-', "_");

    let prelude = config
        .r
        .as_ref()
        .map(|r| r.extra_makevars_prelude.clone())
        .unwrap_or_default();
    let extra_libs = config.r.as_ref().map(|r| r.extra_pkg_libs.clone()).unwrap_or_default();
    let prelude_block = if prelude.is_empty() {
        String::new()
    } else {
        format!("{}\n", prelude.join("\n"))
    };
    let extra_libs_str = if extra_libs.is_empty() {
        String::new()
    } else {
        format!(" {}", extra_libs.join(" "))
    };
    let makevars_content = format!(
        "CARGO_BUILD_ARGS = --release\nSTATLIB = ./rust/target/release/lib{rust_lib_name}.a\n{prelude_block}PKG_LIBS = -L./rust/target/release -l{rust_lib_name}{extra_libs_str} $(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS)\n\nall: $(SHLIB)\n\n$(STATLIB):\n\tcargo build --manifest-path ./rust/Cargo.toml $(CARGO_BUILD_ARGS)\n\n$(SHLIB): $(STATLIB)\n\nbinary:\n\tcd .. && R CMD INSTALL --build .\n\nclean:\n\trm -f $(SHLIB) $(STATLIB)\n\tcargo clean --manifest-path ./rust/Cargo.toml\n",
        rust_lib_name = rust_lib_name,
        prelude_block = prelude_block,
        extra_libs_str = extra_libs_str,
    );

    let makevars_in_content = makevars_content.clone();

    let makevars_win_content = format!(
        "CARGO_BUILD_ARGS = --release --target x86_64-pc-windows-gnu\nSTATLIB = ./rust/target/x86_64-pc-windows-gnu/release/{rust_lib_name}.lib\nPKG_LIBS = -L./rust/target/x86_64-pc-windows-gnu/release -l{rust_lib_name} -lws2_32 -ladvapi32 -luserenv -lbcrypt -lntdll\n\nall: $(SHLIB)\n\n$(STATLIB):\n\tcargo build --manifest-path ./rust/Cargo.toml $(CARGO_BUILD_ARGS)\n\n$(SHLIB): $(STATLIB)\n\nbinary:\n\tcd .. && R CMD INSTALL --build .\n\nclean:\n\trm -f $(SHLIB) $(STATLIB)\n\tcargo clean --manifest-path ./rust/Cargo.toml\n",
        rust_lib_name = rust_lib_name,
    );

    let entrypoint_c_content = format!(
        "// Generated entrypoint: forwards to the extendr-generated init function.\n// Do not edit — regenerate with `alef generate`.\n#include <R_ext/Visibility.h>\n\nvoid R_init_{lib_name}_extendr(void *dll);\n\nvoid attribute_visible R_init_{lib_name}(void *dll) {{\n    R_init_{lib_name}_extendr(dll);\n}}\n",
        lib_name = lib_name,
    );

    Ok(vec![
        GeneratedFile {
            path: PathBuf::from("packages/r/src/rust/Cargo.toml"),
            content: cargo_content,
            generated_header: true,
        },
        GeneratedFile {
            path: PathBuf::from("packages/r/src/Makevars"),
            content: makevars_content,
            generated_header: true,
        },
        GeneratedFile {
            path: PathBuf::from("packages/r/src/Makevars.in"),
            content: makevars_in_content,
            generated_header: true,
        },
        GeneratedFile {
            path: PathBuf::from("packages/r/src/Makevars.win.in"),
            content: makevars_win_content,
            generated_header: true,
        },
        GeneratedFile {
            path: PathBuf::from("packages/r/src/entrypoint.c"),
            content: entrypoint_c_content,
            generated_header: false,
        },
    ])
}
