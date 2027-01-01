//! The `setup`, `follow_up` and `cleanup` calls around a Rust test's main call.

use std::fmt::Write as FmtWrite;

use crate::e2e::fixture::Fixture;

use super::test_function::CallBody;

/// Runs a `cleanup` call when the test body is left, by an assertion's panic too. A `cleanup`
/// call that panics while the test is already failing must not abort the process. ~keep
const CLEANUP_GUARD: &str = r"    struct Cleanup<F: FnMut()>(F);
    impl<F: FnMut()> Drop for Cleanup<F> {
        fn drop(&mut self) {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&mut self.0));
            if let Err(payload) = outcome
                && !std::thread::panicking()
            {
                std::panic::resume_unwind(payload);
            }
        }
    }
";

/// Every call of a test besides the main one, rendered.
pub(super) struct Steps {
    setup: Vec<CallBody>,
    follow_up: Vec<CallBody>,
    cleanup: Vec<CallBody>,
}

impl Steps {
    pub(super) fn render(fixture: &Fixture, render: impl Fn(&Fixture) -> CallBody) -> Self {
        Self {
            setup: fixture.setup_fixtures().map(|step| render(&step)).collect(),
            follow_up: fixture.follow_up_fixtures().map(|step| render(&step)).collect(),
            cleanup: fixture.cleanup_fixtures().map(|step| render(&step)).collect(),
        }
    }

    /// Whether the test needs a runtime. A `cleanup` call never does: a fixture with an async
    /// one is excluded.
    pub(super) fn is_async(&self) -> bool {
        self.setup.iter().chain(&self.follow_up).any(|step| step.is_async)
    }

    /// Write the cleanup guards, the `setup` calls, `main` and the `follow_up` calls. Each call
    /// runs in a block of its own, before the main call's handle is torn down. ~keep
    pub(super) fn write(&self, out: &mut String, main: &str) {
        if !self.cleanup.is_empty() {
            out.push_str(CLEANUP_GUARD);
        }
        // Locals drop in reverse, so the last guard declared runs first.
        for (index, step) in self.cleanup.iter().enumerate().rev() {
            let _ = writeln!(out, "    let _cleanup{index} = Cleanup(|| {{");
            out.push_str(&step.body);
            out.push_str(&step.teardown);
            let _ = writeln!(out, "    }});");
        }
        write_blocks(out, &self.setup);
        out.push_str(main);
        write_blocks(out, &self.follow_up);
    }
}

fn write_blocks(out: &mut String, steps: &[CallBody]) {
    for step in steps {
        let _ = writeln!(out, "    {{");
        out.push_str(&step.body);
        out.push_str(&step.teardown);
        let _ = writeln!(out, "    }}");
    }
}
