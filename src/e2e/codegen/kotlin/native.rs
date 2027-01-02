//! The suite of a Kotlin/Native or Multiplatform binding.
//!
//! Those bindings declare an object of free functions and the `<Trait>Bridge` registrations, not
//! the Java facade or the Android data classes, so they have a renderer of their own. It covers
//! text and scalar arguments and results and authored trait stubs; any other fixture is rendered as
//! an `@Ignore`d test that says why. Multiplatform tests go to `commonTest`, so every target runs
//! them. ~keep

use std::collections::BTreeSet;
use std::path::PathBuf;

use heck::{ToLowerCamelCase, ToUpperCamelCase};
use serde_json::Value;

use crate::backends::kotlin::gen_native::trait_bridges::{self, Bridge};
use crate::core::backend::GeneratedFile;
use crate::core::config::{KotlinTarget, ResolvedCrateConfig};
use crate::core::ir::{EnumDef, FunctionDef, MethodDef, PrimitiveType, TypeDef, TypeRef};
use crate::core::template_versions::{maven, toolchain};
use crate::e2e::codegen::{should_include_fixture, stub_returns, with_follow_up_steps};
use crate::e2e::config::E2eConfig;
use crate::e2e::escape::{escape_kotlin, sanitize_filename};
use crate::e2e::fixture::{Assertion, Fixture, FixtureGroup};

use super::values::kotlin_string_literal;

/// The Kotlin binding layout the suite tests.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Layout {
    Native,
    Multiplatform,
}

/// The layout the `kotlin` backend generates, when it is not a JVM one. Matches the precedence of
/// `KotlinBackend::generate_bindings`. ~keep
pub(super) fn layout(config: &ResolvedCrateConfig) -> Option<Layout> {
    let kotlin = config.kotlin.as_ref()?;
    if kotlin.mode.as_deref() == Some("kmp") {
        return Some(Layout::Multiplatform);
    }
    if super::jni::is_jni_binding(config) {
        return None;
    }
    match kotlin.target {
        KotlinTarget::Jvm => None,
        KotlinTarget::Native => Some(Layout::Native),
        KotlinTarget::Multiplatform => Some(Layout::Multiplatform),
    }
}

/// What every test of the suite is rendered against.
struct Suite<'a> {
    layout: Layout,
    e2e_config: &'a E2eConfig,
    object: String,
    functions: Vec<&'a FunctionDef>,
    bridges: Vec<Bridge<'a>>,
}

#[derive(serde::Serialize)]
struct Test {
    name: String,
    description: String,
    reason: Option<String>,
    body: Vec<String>,
    teardown: Vec<String>,
}

