//! Generate the Go package over a built FFI crate and run a probe program against it.

use crate::ffi_cancel::{self, run, write};
use alef::backends::go::GoBackend;
use alef::core::backend::Backend;
use alef::core::config::ResolvedCrateConfig;
use alef::core::ir::ApiSurface;
use std::path::Path;

/// Build the FFI crate under `root`, compile `probe` as `cmd/probe` of the generated Go module and
/// return what it printed.
pub(crate) fn run_go_probe(root: &Path, api: &ApiSurface, config: &ResolvedCrateConfig, probe: &str) -> String {
    let library = ffi_cancel::build_library(root, api, config);
    let module = root.join("probe");
    for file in GoBackend.generate_bindings(api, config).expect("bindings") {
        if file.path.ends_with("binding.go") {
            write(&module.join("binding.go"), &file.content);
        }
    }
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-arm64",
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        other => panic!("no cgo link directive for {other:?}"),
    };
    let extension = library
        .extension()
        .and_then(|extension| extension.to_str())
        .expect("library");
    let libraries = module.join(".lib").join(platform);
    std::fs::create_dir_all(module.join("include")).expect("header directory");
    std::fs::create_dir_all(&libraries).expect("library directory");
    std::fs::copy(
        root.join("crates/sample-core-ffi/include/sample.h"),
        module.join("include/sample.h"),
    )
    .expect("copy C header");
    // The generated bindings link `sample_ffi`, whatever Cargo called the artifact.
    std::fs::copy(&library, libraries.join(format!("libsample_ffi.{extension}"))).expect("copy native library");
    write(&module.join("go.mod"), "module samplecore\n\ngo 1.26\n");
    write(&module.join("cmd/probe/main.go"), probe);

    run(alef::core::tool_command("go")
        .args(["run", "./cmd/probe"])
        .current_dir(&module))
}
