//! Keeping cases that clear a native plugin registry away from the rest of a Dart suite.
//!
//! `dart test` runs every file as an isolate of one process, and the registries are
//! process-global Rust statics, so a `clear_*` call removes the built-ins every later file
//! expects. Such cases are rendered into their own file, run by a `dart test` child process.

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::hash::{self, CommentStyle};
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

/// Whether running `fixture`, or one of its follow-up steps, clears a plugin registry: it calls
/// a bridge's `clear_fn`, or it registers a backend, which the suite's `tearDownAll` clears.
pub(super) fn clears_a_registry(fixture: &Fixture, e2e_config: &E2eConfig, config: &ResolvedCrateConfig) -> bool {
    std::iter::once(fixture.clone())
        .chain(fixture.follow_up_fixtures())
        .any(|step| {
            let call = e2e_config.resolve_call_for_fixture(
                step.call.as_deref(),
                &step.id,
                &step.resolved_category(),
                &step.tags,
                &step.input,
            );
            config.trait_bridges_for(Language::Dart).any(|bridge| {
                let clears = bridge.clear_fn.as_deref().is_some_and(|clear| {
                    step.call.as_deref() == Some(clear) || call.core_lookup_name("dart").as_deref() == Some(clear)
                });
                let registers = bridge
                    .register_fn
                    .as_deref()
                    .is_some_and(|register| step.id.contains(register));
                clears || registers
            })
        })
}

/// The `*_test.dart` file that runs `isolated_name` in a process of its own.
pub(super) fn render_runner(category: &str, isolated_name: &str) -> String {
    let header = hash::e2e_header(CommentStyle::DoubleSlash);
    format!(
        "{header}import 'dart:io';\n\
         \n\
         import 'package:test/test.dart';\n\
         \n\
         void main() {{\n\
         \x20 // These cases clear a process-global plugin registry, which every suite of one\n\
         \x20 // `dart test` process shares.\n\
         \x20 test('{category}: registry-clearing cases, in their own process', () async {{\n\
         \x20   final result = await Process.run('dart', ['test', 'test/{isolated_name}'], runInShell: Platform.isWindows);\n\
         \x20   expect(result.exitCode, 0, reason: '${{result.stdout}}\\n${{result.stderr}}');\n\
         \x20 }}, timeout: const Timeout(Duration(minutes: 10)));\n\
         }}\n"
    )
}
