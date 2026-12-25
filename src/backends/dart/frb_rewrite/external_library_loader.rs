use regex::Regex;
use std::sync::OnceLock;

use super::imports_helpers::{ensure_loader_imports, remove_inline_loader_imports};
use crate::backends::dart::template_env;

/// Idempotency marker injected into `RustLib.init` by
/// [`rewrite_frb_external_library_loader`]. Presence of this token means the
/// loader override has already been applied.
const ALEF_LOADER_MARKER: &str = "alefResolveExternalLibrary";

/// The private resolver method older alef versions injected into `RustLib` itself. It imports
/// `dart:io` and `dart:ffi`, so such a file must be upgraded in place: the marker above alone would
/// freeze it forever, even across regenerations.
const ALEF_INLINE_LOADER: &str = "_alefResolveExternalLibrary";

/// Inject a published-package-aware native-library loader into the
/// flutter_rust_bridge-generated `frb_generated.dart`.
///
/// # Why
///
/// flutter_rust_bridge's default loader (`kDefaultExternalLibraryLoaderConfig`)
/// uses a build-tree-relative `ioDirectory` (e.g. `rust/target/release/`) that
/// is resolved against the *consumer's* current working directory and is NOT
/// shipped in the published pub tarball. When the package is consumed from
/// pub.dev the default loader fails to find the library at that path and falls
/// back to opening a relative framework path (`<stem>.framework/<stem>` on
/// macOS), which a hardened runtime rejects with
/// "Failed to load dynamic library ... (relative path not allowed)".
///
/// # Fix
///
/// This rewrite makes `RustLib.init` call `alefResolveExternalLibrary`, which the backend emits
/// into `lib/src/library_resolver_io.dart`: it resolves the prebuilt library from the package's own
/// installed location as an **absolute** path. On web the call resolves to a stub returning
/// `null`, so flutter_rust_bridge loads its wasm module as usual.
///
/// The transform is **idempotent**, and a no-op on any source that does not contain the canonical
/// FRB `RustLib.init` prologue (e.g. `lib.dart`), so it is safe to apply unconditionally to any
/// frb-generated file.
///
/// `package_name` is the pub package name, used to build the `package:` URIs.
pub fn rewrite_frb_external_library_loader(source: &str, package_name: &str) -> String {
    let with_loader = if source.contains(ALEF_INLINE_LOADER) {
        let Some(found) = injected_loader_region_regex().find(source) else {
            return source.to_string();
        };
        let upgraded = format!(
            "{}{}{}",
            &source[..found.start()],
            frb_init_prologue_replacement(),
            &source[found.end()..]
        );
        remove_inline_loader_imports(&upgraded, package_name)
    } else if source.contains(ALEF_LOADER_MARKER) {
        source.to_string()
    } else {
        let Some(prologue) = frb_init_prologue(source) else {
            return source.to_string();
        };
        source.replacen(&prologue, &frb_init_prologue_replacement(), 1)
    };

    ensure_loader_imports(&with_loader, package_name)
}

/// Match the entire previously-injected loader region: from the helper's leading
/// doc comment (`/// Resolve the prebuilt native library`, stable across every
/// template version) through the injected `externalLibrary ??= await
/// _alefResolveExternalLibrary();` line inside `init`. Non-greedy so it stops at
/// the first such assignment. The original `init` body follows the match and is
/// left untouched.
fn injected_loader_region_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?s)  /// Resolve the prebuilt native library.*?    externalLibrary \?\?= await _alefResolveExternalLibrary\(\);\n",
        )
        .expect("injected loader region regex must compile")
    })
}

/// Return the exact FRB-generated `RustLib.init` prologue present in `source`,
/// up to and including the `async {` that opens the method body, or `None` if
/// the canonical signature is absent.
///
/// Matches the prologue with flexible indentation, since flutter_rust_bridge
/// emits different indentation in different versions.
fn frb_init_prologue(source: &str) -> Option<String> {
    let re = init_prologue_regex();
    re.find(source).map(|m| m.as_str().to_string())
}

fn init_prologue_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^\s*/// Initialize flutter_rust_bridge\n\s*static Future<void> init\((?s:.)*?\}\) async \{\n")
            .expect("init prologue regex must compile")
    })
}

/// The patched `RustLib.init` prologue: the original signature plus the
/// `externalLibrary ??= ...` resolution line.
///
/// Renders `dart_init_prologue_replacement.jinja`, the single source of truth also used by the
/// `patch_published_loader` fallback embedded in the generated dart-bridge crate's `build.rs`.
pub(super) fn frb_init_prologue_replacement() -> String {
    template_env::render("dart_init_prologue_replacement.jinja", crate::alef_context! {})
}

/// Extract the native-library stem from the FRB-generated
/// `kDefaultExternalLibraryLoaderConfig` (the `stem: '<name>'` field), or `None`
/// if the config block is absent (e.g. for `lib.dart`).
fn extract_loader_stem(source: &str) -> Option<String> {
    let re = stem_regex();
    re.captures(source).map(|c| c["stem"].to_string())
}

fn stem_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"stem:\s*'(?P<stem>[A-Za-z0-9_]+)'").expect("stem regex must compile"))
}

/// Apply the published-package loader fix to a frb-generated file that carries FRB's loader
/// configuration; any other source (e.g. `lib.dart`) is returned unchanged.
///
/// `package_name` must be the resolved `[dart] pubspec_name`: the injected import is a `package:`
/// URI.
pub(super) fn apply_loader_fix_from_stem(source: &str, package_name: &str) -> String {
    if extract_loader_stem(source).is_none() {
        return source.to_string();
    }
    rewrite_frb_external_library_loader(source, package_name)
}
