use crate::support::{Workspace, fixture, run, scaffold, write};
use alef::backends::dart::{
    DartBackend, fix_handler_executor_calls, repair_undefined_dart_fn_decoders, rewrite_frb_sealed_variants,
};
use alef::core::backend::Backend;
use alef::core::config::Language;
use std::path::Path;
use std::process::Command;

const PROBE: &str = r#"import 'dart:io' show exit;

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show ExternalLibrary;
import 'lib/src/sample_core_bridge_generated/frb_generated.dart';
import 'lib/src/sample_core_bridge_generated/lib.dart';
import 'lib/src/sample_core_bridge_generated/service_api.dart';

String echo(String request) => '{"body":"${RegExp(r'"path":"([^"]*)"').firstMatch(request)!.group(1)}"}';

Future<void> main(List<String> arguments) async {
  await RustLib.init(externalLibrary: ExternalLibrary.open(arguments.single));
  final app = App();
  try {
    app.config(host: '', port: 1);
    print('a rejected configuration did not throw');
    exit(1);
  } catch (error) {
    if (!error.toString().contains('host must not be empty')) exit(1);
  }
  app.config(host: '127.0.0.1', port: 1);
  app.route(path: '/ok', cb: (request) async => echo(request));
  try {
    app.route(path: 'no', cb: (request) async => echo(request));
    print('a rejected route did not throw');
    exit(1);
  } catch (error) {
    if (!error.toString().contains('must start with')) exit(1);
  }
  await app.run();
  print('ran');
  exit(0);
}
"#;

#[test]
#[ignore = "requires Dart and flutter_rust_bridge_codegen 2.13.0"]
fn generated_dart_service_compiles_and_runs() {
    let workspace = Workspace::new("dart");
    let root = workspace.path();
    let (api, config) = fixture(root, "");
    scaffold(root, &api, &config, Language::Dart, "packages/dart");
    let mut files = DartBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(DartBackend.generate_service_api(&api, &config).expect("service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    let package = root.join("packages/dart");
    let manifest = package.join("rust/Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(root, &manifest, &format!("{content}\n[workspace]\n"));
    }
    write(root, Path::new("packages/dart/check.dart"), PROBE);
    run(Command::new("dart").args(["pub", "get"]).current_dir(&package));
    run(Command::new("flutter_rust_bridge_codegen")
        .args([
            "generate",
            "--rust-root",
            "rust",
            "--rust-input",
            "crate",
            "--rust-output",
            "rust/src/frb_generated.rs",
            "--dart-root",
            ".",
            "--dart-output",
            "lib/src/sample_core_bridge_generated",
            "--no-add-mod-to-lib",
            "--no-deps-check",
            "--no-auto-upgrade-dependency",
            "--stop-on-error",
        ])
        .current_dir(&package));
    let dart = package.join("lib/src/sample_core_bridge_generated/frb_generated.dart");
    let source = std::fs::read_to_string(&dart).expect("FRB output");
    let source = rewrite_frb_sealed_variants(&source, &config.dart_pubspec_name());
    write(
        root,
        &dart,
        &repair_undefined_dart_fn_decoders(&fix_handler_executor_calls(&source)),
    );
    let target =
        std::env::var_os("ALEF_SERVICE_API_TARGET_DIR").map_or_else(|| root.join("target"), std::path::PathBuf::from);
    run(Command::new("cargo")
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .env("CARGO_TARGET_DIR", &target)
        .env("RUSTC_WRAPPER", ""));
    let library = target.join("debug").join(format!(
        "{}sample_core_dart{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    run(Command::new("dart")
        .args(["run", "check.dart"])
        .arg(library)
        .current_dir(&package));
}
