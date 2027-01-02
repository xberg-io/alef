//! Without `[crates.output]`, the Ruby, Elixir and R sources land in the crates their scaffolds
//! create.

use alef::backends::extendr::ExtendrBackend;
use alef::backends::magnus::MagnusBackend;
use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;

fn resolve(toml: &str) -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(toml).expect("config");
    config.resolve().expect("resolved config").remove(0)
}

fn config(extra: &str) -> ResolvedCrateConfig {
    resolve(&format!(
        "[workspace]\nlanguages = [\"ruby\", \"elixir\", \"r\"]\n\n[[crates]]\nname = \"sample-lib\"\n\
         sources = [\"src/lib.rs\"]\n{extra}"
    ))
}

fn paths(backend: &dyn Backend, config: &ResolvedCrateConfig) -> Vec<String> {
    let api = ApiSurface {
        crate_name: "sample-lib".into(),
        version: "0.1.0".into(),
        ..Default::default()
    };
    let mut files = backend.generate_bindings(&api, config).expect("bindings");
    files.extend(backend.generate_public_api(&api, config).expect("public API"));
    files
        .iter()
        .map(|file| file.path.display().to_string().replace('\\', "/"))
        .collect()
}

fn assert_contains(paths: &[String], expected: &str) {
    assert!(
        paths.iter().any(|path| path == expected),
        "{expected} not in {paths:#?}"
    );
}

fn assert_all_under(paths: &[String], extension: &str, directory: &str) {
    let matching = paths
        .iter()
        .filter(|path| path.ends_with(extension))
        .collect::<Vec<_>>();
    assert!(!matching.is_empty(), "no {extension} file in {paths:#?}");
    assert!(matching.iter().all(|path| path.starts_with(directory)), "{matching:#?}");
}

#[test]
fn unconfigured_outputs_follow_the_scaffolded_crates() {
    let config = config("");

    assert_contains(
        &paths(&MagnusBackend, &config),
        "packages/ruby/ext/sample_lib_rb/src/lib.rs",
    );
    let elixir = paths(&RustlerBackend, &config);
    assert_contains(&elixir, "packages/elixir/native/sample_lib_nif/src/lib.rs");
    assert_all_under(&elixir, ".ex", "packages/elixir/lib/");
    let r = paths(&ExtendrBackend, &config);
    assert_contains(&r, "packages/r/src/rust/src/lib.rs");
    assert_all_under(&r, ".R", "packages/r/R/");
}

#[test]
fn configured_outputs_are_kept() {
    let explicit = config("\n[crates.output]\nruby = \"bindings/ruby/src\"\n");
    assert_contains(&paths(&MagnusBackend, &explicit), "bindings/ruby/src/lib.rs");

    let templated = resolve(
        "[workspace]\nlanguages = [\"ruby\"]\n\n[workspace.output_template]\nruby = \"gems/{crate}/src\"\n\n\
         [[crates]]\nname = \"sample-lib\"\nsources = [\"src/lib.rs\"]\n",
    );
    assert_contains(&paths(&MagnusBackend, &templated), "gems/sample-lib/src/lib.rs");
}

#[test]
fn default_source_dirs_use_forward_slashes() {
    let config = config("");
    for language in ["ruby", "elixir", "r"] {
        let path = config.output_paths[language].to_string_lossy();
        assert!(!path.contains('\\'), "{language}: {path}");
    }
}

#[test]
fn elixir_sources_follow_the_app_name() {
    let listed = config("\n[crates.elixir]\napp_name = \"my_app\"\n");
    // Elixir generated on request, for a crate whose `languages` do not name it.
    let unlisted = resolve(
        "[workspace]\nlanguages = [\"ruby\"]\n\n[[crates]]\nname = \"sample-lib\"\nsources = [\"src/lib.rs\"]\n\
         [crates.elixir]\napp_name = \"my_app\"\n",
    );

    for config in [listed, unlisted] {
        assert_contains(
            &paths(&RustlerBackend, &config),
            "packages/elixir/native/my_app_nif/src/lib.rs",
        );
    }
}
