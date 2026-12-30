use crate::support::{Workspace, cargo, fixture, fixture_with_configurators, run, scaffold, standalone, write};
use alef::backends::php::PhpBackend;
use alef::core::backend::Backend;
use alef::core::config::Language;
use std::path::Path;
use std::process::Command;

/// Configurators taking optional borrowed parameters, of a type that derefs and of one that does not.
const OPTIONAL_REFERENCES: &str = r#"
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub routes: u32,
}

impl App {
    pub fn limit(&mut self, limits: Option<&Limits>) -> Result<(), RouteError> {
        match limits {
            Some(limits) if limits.routes == 0 => Err(RouteError("limits allow no routes".to_owned())),
            _ => Ok(()),
        }
    }

    pub fn label(&mut self, label: Option<&str>) -> Result<(), RouteError> {
        match label {
            Some("") => Err(RouteError("label must not be empty".to_owned())),
            _ => Ok(()),
        }
    }
}
"#;

const PROBE: &str = r#"<?php
declare(strict_types=1);

require __DIR__ . '/Service.php';

$echo = static fn (array $request): array => ['body' => $request['path']];

$app = new App();
$app->route('/ok', $echo);
$app->mount(Sample\Core\RouteBuilder::new('/built'), $echo);
$app->run();

(new App())->config('localhost', 80)->limit(null)->label(null)->run();
(new App())->limit(Sample\Core\Limits::from_json('{"routes":1}'))->label('api')->run();
try {
    (new App())->limit(Sample\Core\Limits::from_json('{"routes":0}'))->run();
    echo "rejected limits did not throw\n";
    exit(1);
} catch (Exception $error) {
    str_contains($error->getMessage(), 'no routes') || exit(1);
}
try {
    (new App())->config('', 80)->run();
    echo "a rejected configuration did not throw\n";
    exit(1);
} catch (Exception $error) {
    str_contains($error->getMessage(), 'host') || exit(1);
}

$rejected = new App();
$rejected->route('no', $echo);
try {
    $rejected->run();
    echo "a rejected route did not throw\n";
    exit(1);
} catch (Exception $error) {
    str_contains($error->getMessage(), 'must start with') || exit(1);
}

$failing = new App();
$failing->route('/ok', static fn (array $request): array => throw new RuntimeException('the database is gone'));
try {
    $failing->run();
    echo "a failing handler did not throw\n";
    exit(1);
} catch (Exception $error) {
    str_contains($error->getMessage(), 'the database is gone') || exit(1);
}
"#;

#[test]
#[ignore = "requires cached Cargo dependencies and PHP with development headers"]
fn generated_php_service_compiles_and_runs() {
    let workspace = Workspace::new("php");
    let root = workspace.path();
    let (api, mut config) = fixture_with_configurators(
        root,
        OPTIONAL_REFERENCES,
        &["limit", "label"],
        "\n[crates.php]\nallow_service_handler_callbacks = true\n",
    );
    config
        .output_paths
        .insert("php".into(), root.join("crates/sample-core-php/src"));
    scaffold(root, &api, &config, Language::Php, "crates/sample-core-php");
    let mut files = PhpBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(PhpBackend.generate_service_api(&api, &config).expect("service API"));
    let mut service_class = None;
    for file in files {
        write(root, &file.path, &file.content);
        if file.path.ends_with("Service.php") {
            service_class = Some(file.content);
        }
    }
    write(
        root,
        Path::new("probe/Service.php"),
        &service_class.expect("Service.php"),
    );
    write(root, Path::new("probe/probe.php"), PROBE);
    let manifest = standalone(root, "crates/sample-core-php");
    cargo(root, &manifest, &["build", "--quiet"]);
    let target =
        std::env::var_os("ALEF_SERVICE_API_TARGET_DIR").map_or_else(|| root.join("target"), std::path::PathBuf::from);
    let library = target.join("debug").join(format!(
        "{}sample_core_php{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    run(Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg(root.join("probe/probe.php")));
}

#[test]
#[ignore = "requires cached Cargo dependencies and phpize"]
fn generated_config_m4_builds_and_installs_a_loadable_extension() {
    let workspace = Workspace::new("php-pie");
    let root = workspace.path();
    let (api, mut config) = fixture(root, "\n[crates.php]\nfeature_gate = \"extension-module\"\n");
    config
        .output_paths
        .insert("php".into(), root.join("crates/sample-core-php/src"));
    scaffold(root, &api, &config, Language::Php, "crates/sample-core-php");
    for file in PhpBackend.generate_bindings(&api, &config).expect("bindings") {
        write(root, &file.path, &file.content);
    }
    standalone(root, "crates/sample-core-php");
    for step in [
        "phpize",
        "./configure",
        "make",
        "make install INSTALL_ROOT=\"$PWD/install\"",
    ] {
        run(Command::new("sh").args(["-c", step]).current_dir(root));
    }
    let installed = Command::new("find")
        .args(["install", "-name", "sample_core.so"])
        .current_dir(root)
        .output()
        .expect("find");
    let installed = String::from_utf8(installed.stdout).expect("UTF-8 path");
    run(Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", root.join(installed.trim()).display()))
        .args(["-r", "exit(class_exists('Sample\\\\Core\\\\RouteBuilder') ? 0 : 1);"]));
}
