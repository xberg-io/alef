//! Regression for the C# defaulted-method interface surface (#1135).
//!
//! A defaulted trait member must stay implementable through the old explicit form
//! `I<Trait>.<Member>` while new hosts may omit it (and provider-explicit forms
//! from the provider-interface compatibility surface keep working). The bridge's
//! reflection probe must report overrides on either interface map and leave the
//! unoverridden default body undetected.

use std::path::Path;
use std::process::{Command, Output};

use alef::backends::csharp::CsharpBackend;
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::{BridgeBinding, NewAlefConfig, ResolvedCrateConfig, TraitBridgeConfig};
use alef::core::ir::{ApiSurface, MethodDef, ReceiverKind, TypeDef, TypeRef};

const PROJECT_FILE: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
<PropertyGroup>
<TargetFramework>net8.0</TargetFramework>
<OutputType>Exe</OutputType>
<RollForward>Major</RollForward>
<Nullable>enable</Nullable>
<NuGetAudit>false</NuGetAudit>
</PropertyGroup>
</Project>"#;

fn config() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["csharp", "ffi"]

[[crates]]
name = "test"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.csharp]
namespace = "Test"
"#,
    )
    .expect("valid config");
    let mut resolved = config.resolve().expect("resolved config").remove(0);
    resolved.push_trait_bridge(TraitBridgeConfig {
        trait_name: "OcrBackend".into(),
        register_fn: Some("register_ocr_backend".into()),
        unregister_fn: Some("unregister_ocr_backend".into()),
        bind_via: BridgeBinding::FunctionParam,
        ..Default::default()
    });
    resolved
}

fn ocr_backend_api() -> ApiSurface {
    ApiSurface {
        crate_name: "test".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "OcrBackend".into(),
            rust_path: "test::OcrBackend".into(),
            is_trait: true,
            methods: vec![MethodDef {
                name: "supported_languages".into(),
                return_type: TypeRef::Vec(Box::new(TypeRef::String)),
                receiver: Some(ReceiverKind::Ref),
                has_default_impl: true,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn generated() -> Vec<GeneratedFile> {
    CsharpBackend
        .generate_bindings(&ocr_backend_api(), &config())
        .expect("C# generation")
}

fn trait_bridges(files: &[GeneratedFile]) -> &str {
    &files
        .iter()
        .find(|file| file.path.to_string_lossy().ends_with("TraitBridges.cs"))
        .expect("generated TraitBridges.cs")
        .content
}

/// `false` when `dotnet` is not on `PATH`; panic instead when `ALEF_REQUIRE_DOTNET` is set
/// so CI cannot silently skip the compile probe.
fn dotnet_available() -> bool {
    let available = Command::new("dotnet")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(
        available || std::env::var_os("ALEF_REQUIRE_DOTNET").is_none(),
        "ALEF_REQUIRE_DOTNET is set but dotnet is unavailable"
    );
    available
}

fn dotnet(directory: &Path, verb: &str) -> Output {
    Command::new("dotnet")
        .args([verb, "--nologo", "-v:quiet"])
        .current_dir(directory)
        .output()
        .expect("dotnet command")
}

#[test]
fn defaulted_ocr_backend_member_keeps_explicit_interface_surface() {
    let files = generated();
    let source = trait_bridges(&files);

    assert!(
        source.contains("public interface IOcrBackend : IOcrBackendSupportedLanguagesProvider {"),
        "main interface must inherit the provider interface:\n{source}"
    );
    assert!(
        source.contains(
            "new List<string> SupportedLanguages => ((IOcrBackendSupportedLanguagesProvider)this).SupportedLanguages;"
        ),
        "main interface must declare the defaulted member so `List<string> IOcrBackend.SupportedLanguages` compiles:\n{source}"
    );
    assert!(
        source.contains(
            "if (TraitBridgeOptionalMembers.IsOverridden(_impl, typeof(IOcrBackend), typeof(IOcrBackendSupportedLanguagesProvider), \"SupportedLanguages\")) {"
        ),
        "vtable slot must reflect overrides from both interface maps:\n{source}"
    );
    assert!(
        source.contains("OverridesMember(implementation, traitInterface, memberName)")
            && source.contains("OverridesMember(implementation, providerInterface, memberName)"),
        "override detection must inspect the main interface map as well as the provider map:\n{source}"
    );
    assert!(
        source.contains("((IOcrBackend)bridge._impl).SupportedLanguages")
            && !source.contains("((IOcrBackendSupportedLanguagesProvider)bridge._impl)"),
        "callback must dispatch through the main interface:\n{source}"
    );
}

#[test]
fn defaulted_ocr_backend_explicit_implementations_compile_and_probe() {
    if !dotnet_available() {
        return;
    }
    let files = generated();
    let directory = tempfile::tempdir().expect("temporary C# project");
    for file in &files {
        let name = file.path.file_name().expect("generated file name");
        std::fs::write(directory.path().join(name), &file.content).expect("write generated C#");
    }
    std::fs::write(directory.path().join("Test.csproj"), PROJECT_FILE).expect("write project");
    std::fs::write(
        directory.path().join("Program.cs"),
        r#"using System.Collections.Generic;
using Test;

sealed class OldExplicitBackend : IOcrBackend
{
    List<string> IOcrBackend.SupportedLanguages => new() { "eng" };
}

sealed class ProviderExplicitBackend : IOcrBackend
{
    List<string> IOcrBackendSupportedLanguagesProvider.SupportedLanguages => new() { "fra" };
}

class ImplicitBackend : IOcrBackend
{
    public List<string> SupportedLanguages => new() { "deu" };
}

sealed class InheritedBackend : ImplicitBackend, IOcrBackend { }

sealed class DefaultBackend : IOcrBackend { }

static class Program
{
    static int Main()
    {
        if (!TraitBridgeOptionalMembers.IsOverridden(new OldExplicitBackend(), typeof(IOcrBackend), typeof(IOcrBackendSupportedLanguagesProvider), "SupportedLanguages"))
            return 1;
        if (!TraitBridgeOptionalMembers.IsOverridden(new ProviderExplicitBackend(), typeof(IOcrBackend), typeof(IOcrBackendSupportedLanguagesProvider), "SupportedLanguages"))
            return 2;
        if (!TraitBridgeOptionalMembers.IsOverridden(new ImplicitBackend(), typeof(IOcrBackend), typeof(IOcrBackendSupportedLanguagesProvider), "SupportedLanguages"))
            return 3;
        if (!TraitBridgeOptionalMembers.IsOverridden(new InheritedBackend(), typeof(IOcrBackend), typeof(IOcrBackendSupportedLanguagesProvider), "SupportedLanguages"))
            return 4;
        if (TraitBridgeOptionalMembers.IsOverridden(new DefaultBackend(), typeof(IOcrBackend), typeof(IOcrBackendSupportedLanguagesProvider), "SupportedLanguages"))
            return 5;
        if (((IOcrBackend)new OldExplicitBackend()).SupportedLanguages[0] != "eng")
            return 6;
        if (((IOcrBackend)new ProviderExplicitBackend()).SupportedLanguages[0] != "fra")
            return 7;
        return 0;
    }
}
"#,
    )
    .expect("write program");

    let build = dotnet(directory.path(), "build");
    assert!(
        build.status.success(),
        "generated C# with old explicit IOcrBackend.SupportedLanguages must compile:\nstdout:\n{}\nstderr:\n{}\n{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr),
        trait_bridges(&files)
    );

    let run = dotnet(directory.path(), "run");
    assert!(
        run.status.success(),
        "override probe and explicit dispatch must pass:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
