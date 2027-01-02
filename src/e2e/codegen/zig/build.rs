use super::build_coverage;
use super::*;

pub(super) fn render_build_zig_zon(
    pkg_name: &str,
    pkg_path: &str,
    dep_mode: crate::e2e::config::DependencyMode,
    version: &str,
    platform_hashes: &BTreeMap<String, (String, Option<String>)>,
    hash_is_stale: bool,
    capsule_deps: &[(String, String, String)],
) -> String {
    let dep_block = match dep_mode {
        crate::e2e::config::DependencyMode::Registry => {
            let use_platform_registry_deps = uses_platform_registry_deps(platform_hashes);
            let mut entries = Vec::new();
            for (platform, (url, hash_opt)) in platform_hashes {
                let dep_name = if use_platform_registry_deps {
                    format!("{}_{}", pkg_name, platform.replace('-', "_"))
                } else {
                    pkg_name.to_string()
                };
                let lazy_line = if use_platform_registry_deps {
                    "\n            .lazy = true,"
                } else {
                    ""
                };
                let entry = match hash_opt {
                    Some(h) if hash_is_stale => {
                        format!(
                            "        // STALE hash (embedded version != current); regenerate via `alef sync-versions`\n        // expected to match crate v{version}, was: {h}\n        .{dep_name} = .{{\n            .url = \"{url}\",{lazy_line}\n        }},",
                            version = version,
                            url = url,
                            h = h,
                            dep_name = dep_name,
                            lazy_line = lazy_line
                        )
                    }
                    Some(h) => {
                        format!(
                            "        .{dep_name} = .{{\n            .url = \"{url}\",\n            .hash = \"{h}\",{lazy_line}\n        }},",
                            dep_name = dep_name,
                            url = url,
                            h = h,
                            lazy_line = lazy_line
                        )
                    }
                    None => {
                        format!(
                            "        .{dep_name} = .{{\n            .url = \"{url}\",{lazy_line}\n        }},",
                            dep_name = dep_name,
                            url = url,
                            lazy_line = lazy_line
                        )
                    }
                };
                entries.push(entry);
            }
            entries.join("\n")
        }
        crate::e2e::config::DependencyMode::Local => {
            // Zig 0.16+ requires named dependencies. Use the package name as the key.
            // Local mode rebuilds the binding module from source (see `build.zig`), so any
            // host-capsule dependency (e.g. zig-tree-sitter) the binding `@import`s must be
            // declared here too — the published-package zon's copy is not consulted.
            let mut block = format!("        .{pkg_name} = .{{\n            .path = \"{pkg_path}\",\n        }},");
            for (module_name, url, hash) in capsule_deps {
                let hash_field = if hash.is_empty() {
                    String::new()
                } else {
                    format!("\n            .hash = \"{hash}\",")
                };
                let _ = write!(
                    block,
                    "\n        .{module_name} = .{{\n            .url = \"{url}\",{hash_field}\n        }},"
                );
            }
            block
        }
    };

    let min_zig = toolchain::MIN_ZIG_VERSION;
    // Zig 0.16+ requires a fingerprint of the form (crc32_ieee(name) << 32) | id.
    let name_bytes: &[u8] = b"e2e_zig";
    let mut crc: u32 = 0xffff_ffff;
    for byte in name_bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    let name_crc: u32 = !crc;
    let mut id: u32 = 0x811c_9dc5;
    for byte in name_bytes {
        id ^= *byte as u32;
        id = id.wrapping_mul(0x0100_0193);
    }
    if id == 0 || id == 0xffff_ffff {
        id = 0x1;
    }
    let fingerprint: u64 = ((name_crc as u64) << 32) | (id as u64);

    let dep_content = format!(".{{\n{dep_block}\n    }}");

    format!(
        r#".{{
    .name = .e2e_zig,
    .version = "0.1.0",
    .fingerprint = 0x{fingerprint:016x},
    .minimum_zig_version = "{min_zig}",
    .dependencies = {dep_content},
    .paths = .{{
        "build.zig",
        "build.zig.zon",
        "src",
    }},
}}
"#
    )
}

