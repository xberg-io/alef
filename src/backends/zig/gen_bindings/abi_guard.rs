//! Zig has no library load hook, so each public function that calls into the library checks its ABI
//! version first.

use crate::backends::zig::template_env::render;

const CHECK: &str = "_require_abi_version();";

/// Adds the version check to every `pub fn` in `module` whose body calls a `{prefix}_` export, and
/// appends the function it calls. `checkAbiVersion` is left alone: it reports a mismatch as an error.
pub(super) fn guard_entry_points(module: &str, prefix: &str, version: u32) -> String {
    let lines: Vec<&str> = module.lines().collect();
    let call = format!("c.{prefix}_");
    let mut guards: Vec<(usize, String)> = Vec::new();
    for (start, line) in lines.iter().enumerate() {
        let declaration = line.trim_start();
        if !declaration.starts_with("pub fn ") || declaration.starts_with("pub fn checkAbiVersion(") {
            continue;
        }
        let indent = &line[..line.len() - declaration.len()];
        let Some(open) = (start..lines.len()).find(|&index| lines[index].trim_end().ends_with('{')) else {
            continue;
        };
        let close = format!("{indent}}}");
        let calls_library = lines[open + 1..]
            .iter()
            .take_while(|line| line.trim_end() != close)
            .any(|line| line.contains(&call));
        if calls_library {
            guards.push((open, format!("{indent}    {CHECK}")));
        }
    }

    let mut guarded = String::with_capacity(module.len() + guards.len() * 40);
    let mut guards = guards.into_iter().peekable();
    for (index, line) in lines.iter().enumerate() {
        guarded.push_str(line);
        guarded.push('\n');
        if let Some((_, guard)) = guards.next_if(|(open, _)| *open == index) {
            guarded.push_str(&guard);
            guarded.push('\n');
        }
    }
    guarded.push('\n');
    guarded.push_str(&render("abi_guard.jinja", crate::alef_context! { prefix, version }));
    guarded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_guard_only_public_functions_that_call_the_library() {
        let module = "\
pub const Service = struct {
    pub fn start(self: *Service) void {
        _ = c.demo_service_start(self.handle);
    }
    pub fn name(self: *Service) []const u8 {
        return self.name;
    }
};
pub fn checkAbiVersion() error{AbiVersionMismatch}!void {
    if (c.demo_abi_version() != 3) return error.AbiVersionMismatch;
}
";
        let guarded = guard_entry_points(module, "demo", 3);

        assert_eq!(
            guarded.split("\nvar _abi_checked").next().unwrap(),
            module.replace(
                "pub fn start(self: *Service) void {\n",
                "pub fn start(self: *Service) void {\n        _require_abi_version();\n"
            )
        );
        assert_eq!(guarded.matches("fn _require_abi_version() void {").count(), 1);
    }
}
