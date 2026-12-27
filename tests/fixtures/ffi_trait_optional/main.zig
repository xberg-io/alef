const std = @import("std");
const sample = @import("sample");

fn text(value: [*c]const u8) []const u8 {
    return if (value == null) "null" else std.mem.span(value);
}

var buffer: [256]u8 = undefined;

const Scorer = struct {
    pub fn describe(_: *Scorer, flag: [*c]const u8, count: [*c]const u8, offset: [*c]const u8, ratio: [*c]const u8, wait: u64, maybe_wait: [*c]const u8) anyerror![*c]const u8 {
        const values = .{ text(flag), text(count), text(offset), text(ratio), wait, text(maybe_wait) };
        const out = try std.fmt.bufPrintSentinel(&buffer, "{s} {s} {s} {s} {d} {s}", values, 0);
        return out.ptr;
    }
};

pub fn main() !void {
    var scorer = Scorer{};
    const vtable = sample.make_scorer_vtable(Scorer, &scorer);
    if (sample.register_scorer("host", vtable, &scorer, null) != 0) return error.Register;
    const output = try sample.run_scorer();
    std.debug.print("{s}\n", .{output});
}
