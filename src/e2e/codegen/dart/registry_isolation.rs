//! Keeping cases that clear a native plugin registry away from the rest of a Dart suite.
//!
//! `dart test` runs every file as an isolate of one process, so such cases are rendered into
//! their own file, run by a `dart test` child process.

use crate::core::hash::{self, CommentStyle};

/// The `*_test.dart` file that runs `isolated_name` in a process of its own.
pub(super) fn render_runner(category: &str, isolated_name: &str) -> String {
    let header = hash::e2e_header(CommentStyle::DoubleSlash);
    format!(
        "{header}import 'dart:io';\n\
         import 'dart:isolate';\n\
         \n\
         import 'package:test/test.dart';\n\
         \n\
         void main() {{\n\
         \x20 // These cases clear a process-global plugin registry, which every suite of one\n\
         \x20 // `dart test` process shares.\n\
         \x20 test('{category}: registry-clearing cases, in their own process', () async {{\n\
         \x20   // Another suite may have changed the working directory, which every suite shares.\n\
         \x20   final packages = File.fromUri((await Isolate.packageConfig)!);\n\
         \x20   final result = await Process.run('dart', ['test', 'test/{isolated_name}'],\n\
         \x20       workingDirectory: packages.parent.parent.path, runInShell: Platform.isWindows);\n\
         \x20   expect(result.exitCode, 0, reason: '${{result.stdout}}\\n${{result.stderr}}');\n\
         \x20   if (RegExp(r' ~[1-9]').hasMatch('${{result.stdout}}')) {{\n\
         \x20     markTestSkipped('${{result.stdout}}');\n\
         \x20   }}\n\
         \x20 }}, timeout: const Timeout(Duration(minutes: 10)));\n\
         }}\n"
    )
}
