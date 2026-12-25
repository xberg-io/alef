/// The import of `alefResolveExternalLibrary`: the `dart:io` implementation, or on web the stub, so
/// that `frb_generated.dart` itself imports nothing web lacks.
pub(super) fn resolver_import(package_name: &str) -> String {
    format!(
        "import 'package:{package_name}/src/library_resolver_io.dart'\n    \
         if (dart.library.js_interop) 'package:{package_name}/src/library_resolver_web.dart';\n"
    )
}

/// Insert the resolver import before the first existing `import`. Idempotent.
pub(super) fn ensure_loader_imports(source: &str, package_name: &str) -> String {
    let import = resolver_import(package_name);
    let mut result = source.to_string();
    if !result.contains("library_resolver_web.dart") {
        let anchor = result.find("\nimport ").map_or(0, |position| position + 1);
        result.insert_str(anchor, &import);
    }
    result
}

/// Remove the imports an older alef added for a loader that lived in `frb_generated.dart`.
pub(super) fn remove_inline_loader_imports(source: &str, package_name: &str) -> String {
    let native_loader = format!("import 'package:{package_name}/src/native_loader.dart';\n");
    [
        "import 'dart:io';\n",
        "import 'dart:isolate';\n",
        "import 'dart:ffi';\n",
        "import '../native_loader.dart';\n",
        native_loader.as_str(),
    ]
    .iter()
    .fold(source.to_string(), |result, import| result.replacen(import, "", 1))
}
