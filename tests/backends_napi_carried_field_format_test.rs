use std::io::Write;
use std::process::{Command, Stdio};

use alef::backends::napi::NapiBackend;
use alef::core::backend::Backend;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::ir::*;

fn generated_lib() -> String {
    let api = ApiSurface {
        crate_name: "fixture".into(),
        types: vec![TypeDef {
            name: "Message".into(),
            rust_path: "fixture::Message".into(),
            has_serde: true,
            is_clone: true,
            fields: vec![
                FieldDef {
                    name: "text".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                },
                FieldDef {
                    name: "cache_control".into(),
                    ty: TypeRef::String,
                    optional: true,
                    binding_excluded: true,
                    binding_exclusion_reason: Some("alef(skip)".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    };
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("config parses");
    NapiBackend
        .generate_bindings(&api, &config.resolve().expect("config resolves").remove(0))
        .expect("napi bindings generate")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("lib.rs is generated")
        .content
}

/// Trailing whitespace inside the hand-written `ToNapiValue` impl makes rustfmt give up on the
/// whole file, so `alef verify` then reports the unformatted render as drift forever.
#[test]
fn carried_field_impls_are_accepted_by_rustfmt() {
    let lib = generated_lib();
    assert!(
        lib.contains("__alef_carry"),
        "fixture must exercise the carried-field impls:\n{lib}"
    );

    let mut rustfmt = Command::new("rustfmt")
        .args(["--edition", "2024"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rustfmt is installed with the pinned toolchain");
    rustfmt
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(lib.as_bytes())
        .expect("write the generated source");
    let output = rustfmt.wait_with_output().expect("rustfmt exits");

    assert!(
        output.status.success(),
        "rustfmt rejected the generated file:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