/// Append `linkSystemLibrary` calls for each configured extra system library to
/// `content`, wiring them into `module_name`'s native build alongside the FFI
/// library. Emits nothing when `extra_system_libs` is empty, so consumers that
/// do not need additional links produce identical output.
fn push_extra_system_libs(content: &mut String, module_name: &str, extra_system_libs: &[String]) {
    for lib in extra_system_libs {
        let _ = writeln!(content, "    {module_name}_module.linkSystemLibrary(\"{lib}\", .{{}});");
    }
}

/// Fixture-shape flags that toggle optional `build.zig` wiring.
#[derive(Debug, Clone, Copy)]
pub(super) struct ZigBuildFlags {
    /// Any fixture loads files by path (`file_path`/`bytes` args) and so the
    /// test run step must `setCwd` into the test-documents directory.
    pub(super) has_file_fixtures: bool,
    /// Any fixture hits the mock server, so `build.zig` must spawn it and export
    /// `MOCK_SERVER_URL` into the test run steps.
    pub(super) needs_mock_server: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_build_zig(
    test_filenames: &[String],
    pkg_name: &str,
    module_name: &str,
    ffi_lib_name: &str,
    ffi_header_name: &str,
    ffi_crate_path: &str,
    flags: ZigBuildFlags,
    test_documents_path: &str,
    dep_mode: crate::e2e::config::DependencyMode,
    use_platform_registry_deps: bool,
    env: &std::collections::BTreeMap<String, String>,
    capsule_deps: &[(String, String, String)],
    extra_system_libs: &[String],
    alt_host: &str,
) -> String {
    let ZigBuildFlags {
        has_file_fixtures,
        needs_mock_server,
    } = flags;
    if test_filenames.is_empty() {
        return match dep_mode {
            crate::e2e::config::DependencyMode::Registry => {
                if !use_platform_registry_deps {
                    return format!(
                        r#"const std = @import("std");

pub fn build(b: *std.Build) void {{
    const target = b.standardTargetOptions(.{{}});
    const optimize = b.standardOptimizeOption(.{{}});

    const {module_name}_module = b.dependency("{pkg_name}", .{{
        .target = target,
        .optimize = optimize,
    }}).module("{module_name}");

    const test_step = b.step("test", "Run tests");
}}
"#
                    );
                }
                format!(
                    r#"const std = @import("std");

pub fn build(b: *std.Build) void {{
    const target = b.standardTargetOptions(.{{}});
    const optimize = b.standardOptimizeOption(.{{}});

    // Fetch the published Zig package from the registry (multi-target lazy dependency).
    const target_os = target.result.os.tag;
    const target_arch = target.result.cpu.arch;

    const {pkg_name}_dep_name = if (target_os == .linux and target_arch == .x86_64)
        "{pkg_name}_x86_64_unknown_linux_gnu"
    else if (target_os == .linux and target_arch == .aarch64)
        "{pkg_name}_aarch64_unknown_linux_gnu"
    else if (target_os == .macos and target_arch == .aarch64)
        "{pkg_name}_aarch64_apple_darwin"
    else if (target_os == .windows and target_arch == .x86_64)
        "{pkg_name}_x86_64_pc_windows_msvc"
    else
        @panic("unsupported target — supported: linux-{{x86_64,aarch64}}, macos-arm64, windows-x86_64");

    const {module_name}_module = (b.lazyDependency({pkg_name}_dep_name, .{{
        .target = target,
        .optimize = optimize,
    }}) orelse return).module("{module_name}");

    const test_step = b.step("test", "Run tests");
}}
"#
                )
            }
            crate::e2e::config::DependencyMode::Local => r#"const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});

    const test_step = b.step("test", "Run tests");
}
"#
            .to_string(),
        };
    }

