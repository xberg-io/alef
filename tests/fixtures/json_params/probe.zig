const std = @import("std");
const sample = @import("sample_core.zig");

var checks: u32 = 0;

fn checkText(actual: []u8, expected: []const u8) !void {
    defer std.heap.c_allocator.free(actual);
    if (!std.mem.eql(u8, actual, expected)) {
        std.debug.print("check {d}: expected {s}, got {s}\n", .{ checks + 1, expected, actual });
        return error.CheckFailed;
    }
    checks += 1;
}

pub fn main() !void {
    const text = "{\"type\":\"string\"}";
    // A slice that is not NUL-terminated where it ends.
    const slice: []const u8 = (text ++ "trailing")[0..text.len];

    try checkText(try sample.free_schema(slice), text);
    try checkText(try sample.free_optional_schema(null), "none");
    try checkText(try sample.free_optional_schema(slice), text);

    var route = try sample.new_route();
    defer route.free();
    try checkText(try route.request_schema(slice), text);
    try checkText(try route.params_schema(null), "none");
    try checkText(try route.params_schema(slice), text);

    var stored = try sample.with_schema_route(slice);
    defer stored.free();
    try checkText(try stored.stored(), text);
    var absent = try sample.with_optional_schema_route(null);
    defer absent.free();
    try checkText(try absent.stored(), "none");
    var present = try sample.with_optional_schema_route(slice);
    defer present.free();
    try checkText(try present.stored(), text);

    std.debug.print("json parameters: {d} checks passed\n", .{checks});
}
