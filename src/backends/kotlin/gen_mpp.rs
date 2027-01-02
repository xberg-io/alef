//! Kotlin Multiplatform (KMP) binding generator — Phase 3.
//!
//! Emits a KMP project layout under `packages/kotlin-mpp/`:
//!
//! - `src/commonMain/kotlin/<package>/<Module>.kt`  — shared DTOs + `expect object` declarations
//! - `src/jvmMain/kotlin/<package>/<Module>.kt`     — `actual object` delegating to the JVM facade
//! - `src/nativeMain/kotlin/<package>/<Module>.kt`  — `actual object` using `kotlinx.cinterop.*`
//! - `<crate>.def`                                  — cinterop definition (same as Native target)
//! - `build.gradle.kts`                             — KMP project build script

use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, EnumDef, FunctionDef, TypeDef, TypeRef};
use crate::core::template_versions;
use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::backends::kotlin::gen_bindings::{to_lower_camel, to_pascal_case};
use crate::backends::kotlin::gen_mpp_jvm;
use crate::backends::kotlin::gen_native::{
    FILE_OPT_IN, cinterop_def, emit_actual_object, native_build_gradle, native_types, peel, trait_bridges,
    visible_enums, wrapper_signature,
};
use crate::codegen::generators::trait_bridge::bridge_targets_language;

const BRIDGE_ALIAS: &str = "Bridge";

/// Emit all Kotlin Multiplatform files for the given API surface.
///
/// Returns five generated files:
/// 1. `packages/kotlin-mpp/src/commonMain/kotlin/<package>/<Module>.kt`
/// 2. `packages/kotlin-mpp/src/jvmMain/kotlin/<package>/<Module>.kt`
/// 3. `packages/kotlin-mpp/src/nativeMain/kotlin/<package>/<Module>.kt`
/// 4. `packages/kotlin-mpp/<crate>.def`
/// 5. `packages/kotlin-mpp/build.gradle.kts`
pub fn emit(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    let package = mpp_package(config);
    let package_path = package.replace('.', "/");
    let module_name = to_pascal_case(&config.name);
    let crate_name = &config.name;

    let mpp_root = "packages/kotlin-mpp".to_string();

    let common_kt_path = PathBuf::from(&mpp_root)
        .join("src/commonMain/kotlin")
        .join(&package_path)
        .join(format!("{module_name}.kt"));

    let jvm_kt_path = PathBuf::from(&mpp_root)
        .join("src/jvmMain/kotlin")
        .join(&package_path)
        .join(format!("{module_name}.kt"));

    let native_kt_path = PathBuf::from(&mpp_root)
        .join("src/nativeMain/kotlin")
        .join(&package_path)
        .join(format!("{module_name}.kt"));

    let def_path = PathBuf::from(&mpp_root).join(format!("{crate_name}.def"));
    let gradle_path = PathBuf::from(&mpp_root).join("build.gradle.kts");

    Ok(vec![
        GeneratedFile {
            path: common_kt_path,
            content: emit_common(api, config),
            generated_header: false,
        },
        GeneratedFile {
            path: jvm_kt_path,
            content: emit_jvm_actual(api, config),
            generated_header: false,
        },
        GeneratedFile {
            path: native_kt_path,
            content: emit_native_actual(api, config),
            generated_header: false,
        },
        GeneratedFile {
            path: def_path,
            content: cinterop_def::emit_def_file(config),
            generated_header: false,
        },
        GeneratedFile {
            path: gradle_path,
            content: emit_gradle_build(config),
            generated_header: false,
        },
    ])
}

/// The common package. It differs from the Java facade's, whose class names it would repeat.
pub(crate) fn mpp_package(config: &ResolvedCrateConfig) -> String {
    let package = config.kotlin_package();
    if package == config.java_package() {
        format!("{package}.kt")
    } else {
        package
    }
}

