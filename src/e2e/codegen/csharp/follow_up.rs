//! A fixture's `follow_up` calls in a C# test: each step becomes a private method that the main
//! test calls after its assertions and before its teardown.

use heck::ToUpperCamelCase;

use crate::e2e::fixture::Fixture;

fn helper_name(fixture: &Fixture, position: usize) -> String {
    format!("FollowUp_{}_{position}", fixture.id.to_upper_camel_case())
}

fn is_async(helper: &str) -> bool {
    helper.contains("private async Task ")
}

/// The `[Fact(Skip = ..)]` line of a refused method.
fn skip_attribute(method: &str) -> Option<&str> {
    method.lines().find(|line| line.trim_start().starts_with("[Fact(Skip"))
}

/// Turn a step rendered as a test into a private method, keeping a skip attribute for
/// [`join`] to move onto the main test. A stub the step declares is renamed, because C# declares
/// it in the test class beside the main test's.
pub(super) fn into_helper(method: &str, class_decls: &mut [String], step: &Fixture, position: usize) -> String {
    let name = step.id.to_upper_camel_case();
    let stub = format!(
        "TestStub_{}",
        crate::e2e::escape::sanitize_ident(&step.id).to_upper_camel_case()
    );
    let renamed_stub = format!("{stub}Then{position}");
    for declaration in class_decls {
        *declaration = declaration.replace(&stub, &renamed_stub);
    }
    let helper = helper_name(step, position);
    method
        .split_inclusive('\n')
        .filter(|line| line.trim() != "[Fact]")
        .collect::<String>()
        .replacen(
            &format!("public async Task Test_{name}("),
            &format!("private async Task {helper}("),
            1,
        )
        .replacen(
            &format!("public void Test_{name}("),
            &format!("private void {helper}("),
            1,
        )
        .replace(&stub, &renamed_stub)
}

/// Add the calls to the step methods, and the teardown they deferred, to the main test, then
/// append the step methods.
pub(super) fn join(main: String, fixture: &Fixture, helpers: Vec<String>, teardown: Vec<String>) -> String {
    if helpers.is_empty() {
        return main;
    }
    let calls: String = helpers
        .iter()
        .enumerate()
        .map(|(index, helper)| {
            let awaited = if is_async(helper) { "await " } else { "" };
            format!("{awaited}{}();\n", helper_name(fixture, index + 1))
        })
        .collect();
    let teardown: String = teardown.iter().map(|line| format!("{line}\n")).collect();
    let indented = |text: &str, spaces: usize| -> String {
        text.lines()
            .map(|line| format!("{}{line}\n", " ".repeat(spaces)))
            .collect()
    };

    let mut main = main;
    // A trait-bridge test unregisters in `finally`, so the calls end its `try` block.
    if let Some(finally) = main.rfind("\n            finally\n") {
        let end_of_try = main[..finally].rfind('\n').map_or(0, |at| at + 1);
        let end_of_finally = main.rfind("\n            }\n").map_or(main.len(), |at| at + 1);
        main.insert_str(end_of_finally, &indented(&teardown, 16));
        main.insert_str(end_of_try, &indented(&calls, 16));
    } else if teardown.is_empty() {
        let end = main.rfind("\n        }").map_or(main.len(), |at| at + 1);
        main.insert_str(end, &indented(&calls, 12));
    } else {
        // Only a step registered a backend: guard the whole body, so a failed assertion
        // still unregisters it.
        let body_start = main.find("\n        {\n").map_or(0, |at| at + "\n        {\n".len());
        let end = main.rfind("\n        }").map_or(main.len(), |at| at + 1);
        let guarded: String = main[body_start..end]
            .lines()
            .map(|line| {
                if line.is_empty() {
                    "\n".to_string()
                } else {
                    format!("    {line}\n")
                }
            })
            .collect();
        let block = format!(
            "            try\n            {{\n{guarded}{}            }}\n            finally\n            {{\n{}            \
             }}\n",
            indented(&calls, 16),
            indented(&teardown, 16)
        );
        main.replace_range(body_start..end, &block);
    }

    if helpers.iter().any(|helper| is_async(helper)) {
        let name = fixture.id.to_upper_camel_case();
        main = main.replacen(
            &format!("public void Test_{name}("),
            &format!("public async Task Test_{name}("),
            1,
        );
    }
    // A step that cannot run skips the whole test, as it does in the other languages.
    if let Some(skip) = helpers.iter().find_map(|helper| skip_attribute(helper))
        && skip_attribute(&main).is_none()
    {
        main = main.replacen("        [Fact]", skip, 1);
    }
    for helper in helpers {
        main.push('\n');
        main.extend(
            helper
                .split_inclusive('\n')
                .filter(|line| !line.trim_start().starts_with("[Fact")),
        );
    }
    main
}
