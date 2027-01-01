//! `#[serde(default = "path")]` functions that the field's type does not define.

use super::gen_serde_defaults_module;
use crate::test_support::cargo_artifacts::{add_dependency_search_paths, dependency_rlibs};
use ahash::AHashSet;

const CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Policy {
    pub depth: u32,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Level {
    #[default]
    Low,
    High,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Guarded {
    #[serde(default = "Guarded::policy")]
    pub policy: Policy,
    #[serde(default = "Guarded::level")]
    pub level: Level,
    #[serde(default = "spares::spare_policy")]
    pub spare: Policy,
    #[serde(default = "Guarded::hidden")]
    pub hidden_policy: Policy,
    #[serde(default = "private::spare_policy")]
    pub unreachable_policy: Policy,
    #[serde(default = "named::named_policy")]
    pub named_policy: Policy,
    #[serde(default = "outer::globbed::globbed_policy")]
    pub globbed_policy: Policy,
}

mod named {
    use super::Policy;

    pub fn named_policy() -> Policy {
        Policy { depth: 4 }
    }
}

pub use named::named_policy;

mod outer {
    pub mod globbed {
        use super::super::Policy;

        pub fn globbed_policy() -> Policy {
            Policy { depth: 5 }
        }
    }

    pub use self::globbed::*;
}

pub use outer::*;

impl Guarded {
    pub fn policy() -> Policy {
        Policy { depth: 7 }
    }

    pub fn level() -> Level {
        Level::High
    }

    fn hidden() -> Policy {
        Policy::default()
    }
}

pub mod spares {
    use super::Policy;

    pub fn spare_policy() -> Policy {
        Policy { depth: 3 }
    }
}

mod private {
    use super::Policy;

    pub fn spare_policy() -> Policy {
        Policy { depth: 1 }
    }
}

/// Only shares its name with the functions the fields default to.
pub fn spare_policy() -> Policy {
    Policy { depth: 99 }
}
"#;

#[test]
fn a_default_function_outside_the_field_type_is_called_where_it_is_declared() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("lib.rs");
    std::fs::write(&source, CORE).unwrap();
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "1.0.0", None).unwrap();
    let enum_names: AHashSet<String> = ["Level".to_string()].into();

    let module = gen_serde_defaults_module(&api, &enum_names, |_, _| true, |_, _| true).expect("module");

    assert!(
        !module.contains("hidden"),
        "a private function cannot be called: {module}"
    );
    assert!(
        !module.contains("unreachable_policy"),
        "a private module's function is not the public one of the same name: {module}"
    );
    let program = format!(
        "mod sample_core {{ pub mod core {{ {CORE} }} pub use self::core::*; }}
         pub struct Policy {{ pub depth: i64 }}
         impl From<sample_core::core::Policy> for Policy {{
             fn from(value: sample_core::core::Policy) -> Self {{ Self {{ depth: i64::from(value.depth) }} }}
         }}
         {}
         fn main() {{
             assert_eq!(serde_defaults::guarded_policy().depth, 7);
             assert_eq!(serde_defaults::guarded_level(), \"High\");
             assert_eq!(serde_defaults::guarded_spare().depth, 3);
            assert_eq!(serde_defaults::guarded_named_policy().depth, 4);
            assert_eq!(serde_defaults::guarded_globbed_policy().depth, 5);
         }}",
        module.replace(
            "mod serde_defaults {",
            "mod serde_defaults {\n    use super::sample_core;"
        )
    );
    let probe = root.path().join("probe.rs");
    let binary = root.path().join(if cfg!(windows) { "probe.exe" } else { "probe" });
    std::fs::write(&probe, program).unwrap();
    let mut command = std::process::Command::new("rustc");
    command.arg("--edition=2024").arg(&probe).arg("-o").arg(&binary);
    for name in ["serde", "serde_json"] {
        let library = dependency_rlibs(name).into_iter().next().expect("compiled dependency");
        command.arg("--extern").arg(format!("{name}={}", library.display()));
    }
    let built = add_dependency_search_paths(&mut command).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(
        std::process::Command::new(binary).status().unwrap().success(),
        "{module}"
    );
}