/// The trait bridges every target registers: Kotlin/Native through the C ABI, the JVM through the
/// Java bridge.
pub(crate) fn mpp_bridges<'a>(types: &'a [TypeDef], config: &'a ResolvedCrateConfig) -> Vec<trait_bridges::Bridge<'a>> {
    let mut bridges = trait_bridges::bridges(types, config);
    bridges.retain(|bridge| bridge_targets_language(bridge.config, &["java"]));
    bridges
}

/// Why a function cannot be declared for every target, or `None` when it can.
pub(crate) fn omission(f: &FunctionDef, enums: &[EnumDef], config: &ResolvedCrateConfig) -> Option<String> {
    let excluded_by = |functions: Option<&Vec<String>>| functions.is_some_and(|names| names.contains(&f.name));
    if excluded_by(config.ffi.as_ref().map(|c| &c.exclude_functions)) {
        return Some("the FFI crate excludes it".to_owned());
    }
    if excluded_by(config.java.as_ref().map(|c| &c.exclude_functions)) {
        return Some("the Java facade excludes it".to_owned());
    }
    if let Err(reason) = wrapper_signature(f, enums) {
        return Some(reason);
    }
    // These reach Kotlin/Native as JSON or C strings but the Java facade as other types.
    let differs = |ty: &TypeRef| {
        let (ty, _) = peel(ty);
        match ty {
            TypeRef::Char | TypeRef::Path | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) => true,
            TypeRef::Named(name) => !enums.iter().any(|en| en.name == *name && en.has_serde),
            _ => false,
        }
    };
    let nested = matches!(&f.return_type, TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Optional(_)));
    (nested || f.params.iter().any(|p| differs(&p.ty)) || differs(&f.return_type))
        .then(|| "its types differ between the JVM and native targets".to_owned())
}

/// The functions every target declares, and a comment naming each one that none does.
fn split_functions<'a>(
    api: &'a ApiSurface,
    enums: &[EnumDef],
    config: &ResolvedCrateConfig,
) -> (Vec<&'a FunctionDef>, String) {
    let excluded = config
        .kotlin
        .as_ref()
        .map_or(&[][..], |kotlin| &kotlin.exclude_functions);
    let bridges = mpp_bridges(&api.types, config);
    let bridged = trait_bridges::managed_functions(&bridges);
    let mut supported = Vec::new();
    let mut omitted = String::new();
    for f in api
        .functions
        .iter()
        .filter(|f| !excluded.contains(&f.name) && !bridged.contains(f.name.as_str()))
    {
        match omission(f, enums, config) {
            None => supported.push(f),
            Some(reason) => {
                tracing::warn!(function = %f.name, %reason, "function omitted from the Multiplatform bindings");
                omitted.push_str(&format!("// `{}` is not generated: {reason}.\n", f.name));
            }
        }
    }
    (supported, omitted)
}

fn emit_common(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let excluded = config.kotlin.as_ref().map_or(&[][..], |kotlin| &kotlin.exclude_types);
    let enums = visible_enums(api, config);

    // The Kotlin/Native declarations: the JVM ones carry Jackson annotations, which no common
    // source set can see.
    let mut body = String::new();
    for ty in api.types.iter().filter(|t| !excluded.contains(&t.name)) {
        native_types::emit_native_type(ty, &mut body);
        body.push('\n');
    }
    for en in &enums {
        native_types::emit_native_enum(en, &mpp_package(config), &mut body);
        body.push('\n');
    }
    let captured = crate::codegen::error_gen::last_error_fields(&api.errors);
    for error in &api.errors {
        native_types::emit_native_error(error, &captured, &mut body);
        body.push('\n');
    }

    let (functions, omitted) = split_functions(api, &enums, config);
    body.push_str(&omitted);
    if !functions.is_empty() {
        body.push_str(&crate::backends::kotlin::template_env::render(
            "expect_object_declaration.jinja",
            crate::alef_context! {
                name => to_pascal_case(&config.name),
            },
        ));
        for f in functions {
            emit_expect_function(f, &enums, &mut body);
            body.push('\n');
        }
        body.push_str("}\n");
    }
    for bridge in mpp_bridges(&api.types, config) {
        body.push_str(&trait_bridges::emit_interfaces(&bridge));
        body.push_str(&trait_bridges::emit_expect(&bridge));
    }

    render_kt_file(&mpp_package(config), &BTreeSet::new(), &body)
}