#[derive(serde::Serialize)]
struct Stub {
    class_name: String,
    interfaces: Vec<String>,
    members: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn generate(
    layout: Layout,
    groups: &[FixtureGroup],
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
    functions: &[FunctionDef],
) -> anyhow::Result<Vec<GeneratedFile>> {
    let output_base = PathBuf::from(e2e_config.effective_output()).join("kotlin");
    let suite = suite(layout, e2e_config, config, type_defs, enums, functions);
    let package = match layout {
        Layout::Native => config.kotlin_package(),
        Layout::Multiplatform => crate::backends::kotlin::gen_mpp::mpp_package(config),
    };
    let source_set = match layout {
        Layout::Native => "nativeTest",
        Layout::Multiplatform => "commonTest",
    };
    let mut test_base = output_base.join("src").join(source_set).join("kotlin");
    test_base.extend(package.split('.'));
    let test_base = test_base.join("e2e");

    let mut files = vec![
        GeneratedFile {
            path: output_base.join("build.gradle.kts"),
            content: build_gradle(layout, config),
            generated_header: false,
        },
        // `nativeMain` is shared by the targets, so its C declarations must be commonized.
        GeneratedFile {
            path: output_base.join("gradle.properties"),
            content: "kotlin.mpp.enableCInteropCommonization=true\n".to_string(),
            generated_header: false,
        },
    ];
    for group in groups {
        let fixtures: Vec<&Fixture> = group
            .fixtures
            .iter()
            .filter(|fixture| should_include_fixture(fixture, "kotlin", e2e_config))
            .collect();
        if fixtures.is_empty() {
            continue;
        }
        let class_name = format!("{}Test", sanitize_filename(&group.category).to_upper_camel_case());
        files.push(GeneratedFile {
            path: test_base.join(format!("{class_name}.kt")),
            content: test_file(&suite, &package, &class_name, &fixtures),
            generated_header: true,
        });
    }
    Ok(files)
}

fn suite<'a>(
    layout: Layout,
    e2e_config: &'a E2eConfig,
    config: &'a ResolvedCrateConfig,
    type_defs: &'a [TypeDef],
    enums: &[EnumDef],
    functions: &'a [FunctionDef],
) -> Suite<'a> {
    let bridges = match layout {
        Layout::Native => trait_bridges::bridges(type_defs, config),
        Layout::Multiplatform => crate::backends::kotlin::gen_mpp::mpp_bridges(type_defs, config),
    };
    let bridged = trait_bridges::managed_functions(&bridges);
    let excluded = config
        .kotlin
        .as_ref()
        .map_or(&[][..], |kotlin| &kotlin.exclude_functions);
    // The functions the binding declares with text and scalar types only.
    let declared = functions
        .iter()
        .filter(|f| !f.sanitized && !excluded.contains(&f.name) && !bridged.contains(f.name.as_str()))
        .filter(|f| match layout {
            Layout::Native => crate::backends::kotlin::gen_native::wrapper_signature(f, enums).is_ok(),
            Layout::Multiplatform => crate::backends::kotlin::gen_mpp::omission(f, enums, config).is_none(),
        })
        .collect();
    Suite {
        layout,
        e2e_config,
        object: crate::backends::kotlin::to_pascal_case(&config.name),
        functions: declared,
        bridges,
    }
}

fn test_file(suite: &Suite<'_>, package: &str, class_name: &str, fixtures: &[&Fixture]) -> String {
    let mut stubs = Vec::new();
    let tests: Vec<Test> = fixtures
        .iter()
        .map(|fixture| {
            let mut test = Test {
                name: fixture.id.to_upper_camel_case(),
                // Kotlin nests block comments, so neither delimiter may survive in the doc comment.
                description: fixture
                    .description
                    .replace("*/", "* /")
                    .replace("/*", "/ *")
                    .replace('\n', " "),
                reason: None,
                body: Vec::new(),
                teardown: Vec::new(),
            };
            match render(suite, fixture) {
                Ok((body, teardown, rendered)) => {
                    test.body = body;
                    test.teardown = teardown;
                    stubs.extend(rendered);
                }
                Err(reason) => {
                    tracing::warn!(fixture = %fixture.id, layout = ?suite.layout, "skipping the Kotlin test: {reason}");
                    test.reason = Some(reason.replace('\n', " "));
                }
            }
            test
        })
        .collect();
    let mut imports = BTreeSet::from(["Test"]);
    if tests.iter().any(|test| test.reason.is_some()) {
        imports.insert("Ignore");
    }
    for line in tests.iter().flat_map(|test| &test.body) {
        for name in ["assertEquals", "assertTrue", "assertFails"] {
            if line.contains(&format!("{name}(")) || line.contains(&format!("{name} {{")) {
                imports.insert(name);
            }
        }
    }
    crate::e2e::template_env::render(
        "kotlin/native_test_file.kt.jinja",
        crate::alef_context! {
            package => package,
            class_name => class_name,
            imports => imports,
            tests => tests,
            stubs => stubs,
        },
    )
}

type Rendered = (Vec<String>, Vec<String>, Vec<Stub>);

