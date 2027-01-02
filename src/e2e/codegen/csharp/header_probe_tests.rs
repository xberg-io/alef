//! The generated xUnit header assertions, compiled and run with a real .NET SDK and the few xUnit names they use.

use std::process::Command;

use super::CSharpTestClientRenderer;
use crate::e2e::codegen::client::{header_probe, http_call};

const XUNIT: &str = r#"
sealed class FactAttribute : System.Attribute {}
static class Assert
{
    public static void Equal<T>(T want, T got) { if (!Equals(want, got)) throw new System.Exception($"{got} != {want}"); }
    public static void True(bool holds, string message = "") { if (!holds) throw new System.Exception(message); }
    public static void False(bool holds, string message = "") { if (holds) throw new System.Exception(message); }
}
"#;

#[test]
fn header_expectations_hold_against_a_real_server() {
    let version = Command::new("dotnet").arg("--version").output();
    let Some(major) = version
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|version| version.split('.').next().map(str::to_owned))
    else {
        assert!(
            std::env::var_os("ALEF_REQUIRE_DOTNET").is_none(),
            "ALEF_REQUIRE_DOTNET is set but dotnet is unavailable"
        );
        return;
    };
    let directory = tempfile::tempdir().expect("temporary .NET project");
    let mut program = format!("{XUNIT}\n");
    for (index, (_, _, header, expected, _)) in header_probe::CASES.iter().enumerate() {
        let mut test = String::new();
        http_call::render_http_test(
            &mut test,
            &CSharpTestClientRenderer,
            &header_probe::fixture("probe", header, expected),
        );
        program.push_str(&format!("public class Case{index}\n{{\n{test}}}\n"));
    }
    let main = "var type = System.Type.GetType(\"Case\" + args[0])!;\n\
                await (System.Threading.Tasks.Task)type.GetMethod(\"Test_Probe\")!\
                .Invoke(System.Activator.CreateInstance(type), null)!;\n";
    let project = format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType>\
         <TargetFramework>net{major}.0</TargetFramework><ImplicitUsings>enable</ImplicitUsings>\
         </PropertyGroup></Project>"
    );
    std::fs::write(directory.path().join("probe.csproj"), project).expect("write project");
    std::fs::write(directory.path().join("Program.cs"), format!("{main}{program}")).expect("write program");
    let (built, output) = header_probe::outcome(
        Command::new("dotnet")
            .args(["build", "--output", "out", "--nologo"])
            .current_dir(directory.path()),
    );
    assert!(built, "{output}");
    header_probe::assert_cases(|index, _, url| {
        header_probe::outcome(
            Command::new("dotnet")
                .arg("out/probe.dll")
                .arg(index.to_string())
                .current_dir(directory.path())
                .env("SUT_URL", url),
        )
    });
}
