use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

fn dependency_dirs() -> &'static [PathBuf] {
    static DIRECTORIES: OnceLock<Vec<PathBuf>> = OnceLock::new();
    DIRECTORIES.get_or_init(|| {
        let executable = std::env::current_exe().expect("test executable path");
        let parent = executable.parent().expect("test executable directory");
        let Some(build) = parent
            .ancestors()
            .nth(3)
            .filter(|path| path.file_name().is_some_and(|name| name == "build"))
            .filter(|_| parent.file_name().is_some_and(|name| name == "out"))
        else {
            return vec![parent.to_path_buf()];
        };
        fs::read_dir(build)
            .expect("Cargo build directory")
            .filter_map(Result::ok)
            .filter_map(|entry| fs::read_dir(entry.path()).ok())
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("out"))
            .filter(|path| path.is_dir())
            .collect()
    })
}

fn dependency_rlibs(name: &str) -> Vec<PathBuf> {
    let prefix = format!("lib{name}-");
    let mut matches: Vec<_> = dependency_dirs()
        .iter()
        .filter_map(|directory| fs::read_dir(directory).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|file| file.starts_with(&prefix) && file.ends_with(".rlib"))
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    matches.sort_unstable_by(|left, right| right.cmp(left));
    matches.into_iter().map(|(_, path)| path).collect()
}

fn add_dependency_search_paths(command: &mut Command) -> &mut Command {
    static SEARCH_PATHS: OnceLock<tempfile::NamedTempFile> = OnceLock::new();
    let arguments = SEARCH_PATHS.get_or_init(|| {
        let mut file = tempfile::NamedTempFile::new().expect("compiler argument file");
        for directory in dependency_dirs() {
            writeln!(file, "-Ldependency={}", directory.display()).expect("write dependency search path");
        }
        file
    });
    command.arg(format!("@{}", arguments.path().display()))
}

/// Adds `--extern serde` and `--extern serde_json` for a hand-run `rustc`, with the search paths
/// their dependencies need.
pub(crate) fn add_serde_externs(command: &mut Command) -> &mut Command {
    static PAIR: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
    let (serde, json) = PAIR.get_or_init(|| {
        select_serde_pair(&dependency_rlibs("serde"), &dependency_rlibs("serde_json"))
            .unwrap_or_else(|error| panic!("no serde and serde_json rlibs link together: {error}"))
    });
    add_dependency_search_paths(command)
        .arg("--extern")
        .arg(format!("serde={}", serde.display()))
        .arg("--extern")
        .arg(format!("serde_json={}", json.display()))
}

/// Cargo leaves one rlib per feature set it built, and each links its own `serde_core`. Only a
/// compiled control tells which `serde` and `serde_json` share one, and which `serde` has the
/// `derive` and `rc` features of the dev-dependency.
fn select_serde_pair(serde: &[PathBuf], json: &[PathBuf]) -> Result<(PathBuf, PathBuf), String> {
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let control = directory.path().join("control.rs");
    fs::write(
        &control,
        "#[derive(serde::Serialize, serde::Deserialize)]\n\
         struct Control(serde_json::Value, std::sync::Arc<str>);\n\
         pub fn control() {\n    \
         let value = serde_json::to_value(Control(serde_json::Value::Null, \"\".into())).unwrap();\n    \
         let _: Control = serde_json::from_value(value).unwrap();\n}\n",
    )
    .map_err(|error| error.to_string())?;
    let mut last_error = format!("{} serde and {} serde_json candidates", serde.len(), json.len());
    for serde in serde {
        for json in json {
            let output = add_dependency_search_paths(&mut Command::new("rustc"))
                .current_dir(directory.path())
                .args(["--edition=2024", "--crate-type=lib", "--emit=metadata"])
                .arg("--extern")
                .arg(format!("serde={}", serde.display()))
                .arg("--extern")
                .arg(format!("serde_json={}", json.display()))
                .arg(&control)
                .output()
                .map_err(|error| error.to_string())?;
            if output.status.success() {
                return Ok((serde.clone(), json.clone()));
            }
            last_error = String::from_utf8_lossy(&output.stderr).into_owned();
        }
    }
    Err(last_error)
}

#[test]
fn should_pass_over_newer_libraries_that_do_not_link() {
    let directory = tempfile::tempdir().unwrap();
    let candidates = |name: &str| {
        let broken = directory.path().join(format!("lib{name}-broken.rlib"));
        fs::write(&broken, "invalid Rust library metadata").unwrap();
        let mut candidates = dependency_rlibs(name);
        candidates.insert(0, broken.clone());
        (broken, candidates)
    };
    let (broken_serde, serde) = candidates("serde");
    let (broken_json, json) = candidates("serde_json");

    let (serde, json) = select_serde_pair(&serde, &json).expect("a pair that links");

    assert_ne!(serde, broken_serde);
    assert_ne!(json, broken_json);
    assert!(select_serde_pair(&[broken_serde], &[broken_json]).is_err());
}