/// The body, teardown and stub classes of one test, or why it cannot be written.
fn render(suite: &Suite<'_>, fixture: &Fixture) -> Result<Rendered, String> {
    if fixture.http.is_some() || !fixture.setup.is_empty() || fixture.repeat.is_some() {
        return Err("HTTP, `setup` and `repeat` fixtures are not rendered for this target".to_string());
    }
    let (mut body, mut teardown, mut stubs) = (Vec::new(), Vec::new(), Vec::new());
    for (index, step) in with_follow_up_steps(fixture).enumerate() {
        let call = suite.e2e_config.resolve_call_for_fixture(
            step.call.as_deref(),
            &step.id,
            &step.resolved_category(),
            &step.tags,
            &step.input,
        );
        let args = step.resolved_args(call);
        if let Some(arg) = args.iter().find(|arg| arg.arg_type == "test_backend") {
            let bridge = suite
                .bridges
                .iter()
                .find(|bridge| Some(&bridge.trait_def.name) == arg.trait_name.as_ref())
                .ok_or_else(|| "its trait has no registration in this binding".to_string())?;
            let class_name = format!("TestStub{}", step.id.to_upper_camel_case());
            stubs.push(stub(bridge, &step, class_name.clone()));
            let name = kotlin_string_literal(&stub_returns::backend_name(&step));
            let local = format!("backend{index}");
            let register_name = if bridge.has_lifecycle() {
                String::new()
            } else {
                format!(", {name}")
            };
            body.push(format!("val {local} = {class_name}()"));
            body.push(format!("{}.register({local}{register_name})", bridge.object_name()));
            if bridge.config.unregister_fn.is_some() {
                teardown.push(format!("{}.unregister({name})", bridge.object_name()));
            }
            continue;
        }
        let called = call
            .core_lookup_name("kotlin")
            .ok_or_else(|| "the call names no function".to_string())?;
        if let Some((bridge, method)) = registry_call(suite, &called) {
            let argument = match args.first() {
                Some(arg) if method == "unregister" => {
                    let value = step.resolve_field(&arg.field);
                    kotlin_string_literal(value.as_str().ok_or("`unregister` takes a name")?)
                }
                _ => String::new(),
            };
            body.push(format!("{}.{method}({argument})", bridge.object_name()));
            continue;
        }

        let function = suite
            .functions
            .iter()
            .find(|f| f.name.to_lower_camel_case() == called.to_lower_camel_case())
            .ok_or_else(|| format!("`{called}` is not a function of text and scalar types here"))?;
        if args.len() > function.params.len() {
            return Err(format!("`{called}` takes fewer arguments than configured"));
        }
        let mut values = Vec::new();
        for param in &function.params {
            let name = param.name.to_lower_camel_case();
            let value = args
                .iter()
                .find(|arg| arg.name.to_lower_camel_case() == name)
                .map_or(&Value::Null, |arg| step.resolve_field(&arg.field));
            if value.is_null() && param.optional {
                // Only Multiplatform declares defaults, on the `expect` function.
                if suite.layout == Layout::Native {
                    values.push(format!("{name} = null"));
                }
                continue;
            }
            let literal = literal(&param.ty, value)
                .ok_or_else(|| format!("argument `{}` of `{called}` has no literal", param.name))?;
            values.push(format!("{name} = {literal}"));
        }
        let invocation = format!(
            "{}.{}({})",
            suite.object,
            function.name.to_lower_camel_case(),
            values.join(", ")
        );
        // A `suspend` function exists only on Multiplatform, where common tests cannot block on it.
        if function.is_async && suite.layout == Layout::Multiplatform {
            return Err(format!("`{called}` is `suspend`"));
        }
        if let Some(error) = step.assertions.iter().find(|a| a.assertion_type == "error") {
            let failure = format!("failure{index}");
            body.push(format!("val {failure} = assertFails {{ {invocation} }}"));
            if let Some(expected) = error.value.as_ref().and_then(Value::as_str) {
                body.push(format!(
                    "assertTrue(\"${{{failure}::class.simpleName}}: ${{{failure}.message}}\".contains(\"{}\"))",
                    escape_kotlin(expected)
                ));
            }
            continue;
        }
        let result = format!("result{index}");
        let checks: Vec<String> = step
            .assertions
            .iter()
            .filter(|a| a.assertion_type != "not_error")
            .map(|a| check(a, &function.return_type, &result))
            .collect::<Result<_, _>>()?;
        if checks.is_empty() {
            body.push(invocation);
        } else {
            body.push(format!("val {result} = {invocation}"));
            body.extend(checks);
        }
    }
    Ok((body, teardown, stubs))
}

