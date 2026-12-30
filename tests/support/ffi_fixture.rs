//! A core crate plus alef's generated FFI crate, built for real so that cbindgen writes the header
//! and the C compiler and language runtimes see exactly what a consumer sees.

use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

pub struct Fixture {
    pub root: PathBuf,
    pub api: ApiSurface,
    pub config: ResolvedCrateConfig,
}

impl Fixture {
    /// Write the `sample-core` crate at `root` and resolve `alef_toml` against it.
    pub fn new(root: &Path, core: &str, core_dependencies: &str, alef_toml: &str) -> Self {
        let source = root.join("crates/sample-core/src/lib.rs");
        write(&source, core);
        write(
            &root.join("crates/sample-core/Cargo.toml"),
            &format!(
                "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
                 [dependencies]\n{core_dependencies}"
            ),
        );
        let api =
            alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
        let raw: NewAlefConfig = toml::from_str(alef_toml).expect("configuration");
        let mut config = raw.resolve().expect("resolves").remove(0);
        config.workspace_root = Some(root.to_path_buf());
        Self {
            root: root.to_path_buf(),
            api,
            config,
        }
    }

    /// Scaffold and generate `language`, writing every file under the fixture root.
    pub fn generate(&self, language: Language, backend: &dyn Backend) -> Vec<PathBuf> {
        let scaffold = alef::scaffold::scaffold(&self.api, &self.config, &[language]).expect("scaffolds");
        let bindings = backend.generate_bindings(&self.api, &self.config).expect("generates");
        scaffold
            .into_iter()
            .chain(bindings)
            .map(|file| {
                let path = self.root.join(&file.path);
                write(&path, &file.content);
                path
            })
            .collect()
    }

    /// Build the generated FFI crate with header export on and return the directory holding the
    /// library. `probe` names the cargo target directory, kept across runs to reuse dependencies.
    #[allow(dead_code, reason = "not every test that includes this fixture builds the library")]
    pub fn build_ffi(&self, probe: &str) -> PathBuf {
        let crate_dir = self.ffi_crate_dir();
        let manifest = crate_dir.join("Cargo.toml");
        let content = std::fs::read_to_string(&manifest).expect("scaffolded FFI manifest");
        write(&manifest, &format!("{content}\n[workspace]\n"));
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join(probe);
        run(Command::new("cargo")
            .args(["build", "--quiet"])
            .current_dir(&crate_dir)
            .env("CARGO_TARGET_DIR", &target)
            .env_remove("CARGO_BUILD_TARGET")
            .env("ALEF_EXPORT_GENERATED_HEADERS", "1")
            .env("RUSTC_WRAPPER", ""));
        target.join("debug")
    }

    pub fn ffi_crate_dir(&self) -> PathBuf {
        self.root.join("crates/sample-core-ffi")
    }

    /// The header cbindgen wrote into the FFI crate.
    #[allow(dead_code)] // Only the consumers that read the header's text use this. ~keep
    pub fn header_path(&self) -> PathBuf {
        let include = self.ffi_crate_dir().join("include");
        let mut headers: Vec<_> = std::fs::read_dir(&include)
            .expect("include directory")
            .map(|entry| entry.expect("directory entry").path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "h"))
            .collect();
        assert_eq!(headers.len(), 1, "expected one generated header, got {headers:?}");
        headers.remove(0)
    }
}

pub fn output(command: &mut Command) -> Output {
    command
        .output()
        .unwrap_or_else(|error| panic!("could not run {command:?}: {error}"))
}

pub fn run(command: &mut Command) -> String {
    let output = output(command);
    assert!(
        output.status.success(),
        "{command:?}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

/// Compile `source` as C11 against the generated header, link it to the built library and run it.
#[allow(dead_code)] // Not every test binary including this module has a C consumer. ~keep
pub fn run_c_consumer(fixture: &Fixture, library_dir: &Path, library: &str, source: &str) -> String {
    run_consumer(fixture, library_dir, library, source, ["cc", "-std=c11", "main.c"])
}

/// Like [`run_c_consumer`], but as C++17: the link also proves the declarations have C linkage.
#[allow(dead_code)] // Not every test binary including this module has a C++ consumer. ~keep
pub fn run_cxx_consumer(fixture: &Fixture, library_dir: &Path, library: &str, source: &str) -> String {
    run_consumer(fixture, library_dir, library, source, ["c++", "-std=c++17", "main.cc"])
}

#[allow(dead_code)]
fn run_consumer(
    fixture: &Fixture,
    library_dir: &Path,
    library: &str,
    source: &str,
    [compiler, standard, file_name]: [&str; 3],
) -> String {
    let main = fixture.root.join("consumer").join(file_name);
    write(&main, source);
    let executable = fixture.root.join("consumer").join(format!("probe-{compiler}"));
    run(Command::new(compiler)
        .args([standard, "-Wall", "-Werror"])
        .arg(&main)
        .arg("-I")
        .arg(fixture.ffi_crate_dir().join("include"))
        .arg("-L")
        .arg(library_dir)
        .arg(format!("-l{library}"))
        .arg(format!("-Wl,-rpath,{}", library_dir.display()))
        .arg("-o")
        .arg(&executable));
    run(Command::new(&executable)
        .env("DYLD_LIBRARY_PATH", library_dir)
        .env("LD_LIBRARY_PATH", library_dir))
}
