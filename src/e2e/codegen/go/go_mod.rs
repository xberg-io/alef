//! The `go.mod` of a generated Go test module, spelled as `go mod tidy` leaves it.

use std::fmt::Write as _;

use super::dependency_requires;
use crate::core::backend::GeneratedFile;

pub(super) const TESTIFY_MODULE: &str = "github.com/stretchr/testify";

/// Whether any generated source imports testify; requiring an unimported module is something
/// `go mod tidy` undoes, which then fails `alef verify` (alef#1421).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Testify {
    Imported,
    Unused,
}

impl Testify {
    pub(super) fn of(files: &[GeneratedFile]) -> Self {
        let import = format!("\"{TESTIFY_MODULE}/");
        if files.iter().any(|file| file.content.contains(&import)) {
            Self::Imported
        } else {
            Self::Unused
        }
    }
}

fn push_require(out: &mut String, requires: &[(String, String)], suffix: &str) {
    if let [(module, version)] = requires {
        let _ = writeln!(out, "require {module} {version}{suffix}");
        return;
    }
    let _ = writeln!(out, "require (");
    for (module, version) in requires {
        let _ = writeln!(out, "\t{module} {version}{suffix}");
    }
    let _ = writeln!(out, ")");
}

pub(super) fn render_go_mod(
    go_module_path: &str,
    replace_path: Option<&str>,
    version: &str,
    extras: Option<&crate::core::config::manifest_extras::ManifestExtras>,
    dependency_go_mod_dir: Option<&std::path::Path>,
    testify: Testify,
) -> String {
    let mut out = String::new();
    // The generated test module must not be a subpath of the module under test.
    // In local mode a `replace` directive redirects the required module to a local
    // path, so a nested `{path}/e2e` main module resolves fine. In registry mode the
    // required module is fetched from the proxy; a nested `{path}/e2e` main module
    // shadows it — Go treats that path as owned by the main module, ignores the
    // `require`, and "finds" a stray upstream tag (e.g. `v4.9.9+incompatible`)
    // instead of the pinned version. Use a sibling `{path}-e2e` path in registry
    // mode so the `require` directive is authoritative.
    let main_module = if replace_path.is_some() {
        format!("{go_module_path}/e2e")
    } else {
        format!("{go_module_path}-e2e")
    };
    let _ = writeln!(out, "module {main_module}");
    let _ = writeln!(out);
    let _ = writeln!(out, "go {}", crate::core::template_versions::toolchain::GO_VERSION);
    let _ = writeln!(out);

    // Build the full direct-require set and sort it alphabetically by module path -- `gofmt`/`go
    // mod tidy` sort `require (...)` blocks alphabetically, and every consumer module path is
    // `github.com/xberg-io/...`, which always sorts after `github.com/stretchr/testify` ('s' <
    // 'x'). Hand-ordering module-then-testify was therefore wrong for every consumer, always.
    let mut direct_requires: Vec<(String, String)> = vec![(go_module_path.to_string(), version.to_string())];
    if testify == Testify::Imported {
        direct_requires.push((
            TESTIFY_MODULE.to_string(),
            crate::core::template_versions::golang::TESTIFY.to_string(),
        ));
    }
    // Inject extras: Go has no dev/runtime distinction, so merge both buckets
    if let Some(e) = extras
        && !e.is_empty()
    {
        let mut extra_modules: Vec<(&String, &crate::core::config::manifest_extras::ExtraDepSpec)> =
            e.dependencies.iter().chain(e.dev_dependencies.iter()).collect();
        // Sort for deterministic iteration below (BTreeMap already sorted, but we're chaining
        // two maps).
        extra_modules.sort_by_key(|(k, _)| k.as_str());
        for (module_path, spec) in extra_modules {
            if let Some(version_str) = spec.version() {
                direct_requires.push((module_path.clone(), version_str.to_string()));
            }
        }
    }
    direct_requires.sort_by(|a, b| a.0.cmp(&b.0));
    let direct_modules: std::collections::BTreeSet<String> =
        direct_requires.iter().map(|(module, _)| module.clone()).collect();

    push_require(&mut out, &direct_requires, "");

    // Emit an explicit `// indirect` require block covering both testify's own pinned
    // transitive deps AND the required module's own direct+indirect requires. Without the
    // former, `go test` / `go mod download` abort with "updates to go.mod needed; to update it:
    // go mod tidy" because the generated go.mod would be an incomplete dependency graph. Without
    // the latter, Go's module-graph-pruning rule (go >= 1.17, go.dev/ref/mod#graph-pruning)
    // still requires this importing module's own go.mod to carry explicit indirect requirements
    // for every module that provides a package transitively imported through the required
    // module -- `go build -mod=readonly` doesn't need them (pruning), but `go test -mod=readonly
    // ./...` fails on the missing entries, so this is a correctness gap a build-only check
    // wouldn't catch. `direct_modules` excludes anything already required directly above (e.g. a
    // Local-mode `harness_extras` entry that duplicates one of the dependency's own direct
    // requires, as a real downstream crate's `e2e/go` does with `go-tree-sitter`) -- a module
    // cannot be required both directly and as `// indirect` in the same go.mod. See
    // `dependency_requires::resolve_indirect_requires`.
    let indirect_requires = dependency_requires::resolve_indirect_requires(dependency_go_mod_dir, &direct_modules);
    if !indirect_requires.is_empty() {
        let _ = writeln!(out);
        push_require(&mut out, &indirect_requires, " // indirect");
    }

    if let Some(path) = replace_path {
        let _ = writeln!(out);
        let _ = writeln!(out, "replace {go_module_path} => {path}");
    }

    out
}

/// Transitive (indirect) dependencies of `github.com/stretchr/testify v1.12.1`,
/// pinned to the versions its own `go.mod` selects. These must appear in the
/// generated test_app's go.mod (as `// indirect`) so `go test` builds without a
/// manual `go mod tidy` — otherwise Go reports the go.mod as incomplete.
pub(super) const TESTIFY_INDIRECT_DEPS: &[(&str, &str)] =
    &[("github.com/stretchr/objx", "v0.5.3"), ("go.yaml.in/yaml/v3", "v3.0.5")];