/// The bridge and method that stand for a configured `unregister`/`clear` call.
fn registry_call<'s, 'a>(suite: &'s Suite<'a>, function: &str) -> Option<(&'s Bridge<'a>, &'static str)> {
    suite.bridges.iter().find_map(|bridge| {
        if bridge.config.unregister_fn.as_deref() == Some(function) {
            Some((bridge, "unregister"))
        } else if bridge.config.clear_fn.as_deref() == Some(function) {
            Some((bridge, "clearAll"))
        } else {
            None
        }
    })
}

/// The Kotlin literal of `value` for a parameter of type `ty`.
fn literal(ty: &TypeRef, value: &Value) -> Option<String> {
    match ty {
        TypeRef::Optional(inner) if !value.is_null() => literal(inner, value),
        TypeRef::Optional(_) => Some("null".to_string()),
        TypeRef::String | TypeRef::Path => value.as_str().map(kotlin_string_literal),
        TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) if !value.is_null() => {
            let text = value.as_str().map_or_else(|| value.to_string(), str::to_string);
            Some(kotlin_string_literal(&text))
        }
        TypeRef::Duration => value.as_u64().map(|millis| format!("{millis}L")),
        TypeRef::Primitive(primitive) => match primitive {
            PrimitiveType::Bool => value.as_bool().map(|b| b.to_string()),
            PrimitiveType::F32 => value.as_f64().map(|f| format!("{f:?}f")),
            PrimitiveType::F64 => value.as_f64().map(|f| format!("{f:?}")),
            PrimitiveType::U8 | PrimitiveType::I8 => value.as_i64().map(|i| format!("({i}).toByte()")),
            PrimitiveType::U16 | PrimitiveType::I16 => value.as_i64().map(|i| format!("({i}).toShort()")),
            PrimitiveType::U32 | PrimitiveType::I32 => value.as_i64().map(|i| i.to_string()),
            _ => value.as_i64().map(|i| format!("{i}L")),
        },
        _ => None,
    }
}

/// The statement for one assertion on the call's whole result.
fn check(assertion: &Assertion, ty: &TypeRef, result: &str) -> Result<String, String> {
    let kind = assertion.assertion_type.as_str();
    if assertion.field.is_some() {
        return Err(format!(
            "a `{kind}` assertion on a result field is not rendered for this target"
        ));
    }
    let (inner, optional) = match ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    let text = matches!(inner, TypeRef::String | TypeRef::Path | TypeRef::Json);
    let receiver = if optional {
        format!("{result}.orEmpty()")
    } else {
        result.to_string()
    };
    let unsupported = || format!("a `{kind}` assertion on this result is not rendered for this target");
    let contains = |value: &Value| {
        let value = value.as_str().filter(|_| text).ok_or_else(unsupported)?;
        Ok::<_, String>(format!("{receiver}.contains({})", kotlin_string_literal(value)))
    };
    let all = |separator: &str| {
        let values = assertion.values.as_deref().unwrap_or_default();
        let conditions: Vec<String> = values.iter().map(contains).collect::<Result<_, _>>()?;
        if conditions.is_empty() {
            return Err(unsupported());
        }
        Ok(format!("assertTrue({})", conditions.join(separator)))
    };
    match kind {
        "equals" => {
            let expected = assertion
                .value
                .as_ref()
                .and_then(|value| literal(ty, value))
                .ok_or_else(unsupported)?;
            Ok(format!("assertEquals({expected}, {result})"))
        }
        "contains" => Ok(format!(
            "assertTrue({})",
            contains(assertion.value.as_ref().ok_or_else(unsupported)?)?
        )),
        "not_contains" => Ok(format!(
            "assertTrue(!{})",
            contains(assertion.value.as_ref().ok_or_else(unsupported)?)?
        )),
        "contains_all" => all(" && "),
        "contains_any" => all(" || "),
        "not_empty" if text => Ok(format!("assertTrue({receiver}.isNotEmpty())")),
        "is_empty" if text => Ok(format!("assertTrue({receiver}.isEmpty())")),
        _ => Err(unsupported()),
    }
}