    // The Zig build script wires up three names that all derive from the
    // crate config:
    //   * `ffi_lib_name`     — the dynamic library to link (e.g. `mylib_ffi`).
    //   * `pkg_name`         — the Zig package directory and source file stem
    //                          under `packages/zig/src/<pkg_name>.zig`.
    //   * `module_name`      — the Zig `@import("...")` identifier other test
    //                          files use to import the binding module.
    // Callers pass these in resolved form so this function never embeds a
    // binding crate's name.
    let mut content = String::from(
        "const std = @import(\"std\");\nconst builtin = @import(\"builtin\");\n\npub fn build(b: *std.Build) void {\n",
    );
    content.push_str("    const target = b.standardTargetOptions(.{});\n");
    content.push_str("    const optimize = b.standardOptimizeOption(.{});\n");
    content.push_str("    const test_step = b.step(\"test\", \"Run tests\");\n");
    let measurable = matches!(dep_mode, crate::e2e::config::DependencyMode::Local);
    if measurable {
        content.push_str(build_coverage::OPTIONS_LINE);
    }
    // A dedicated `smoke` step runs only `smoke_test.zig`, unchained from the
    // serial suite, so `zig build smoke` is a fast published-package sanity
    // check. Zig 0.16's `zig build` has no `--test-filter`, so the isolation
    // must be wired as its own build step. Declared only when a smoke fixture
    // exists to avoid emitting a dead step.
    let has_smoke_test = test_filenames
        .iter()
        .any(|f| f.trim_end_matches("_test.zig") == "smoke");
    if has_smoke_test {
        content.push_str("    const smoke_step = b.step(\"smoke\", \"Run smoke tests only\");\n");
    }
    match dep_mode {
        crate::e2e::config::DependencyMode::Registry => {
            if !use_platform_registry_deps {
                content.push_str("\n    // Fetch the published Zig package from the registry.\n");
                let _ = writeln!(content, "    const {pkg_name}_dep = b.dependency(\"{pkg_name}\", .{{");
                content.push_str("        .target = target,\n");
                content.push_str("        .optimize = optimize,\n");
                let _ = writeln!(content, "    }});");
                let _ = writeln!(
                    content,
                    "    const {module_name}_module = {pkg_name}_dep.module(\"{module_name}\");"
                );
                let _ = writeln!(content, "    const {pkg_name}_lib_path = {pkg_name}_dep.path(\"lib\");");
                let _ = writeln!(
                    content,
                    "    const {pkg_name}_include_path = {pkg_name}_dep.path(\"include\");"
                );
                let _ = writeln!(content, "    {module_name}_module.addLibraryPath({pkg_name}_lib_path);");
                let _ = writeln!(
                    content,
                    "    {module_name}_module.addIncludePath({pkg_name}_include_path);"
                );
                let _ = writeln!(
                    content,
                    "    {module_name}_module.linkSystemLibrary(\"{ffi_lib_name}\", .{{}});"
                );
                push_extra_system_libs(&mut content, module_name, extra_system_libs);
                let _ = writeln!(content);
            } else {
                // Registry mode with per-platform assets: use multi-target lazy dependencies (Zig 0.13+).
                // Each platform variant is declared with .lazy = true so Zig only fetches
                // the one matching this build's target triple. The build script selects the
                // right dependency name based on the target via `b.lazyDependency(name, .{})`.
                content.push_str(
                    "\n    // Fetch the published Zig package from the registry (multi-target lazy dependency).\n",
                );
                content.push_str("    // Select the appropriate platform variant based on the target triple.\n");
                content.push_str("    const target_os = target.result.os.tag;\n");
                content.push_str("    const target_arch = target.result.cpu.arch;\n");
                content.push('\n');
                content.push_str(&format!(
                    "    const {pkg_name}_dep_name = if (target_os == .linux and target_arch == .x86_64)\n"
                ));
                content.push_str(&format!("        \"{pkg_name}_x86_64_unknown_linux_gnu\"\n"));
                content.push_str("    else if (target_os == .linux and target_arch == .aarch64)\n");
                content.push_str(&format!("        \"{pkg_name}_aarch64_unknown_linux_gnu\"\n"));
                content.push_str("    else if (target_os == .macos and target_arch == .aarch64)\n");
                content.push_str(&format!("        \"{pkg_name}_aarch64_apple_darwin\"\n"));
                content.push_str("    else if (target_os == .windows and target_arch == .x86_64)\n");
                content.push_str(&format!("        \"{pkg_name}_x86_64_pc_windows_msvc\"\n"));
                content.push_str("    else\n");
                content.push_str("        @panic(\"unsupported target — supported: linux-{x86_64,aarch64}, macos-arm64, windows-x86_64\");\n");
                content.push('\n');
                let _ = writeln!(
                    content,
                    "    const {pkg_name}_dep = b.lazyDependency({pkg_name}_dep_name, .{{"
                );
                content.push_str("        .target = target,\n");
                content.push_str("        .optimize = optimize,\n");
                let _ = writeln!(content, "    }}) orelse return;");
                let _ = writeln!(
                    content,
                    "    const {module_name}_module = {pkg_name}_dep.module(\"{module_name}\");"
                );
                // Conditionally link FFI from the fetched package's bundled lib/include.
                // If the fetched package's build.zig is the new distributable version,
                // it already exports a module with FFI linked, and these lines are
                // redundant but harmless. If the fetched package's build.zig is an old
                // development version (still references ../../target/release), these
                // lines ensure FFI linking works from the tarball's own lib/ directory.
                let _ = writeln!(content, "    const {pkg_name}_lib_path = {pkg_name}_dep.path(\"lib\");");
                let _ = writeln!(
                    content,
                    "    const {pkg_name}_include_path = {pkg_name}_dep.path(\"include\");"
                );
                let _ = writeln!(content, "    {module_name}_module.addLibraryPath({pkg_name}_lib_path);");
                let _ = writeln!(
                    content,
                    "    {module_name}_module.addIncludePath({pkg_name}_include_path);"
                );
                let _ = writeln!(
                    content,
                    "    {module_name}_module.linkSystemLibrary(\"{ffi_lib_name}\", .{{}});"
                );
                push_extra_system_libs(&mut content, module_name, extra_system_libs);
                let _ = writeln!(content);
            }
        }
        crate::e2e::config::DependencyMode::Local => {
            let _ = writeln!(
                content,
                "    const ffi_path = b.option([]const u8, \"ffi_path\", \"Path to directory containing lib{ffi_lib_name}\") orelse \"../../target/release\";"
            );
            let _ = writeln!(
                content,
                "    const ffi_include = b.option([]const u8, \"ffi_include_path\", \"Path to directory containing FFI header\") orelse \"{ffi_crate_path}/include\";"
            );
            let _ = writeln!(
                content,
                "    const ffi_path_lazy: std.Build.LazyPath = if (std.fs.path.isAbsolute(ffi_path)) .{{ .cwd_relative = ffi_path }} else b.path(ffi_path);"
            );
            let _ = writeln!(
                content,
                "    const ffi_include_path: std.Build.LazyPath = if (std.fs.path.isAbsolute(ffi_include)) .{{ .cwd_relative = ffi_include }} else b.path(ffi_include);"
            );
            let _ = writeln!(
                content,
                "    const ffi_header = b.pathJoin(&.{{ ffi_include, \"{ffi_header_name}\" }});"
            );
            let _ = writeln!(
                content,
                "    const translate_c = b.addTranslateC(.{{ .root_source_file = if (std.fs.path.isAbsolute(ffi_header)) .{{ .cwd_relative = ffi_header }} else b.path(ffi_header), .target = target, .optimize = optimize }});"
            );
            let _ = writeln!(content, "    translate_c.addIncludePath(ffi_include_path);");
            let _ = writeln!(content);
            let _ = writeln!(
                content,
                "    const {module_name}_module = b.addModule(\"{module_name}\", .{{"
            );
            let _ = writeln!(
                content,
                "        .root_source_file = b.path(\"../../packages/zig/src/{module_name}.zig\"),"
            );
            content.push_str("        .target = target,\n");
            content.push_str("        .optimize = optimize,\n");
            // Zig 0.16 requires explicit libc linking for any module that transitively
            // references stdlib C bindings (e.g. `c.getenv` via std.posix). The shared
            // binding module pulls in the FFI header, so libc is always required.
            content.push_str("        .link_libc = true,\n");
            content.push_str("    });\n");
            let _ = writeln!(
                content,
                "    {module_name}_module.addImport(\"c\", translate_c.createModule());"
            );
            let _ = writeln!(content, "    {module_name}_module.addLibraryPath(ffi_path_lazy);");
            let _ = writeln!(content, "    {module_name}_module.addIncludePath(ffi_include_path);");
            let _ = writeln!(
                content,
                "    {module_name}_module.linkSystemLibrary(\"{ffi_lib_name}\", .{{}});"
            );
            push_extra_system_libs(&mut content, module_name, extra_system_libs);
            // Add rpath support for macOS dylib runtime linking using the absolute path.
            let _ = writeln!(content, "    {module_name}_module.addRPath(ffi_path_lazy);");
            // Host-capsule passthrough: Local mode rebuilds the binding module from source,
            // so it must receive the same `tree_sitter` (host-capsule) import the published
            // package's build.zig wires in. The dependency itself is declared in build.zig.zon.
            for (capsule_module, _url, _hash) in capsule_deps {
                let _ = writeln!(
                    content,
                    "    const {capsule_module}_dep = b.dependency(\"{capsule_module}\", .{{ .target = target, .optimize = optimize }});"
                );
                let _ = writeln!(
                    content,
                    "    {module_name}_module.addImport(\"{capsule_module}\", {capsule_module}_dep.module(\"{capsule_module}\"));"
                );
            }
            let _ = writeln!(content);
        }
    }