/// Emit a single `expect` function signature (no body). Only `expect` may declare defaults.
fn emit_expect_function(f: &FunctionDef, enums: &[EnumDef], out: &mut String) {
    let Ok((params, return_ty)) = wrapper_signature(f, enums) else {
        return;
    };
    if !f.doc.is_empty() {
        let doc_lines: Vec<String> = f.doc.lines().map(ToString::to_string).collect();
        out.push_str(&crate::backends::kotlin::template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "    ",
                lines => doc_lines,
            },
        ));
    }
    let params: Vec<String> = params
        .into_iter()
        .map(|p| if p.ends_with('?') { format!("{p} = null") } else { p })
        .collect();
    out.push_str(&crate::backends::kotlin::template_env::render(
        "expect_function_signature.jinja",
        crate::alef_context! {
            async_kw => if f.is_async { "suspend " } else { "" },
            name => to_lower_camel(&f.name),
            params => params.join(", "),
            return_type => return_ty,
        },
    ));
}

fn emit_jvm_actual(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let module_name = to_pascal_case(&config.name);
    let java_package = config.java_package();
    let enums = visible_enums(api, config);
    let (functions, _) = split_functions(api, &enums, config);

    let mut imports: BTreeSet<String> = BTreeSet::new();
    let mut body = String::new();

    if !functions.is_empty() {
        let facade = crate::backends::java::naming::main_class_name(&api.crate_name);
        imports.insert(format!("import {java_package}.{facade} as {BRIDGE_ALIAS}"));
        if functions.iter().any(|f| f.is_async) {
            imports.insert("import kotlinx.coroutines.Dispatchers".to_string());
            imports.insert("import kotlinx.coroutines.withContext".to_string());
        }

        body.push_str(&crate::backends::kotlin::template_env::render(
            "actual_object_declaration.jinja",
            crate::alef_context! {
                name => module_name,
            },
        ));
        for f in &functions {
            emit_jvm_function(f, &enums, &mut body);
        }
        body.push_str("}\n\n");
        body.push_str(&gen_mpp_jvm::enum_helpers(&functions, &enums, &java_package));
    }
    body.push_str(&gen_mpp_jvm::bridges(&mpp_bridges(&api.types, config), &java_package));

    render_kt_file(&mpp_package(config), &imports, &body)
}

fn emit_jvm_function(f: &FunctionDef, enums: &[EnumDef], out: &mut String) {
    let Ok((params, return_ty)) = wrapper_signature(f, enums) else {
        return;
    };
    let call = gen_mpp_jvm::call(f, enums, BRIDGE_ALIAS);
    let suspend = if f.is_async { "suspend " } else { "" };
    let call = if f.is_async {
        format!("withContext(Dispatchers.IO) {{ {call} }}")
    } else {
        call
    };
    let body = if return_ty == "Unit" {
        format!("        {call}\n")
    } else {
        format!("        return {call}\n")
    };
    out.push_str(&format!(
        "    actual {suspend}fun {}({}): {return_ty} {{\n{body}    }}\n\n",
        to_lower_camel(&f.name),
        params.join(", "),
    ));
}

fn emit_native_actual(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let enums = visible_enums(api, config);
    let (functions, _) = split_functions(api, &enums, config);

    let mut imports: BTreeSet<String> = BTreeSet::new();
    imports.insert("import kotlinx.cinterop.*".to_string());
    imports.insert(format!("import {}.*", cinterop_def::package_name(config)));

    let mut body = emit_actual_object(&functions, &enums, api, config);
    body.push_str(&trait_bridges::emit_objects(
        &mpp_bridges(&api.types, config),
        "actual",
        config,
    ));

    // The opt-ins go below the generated-file marker, which must stay the first line.
    let mut content = render_kt_file(&mpp_package(config), &imports, &body);
    let header = format!("{}\n\n", crate::core::hash::SELF_MARKING_HEADER_LINE);
    content.insert_str(header.len(), FILE_OPT_IN);
    content
}

