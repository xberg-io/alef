//! A `#[serde(flatten)]` map of `serde_json::Value` in the generated Kotlin Android data classes.
//! Kotlin JVM aliases the Java records, which `backends_java_wire_shapes_runtime` covers.

use alef::backends::kotlin_android::KotlinAndroidBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};

fn problem_source() -> String {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["kotlin_android", "jni", "ffi"]
[[crates]]
name = "sample"
sources = ["src/lib.rs"]
[crates.kotlin_android]
package = "dev.sample"
namespace = "dev.sample"
[crates.package_metadata]
repository = "https://github.com/example/sample"
license = "MIT"
"#,
    )
    .expect("valid config");
    let config = config.resolve().expect("resolved config").remove(0);
    let api = ApiSurface {
        crate_name: "sample".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "Problem".into(),
            rust_path: "sample::Problem".into(),
            fields: vec![
                FieldDef {
                    name: "title".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                },
                FieldDef {
                    name: "extensions".into(),
                    ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json)),
                    serde_flatten: true,
                    ..Default::default()
                },
            ],
            has_serde: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    KotlinAndroidBackend
        .generate_bindings(&api, &config)
        .expect("generate Kotlin Android bindings")
        .into_iter()
        .find(|file| file.path.ends_with("Problem.kt"))
        .expect("Problem.kt must be generated")
        .content
}

#[test]
fn a_flattened_map_is_an_any_property_in_kotlin() {
    let source = problem_source();

    assert!(
        source.contains(
            "    @get:com.fasterxml.jackson.annotation.JsonAnyGetter\n\
             \x20\x20\x20\x20@param:com.fasterxml.jackson.annotation.JsonAnySetter\n\
             \x20\x20\x20\x20val extensions: Map<String, Any> = emptyMap()"
        ),
        "{source}"
    );

    let kotlin = || alef::core::tool_command("kotlin");
    if !kotlin()
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        assert!(
            std::env::var_os("ALEF_REQUIRE_KOTLINC").is_none(),
            "ALEF_REQUIRE_KOTLINC is set but kotlin is unavailable"
        );
        return;
    }
    let mut script = String::from(DEPENDENCIES);
    for line in source.lines().filter(|line| line.starts_with("import ")) {
        script.push_str(line);
        script.push('\n');
    }
    for line in source
        .lines()
        .filter(|line| !line.starts_with("import ") && !line.starts_with("package "))
    {
        script.push_str(line);
        script.push('\n');
    }
    script.push_str(PROBE);
    let directory = tempfile::tempdir().expect("temporary Kotlin script");
    let path = directory.path().join("flatten.main.kts");
    std::fs::write(&path, script).expect("write Kotlin script");

    let output = kotlin().arg(&path).output().expect("run Kotlin script");
    assert!(
        output.status.success(),
        "generated data class must round-trip:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "flattened map round trip passed"
    );
}

const DEPENDENCIES: &str = r#"@file:DependsOn("com.fasterxml.jackson.module:jackson-module-kotlin:2.23.1")
"#;

const PROBE: &str = r#"
val mapper = com.fasterxml.jackson.module.kotlin.jacksonObjectMapper()
val wire = """{"title":"t","trace":"abc"}"""
val problem = mapper.readValue(wire, Problem::class.java)
check(problem.extensions == mapOf("trace" to "abc")) { problem.toString() }
check(mapper.readTree(mapper.writeValueAsString(problem)) == mapper.readTree(wire))
check(mapper.writeValueAsString(Problem(title = "t")) == """{"title":"t"}""")
val bare = mapper.readValue("""{"title":"t"}""", Problem::class.java)
check(bare.extensions == emptyMap<String, Any>()) { bare.toString() }
check(bare == Problem(title = "t")) { bare.toString() }
println("flattened map round trip passed")
"#;