    if needs_mock_server {
        content.push_str(MOCK_LAUNCHER_COMPILE);
        let _ = writeln!(content);
    }

    let mut prev_run: Option<String> = None;
    for filename in test_filenames {
        // Convert filename like "basic_test.zig" to a test name
        let test_name = filename.trim_end_matches("_test.zig");
        content.push_str(&format!("    const {test_name}_module = b.createModule(.{{\n"));
        content.push_str(&format!("        .root_source_file = b.path(\"src/{filename}\"),\n"));
        content.push_str("        .target = target,\n");
        content.push_str("        .optimize = optimize,\n");
        // Each test module also needs libc linking because it imports the binding
        // module (which references C stdlib symbols) and may directly call helpers
        // like `std.c.getenv` for env-var-driven mock-server URLs.
        content.push_str("        .link_libc = true,\n");
        content.push_str("    });\n");
        content.push_str(&format!(
            "    {test_name}_module.addImport(\"{module_name}\", {module_name}_module);\n"
        ));
        // Zig 0.16: addTest hashes its output binary path off the artifact `.name`.
        // Without an explicit name, every addTest call defaults to "test", colliding
        // in the cache — only one binary survives, every other addRunArtifact fails
        // with FileNotFound at its computed path. Setting a unique name per test
        // module produces a distinct .zig-cache/o/<hash>/<name> binary for each.
        //
        // Zig 0.16 ALSO defaults to the self-hosted backend on aarch64-linux for
        // Debug builds. That backend emits the test binary at a different cache
        // path (or with different permissions) than the build system's RunStep
        // computes when reading `getEmittedBin()`, so every `addRunArtifact` call
        // fails with `FileNotFound` at `.zig-cache/o/<hash>/<name>` even though
        // the compile step reports success. Forcing `.use_llvm = true` pins the
        // LLVM backend, which keeps the emitted binary at the path the RunStep
        // expects. Other Zig backends (x86_64 macOS/Linux) already default to
        // LLVM, so this is a no-op there.
        let (covered, end) = if measurable {
            ("alefCovered(b, coverage, ", ")")
        } else {
            ("", "")
        };
        content.push_str(&format!("    const {test_name}_tests = {covered}b.addTest(.{{\n"));
        content.push_str(&format!("        .name = \"{test_name}_test\",\n"));
        content.push_str(&format!("        .root_module = {test_name}_module,\n"));
        content.push_str("        .use_llvm = true,\n");
        content.push_str(&format!("    }}){end};\n"));
        // Add rpath support for macOS dylib runtime linking in test artifacts (Local mode only).
        // The test binary itself needs an rpath in its load commands to locate the FFI dylib when run.
        if matches!(dep_mode, crate::e2e::config::DependencyMode::Local) {
            content.push_str(&format!("    {test_name}_tests.root_module.addRPath(ffi_path_lazy);\n"));
        }
        // Run the test binary via `addRunArtifact`. When any fixture reads
        // files from `test_documents/` (arg type `file_path` or `bytes`),
        // also point the working directory at the repo-root `test_documents/`
        // so that `std.Io.Dir.cwd().readFileAlloc(...)` resolves paths like
        // `pdf/fake_memo.pdf` correctly. Other languages perform this chdir
        // in a per-suite hook (Go `TestMain`, Python conftest, Kotlin Gradle
        // `workingDir`); Zig has no equivalent test-suite init hook, so it
        // must happen at the build-step level.
        //
        // IMPORTANT: `setCwd` is only emitted when `has_file_fixtures` is
        // true. For consumers whose fixtures are mock-server-only, there is
        // no `test_documents/` directory. Zig's
        // RunStep chdirs into the path before execing the test binary; if
        // the directory does not exist, `chdir(2)` returns ENOENT and the
        // spawn fails with `FileNotFound` — even though the binary itself
        // was compiled successfully and exists in the zig cache.
        let run_name = format!("{test_name}_run");
        push_run_step_creation(&mut content, &run_name, test_name, needs_mock_server, alt_host);
        if measurable {
            // A cached run would write no coverage data. ~keep
            content.push_str(&format!("    {run_name}.has_side_effects = coverage != null;\n"));
        }
        push_run_step_config(
            &mut content,
            &run_name,
            has_file_fixtures,
            test_documents_path,
            &sorted_env(env, needs_mock_server),
        );

        // Sequence test runs to prevent cache races. All tests (including download_test)
        // depend on the previous test, ensuring serial execution rather than parallel.
        // This prevents download_test's clean_cache() from racing with other tests'
        // cache lookups.
        if let Some(prev_name) = &prev_run {
            // Depend on the previous test to enforce serial execution
            content.push_str(&format!("    {run_name}.step.dependOn(&{prev_name}.step);\n"));
        }
        content.push_str(&format!("    test_step.dependOn(&{run_name}.step);\n\n"));
        prev_run = Some(run_name);

        // The `smoke` step gets its OWN run artifact of the same compiled binary,
        // deliberately outside the serial chain, so `zig build smoke` executes
        // `smoke_test.zig` in isolation (no other test's cache mutation runs
        // alongside it). The binary compiles once; only the extra RunStep is new.
        if test_name == "smoke" {
            let smoke_run = format!("{test_name}_smoke_run");
            push_run_step_creation(&mut content, &smoke_run, test_name, needs_mock_server, alt_host);
            push_run_step_config(
                &mut content,
                &smoke_run,
                has_file_fixtures,
                test_documents_path,
                &sorted_env(env, needs_mock_server),
            );
            content.push_str(&format!("    smoke_step.dependOn(&{smoke_run}.step);\n\n"));
        }
    }

