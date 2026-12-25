const std = @import("std");
const sample = @import("sample_core.zig");

var checks: u32 = 0;

fn check(actual: ?i64, expected: ?i64) !void {
    if (actual != expected) {
        std.debug.print("check {d}: expected {?d}, got {?d}\n", .{ checks + 1, expected, actual });
        return error.CheckFailed;
    }
    checks += 1;
}

pub fn main() !void {
    try check(try sample.free_span(null), null);
    try check(try sample.free_span(0), 0);
    try check(try sample.free_span(5), 5);
    try check(@intCast(try sample.free_length(7)), 7);
    var timer = try sample.new_timer();
    defer timer.free();
    try check(try timer.span(null), null);
    try check(try timer.span(0), 0);
    std.debug.print("absent arguments: {d} checks passed\n", .{checks});
}
