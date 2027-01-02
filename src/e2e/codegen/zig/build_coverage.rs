//! `zig build test -Dcoverage`: line coverage of the binding package.
//!
//! Zig has no coverage option. LLVM's gcov pass instruments the bitcode of each test binary, Zig
//! links the result with the profile runtime rustup ships, and `llvm-cov gcov` reads it. Zig only
//! compiles what is referenced, so a further binary references every public declaration: without
//! it a function no test calls would be missing from the total rather than uncovered. ~keep

/// The test source that references the whole binding.
pub(super) const REFS_FILE: &str = "alef_coverage_refs.zig";

/// The declaration of the options, at the head of `build`.
pub(super) const OPTIONS_LINE: &str = "    const coverage = alefCoverage(b);\n";

/// The Zig functions `build` calls, appended after it.
pub(super) const FUNCTIONS: &str = r#"
// `-Dcoverage` measures the binding: LLVM's gcov pass instruments each test binary's bitcode,
// which Zig then links with the profile runtime.
const AlefCoverage = struct { out: []const u8, llvm_tools: []const u8, profiler_runtime: []const u8 };

fn alefCoverage(b: *std.Build) ?AlefCoverage {
    const out = b.option([]const u8, "coverage", "Absolute directory for gcov data of the binding");
    const llvm_tools = b.option([]const u8, "llvm-tools", "Directory of rustup's llvm-tools");
    const profiler_runtime = b.option([]const u8, "profiler-runtime", "Path of rustup's profiler_builtins");
    return .{
        .out = out orelse return null,
        .llvm_tools = llvm_tools orelse @panic("-Dcoverage needs -Dllvm-tools"),
        .profiler_runtime = profiler_runtime orelse @panic("-Dcoverage needs -Dprofiler-runtime"),
    };
}

fn alefCovered(b: *std.Build, coverage: ?AlefCoverage, tests: *std.Build.Step.Compile) *std.Build.Step.Compile {
    const options = coverage orelse return tests;
    tests.bundle_ubsan_rt = false;
    const dir = b.pathJoin(&.{ options.out, tests.name });
    const mkdir = b.addSystemCommand(&.{ "mkdir", "-p", dir });
    mkdir.has_side_effects = true;
    // The pass writes its notes into the working directory, so it must run every time.
    const opt = b.addSystemCommand(&.{ b.pathJoin(&.{ options.llvm_tools, "opt" }), "-passes=insert-gcov-profiling" });
    opt.step.dependOn(&mkdir.step);
    opt.setCwd(.{ .cwd_relative = dir });
    opt.has_side_effects = true;
    opt.addFileArg(tests.getEmittedLlvmBc());
    opt.addArg("-o");
    const bitcode = opt.addOutputFileArg("covered.bc");
    const llc = b.addSystemCommand(&.{ b.pathJoin(&.{ options.llvm_tools, "llc" }), "-O0", "-filetype=obj", "-relocation-model=pic" });
    llc.addFileArg(bitcode);
    llc.addArg("-o");
    const object = llc.addOutputFileArg("covered.o");
    // llc warns about CPU features that a newer LLVM than Zig's does not know.
    _ = llc.captureStdErr(.{});
    const module = b.createModule(.{
        .target = tests.root_module.resolved_target,
        .optimize = tests.root_module.optimize,
        .link_libc = true,
    });
    module.addObjectFile(object);
    module.addObjectFile(.{ .cwd_relative = options.profiler_runtime });
    // The object does not name the libraries its modules link.
    for (tests.root_module.getGraph().modules) |linked| {
        module.link_objects.appendSlice(b.allocator, linked.link_objects.items) catch @panic("OOM");
        module.lib_paths.appendSlice(b.allocator, linked.lib_paths.items) catch @panic("OOM");
        module.rpaths.appendSlice(b.allocator, linked.rpaths.items) catch @panic("OOM");
    }
    return b.addExecutable(.{ .name = tests.name, .root_module = module, .use_llvm = true });
}
"#;

/// The binary that references every public declaration, built with the suite under `-Dcoverage`.
pub(super) fn refs_step(module_name: &str) -> String {
    format!(
        r#"    if (coverage != null) {{
        const refs_module = b.createModule(.{{
            .root_source_file = b.path("src/{REFS_FILE}"),
            .target = target,
            .optimize = optimize,
            .link_libc = true,
        }});
        refs_module.addImport("{module_name}", {module_name}_module);
        const refs_tests = b.addTest(.{{
            .name = "alef_coverage_refs",
            .root_module = refs_module,
            .use_llvm = true,
        }});
        // Building it writes the notes that list every line; running it would add nothing.
        test_step.dependOn(&alefCovered(b, coverage, refs_tests).step);
    }}
"#
    )
}

/// [`REFS_FILE`]. Only declarations nested in the binding are walked, so an alias or a re-export
/// is not followed. A generic function has no code until it is called and stays unmeasured. ~keep
pub(super) fn refs_source(module_name: &str) -> String {
    format!(
        r#"const std = @import("std");
const binding = @import("{module_name}");

fn refAll(comptime T: type) void {{
    inline for (comptime std.meta.declarations(T)) |name| {{
        _ = &@field(T, name);
        if (@TypeOf(@field(T, name)) == type) {{
            const Decl = @field(T, name);
            if (comptime std.mem.eql(u8, @typeName(Decl), @typeName(T) ++ "." ++ name)) {{
                switch (@typeInfo(Decl)) {{
                    .@"struct", .@"enum", .@"union", .@"opaque" => refAll(Decl),
                    else => {{}},
                }}
            }}
        }}
    }}
}}

test "alef coverage: every public declaration" {{
    refAll(binding);
}}
"#
    )
}