    if measurable {
        content.push_str(&build_coverage::refs_step(module_name));
    }
    content.push_str("}\n");
    if measurable {
        content.push_str(build_coverage::FUNCTIONS);
    }
    if needs_mock_server {
        content.push_str(MOCK_FOREIGN_EXECUTOR_FN);
    }
    content
}

/// Environment variables as key/value pairs. `env` is a `BTreeMap`, so `iter()` already
/// yields a stable alphabetical order -- the emitted `build.zig` is deterministic across
/// runs without a separate sort.
///
/// A launched run step drops `MOCK_SERVER_URL`: the launcher reads a preset value as a server
/// owned by whoever runs the suite, which only the inherited environment can say. ~keep
fn sorted_env(env: &std::collections::BTreeMap<String, String>, launched: bool) -> Vec<(&String, &String)> {
    env.iter()
        .filter(|(key, _)| !launched || key.as_str() != "MOCK_SERVER_URL")
        .collect()
}

/// The `build.zig` step that compiles [`MOCK_LAUNCHER_FILE`] for the host.
const MOCK_LAUNCHER_COMPILE: &str = r#"    // Every test binary runs under this launcher, which owns a mock server for as long as the
    // binary runs. A server spawned while configuring dies with the configure process. ~keep
    const mock_server_launcher = b.addExecutable(.{
        .name = "mock_server_launcher",
        .root_module = b.createModule(.{
            .root_source_file = b.path("mock_server_launcher.zig"),
            .target = b.graph.host,
            .optimize = .Debug,
            .link_libc = true,
        }),
        .use_llvm = true,
    });
