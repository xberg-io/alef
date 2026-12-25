//! Emit the `build.gradle.kts` for a Kotlin/Native project.

use crate::core::config::ResolvedCrateConfig;
use crate::core::template_versions;

/// Generate the `build.gradle.kts` contents for the Kotlin/Native module.
pub(crate) fn emit_gradle_build(config: &ResolvedCrateConfig) -> String {
    let cinterop = cinterop_block(config);
    let link = linker_block("linuxX64");
    let kotlin_version = template_versions::maven::KOTLIN_JVM_PLUGIN;
    let marker = crate::core::hash::SELF_MARKING_HEADER_LINE;

    format!(
        r#"{marker}
// To build for a different host triple, replace `linuxX64()` with
// `macosArm64()` and update the linkerOpts path accordingly.

plugins {{
    kotlin("multiplatform") version "{kotlin_version}"
}}

repositories {{
    mavenCentral()
}}

kotlin {{
    linuxX64 {{
{cinterop}        binaries {{
            sharedLib {{
                {link}
            }}
        }}
    }}
}}
"#
    )
}

/// The `cinterops` block of one native target. The crate name may hold hyphens, so it cannot be a
/// Kotlin property name.
pub(crate) fn cinterop_block(config: &ResolvedCrateConfig) -> String {
    let crate_name = &config.name;
    let ffi_dir = config.ffi_crate_relative_dir();
    format!(
        r#"        compilations["main"].cinterops {{
            create("{crate_name}") {{
                defFile(project.file("{crate_name}.def"))
                includeDirs(project.file("../../{ffi_dir}/include"))
            }}
        }}
"#
    )
}

/// The linker options of one binary: the Cargo workspace's release directory.
///
/// Kotlin/Native links Linux binaries against an older glibc than the one that built the Rust
/// library, so the linker must not require the library's own glibc references to resolve. ~keep
pub(crate) fn linker_block(target: &str) -> String {
    let shlib = if target.starts_with("linux") {
        r#", "--allow-shlib-undefined""#
    } else {
        ""
    };
    format!(r#"linkerOpts("-L${{project.file("../../target/release")}}"{shlib})"#)
}
