use crate::support::{Workspace, fixture, run, scaffold, standalone, write};
use alef::backends::swift::SwiftBackend;
use alef::cli::pipeline::StagingProfile;
use alef::core::backend::Backend;
use alef::core::config::Language;
use std::process::Command;

const PROBE: &str = r#"import SampleCore

let app = App()
do {
  _ = try app.config(host: "", port: 80)
  fatalError("an empty host did not throw")
} catch {
  precondition("\(error)".contains("host"), "\(error)")
}
_ = try app.config(host: "localhost", port: 80)
let echo: (String) -> String = { request in
  request.replacingOccurrences(of: "path", with: "body")
}
// Called by `run`, so the service is already consumed and must say so rather than abort.
let reentrant: (String) -> String = { request in
  do {
    try app.route(echo, path: "/late")
    fatalError("a registration during run did not throw")
  } catch {
    precondition("\(error)".contains("consumed"), "\(error)")
  }
  do {
    _ = try app.config(host: "localhost", port: 80)
    fatalError("a configurator during run did not throw")
  } catch {
    precondition("\(error)".contains("consumed"), "\(error)")
  }
  return echo(request)
}
try app.route(reentrant, path: "/ok")
do {
  try app.route(echo, path: "no")
  fatalError("a rejected route did not throw")
} catch {
  precondition("\(error)".contains("must start with"), "\(error)")
}
try app.run()
"#;

/// An executable rather than the generated test target: the command line tools ship no XCTest.
const PROBE_TARGET: &str = r#"
package.targets.removeAll { $0.type == .test }
package.targets.append(.executableTarget(name: "Probe", dependencies: ["SampleCore"], path: "Probe"))
"#;

#[test]
#[ignore = "requires cached Cargo dependencies and Swift"]
fn generated_swift_service_compiles_and_runs() {
    let workspace = Workspace::new("swift");
    let root = workspace.path();
    let (api, mut config) = fixture(root, "");
    // The Swift crate depends on the C FFI crate.
    crate::ffi::generate(root, &api, &mut config);
    scaffold(root, &api, &config, Language::Swift, "packages/swift");
    let mut files = SwiftBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(SwiftBackend.generate_service_api(&api, &config).expect("service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    // The package links `<root>/target`, so both archives are built there.
    for directory in ["crates/sample-core-ffi", "packages/swift/rust"] {
        let manifest = standalone(root, directory);
        run(Command::new("cargo")
            .args(["build", "--quiet", "--manifest-path"])
            .arg(manifest)
            .env("CARGO_TARGET_DIR", root.join("target"))
            .env("RUSTC_WRAPPER", ""));
    }
    // The post-build step copies the swift-bridge sources out of the build output. It finds the
    // target directory from the nearest `Cargo.lock` above the working directory.
    write(root, std::path::Path::new("Cargo.lock"), "");
    // Restored before the fixture is deleted: later tests extract relative to the working directory. ~keep
    let previous = std::env::current_dir().expect("working directory");
    std::env::set_current_dir(root).expect("working directory");
    let build = SwiftBackend
        .build_config_with_config(&config)
        .expect("build configuration");
    alef::cli::pipeline::run_post_build(Language::Swift, &build, &config, root, StagingProfile::PreferOnDisk)
        .expect("post build");
    std::env::set_current_dir(previous).expect("restored working directory");
    let manifest = root.join("packages/swift/Package.swift");
    let package = std::fs::read_to_string(&manifest).expect("package manifest");
    write(root, &manifest, &format!("{package}{PROBE_TARGET}"));
    write(root, std::path::Path::new("packages/swift/Probe/main.swift"), PROBE);
    run(Command::new("/usr/bin/swift")
        .args(["run", "Probe"])
        .current_dir(root.join("packages/swift")));
}