"#;

/// The `build.zig` helper naming the executor of a foreign test binary. Zig only applies `-fqemu`
/// and its siblings to the run step's first argument, which here is the host launcher.
const MOCK_FOREIGN_EXECUTOR_FN: &str = r#"
// Zig wraps only argv[0] in an executor, and that is the launcher, so name the test binary's here. ~keep
fn addForeignExecutorArgs(b: *std.Build, run: *std.Build.Step.Run, target: std.Build.ResolvedTarget) void {
    const host = b.graph.host.result;
    switch (std.zig.system.getExternalExecutor(b.graph.io, &target.result, .{
        .host_cpu_arch = host.cpu.arch,
        .host_os_tag = host.os.tag,
        // `.static` skips a dynamic-linker probe that cannot change which executor applies. ~keep
        .link_mode = .static,
        .link_libc = true,
    })) {
        .qemu => |name| run.addThirdPartyEnabledArgQemu(.{ .enabled = name }),
        .wine => |name| run.addThirdPartyEnabledArgWine(.{ .enabled = name }),
        .darling => |name| run.addThirdPartyEnabledArgDarling(.{ .enabled = name }),
        .wasmtime => |name| {
            run.addThirdPartyEnabledArgWasmtime(.{ .enabled = name });
            run.addThirdPartyEnabledArgWasmtime(.{ .enabled = "--dir=." });
        },
        else => {},
    }
}
"#;