/// Native Kotlin/Native targets and the binary kind each one links.
const NATIVE_TARGETS: [(&str, &str); 6] = [
    ("linuxX64", "sharedLib()"),
    ("macosArm64", "sharedLib()"),
    ("iosX64", "framework()"),
    ("iosArm64", "framework()"),
    ("iosSimulatorArm64", "framework()"),
    ("androidNativeArm64", "sharedLib()"),
];

fn emit_native_target(target: &str, binary: &str, config: &ResolvedCrateConfig) -> String {
    let cinterop = native_build_gradle::cinterop_block(config);
    let link = native_build_gradle::linker_block(target);
    let binary = binary.strip_suffix("()").unwrap_or(binary);
    format!(
        r#"    {target} {{
{cinterop}        binaries {{
            {binary} {{
                {link}
            }}
        }}
    }}

"#
    )
}

pub(crate) fn emit_gradle_build(config: &ResolvedCrateConfig) -> String {
    let kotlin_version = template_versions::maven::KOTLIN_JVM_PLUGIN;
    let marker = crate::core::hash::SELF_MARKING_HEADER_LINE;
    let java_target = template_versions::toolchain::JAVA_JVM_TARGET;
    let coroutines = template_versions::maven::KOTLINX_COROUTINES_CORE;
    let jackson = template_versions::maven::JACKSON;
    let jackson_annotations = template_versions::maven::JACKSON_ANNOTATIONS;
    let jspecify = template_versions::maven::JSPECIFY;
    let native_targets: String = NATIVE_TARGETS
        .iter()
        .map(|(target, binary)| emit_native_target(target, binary, config))
        .collect();

    format!(
        r#"{marker}

plugins {{
    kotlin("multiplatform") version "{kotlin_version}"
}}

repositories {{
    mavenCentral()
}}

kotlin {{
    // The Java facade the JVM target calls uses the foreign function API.
    jvmToolchain({java_target})

    jvm()

{native_targets}    sourceSets {{
        val commonMain by getting
        val jvmMain by getting {{
            dependencies {{
                implementation("com.fasterxml.jackson.core:jackson-annotations:{jackson_annotations}")
                implementation("com.fasterxml.jackson.core:jackson-databind:{jackson}")
                implementation("com.fasterxml.jackson.datatype:jackson-datatype-jdk8:{jackson}")
                implementation("org.jspecify:jspecify:{jspecify}")
                implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:{coroutines}")
            }}
        }}
        val nativeMain by creating {{
            dependsOn(commonMain)
        }}
        val linuxX64Main by getting {{
            dependsOn(nativeMain)
        }}
        val macosArm64Main by getting {{
            dependsOn(nativeMain)
        }}
        val iosMain by creating {{
            dependsOn(nativeMain)
        }}
        val iosX64Main by getting {{
            dependsOn(iosMain)
        }}
        val iosArm64Main by getting {{
            dependsOn(iosMain)
        }}
        val iosSimulatorArm64Main by getting {{
            dependsOn(iosMain)
        }}
        val androidNativeArm64Main by getting {{
            dependsOn(nativeMain)
        }}
    }}
}}

// The alef Java backend writes the facade to `packages/java`.
java.sourceSets.named("jvmMain") {{
    java.srcDir("../java")
}}
"#
    )
}

fn render_kt_file(package: &str, imports: &BTreeSet<String>, body: &str) -> String {
    let mut content = String::new();
    content.push_str(crate::core::hash::SELF_MARKING_HEADER_LINE);
    content.push_str("\n\n");
    content.push_str(&crate::backends::kotlin::template_env::render(
        "package_declaration.jinja",
        crate::alef_context! {
            package => package,
        },
    ));
    content.push_str("\n\n");
    for import in imports {
        content.push_str(import);
        content.push('\n');
    }
    if !imports.is_empty() {
        content.push('\n');
    }
    content.push_str(body);
    content
}