/// The class implementing `bridge`'s interfaces with the values `fixture` authors.
fn stub(bridge: &Bridge<'_>, fixture: &Fixture, class_name: String) -> Stub {
    let mut interfaces = vec![bridge.interface_name()];
    let mut members = Vec::new();
    if bridge.has_lifecycle() {
        let name = kotlin_string_literal(&stub_returns::backend_name(fixture));
        let version = stub_returns::authored(fixture, "version")
            .and_then(Value::as_str)
            .unwrap_or("1.0.0");
        members.push(format!("name(): String = {name}"));
        members.push(format!("version(): String = {}", kotlin_string_literal(version)));
    }
    for method in bridge.methods() {
        let authored = stub_returns::authored(fixture, &method.name);
        if bridge.is_optional(method) {
            if authored.is_none() {
                continue;
            }
            interfaces.push(bridge.optional_interface_name(method));
        }
        members.push(stub_member(method, fixture, authored));
    }
    Stub {
        class_name,
        interfaces,
        members,
    }
}

fn stub_member(method: &MethodDef, fixture: &Fixture, authored: Option<&Value>) -> String {
    let params: Vec<String> = method
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name.to_lower_camel_case(), trait_bridges::param_type(p)))
        .collect();
    let signature = format!("{}({})", method.name.to_lower_camel_case(), params.join(", "));
    let returns = trait_bridges::return_type(method);
    if returns == "Unit" {
        return format!("{signature} {{}}");
    }
    let value = match (returns.strip_suffix('?'), authored) {
        (Some(_), None | Some(Value::Null)) => Some("null".to_string()),
        (optional, Some(value)) => returned(optional.unwrap_or(&returns), value),
        (None, None) => None,
    };
    let value = value.unwrap_or_else(|| {
        let message = stub_returns::must_author("kotlin", &fixture.id, &method.name);
        format!("error(\"{}\")", escape_kotlin(&message))
    });
    format!("{signature}: {returns} = {value}")
}

/// `value` as a literal of the host type `returns`; structured values are returned as JSON text.
fn returned(returns: &str, value: &Value) -> Option<String> {
    match returns {
        "String" => {
            let text = value.as_str().map_or_else(|| value.to_string(), str::to_string);
            Some(kotlin_string_literal(&text))
        }
        "Boolean" => value.as_bool().map(|b| b.to_string()),
        "Byte" => value.as_i64().map(|i| format!("({i}).toByte()")),
        "Short" => value.as_i64().map(|i| format!("({i}).toShort()")),
        "Int" => value.as_i64().map(|i| i.to_string()),
        "Long" => value.as_i64().map(|i| format!("{i}L")),
        "Float" => value.as_f64().map(|f| format!("{f:?}f")),
        "Double" => value.as_f64().map(|f| format!("{f:?}")),
        "ByteArray" => value
            .as_str()
            .map(|text| format!("{}.encodeToByteArray()", kotlin_string_literal(text))),
        _ => None,
    }
}

fn build_gradle(layout: Layout, config: &ResolvedCrateConfig) -> String {
    let jvm = layout == Layout::Multiplatform;
    let binding = match layout {
        Layout::Native => "../../packages/kotlin-native",
        Layout::Multiplatform => "../../packages/kotlin-mpp",
    };
    let jackson = maven::JACKSON;
    let jvm_dependencies = [
        format!(
            "com.fasterxml.jackson.core:jackson-annotations:{}",
            maven::JACKSON_ANNOTATIONS
        ),
        format!("com.fasterxml.jackson.core:jackson-databind:{jackson}"),
        format!("com.fasterxml.jackson.datatype:jackson-datatype-jdk8:{jackson}"),
        format!("org.jspecify:jspecify:{}", maven::JSPECIFY),
        format!(
            "org.jetbrains.kotlinx:kotlinx-coroutines-core:{}",
            maven::KOTLINX_COROUTINES_CORE
        ),
    ];
    crate::e2e::template_env::render(
        "kotlin/native_build.gradle.kts.jinja",
        crate::alef_context! {
            marker => crate::core::hash::SELF_MARKING_HEADER_LINE,
            kotlin_version => maven::KOTLIN_JVM_PLUGIN,
            java_target => toolchain::JAVA_JVM_TARGET,
            jvm => jvm,
            jvm_dependencies => jvm_dependencies,
            targets => ["linuxX64", "macosArm64"],
            crate_name => &config.name,
            ffi_dir => config.ffi_crate_relative_dir(),
            binding => binding,
        },
    )
}