/// File name of the launcher source emitted beside `build.zig` when a suite needs the mock server.
pub(super) const MOCK_LAUNCHER_FILE: &str = "mock_server_launcher.zig";

/// Declare the run step `run_var` for `{test_name}_tests`, going through the mock-server
/// launcher when the suite needs it. The launcher hands stdin and stdout to the test binary, so
/// Zig's test-runner protocol keeps working.
fn push_run_step_creation(
    content: &mut String,
    run_var: &str,
    test_name: &str,
    needs_mock_server: bool,
    alt_host: &str,
) {
    if !needs_mock_server {
        content.push_str(&format!("    const {run_var} = b.addRunArtifact({test_name}_tests);\n"));
        return;
    }
    content.push_str(&crate::e2e::template_env::render(
        "zig/mock_server_run.zig.jinja",
        crate::alef_context! { run_var => run_var, test_name => test_name, alt_host => alt_host },
    ));
}

/// Emit the working-directory and env-var wiring shared by every
/// `addRunArtifact` step. `run_var` is the Zig identifier of the run step to
/// configure. Kept identical across the chained-suite run and the standalone
/// `smoke` run so both see the same fixtures.
fn push_run_step_config(
    content: &mut String,
    run_var: &str,
    has_file_fixtures: bool,
    test_documents_path: &str,
    sorted_env: &[(&String, &String)],
) {
    // Point the working directory at the repo-root `test_documents/` so fixtures
    // that read files (arg type `file_path`/`bytes`) resolve. Only emitted when
    // file fixtures exist. A missing directory is therefore a missing required fixture and should
    // fail the run rather than silently running relative file reads from the wrong directory. ~keep
    if has_file_fixtures {
        content.push_str(&crate::e2e::template_env::render(
            "zig/guarded_set_cwd.zig.jinja",
            crate::alef_context! { run_var => run_var, test_documents_path => test_documents_path },
        ));
    }
    for (key, value) in sorted_env {
        content.push_str(&format!(
            "    {run_var}.setEnvironmentVariable(\"{key}\", \"{value}\");\n"
        ));
    }
}

// ---------------------------------------------------------------------------
// HTTP server test rendering — shared-driver integration
// ---------------------------------------------------------------------------

/// Renderer that emits Zig `test "..." { ... }` blocks targeting a mock server
/// via `std.http.Client`. Satisfies [`client::TestClientRenderer`] so the shared
/// [`client::http_call::render_http_test`] driver drives the call sequence.
#[cfg(test)]
#[path = "build_tests.rs"]
mod zig_build_tests;
