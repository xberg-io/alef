//! A fixture's `repeat` (#1263) and `follow_up` (#1264) in Zig.

use crate::e2e::fixture::Fixture;
use heck::ToSnakeCase;
use std::fmt::Write as FmtWrite;

/// The helper a repeated call hands each earlier result to. The wrapper returns strings and JSON
/// as `[]u8` owned by the C allocator, and handles as structs with a `free` or `deinit`.
const RELEASE: &str = "alefRelease";

const RELEASE_HELPER: &str = r#"fn alefRelease(value: anytype) void {
    const T = @TypeOf(value);
    if (T == []u8 or T == [:0]u8) {
        std.heap.c_allocator.free(value);
    } else switch (@typeInfo(T)) {
        .optional => if (value) |inner| alefRelease(inner),
        .@"struct" => if (@hasDecl(T, "free")) {
            var owned = value;
            owned.free();
        } else if (@hasDecl(T, "deinit")) {
            var owned = value;
            owned.deinit();
        },
        else => {},
    }
}
"#;

/// Make `call` once and release what it returned.
pub(super) fn released_call(call: &str, returns_error_union: bool) -> String {
    let try_kw = if returns_error_union { "try " } else { "" };
    format!("{RELEASE}({try_kw}{call});")
}

/// Append the helper to a file that names it.
pub(super) fn append_release_helper(out: &mut String) {
    if out.contains(RELEASE) {
        out.push('\n');
        out.push_str(RELEASE_HELPER);
    }
}

/// Add `fixture`'s follow-up calls to the test already rendered at the end of `out`.
///
/// Zig forbids shadowing, so each step is a function of its own, which the test calls after its
/// own assertions and before its deferred cleanup runs. ~keep
pub(super) fn append_follow_ups(
    out: &mut String,
    fixture: &Fixture,
    mut render_body: impl FnMut(&mut String, &Fixture),
) {
    // A test that skips itself returns early; a call after that would be unreachable code.
    if fixture.follow_up.is_empty() || out.trim_end().ends_with("return error.SkipZigTest;\n}") {
        return;
    }
    let Some(end) = out.rfind("\n}\n").map(|at| at + 1) else {
        return;
    };
    let mut calls = String::new();
    let mut functions = String::new();
    for (index, step) in fixture.follow_up_fixtures().enumerate() {
        let name = format!("follow_up_{}_{}", index + 1, fixture.id.to_snake_case());
        let _ = writeln!(calls, "    try {name}();");
        let _ = writeln!(functions, "\nfn {name}() !void {{");
        render_body(&mut functions, &step);
        let _ = writeln!(functions, "}}");
    }
    out.insert_str(end, &calls);
    out.push_str(&functions);
}
