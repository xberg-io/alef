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

fn checkText(actual: []u8, expected: []const u8) !void {
    defer std.heap.c_allocator.free(actual);
    if (!std.mem.eql(u8, actual, expected)) {
        std.debug.print("check {d}: expected {s}, got {s}\n", .{ checks + 1, expected, actual });
        return error.CheckFailed;
    }
    checks += 1;
}

fn pace(value: ?sample.Pace) ?i64 {
    return if (value) |found| @intFromEnum(found) else null;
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

    try check(try sample.free_pace(null), 0);
    try check(try sample.free_pace(.fast), 2);
    try check(try sample.free_flag(null), 9);
    try check(try sample.free_flag(false), 0);
    try check(try sample.free_flag(true), 1);

    const line = "{\"kind\":\"line\",\"length\":5}";
    try check(try sample.free_measure(null), 0);
    try check(try sample.free_measure(line), 105);
    try checkText(try sample.free_echo(line), line);
    try check(try timer.measure(line), 105);
    try check(pace(try sample.free_keep(null)), null);
    try check(pace(try sample.free_keep(.fast)), 1);
    try check(pace(try timer.pace(.slow)), 0);
    try check(pace(try sample.preset_timer(.fast)), 1);
    try check(try sample.rate_timer(null), 0);
    try check(try sample.rate_timer(.fast), 2);
    try check(try sample.free_gauge("{\"kind\":\"level\",\"mark\":5}"), 105);
    try check(try sample.free_gauge("{\"kind\":\"blank\"}"), 1);
    var marked = try sample.marked_clock(7);
    defer marked.free();
    try check(try marked.mark(), 7);
    var opened = try sample.open_clock(8);
    defer opened.free();
    try check(try opened.mark(), 8);
    std.debug.print("absent arguments: {d} checks passed\n", .{checks});
}
