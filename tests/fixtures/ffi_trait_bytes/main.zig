const std = @import("std");
const sample = @import("sample");

const Scorer = struct {
    pub fn render(_: *Scorer) []const u8 {
        return &.{ 1, 0, 255 };
    }
    pub fn checked_render(_: *Scorer, fail: i32) anyerror![]const u8 {
        if (fail != 0) return error.boom;
        return &.{ 2, 0 };
    }
    pub fn maybe_render(_: *Scorer, present: i32) ?[]const u8 {
        return if (present != 0) &.{3} else null;
    }
    pub fn checked_maybe_render(_: *Scorer, present: i32) anyerror!?[]const u8 {
        return if (present != 0) &.{ 4, 0, 4 } else null;
    }
    pub fn blank(_: *Scorer) []const u8 {
        return "";
    }
    pub fn maybe_blank(_: *Scorer) ?[]const u8 {
        return "";
    }
    pub fn echo(_: *Scorer, buffer: [*c]const u8) []const u8 {
        return buffer[0..2];
    }
};

pub fn main() !void {
    var scorer = Scorer{};
    const vtable = sample.make_scorer_vtable(Scorer, &scorer);
    if (sample.register_scorer("host", vtable, &scorer, null) != 0) return error.Register;
    const output = try sample.run_scorer();
    std.debug.print("{s}\n", .{output});
}
