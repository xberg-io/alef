//! A parameter named like a local of the emitted Zig wrapper must not shadow it.

mod jvm_wire_support;

use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use jvm_wire_support::api;

fn config() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["zig", "ffi"]

[[crates]]
name = "wire_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"
"#,
    )
    .expect("valid Zig config");
    config.resolve().expect("resolved Zig config").remove(0)
}

#[test]
fn a_parameter_named_value_compiles() {
    let zig = || alef::core::tool_command("zig");
    assert!(
        zig()
            .arg("version")
            .output()
            .is_ok_and(|output| output.status.success()),
        "zig must be installed"
    );
    let files = ZigBackend
        .generate_bindings(&api(), &config())
        .expect("generate Zig package");
    let module = files
        .iter()
        .find(|file| file.path.ends_with("wire_lib.zig"))
        .expect("the module must be generated");
    assert!(module.content.contains("value: []const u8"), "{}", module.content);

    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("wire_lib.zig");
    std::fs::write(&path, &module.content).expect("write module");
    let output = zig().arg("ast-check").arg(&path).output().expect("run zig ast-check");
    assert!(
        output.status.success(),
        "the module must pass ast-check:\n{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        module.content
    );
}
