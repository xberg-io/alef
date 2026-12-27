const std = @import("std");
const sample = @import("sample");

fn some(present: i32, value: [*c]const u8) [*c]const u8 {
    return if (present != 0) value else null;
}

const Scorer = struct {
    pub fn maybe_count(_: *Scorer, present: i32) [*c]const u8 {
        return some(present, "5");
    }
    pub fn maybe_offset(_: *Scorer, present: i32) anyerror![*c]const u8 {
        return some(present, "-7");
    }
    pub fn maybe_label(_: *Scorer, present: i32) [*c]const u8 {
        return some(present, "\"tag\"");
    }
    pub fn maybe_delay(_: *Scorer, present: i32) [*c]const u8 {
        return some(present, "20");
    }
    pub fn delay(_: *Scorer) u64 {
        return 1500;
    }
    pub fn checked_delay(_: *Scorer) anyerror!u64 {
        return 1600;
    }
    pub fn small(_: *Scorer) u8 {
        return 7;
    }
    pub fn ratio(_: *Scorer) f64 {
        return 2.5;
    }
    pub fn checked_count(_: *Scorer) anyerror!u32 {
        return 3_000_000_000;
    }
    pub fn checked_flag(_: *Scorer) anyerror!bool {
        return true;
    }
};

pub fn main() !void {
    var scorer = Scorer{};
    const vtable = sample.make_scorer_vtable(Scorer, &scorer);
    if (sample.register_scorer("host", vtable, &scorer, null) != 0) return error.Register;
    const output = try sample.run_scorer();
    std.debug.print("{s}\n", .{output});
}
